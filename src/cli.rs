use diskclean::clean::{
    clean_rules, create_plan, format_clean_text, load_plan, verify_plan,
};
use diskclean::fsutil::expand_env;
use diskclean::model::{
    format_bytes, new_request_id, CleanReport, Rule, RuleFile, SuggestReport, SCHEMA_VERSION,
    TOOL_VERSION,
};
use diskclean::rules::{load_rules, load_rules_existing, rules_path, save_rules, upsert_rule};
use diskclean::scan::{format_scan_text, scan_rules, scan_with_suggestions};
use diskclean::suggest::{default_suggest_roots, suggest_and_report};
use diskclean::winutil::{is_admin, shell_execute_runas};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process;
use std::thread::sleep;
use std::time::{Duration, Instant};

const EXIT_OK: i32 = 0;
const EXIT_VALIDATION: i32 = 1;
const EXIT_USAGE: i32 = 2;
const EXIT_UNKNOWN_RULE: i32 = 3;
const EXIT_RULES_MISSING: i32 = 4;
const EXIT_UAC_CANCELLED: i32 = 5;
const EXIT_UAC_TIMEOUT: i32 = 6;
const EXIT_OPERATION_ERRORS: i32 = 7;
const EXIT_RUNTIME: i32 = 8;
const EXIT_PLAN: i32 = 9;

const HELP: &str = "\
diskclean-cli — DiskClean 的 AI/命令行接口（JSON 契约 schema_version=2）

用法:
  diskclean-cli scan [--suggest] [--min-mb N] [--plan] [--rule ID[,ID...]]... [--json]
      扫描规则目标，输出每条规则的大小、状态、是否可清理。
      --rule 可重复且支持逗号分隔；未知 ID 会报错（退出码 3）。
      --suggest 同时扫描 %LOCALAPPDATA%、%APPDATA%、%PROGRAMDATA% 的候选目录并给草稿。
      --plan  生成 plan_id（写入 logs/plans/，10 分钟有效），clean --plan ID 会校验规则与目标未变化。
  diskclean-cli clean --all --yes [--json] [--auto-close] [--no-elevate] [--no-log]
  diskclean-cli clean --rule ID[,ID...] --yes [--json] [--auto-close] [--no-elevate] [--no-log]
  diskclean-cli clean --plan PLAN_ID --yes [--json] [--auto-close] [--no-elevate] [--no-log]
      执行清理（永久删除，必须 --yes）。--all 只包含 enabled 规则；--all/--rule/--plan 互斥。
      默认不自动结束进程；--auto-close 才允许结束无可见窗口的后台进程（关键系统进程始终拒绝）。
      需要管理员规则时自动 UAC；被占用文件自动跳过。默认保留最近 20 份日志。
  diskclean-cli suggest [--min-mb N] [--path DIR]... [--json]
      只做候选发现；--path 可反复指定以深入某个目录。
  diskclean-cli rules list|path|validate [--init] [--json]
  diskclean-cli rules add --file RULE.json|- | --rule-json JSON [--replace] [--json]
  diskclean-cli rules remove ID [--json]
  diskclean-cli rules reset --force [--json]
  diskclean-cli rules export [--file OUT.toml] [--json]
  diskclean-cli rules import --file IN.toml|IN.json [--replace] [--json]
      规则文件默认在程序目录 rules.toml，可用 DISKCLEAN_RULES 覆盖；
      日志目录默认在程序目录 logs\\，可用 DISKCLEAN_LOG_DIR 覆盖。
      修改规则前自动备份为 rules.toml.bak-<时间>。
      文档: docs/CLI.md、docs/AI.md、docs/RULES.md、docs/SAFETY.md

推荐 AI 工作流:
  1) diskclean-cli scan --suggest --min-mb 50 --plan --json
  2) 根据 candidates / suggested_rule 判断并修改规则
  3) diskclean-cli rules add --file new-rule.json --replace
  4) diskclean-cli scan --plan --json  验证并生成新计划
  5) 经用户同意后 diskclean-cli clean --plan PLAN_ID --yes --json
";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ElevatedRequest {
    rules_path: String,
    rule_ids: Vec<String>,
    auto_close: bool,
    write_log: bool,
    nonce: String,
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = run(&args);
    process::exit(code);
}

fn run(args: &[String]) -> i32 {
    if args.is_empty() || matches!(args[0].as_str(), "help" | "--help" | "-h") {
        println!("{HELP}");
        return EXIT_OK;
    }
    match args[0].as_str() {
        "version" | "--version" | "-V" => {
            let json = has_flag(&args[1..], "--json");
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "ok": true,
                        "command": "version",
                        "tool_version": TOOL_VERSION,
                        "schema_version": SCHEMA_VERSION,
                    }))
                    .unwrap_or_default()
                );
            } else {
                println!("diskclean-cli {TOOL_VERSION}");
            }
            EXIT_OK
        }
        "scan" => cmd_scan(&args[1..]),
        "clean" => cmd_clean(&args[1..]),
        "suggest" => cmd_suggest(&args[1..]),
        "rules" => cmd_rules(&args[1..]),
        "__elevated-clean" => cmd_elevated(&args[1..]),
        other => {
            let json = has_flag(&args[1..], "--json");
            emit_error(json, &format!("未知命令: {other}（见 diskclean-cli help）"))
        }
    }
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn emit_error_code(json: bool, code: &str, msg: &str, exit: i32) -> i32 {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "ok": false,
                "command": code,
                "tool_version": TOOL_VERSION,
                "request_id": new_request_id(),
                "error": { "code": code, "message": msg },
            }))
            .unwrap_or_default()
        );
    } else {
        eprintln!("错误[{code}]: {msg}");
    }
    exit
}

fn emit_error(json: bool, msg: &str) -> i32 {
    emit_error_code(json, "usage", msg, EXIT_USAGE)
}

fn parse_u64(v: &str, name: &str) -> Result<u64, String> {
    v.parse::<u64>().map_err(|_| format!("{name} 需要非负整数: {v}"))
}

fn cmd_scan(args: &[String]) -> i32 {
    let json = has_flag(args, "--json");
    let mut with_suggest = false;
    let mut min_mb: u64 = 50;
    let mut filter: Vec<String> = Vec::new();
    let mut make_plan = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => {}
            "--suggest" => with_suggest = true,
            "--plan" => make_plan = true,
            "--min-mb" => {
                i += 1;
                match args.get(i) {
                    Some(v) => match parse_u64(v, "--min-mb") {
                        Ok(n) => min_mb = n,
                        Err(e) => return emit_error(json, &e),
                    },
                    None => return emit_error(json, "--min-mb 缺少参数"),
                }
            }
            "--rule" => {
                i += 1;
                match args.get(i) {
                    Some(v) => {
                        for part in v.split(',') {
                            let p = part.trim();
                            if !p.is_empty() {
                                filter.push(p.to_ascii_lowercase());
                            }
                        }
                    }
                    None => return emit_error(json, "--rule 缺少参数"),
                }
            }
            other => return emit_error(json, &format!("scan 未知参数: {other}")),
        }
        i += 1;
    }
    let rp = rules_path();
    let rf = match load_rules(&rp) {
        Ok(rf) => rf,
        Err(e) => return emit_error(json, &e),
    };
    let rules_list: Vec<Rule> = if filter.is_empty() {
        rf.rules.clone()
    } else {
        let unknown: Vec<String> = {
            let mut u: Vec<String> = filter
                .iter()
                .filter(|want| !rf.rules.iter().any(|r| r.id.eq_ignore_ascii_case(want)))
                .cloned()
                .collect();
            u.sort();
            u.dedup();
            u
        };
        if !unknown.is_empty() {
            return emit_error_code(
                json,
                "unknown_rule",
                &format!("未知规则: {}", unknown.join(", ")),
                EXIT_UNKNOWN_RULE,
            );
        }
        rf.rules
            .iter()
            .filter(|r| filter.contains(&r.id.to_ascii_lowercase()))
            .cloned()
            .collect()
    };
    let mut rep = if with_suggest {
        scan_with_suggestions(&rules_list, is_admin(), &rp, min_mb.saturating_mul(1024 * 1024))
    } else {
        scan_rules(&rules_list, is_admin(), &rp)
    };
    if make_plan {
        let plan_rule_ids: Vec<String> = if filter.is_empty() {
            rf.rules
                .iter()
                .filter(|r| r.enabled)
                .map(|r| r.id.clone())
                .collect()
        } else {
            rules_list.iter().map(|r| r.id.clone()).collect()
        };
        match create_plan(&rf.rules, &plan_rule_ids, &rp) {
            Ok(plan) => rep.plan = Some(plan),
            Err(e) => return emit_error_code(json, "plan_invalid", &e, EXIT_PLAN),
        }
    }
    if json {
        match serde_json::to_string_pretty(&rep) {
            Ok(s) => println!("{s}"),
            Err(e) => return emit_error(json, &e.to_string()),
        }
    } else {
        print!("{}", format_scan_text(&rep));
        if let Some(cands) = &rep.candidates {
            println!("\n候选目录（前 60 个，按体积）:");
            for c in cands.iter().take(60) {
                let cov = if c.covered_by.is_empty() {
                    String::new()
                } else {
                    format!("  [已被 {} 覆盖]", c.covered_by.join(","))
                };
                let prot = if c.protected { "  [受保护]" } else { "" };
                println!(
                    "  {:>10}  {}  ({}; {} 文件){}{}",
                    format_bytes(c.bytes),
                    c.path,
                    c.reason,
                    c.files,
                    cov,
                    prot
                );
            }
            if let Some(mb) = rep.candidates_min_bytes {
                println!("（候选最小体积 {} MB；可用 --min-mb 调整）", mb / (1024 * 1024));
            }
        }
    }
    if rep.ok { EXIT_OK } else { EXIT_OPERATION_ERRORS }
}

fn cmd_clean(args: &[String]) -> i32 {
    let json = has_flag(args, "--json");
    let mut all = false;
    let mut rule_ids: Vec<String> = Vec::new();
    let mut yes = false;
    let mut auto_close = false;
    let mut no_elevate = false;
    let mut no_log = false;
    let mut plan_id: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => {}
            "--all" => all = true,
            "--yes" => yes = true,
            "--auto-close" => auto_close = true,
            "--no-auto-close" => auto_close = false,
            "--no-log" => no_log = true,
            "--no-elevate" => no_elevate = true,
            "--plan" => {
                i += 1;
                match args.get(i) {
                    Some(v) => plan_id = Some(v.clone()),
                    None => return emit_error(json, "--plan 缺少计划 ID"),
                }
            }
            "--rule" => {
                i += 1;
                match args.get(i) {
                    Some(v) => {
                        for part in v.split(',') {
                            let p = part.trim();
                            if !p.is_empty() {
                                rule_ids.push(p.to_string());
                            }
                        }
                    }
                    None => return emit_error(json, "--rule 缺少参数"),
                }
            }
            other => return emit_error(json, &format!("clean 未知参数: {other}")),
        }
        i += 1;
    }
    if !yes {
        return emit_error(json, "clean 需要 --yes 确认（或由用户明确授权后调用）");
    }
    if plan_id.is_some() && (all || !rule_ids.is_empty()) {
        return emit_error(json, "--plan 不能与 --all 或 --rule 同时使用");
    }
    if plan_id.is_none() && all && !rule_ids.is_empty() {
        return emit_error(json, "--all 与 --rule 不能同时使用");
    }
    if plan_id.is_none() && !all && rule_ids.is_empty() {
        return emit_error(json, "clean 需要 --all、--rule ID 或 --plan ID");
    }
    let rp = rules_path();
    let rf = match load_rules(&rp) {
        Ok(rf) => rf,
        Err(e) => return emit_error_code(json, "rules_invalid", &e, EXIT_VALIDATION),
    };
    let selected_ids: Vec<String> = if let Some(pid) = &plan_id {
        let plan = match load_plan(pid) {
            Ok(p) => p,
            Err(e) => return emit_error_code(json, "plan_invalid", &e, EXIT_PLAN),
        };
        let selected = match verify_plan(&plan, &rf.rules, &rp) {
            Ok(s) => s,
            Err(e) => {
                let code = if e.contains("过期") {
                    "plan_expired"
                } else {
                    "plan_stale"
                };
                return emit_error_code(json, code, &e, EXIT_PLAN);
            }
        };
        selected.into_iter().map(|r| r.id).collect()
    } else if all {
        rf.rules
            .iter()
            .filter(|r| r.enabled)
            .map(|r| r.id.clone())
            .collect()
    } else {
        let mut ids = Vec::new();
        for want in &rule_ids {
            match rf.rules.iter().find(|r| r.id.eq_ignore_ascii_case(want)) {
                Some(r) => ids.push(r.id.clone()),
                None => {
                    return emit_error_code(
                        json,
                        "unknown_rule",
                        &format!("未知规则: {want}"),
                        EXIT_UNKNOWN_RULE,
                    )
                }
            }
        }
        ids.sort();
        ids.dedup();
        ids
    };
    if selected_ids.is_empty() {
        return emit_error(json, "没有选中的规则");
    }

    let admin = is_admin();
    let need_admin = !admin
        && rf
            .rules
            .iter()
            .any(|r| selected_ids.iter().any(|id| id.eq_ignore_ascii_case(&r.id)) && r.requires_admin);

    if need_admin && !no_elevate {
        return elevate_clean(&rp, &selected_ids, auto_close, !no_log, json);
    }

    let rep = clean_rules(&rf.rules, &selected_ids, admin, auto_close, !no_log, &rp);
    print_clean(&rep, json)
}

fn print_clean(rep: &CleanReport, json: bool) -> i32 {
    if json {
        match serde_json::to_string_pretty(rep) {
            Ok(s) => println!("{s}"),
            Err(e) => return emit_error(json, &e.to_string()),
        }
    } else {
        print!("{}", format_clean_text(rep));
    }
    if rep.ok { EXIT_OK } else { EXIT_OPERATION_ERRORS }
}

fn elevate_clean(rp: &Path, ids: &[String], auto_close: bool, write_log: bool, json: bool) -> i32 {
    let nonce = new_request_id();
    let req = ElevatedRequest {
        rules_path: rp.to_string_lossy().to_string(),
        rule_ids: ids.to_vec(),
        auto_close,
        write_log,
        nonce: nonce.clone(),
    };
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
    let dir = env::temp_dir();
    let req_path = dir.join(format!("diskclean-elev-{}-{}.json", process::id(), stamp));
    let res_path = dir.join(format!("diskclean-elev-{}-{}-result.json", process::id(), stamp));
    if let Err(e) = fs::write(&req_path, serde_json::to_string_pretty(&req).unwrap_or_default()) {
        return emit_error_code(json, "runtime", &format!("写入提权请求失败: {e}"), EXIT_RUNTIME);
    }
    let Ok(exe) = env::current_exe() else {
        return emit_error_code(json, "runtime", "无法定位 diskclean-cli.exe", EXIT_RUNTIME);
    };
    let params = format!(
        "__elevated-clean \"{}\" \"{}\" {}",
        req_path.display(),
        res_path.display(),
        nonce
    );
    if let Err(e) = shell_execute_runas(&exe, &params, false) {
        let _ = fs::remove_file(&req_path);
        let code = if e.contains("UAC") {
            "uac_cancelled"
        } else {
            "elevated_failed"
        };
        return emit_error_code(json, code, &e, EXIT_UAC_CANCELLED);
    }
    let deadline = Instant::now() + Duration::from_secs(900);
    while Instant::now() < deadline {
        if res_path.exists() {
            sleep(Duration::from_millis(120));
            let text = match fs::read_to_string(&res_path) {
                Ok(t) => t,
                Err(e) => {
                    let _ = fs::remove_file(&res_path);
                    let _ = fs::remove_file(&req_path);
                    return emit_error_code(
                        json,
                        "elevated_failed",
                        &format!("读取管理员结果失败: {e}"),
                        EXIT_UAC_TIMEOUT,
                    );
                }
            };
            let _ = fs::remove_file(&res_path);
            let _ = fs::remove_file(&req_path);
            let val: serde_json::Value = match serde_json::from_str(&text) {
                Ok(v) => v,
                Err(e) => {
                    return emit_error_code(
                        json,
                        "elevated_failed",
                        &format!("管理员结果不是有效 JSON: {e}"),
                        EXIT_UAC_TIMEOUT,
                    )
                }
            };
            if val.get("request_id").and_then(|v| v.as_str()) != Some(nonce.as_str()) {
                return emit_error_code(
                    json,
                    "elevated_failed",
                    "管理员结果校验失败（nonce 不匹配）",
                    EXIT_UAC_TIMEOUT,
                );
            }
            let ok = val.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            if json {
                println!("{text}");
            } else {
                match serde_json::from_str::<CleanReport>(&text) {
                    Ok(rep) => print!("{}", format_clean_text(&rep)),
                    Err(_) => eprintln!("{text}"),
                }
            }
            if ok {
                return EXIT_OK;
            }
            return if val.get("error").is_some() {
                EXIT_UAC_TIMEOUT
            } else {
                EXIT_OPERATION_ERRORS
            };
        }
        sleep(Duration::from_millis(150));
    }
    let _ = fs::remove_file(&req_path);
    emit_error_code(
        json,
        "uac_timeout",
        "等待管理员进程超时（请确认 UAC 是否已授权）",
        EXIT_UAC_TIMEOUT,
    )
}

fn cmd_elevated(args: &[String]) -> i32 {
    if args.len() < 2 {
        return EXIT_USAGE;
    }
    let req_path = &args[0];
    let res_path = &args[1];
    let nonce = args.get(2).cloned().unwrap_or_default();
    let write = |v: &serde_json::Value| {
        let text = serde_json::to_string_pretty(v).unwrap_or_default();
        let tmp = format!("{res_path}.tmp");
        let _ = fs::write(&tmp, text);
        let _ = fs::rename(&tmp, res_path);
    };
    let req: ElevatedRequest = match fs::read_to_string(req_path)
        .map_err(|e| e.to_string())
        .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
    {
        Ok(r) => r,
        Err(e) => {
            write(&serde_json::json!({
                "ok": false,
                "request_id": nonce,
                "tool_version": TOOL_VERSION,
                "error": { "code": "elevated_failed", "message": format!("读取提权请求失败: {e}") }
            }));
            return 0;
        }
    };
    let rp = PathBuf::from(&req.rules_path);
    let rf = match load_rules(&rp) {
        Ok(rf) => rf,
        Err(e) => {
            write(&serde_json::json!({
                "ok": false,
                "request_id": nonce,
                "tool_version": TOOL_VERSION,
                "error": { "code": "rules_invalid", "message": e }
            }));
            return 0;
        }
    };
    let mut rep = clean_rules(
        &rf.rules,
        &req.rule_ids,
        is_admin(),
        req.auto_close,
        req.write_log,
        &rp,
    );
    rep.request_id = if req.nonce.is_empty() { nonce } else { req.nonce };
    let text = serde_json::to_string_pretty(&rep).unwrap_or_default();
    let tmp = format!("{res_path}.tmp");
    let _ = fs::write(&tmp, text);
    let _ = fs::rename(&tmp, res_path);
    0
}

fn cmd_suggest(args: &[String]) -> i32 {
    let json = has_flag(args, "--json");
    let mut min_mb: u64 = 50;
    let mut paths: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => {}
            "--min-mb" => {
                i += 1;
                match args.get(i) {
                    Some(v) => match parse_u64(v, "--min-mb") {
                        Ok(n) => min_mb = n,
                        Err(e) => return emit_error(json, &e),
                    },
                    None => return emit_error(json, "--min-mb 缺少参数"),
                }
            }
            "--path" => {
                i += 1;
                match args.get(i) {
                    Some(v) => paths.push(v.clone()),
                    None => return emit_error(json, "--path 缺少参数"),
                }
            }
            other => return emit_error(json, &format!("suggest 未知参数: {other}")),
        }
        i += 1;
    }
    let rp = rules_path();
    let rf = match load_rules(&rp) {
        Ok(rf) => rf,
        Err(e) => return emit_error(json, &e),
    };
    let roots: Vec<PathBuf> = if paths.is_empty() {
        default_suggest_roots()
    } else {
        paths
            .iter()
            .map(|p| PathBuf::from(expand_env(p).unwrap_or_else(|_| p.clone())))
            .collect()
    };
    let min_bytes = min_mb.saturating_mul(1024 * 1024);
    let rep = suggest_and_report(&roots, &rf.rules, min_bytes, &rp);
    if json {
        match serde_json::to_string_pretty(&rep) {
            Ok(s) => println!("{s}"),
            Err(e) => return emit_error(json, &e.to_string()),
        }
    } else {
        print!("{}", format_suggest_text(&rep));
    }
    0
}

fn format_suggest_text(rep: &SuggestReport) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "DiskClean 候选目录（最小 {} MB）\n",
        rep.min_bytes / (1024 * 1024)
    ));
    for c in &rep.candidates {
        let cov = if c.covered_by.is_empty() {
            String::new()
        } else {
            format!(" [已被 {} 覆盖]", c.covered_by.join(","))
        };
        let prot = if c.protected { " [受保护]" } else { "" };
        s.push_str(&format!(
            "{:>10}  {}  ({}; {} 文件){}{}\n",
            format_bytes(c.bytes),
            c.path,
            c.reason,
            c.files,
            cov,
            prot
        ));
        if let Some(rule) = &c.suggested_rule {
            s.push_str(&format!(
                "            建议规则: id={} mode={} path={}\n",
                rule.id,
                rule.mode.as_str(),
                rule.paths.join(" | ")
            ));
        }
    }
    s
}

fn cmd_rules(args: &[String]) -> i32 {
    if args.is_empty() || matches!(args[0].as_str(), "help" | "--help" | "-h") {
        println!("rules list [--json] | rules path | rules validate [--init] [--json] | rules add --file FILE|- | --rule-json JSON [--replace] [--json] | rules remove ID [--json] | rules reset --force [--json] | rules export [--file OUT] [--json] | rules import --file IN [--replace] [--json]");
        return 0;
    }
    let json = has_flag(&args[1..], "--json");
    match args[0].as_str() {
        "path" => {
            println!("{}", rules_path().display());
            0
        }
        "list" => {
            let rp = rules_path();
            let rf = match load_rules_existing(&rp) {
                Ok(rf) => rf,
                Err(e) => {
                    let missing = e.starts_with("规则文件不存在");
                    return emit_error_code(
                        json,
                        if missing { "rules_missing" } else { "rules_invalid" },
                        &e,
                        if missing { EXIT_RULES_MISSING } else { EXIT_VALIDATION },
                    );
                }
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "ok": true,
                        "command": "rules_list",
                        "tool_version": TOOL_VERSION,
                        "rules_path": rp.to_string_lossy(),
                        "count": rf.rules.len(),
                        "rules": rf.rules,
                    }))
                    .unwrap_or_default()
                );
            } else {
                println!("规则文件: {}", rp.display());
                for r in &rf.rules {
                    println!(
                        "{:<22} {:<8} {:<6} {:<8} {}",
                        r.id,
                        r.name,
                        r.mode.as_str(),
                        if r.requires_admin { "admin" } else { "" },
                        r.paths.join(" | ")
                    );
                }
            }
            0
        }
        "validate" => {
            let rp = rules_path();
            let init = has_flag(&args[1..], "--init");
            let res = if init && !rp.exists() {
                load_rules(&rp)
            } else {
                load_rules_existing(&rp)
            };
            match res {
                Ok(rf) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "ok": true,
                                "command": "rules_validate",
                                "tool_version": TOOL_VERSION,
                                "rules_path": rp.to_string_lossy(),
                                "count": rf.rules.len(),
                                "errors": [],
                            }))
                            .unwrap_or_default()
                        );
                    } else {
                        println!("规则校验通过: {} 条 ({})", rf.rules.len(), rp.display());
                    }
                    EXIT_OK
                }
                Err(e) => {
                    let missing = e.starts_with("规则文件不存在");
                    let code = if missing { "rules_missing" } else { "rules_invalid" };
                    let exit = if missing { EXIT_RULES_MISSING } else { EXIT_VALIDATION };
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "ok": false,
                                "command": "rules_validate",
                                "tool_version": TOOL_VERSION,
                                "request_id": new_request_id(),
                                "error": { "code": code, "message": e },
                                "rules_path": rp.to_string_lossy(),
                                "errors": [e],
                            }))
                            .unwrap_or_default()
                        );
                    } else {
                        eprintln!("规则校验失败[{code}]: {e}");
                    }
                    exit
                }
            }
        }
        "add" => {
            let mut file: Option<String> = None;
            let mut inline: Option<String> = None;
            let mut replace = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--json" => {}
                    "--replace" => replace = true,
                    "--file" => {
                        i += 1;
                        match args.get(i) {
                            Some(v) => file = Some(v.clone()),
                            None => return emit_error(json, "--file 缺少参数"),
                        }
                    }
                    "--rule-json" => {
                        i += 1;
                        match args.get(i) {
                            Some(v) => inline = Some(v.clone()),
                            None => return emit_error(json, "--rule-json 缺少参数"),
                        }
                    }
                    other => return emit_error(json, &format!("rules add 未知参数: {other}")),
                }
                i += 1;
            }
            let text = if let Some(f) = &file {
                if f == "-" {
                    let mut s = String::new();
                    match std::io::stdin().read_to_string(&mut s) {
                        Ok(_) => s,
                        Err(e) => return emit_error(json, &format!("读取标准输入失败: {e}")),
                    }
                } else {
                    match fs::read_to_string(f) {
                        Ok(t) => t,
                        Err(e) => return emit_error(json, &format!("读取 {f} 失败: {e}")),
                    }
                }
            } else if let Some(t) = inline {
                t
            } else {
                return emit_error(json, "rules add 需要 --file FILE 或 --rule-json JSON");
            };
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            let val: serde_json::Value = match serde_json::from_str(text) {
                Ok(v) => v,
                Err(e) => return emit_error(json, &format!("JSON 解析失败: {e}")),
            };
            let new_rules: Vec<Rule> = if val.is_array() {
                match serde_json::from_value(val) {
                    Ok(v) => v,
                    Err(e) => return emit_error(json, &format!("规则解析失败: {e}")),
                }
            } else if val.get("rules").is_some() {
                match serde_json::from_value::<RuleFile>(val) {
                    Ok(rf) => rf.rules,
                    Err(e) => return emit_error(json, &format!("规则文件解析失败: {e}")),
                }
            } else {
                match serde_json::from_value::<Rule>(val) {
                    Ok(r) => vec![r],
                    Err(e) => return emit_error(json, &format!("规则解析失败: {e}")),
                }
            };
            let rp = rules_path();
            let mut rf = match load_rules(&rp) {
                Ok(rf) => rf,
                Err(e) => return emit_error_code(json, "rules_invalid", &e, EXIT_VALIDATION),
            };
            let mut added = Vec::new();
            let mut replaced = Vec::new();
            for r in new_rules {
                match upsert_rule(&mut rf, r.clone(), replace) {
                    Ok(was_replaced) => {
                        if was_replaced {
                            replaced.push(r.id.clone());
                        } else {
                            added.push(r.id.clone());
                        }
                    }
                    Err(e) => return emit_error_code(json, "rules_invalid", &e, EXIT_VALIDATION),
                }
            }
            let backup = match save_rules(&rp, &rf) {
                Ok(b) => b,
                Err(e) => return emit_error_code(json, "runtime", &e, EXIT_RUNTIME),
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "ok": true,
                        "command": "rules_add",
                        "tool_version": TOOL_VERSION,
                        "rules_path": rp.to_string_lossy(),
                        "added": added,
                        "replaced": replaced,
                        "count": rf.rules.len(),
                        "backup_path": backup.map(|p| p.to_string_lossy().to_string()),
                    }))
                    .unwrap_or_default()
                );
            } else {
                println!(
                    "已写入 {}: 新增 {}，替换 {}，共 {} 条",
                    rp.display(),
                    added.len(),
                    replaced.len(),
                    rf.rules.len()
                );
            }
            EXIT_OK
        }
        "remove" => {
            let id = match args.get(1) {
                Some(v) => v,
                None => return emit_error(json, "rules remove 需要 ID"),
            };
            let rp = rules_path();
            let mut rf = match load_rules(&rp) {
                Ok(rf) => rf,
                Err(e) => return emit_error_code(json, "rules_invalid", &e, EXIT_VALIDATION),
            };
            let before = rf.rules.len();
            rf.rules.retain(|r| !r.id.eq_ignore_ascii_case(id));
            if rf.rules.len() == before {
                return emit_error_code(
                    json,
                    "unknown_rule",
                    &format!("规则不存在: {id}"),
                    EXIT_UNKNOWN_RULE,
                );
            }
            let backup = match save_rules(&rp, &rf) {
                Ok(b) => b,
                Err(e) => return emit_error_code(json, "runtime", &e, EXIT_RUNTIME),
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "ok": true,
                        "command": "rules_remove",
                        "tool_version": TOOL_VERSION,
                        "rules_path": rp.to_string_lossy(),
                        "removed": id,
                        "count": rf.rules.len(),
                        "backup_path": backup.map(|p| p.to_string_lossy().to_string()),
                    }))
                    .unwrap_or_default()
                );
            } else {
                println!("已删除规则 {id}，现在共 {} 条", rf.rules.len());
            }
            EXIT_OK
        }
        "reset" => {
            if !has_flag(&args[1..], "--force") {
                return emit_error(json, "rules reset 需要 --force");
            }
            let rp = rules_path();
            let rf = RuleFile::new(diskclean::rules::default_rules());
            let backup = match save_rules(&rp, &rf) {
                Ok(b) => b,
                Err(e) => return emit_error_code(json, "runtime", &e, EXIT_RUNTIME),
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "ok": true,
                        "command": "rules_reset",
                        "tool_version": TOOL_VERSION,
                        "rules_path": rp.to_string_lossy(),
                        "count": rf.rules.len(),
                        "backup_path": backup.map(|p| p.to_string_lossy().to_string()),
                    }))
                    .unwrap_or_default()
                );
            } else {
                println!("已恢复默认 {} 条规则: {}", rf.rules.len(), rp.display());
            }
            EXIT_OK
        }
        "export" => {
            let mut file: Option<String> = None;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--json" => {}
                    "--file" => {
                        i += 1;
                        match args.get(i) {
                            Some(v) => file = Some(v.clone()),
                            None => return emit_error(json, "--file 缺少参数"),
                        }
                    }
                    other => return emit_error(json, &format!("rules export 未知参数: {other}")),
                }
                i += 1;
            }
            let rp = rules_path();
            let rf = match load_rules_existing(&rp) {
                Ok(rf) => rf,
                Err(e) => return emit_error_code(json, "rules_invalid", &e, EXIT_VALIDATION),
            };
            let toml_text = match toml::to_string_pretty(&rf) {
                Ok(t) => format!("{}{}", diskclean::rules::RULES_HEADER, t),
                Err(e) => return emit_error_code(json, "runtime", &e.to_string(), EXIT_RUNTIME),
            };
            if let Some(f) = &file {
                if let Err(e) = fs::write(f, &toml_text) {
                    return emit_error_code(json, "runtime", &e.to_string(), EXIT_RUNTIME);
                }
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "ok": true,
                        "command": "rules_export",
                        "tool_version": TOOL_VERSION,
                        "rules_path": rp.to_string_lossy(),
                        "file": file,
                        "rules": rf.rules,
                    }))
                    .unwrap_or_default()
                );
            } else if file.is_none() {
                print!("{toml_text}");
            } else {
                println!("已导出 {} 条规则到 {}", rf.rules.len(), file.unwrap_or_default());
            }
            EXIT_OK
        }
        "import" => {
            let mut file: Option<String> = None;
            let mut replace = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--json" => {}
                    "--replace" => replace = true,
                    "--file" => {
                        i += 1;
                        match args.get(i) {
                            Some(v) => file = Some(v.clone()),
                            None => return emit_error(json, "--file 缺少参数"),
                        }
                    }
                    other => return emit_error(json, &format!("rules import 未知参数: {other}")),
                }
                i += 1;
            }
            let Some(f) = file else {
                return emit_error(json, "rules import 需要 --file");
            };
            let text = match fs::read_to_string(&f) {
                Ok(t) => t,
                Err(e) => return emit_error_code(json, "runtime", &e.to_string(), EXIT_RUNTIME),
            };
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            let new_rules: Vec<Rule> = if text.trim_start().starts_with('{') || text.trim_start().starts_with('[') {
                let val: serde_json::Value = match serde_json::from_str(text) {
                    Ok(v) => v,
                    Err(e) => return emit_error_code(json, "rules_invalid", &e.to_string(), EXIT_VALIDATION),
                };
                if val.is_array() {
                    match serde_json::from_value(val) {
                        Ok(v) => v,
                        Err(e) => return emit_error_code(json, "rules_invalid", &e.to_string(), EXIT_VALIDATION),
                    }
                } else if val.get("rules").is_some() {
                    match serde_json::from_value::<RuleFile>(val) {
                        Ok(rf) => rf.rules,
                        Err(e) => return emit_error_code(json, "rules_invalid", &e.to_string(), EXIT_VALIDATION),
                    }
                } else {
                    match serde_json::from_value::<Rule>(val) {
                        Ok(r) => vec![r],
                        Err(e) => return emit_error_code(json, "rules_invalid", &e.to_string(), EXIT_VALIDATION),
                    }
                }
            } else {
                match toml::from_str::<RuleFile>(text) {
                    Ok(rf) => rf.rules,
                    Err(e) => return emit_error_code(json, "rules_invalid", &e.to_string(), EXIT_VALIDATION),
                }
            };
            let rp = rules_path();
            let mut rf = match load_rules(&rp) {
                Ok(rf) => rf,
                Err(e) => return emit_error_code(json, "rules_invalid", &e, EXIT_VALIDATION),
            };
            let mut added = Vec::new();
            let mut replaced = Vec::new();
            for r in new_rules {
                match upsert_rule(&mut rf, r.clone(), replace) {
                    Ok(was_replaced) => {
                        if was_replaced { replaced.push(r.id.clone()); } else { added.push(r.id); }
                    }
                    Err(e) => return emit_error_code(json, "rules_invalid", &e, EXIT_VALIDATION),
                }
            }
            let backup = match save_rules(&rp, &rf) {
                Ok(b) => b,
                Err(e) => return emit_error_code(json, "runtime", &e, EXIT_RUNTIME),
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "ok": true,
                        "command": "rules_import",
                        "tool_version": TOOL_VERSION,
                        "rules_path": rp.to_string_lossy(),
                        "added": added,
                        "replaced": replaced,
                        "count": rf.rules.len(),
                        "backup_path": backup.map(|p| p.to_string_lossy().to_string()),
                    }))
                    .unwrap_or_default()
                );
            } else {
                println!("已导入 {} 条规则，共 {} 条", added.len() + replaced.len(), rf.rules.len());
            }
            EXIT_OK
        }
        other => emit_error(json, &format!("rules 未知子命令: {other}")),
    }
}
