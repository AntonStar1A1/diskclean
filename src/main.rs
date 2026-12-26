#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use diskclean::clean::{clean_rules, log_dir};
use diskclean::model::{
    format_bytes, new_request_id, CleanReport, Rule, RuleFile, RuleScan, ScanReport, TOOL_VERSION,
};
use diskclean::rules::{default_rules, load_rules, rules_path, save_rules};
use diskclean::scan::scan_rules;
use diskclean::winutil::{
    acquire_single_instance, disk_info, is_admin, message_box, shell_execute_runas,
};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

const SCAN_STALE_SECS: u64 = 300;

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for path in [
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\msyhbd.ttc",
        "C:\\Windows\\Fonts\\simhei.ttf",
        "C:\\Windows\\Fonts\\simsun.ttc",
        "C:\\Windows\\Fonts\\Deng.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "cjk".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push("cjk".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("cjk".to_owned());
            break;
        }
    }
    ctx.set_fonts(fonts);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct GuiElevatedRequest {
    rules_path: String,
    rule_ids: Vec<String>,
    auto_close: bool,
    write_log: bool,
    nonce: String,
}

enum WorkerMsg {
    Progress(String),
    ScanDone(Result<ScanReport, String>),
    CleanDone(Result<CleanReport, String>),
}

struct App {
    rules: Vec<Rule>,
    rules_path: PathBuf,
    selected: Vec<bool>,
    scan: Option<ScanReport>,
    result: Option<CleanReport>,
    busy: bool,
    status: String,
    tx: Sender<WorkerMsg>,
    rx: Receiver<WorkerMsg>,
    auto_started: bool,
    rules_error: Option<String>,
    admin: bool,
    auto_close: bool,
    confirm_open: bool,
    banner: Option<String>,
    scan_at: Option<Instant>,
    show_about: bool,
    details_id: Option<String>,
}

fn status_label(status: &str) -> &'static str {
    match status {
        "ok" => "可清理",
        "partial" => "部分完成",
        "error" => "出错",
        "needs_admin" => "需管理员",
        "needs_close" => "需关闭应用",
        "skipped_needs_admin" => "已跳过（需管理员）",
        "skipped_needs_close" => "已跳过（应用占用）",
        "missing" => "不存在",
        "no_match" => "无匹配",
        "skipped_recent" => "跳过较新文件",
        "protected" => "受保护",
        "skipped_link" => "跳过链接",
        _ => "未知",
    }
}

fn target_label(status: &str) -> &'static str {
    match status {
        "ok" => "可清理",
        "partial" => "部分",
        "error" => "出错",
        "missing" => "不存在",
        "no_match" => "无匹配",
        "skipped_recent" => "较新跳过",
        "protected" => "受保护",
        "skipped_link" => "链接跳过",
        _ => "未知",
    }
}

fn risk_label(risk: &str) -> &'static str {
    match risk {
        "low" => "低",
        "medium" => "中",
        "high" => "高",
        _ => "未知",
    }
}

fn category_title(cat: &str) -> &'static str {
    match cat {
        "package-manager" => "包管理器缓存",
        "browser" => "浏览器缓存",
        "temp" => "系统临时文件",
        "updater" => "更新器缓存",
        "staging" => "安装残留",
        "dev-tool" => "开发工具",
        "logs" => "应用日志",
        "office" => "办公软件",
        "programdata" => "系统级 / ProgramData",
        _ => "其他",
    }
}

fn status_color(status: &str) -> egui::Color32 {
    match status {
        "ok" => egui::Color32::from_rgb(0, 140, 80),
        "needs_admin" | "needs_close" | "partial" | "skipped_recent"
        | "skipped_needs_admin" | "skipped_needs_close" => {
            egui::Color32::from_rgb(190, 110, 0)
        }
        "error" => egui::Color32::from_rgb(190, 40, 40),
        _ => egui::Color32::GRAY,
    }
}

fn open_folder(path: &Path) {
    let _ = Command::new("explorer").arg(path).spawn();
}

fn open_file(path: &Path) {
    let _ = Command::new("notepad").arg(path).spawn();
}

fn short_impact(rule: &Rule) -> String {
    let note = rule.rebuild_note.as_str();
    if note.contains("重新下载") || note.contains("下载") {
        "需重新下载".into()
    } else if note.contains("重新") || note.contains("重建") {
        "自动重建".into()
    } else if note.contains("日志") {
        "日志继续产生".into()
    } else if note.contains("聊天") {
        "不影响聊天记录".into()
    } else if note.contains("临时文件") {
        "临时文件按需重建".into()
    } else if note.is_empty() {
        format!("风险:{}", risk_label(&rule.risk))
    } else {
        "删除后按需重建".into()
    }
}

fn cell(ui: &mut egui::Ui, width: f32, text: egui::RichText) -> egui::Response {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 20.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_max_width(width);
            ui.add(egui::Label::new(text).truncate())
        },
    )
    .inner
}

fn write_atomic(path: &Path, text: &str) {
    let tmp = path.with_extension("tmp");
    let _ = fs::write(&tmp, text);
    let _ = fs::rename(&tmp, path);
}

/// Child mode: clean as administrator for the GUI and write the report file.
fn run_elevated_helper(args: &[String]) {
    if args.len() < 2 {
        process::exit(2);
    }
    let req_path = &args[0];
    let res_path = &args[1];
    let nonce = args.get(2).cloned().unwrap_or_default();
    let write_err = |msg: &str| -> ! {
        let v = serde_json::json!({
            "ok": false,
            "request_id": nonce,
            "tool_version": TOOL_VERSION,
            "error": { "code": "elevated_failed", "message": msg }
        });
        write_atomic(Path::new(res_path), &v.to_string());
        process::exit(0)
    };
    let req: GuiElevatedRequest = match fs::read_to_string(req_path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
    {
        Some(r) => r,
        None => write_err("无法读取提权请求"),
    };
    let rp = PathBuf::from(&req.rules_path);
    let rf = match load_rules(&rp) {
        Ok(rf) => rf,
        Err(e) => write_err(&e),
    };
    let mut rep = clean_rules(
        &rf.rules,
        &req.rule_ids,
        is_admin(),
        req.auto_close,
        req.write_log,
        &rp,
    );
    rep.request_id = if req.nonce.is_empty() {
        nonce.clone()
    } else {
        req.nonce.clone()
    };
    match serde_json::to_string_pretty(&rep) {
        Ok(text) => write_atomic(Path::new(res_path), &text),
        Err(e) => write_err(&e.to_string()),
    }
    process::exit(0);
}

/// Run one clean in a worker; if selected rules need elevation, raise UAC only now.
fn clean_with_delayed_elevation(
    rules_path: &Path,
    rules: &[Rule],
    ids: &[String],
    auto_close: bool,
) -> Result<CleanReport, String> {
    let admin_now = is_admin();
    let need_admin = !admin_now
        && rules.iter().any(|r| {
            ids.iter().any(|id| id.eq_ignore_ascii_case(&r.id)) && r.requires_admin
        });
    if !need_admin {
        return Ok(clean_rules(rules, ids, admin_now, auto_close, true, rules_path));
    }
    let nonce = new_request_id();
    let req = GuiElevatedRequest {
        rules_path: rules_path.to_string_lossy().to_string(),
        rule_ids: ids.to_vec(),
        auto_close,
        write_log: true,
        nonce: nonce.clone(),
    };
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
    let dir = env::temp_dir();
    let req_path = dir.join(format!("diskclean-gui-elev-{}-{}.json", process::id(), stamp));
    let res_path = dir.join(format!(
        "diskclean-gui-elev-{}-{}-result.json",
        process::id(),
        stamp
    ));
    let req_text = serde_json::to_string_pretty(&req).map_err(|e| e.to_string())?;
    fs::write(&req_path, req_text).map_err(|e| format!("写入提权请求失败: {e}"))?;
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let params = format!(
        "--elevated-clean \"{}\" \"{}\" {}",
        req_path.display(),
        res_path.display(),
        nonce
    );
    if let Err(e) = shell_execute_runas(&exe, &params, false) {
        let _ = fs::remove_file(&req_path);
        return Err(format!("未获得管理员权限：{e}"));
    }
    let deadline = Instant::now() + Duration::from_secs(900);
    while Instant::now() < deadline {
        if res_path.exists() {
            thread::sleep(Duration::from_millis(120));
            let text = fs::read_to_string(&res_path).unwrap_or_default();
            let _ = fs::remove_file(&res_path);
            let _ = fs::remove_file(&req_path);
            let val: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| format!("管理员结果无效: {e}"))?;
            if val.get("request_id").and_then(|v| v.as_str()) != Some(nonce.as_str()) {
                return Err("管理员结果校验失败（nonce 不匹配）".into());
            }
            if val.get("ok").and_then(|v| v.as_bool()) == Some(true) {
                return serde_json::from_str::<CleanReport>(&text).map_err(|e| e.to_string());
            }
            let msg = val
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(|m| m.as_str())
                .unwrap_or("管理员清理失败")
                .to_string();
            return Err(msg);
        }
        thread::sleep(Duration::from_millis(150));
    }
    let _ = fs::remove_file(&req_path);
    Err("等待管理员授权超时（请确认 UAC 窗口）".into())
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_fonts(&cc.egui_ctx);
        let rp = rules_path();
        let (rules, rules_error) = match load_rules(&rp) {
            Ok(rf) => (rf.rules, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let selected = rules.iter().map(|r| r.enabled).collect();
        let (tx, rx) = mpsc::channel();
        Self {
            rules,
            rules_path: rp,
            selected,
            scan: None,
            result: None,
            busy: false,
            status: String::new(),
            tx,
            rx,
            auto_started: false,
            rules_error,
            admin: is_admin(),
            auto_close: false,
            confirm_open: false,
            banner: None,
            scan_at: None,
            show_about: false,
            details_id: None,
        }
    }

    fn reload_rules(&mut self) {
        match load_rules(&self.rules_path) {
            Ok(rf) => {
                self.rules = rf.rules;
                self.selected = self.rules.iter().map(|r| r.enabled).collect();
                self.rules_error = None;
                self.scan = None;
                self.scan_at = None;
                self.status = "规则已重新加载".into();
            }
            Err(e) => self.rules_error = Some(e),
        }
    }

    fn reset_rules(&mut self) {
        let rf = RuleFile::new(default_rules());
        match save_rules(&self.rules_path, &rf) {
            Ok(backup) => {
                self.reload_rules();
                if let Some(b) = backup {
                    self.banner = Some(format!("已备份旧规则到 {}", b.display()));
                }
            }
            Err(e) => self.rules_error = Some(e),
        }
    }

    fn scan_stale(&self) -> bool {
        self.scan_at
            .map(|t| t.elapsed() > Duration::from_secs(SCAN_STALE_SECS))
            .unwrap_or(true)
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = "正在扫描…".to_string();
        let tx = self.tx.clone();
        let rules = self.rules.clone();
        let rp = self.rules_path.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let admin = is_admin();
            let _ = tx.send(WorkerMsg::Progress("正在扫描规则目标…".into()));
            let rep = scan_rules(&rules, admin, &rp);
            let _ = tx.send(WorkerMsg::ScanDone(Ok(rep)));
            ctx.request_repaint();
        });
    }

    fn start_clean(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        let ids: Vec<String> = self
            .rules
            .iter()
            .enumerate()
            .filter(|(i, _)| self.selected.get(*i).copied().unwrap_or(false))
            .map(|(_, r)| r.id.clone())
            .collect();
        if ids.is_empty() {
            self.status = "请至少勾选一条规则".to_string();
            return;
        }
        if self.scan.is_none() || self.scan_stale() {
            self.status = "扫描结果已过期，请先重新扫描".to_string();
            self.start_scan(ctx);
            return;
        }
        self.busy = true;
        self.confirm_open = false;
        self.status = "正在清理…".to_string();
        let tx = self.tx.clone();
        let rules = self.rules.clone();
        let rp = self.rules_path.clone();
        let auto_close = self.auto_close;
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerMsg::Progress(format!("正在清理 {} 条规则…", ids.len())));
            let res = clean_with_delayed_elevation(&rp, &rules, &ids, auto_close);
            let _ = tx.send(WorkerMsg::CleanDone(res));
            ctx.request_repaint();
        });
    }

    fn drain_messages(&mut self, ctx: &egui::Context) {
        loop {
            match self.rx.try_recv() {
                Ok(WorkerMsg::Progress(s)) => self.status = s,
                Ok(WorkerMsg::ScanDone(res)) => {
                    self.busy = false;
                    match res {
                        Ok(rep) => {
                            self.status = "扫描完成".to_string();
                            self.scan_at = Some(Instant::now());
                            self.scan = Some(rep);
                        }
                        Err(e) => self.status = format!("扫描失败: {e}"),
                    }
                }
                Ok(WorkerMsg::CleanDone(res)) => {
                    self.busy = false;
                    match res {
                        Ok(rep) => {
                            self.banner = Some(format!(
                                "清理完成：释放 {}（{} 个文件，跳过 {} 个）",
                                format_bytes(rep.freed_bytes),
                                rep.deleted_files,
                                rep.skipped_files
                            ));
                            self.result = Some(rep);
                            self.start_scan(ctx);
                        }
                        Err(e) => self.status = format!("清理失败: {e}"),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        }
    }

    fn selected_summary(&self) -> (usize, u64, u64) {
        let mut count = 0usize;
        let mut bytes = 0u64;
        let mut files = 0u64;
        if let Some(rep) = &self.scan {
            for (i, rule) in self.rules.iter().enumerate() {
                if !self.selected.get(i).copied().unwrap_or(false) {
                    continue;
                }
                count += 1;
                if let Some(rs) = rep.rules.iter().find(|r| r.id == rule.id) {
                    if rs.status == "ok" || rs.status == "needs_admin" {
                        bytes += rs.bytes;
                        files += rs.files;
                    }
                }
            }
        }
        (count, bytes, files)
    }

    fn draw_about(&mut self, ctx: &egui::Context) {
        if !self.show_about {
            return;
        }
        let mut open = true;
        let rules_path = self.rules_path.clone();
        let logs_path = log_dir();
        let admin = self.admin;
        let auto_close = self.auto_close;
        let mut open_logs = false;
        let mut open_rules_folder = false;
        let mut edit_rules = false;
        egui::Window::new("关于 / 帮助")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.heading(format!("DiskClean {}", TOOL_VERSION));
                ui.label("给人和 AI Agent 共用的可审计 Windows 缓存清理工具");
                ui.label(format!(
                    "当前权限：{}（启动不请求管理员；确认清理管理员规则时才弹 UAC）",
                    if admin { "管理员" } else { "非管理员（管理员规则会跳过或确认时提权）" }
                ));
                ui.label(format!(
                    "自动结束后台进程：{}",
                    if auto_close { "开启（仅无窗口进程）" } else { "关闭（默认）" }
                ));
                ui.separator();
                ui.label(format!("规则文件：{}", rules_path.display()));
                ui.label(format!("日志目录：{}", logs_path.display()));
                ui.horizontal(|ui| {
                    if ui.button("打开日志文件夹").clicked() {
                        open_logs = true;
                    }
                    if ui.button("打开规则文件夹").clicked() {
                        open_rules_folder = true;
                    }
                    if ui.button("编辑规则").clicked() {
                        edit_rules = true;
                    }
                });
                ui.separator();
                ui.label("CLI: diskclean-cli.exe help");
                ui.label("AI 接口：scan --plan --json / clean --plan PLAN_ID --yes --json");
                ui.label("更新：到 GitHub Releases 重新下载；本程序不联网、不上传数据。");
                ui.label("误删/保护绕过请参考 SECURITY.md 并使用私密漏洞报告。");
            });
        if !open {
            self.show_about = false;
        }
        if open_logs {
            let _ = fs::create_dir_all(&log_dir());
            open_folder(&log_dir());
        }
        if open_rules_folder {
            if let Some(p) = self.rules_path.parent() {
                open_folder(p);
            }
        }
        if edit_rules {
            open_file(&self.rules_path);
        }
    }

    fn draw_details(&mut self, ctx: &egui::Context) {
        let Some(id) = self.details_id.clone() else {
            return;
        };
        let Some(rule) = self.rules.iter().find(|r| r.id == id).cloned() else {
            self.details_id = None;
            return;
        };
        let rs = self
            .scan
            .as_ref()
            .and_then(|rep| rep.rules.iter().find(|r| r.id == id))
            .cloned();
        let mut open = true;
        egui::Window::new(format!("规则详情 — {}", rule.name))
            .collapsible(false)
            .resizable(true)
            .default_width(620.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(&rule.id).weak());
                    if !rule.risk.is_empty() {
                        ui.label(format!("风险: {}", risk_label(&rule.risk)));
                    }
                    if rule.requires_admin {
                        ui.label("需管理员");
                    }
                });
                if !rule.description.is_empty() {
                    ui.label(&rule.description);
                }
                if !rule.rebuild_note.is_empty() {
                    ui.label(format!("删除后：{}", rule.rebuild_note));
                }
                if !rule.tested_app_version.is_empty() || !rule.last_verified.is_empty() {
                    ui.label(
                        egui::RichText::new(format!(
                            "验证版本: {} · 最近验证: {}",
                            rule.tested_app_version, rule.last_verified
                        ))
                        .weak()
                        .small(),
                    );
                }
                if let Some(rs) = &rs {
                    ui.separator();
                    ui.label(format!(
                        "状态: {} · {} · {} 个文件",
                        status_label(&rs.status),
                        format_bytes(rs.bytes),
                        rs.files
                    ));
                    if !rs.message.is_empty() {
                        ui.label(&rs.message);
                    }
                    if !rs.targets.is_empty() {
                        ui.label(format!("目标路径（{}）", rs.targets.len()));
                        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                            for t in rs.targets.iter().take(200) {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "[{}] {} — {}",
                                        target_label(&t.status),
                                        format_bytes(t.bytes),
                                        t.path
                                    ))
                                    .weak()
                                    .small(),
                                );
                            }
                            if rs.targets.len() > 200 {
                                ui.label(format!("…… 另有 {} 个目标", rs.targets.len() - 200));
                            }
                        });
                    }
                }
            });
        if !open {
            self.details_id = None;
        }
    }

    fn draw_confirm(&mut self, ctx: &egui::Context) {
        if !self.confirm_open {
            return;
        }
        let selected_info: Vec<(Rule, Option<RuleScan>)> = self
            .rules
            .iter()
            .enumerate()
            .filter(|(i, _)| self.selected.get(*i).copied().unwrap_or(false))
            .map(|(_, r)| {
                let rs = self
                    .scan
                    .as_ref()
                    .and_then(|rep| rep.rules.iter().find(|x| x.id == r.id))
                    .cloned();
                (r.clone(), rs)
            })
            .collect();
        let auto_close = self.auto_close;
        let admin = self.admin;
        let stale = self.scan_stale();
        let mut cancel = false;
        let mut confirm = false;
        let mut rescan = false;
        let executable: Vec<&(Rule, Option<RuleScan>)> = selected_info
            .iter()
            .filter(|(_, rs)| rs.as_ref().map(|r| r.status == "ok" || r.status == "needs_admin").unwrap_or(false))
            .collect();
        let skipped: Vec<&(Rule, Option<RuleScan>)> = selected_info
            .iter()
            .filter(|(_, rs)| rs.as_ref().map(|r| r.status != "ok" && r.status != "needs_admin").unwrap_or(true))
            .collect();
        let total: u64 = executable
            .iter()
            .filter_map(|(_, rs)| rs.as_ref().map(|r| r.bytes))
            .sum();
        let will_elevate = !admin
            && executable
                .iter()
                .any(|(_, rs)| rs.as_ref().map(|r| r.status == "needs_admin").unwrap_or(false));
        let mut processes: Vec<String> = Vec::new();
        if auto_close {
            for (rule, rs) in &executable {
                if rule.auto_close_background {
                    if let Some(rs) = rs {
                        for p in &rs.running_processes {
                            if !processes.contains(p) {
                                processes.push(p.clone());
                            }
                        }
                    }
                }
            }
        }
        egui::Window::new("确认清理")
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                if stale {
                    ui.colored_label(
                        egui::Color32::from_rgb(190, 110, 0),
                        "扫描结果已过期，不能直接清理，请先重新扫描。",
                    );
                } else {
                    ui.colored_label(
                        egui::Color32::from_rgb(190, 40, 40),
                        "以下内容将被永久删除（不进入回收站，无法恢复）：",
                    );
                }
                ui.label(egui::RichText::new(format!("可执行项（{}）", executable.len())).strong());
                if executable.is_empty() {
                    ui.label("（无可执行项）");
                }
                for (rule, rs) in &executable {
                    let bytes = rs.as_ref().map(|r| r.bytes).unwrap_or(0);
                    let st = rs.as_ref().map(|r| status_label(&r.status)).unwrap_or("未扫描");
                    ui.label(format!(
                        "  · {} — {} — {}",
                        rule.name,
                        format_bytes(bytes),
                        st
                    ));
                }
                if !skipped.is_empty() {
                    ui.label(egui::RichText::new(format!("将跳过/受限（{}）", skipped.len())).strong());
                    for (rule, rs) in &skipped {
                        let st = rs.as_ref().map(|r| status_label(&r.status)).unwrap_or("未扫描");
                        let msg = rs.as_ref().map(|r| r.message.clone()).unwrap_or_default();
                        ui.label(format!("  · {} — {}{}", rule.name, st, if msg.is_empty() { String::new() } else { format!("（{msg}）") }));
                    }
                }
                ui.separator();
                ui.label(format!("预计释放：{}", format_bytes(total)));
                if will_elevate {
                    ui.label("确认后将弹出 UAC 请求管理员权限（仅清理已选规则）。");
                }
                if auto_close && !processes.is_empty() {
                    ui.label(format!("可能结束的后台进程：{}", processes.join(", ")));
                }
                ui.label("被占用文件会自动跳过；清理完成后会在主界面显示结果和日志。");
                ui.horizontal(|ui| {
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                    if stale {
                        if ui.button("重新扫描").clicked() {
                            rescan = true;
                        }
                    } else if ui
                        .add_enabled(
                            !executable.is_empty(),
                            egui::Button::new(
                                egui::RichText::new(format!(
                                    "确认永久删除 · 预计释放 {}",
                                    format_bytes(total)
                                ))
                                .color(egui::Color32::from_rgb(190, 40, 40)),
                            ),
                        )
                        .clicked()
                    {
                        confirm = true;
                    }
                });
            });
        if cancel {
            self.confirm_open = false;
        }
        if rescan {
            self.confirm_open = false;
            self.start_scan(ctx);
        }
        if confirm {
            self.confirm_open = false;
            self.start_clean(ctx);
        }
    }

    fn draw_rule_row(
        &mut self,
        ui: &mut egui::Ui,
        i: usize,
        rule: &Rule,
        rs: Option<&RuleScan>,
        ctx: &egui::Context,
    ) {
        let rule = rule.clone();
        let rs = rs.cloned();
        let mut checked = self.selected.get(i).copied().unwrap_or(false);
        let mut action: Option<&'static str> = None;
        let status = rs.as_ref().map(|r| r.status.clone()).unwrap_or_default();
        let status_text = if status.is_empty() {
            "未扫描".to_string()
        } else {
            status_label(&status).to_string()
        };
        let size_text = rs
            .as_ref()
            .map(|r| format_bytes(r.bytes))
            .unwrap_or_else(|| "—".to_string());
        let impact = short_impact(&rule);
        ui.horizontal(|ui| {
            ui.checkbox(&mut checked, "");
            let name_resp = cell(
                ui,
                140.0,
                egui::RichText::new(&rule.name).strong(),
            );
            name_resp.on_hover_text(format!(
                "{}\n{}\n{}",
                rule.id, rule.description, rule.rebuild_note
            ));
            cell(
                ui,
                68.0,
                egui::RichText::new(size_text).monospace(),
            );
            cell(
                ui,
                90.0,
                egui::RichText::new(status_text.clone()).color(status_color(&status)),
            );
            cell(
                ui,
                105.0,
                egui::RichText::new(impact).weak().small(),
            )
            .on_hover_text(&rule.rebuild_note);
            if status == "needs_admin" {
                if ui.small_button("提权").clicked() {
                    action = Some("admin");
                }
            } else if status == "needs_close" {
                if ui.small_button("已处理重扫").clicked() {
                    action = Some("rescan");
                }
            } else if status == "skipped_recent" {
                if ui.small_button("重扫").clicked() {
                    action = Some("rescan");
                }
            } else if ui.small_button("详情").clicked() {
                action = Some("details");
            }
        });
        self.selected[i] = checked;
        match action {
            Some("admin") => {
                self.selected[i] = true;
                if !self.scan_stale() && self.scan.is_some() {
                    self.confirm_open = true;
                } else {
                    self.status = "扫描结果已过期，请先重新扫描".into();
                    self.start_scan(ctx);
                }
            }
            Some("rescan") => self.start_scan(ctx),
            Some("details") => self.details_id = Some(rule.id.clone()),
            _ => {}
        }
    }

    fn ui_content(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let admin = self.admin;
        let stale = self.scan_stale();
        let (selected_count, selected_bytes, selected_files) = self.selected_summary();
        let can_primary = !stale && self.scan.is_some();

        ui.horizontal_wrapped(|ui| {
            ui.heading(format!("DiskClean {}", TOOL_VERSION));
            ui.label(egui::RichText::new("规则驱动的磁盘缓存清理").weak());
            if admin {
                ui.colored_label(egui::Color32::from_rgb(0, 140, 80), "管理员");
            } else {
                ui.colored_label(egui::Color32::from_rgb(190, 110, 0), "非管理员");
            }
            if ui.button("关于/帮助").clicked() {
                self.show_about = true;
            }
        });
        ui.add_space(4.0);

        // Task card: last scan + primary actions.
        let scan_time = self
            .scan
            .as_ref()
            .map(|s| s.scanned_at.clone())
            .unwrap_or_else(|| "尚未扫描".to_string());
        let disk = self
            .scan
            .as_ref()
            .map(|s| s.disk.clone())
            .unwrap_or_else(disk_info);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(format!("上次扫描：{scan_time}")).strong());
                if ui.add_enabled(!self.busy, egui::Button::new("重新扫描")).clicked() {
                    self.start_scan(ctx);
                }
            });
            ui.label(
                egui::RichText::new(format!(
                    "{} 可用 {} / 总计 {}",
                    disk.drive,
                    format_bytes(disk.free_bytes),
                    format_bytes(disk.total_bytes)
                ))
                .weak()
                .small(),
            );
            if stale && self.scan.is_some() {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        egui::Color32::from_rgb(190, 110, 0),
                        "扫描结果已过期（超过 5 分钟），需要重新扫描才能清理。",
                    );
                    if ui.add_enabled(!self.busy, egui::Button::new("重新扫描")).clicked() {
                        self.start_scan(ctx);
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                let label = if selected_count == 0 {
                    "请选择清理项".to_string()
                } else if can_primary {
                    format!(
                        "清理已选项目 · 预计释放 {}",
                        format_bytes(selected_bytes)
                    )
                } else {
                    format!("清理已选项目（{} 项）", selected_count)
                };
                if ui
                    .add_enabled(
                        !self.busy && selected_count > 0 && can_primary,
                        egui::Button::new(egui::RichText::new(label).strong())
                            .min_size(egui::vec2(300.0, 34.0)),
                    )
                    .on_hover_text("先打开确认窗口，列出可执行项、跳过项和可能结束的进程")
                    .clicked()
                {
                    self.confirm_open = true;
                }
                ui.label(
                    egui::RichText::new(format!(
                        "已选 {} 项 · {} 个文件",
                        selected_count, selected_files
                    ))
                    .weak()
                    .small(),
                );
            });
            ui.checkbox(
                &mut self.auto_close,
                "清理前自动结束后台进程（仅无窗口进程；有可见窗口的应用始终跳过）",
            );
        });

        if self.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(&self.status);
            });
        } else if !self.status.is_empty() {
            ui.label(&self.status);
        }
        if let Some(b) = &self.banner {
            ui.colored_label(egui::Color32::from_rgb(0, 130, 80), b);
        }
        if let Some(e) = &self.rules_error {
            ui.colored_label(egui::Color32::from_rgb(190, 40, 40), format!("规则错误: {e}"));
            ui.horizontal_wrapped(|ui| {
                if ui.button("重新加载规则").clicked() {
                    self.reload_rules();
                }
                if ui.button("用默认规则重建（自动备份）").clicked() {
                    self.reset_rules();
                }
                if ui.button("打开规则文件夹").clicked() {
                    if let Some(p) = self.rules_path.parent() {
                        open_folder(p);
                    }
                }
            });
        }

        // Prominent clean result panel (persists until next clean).
        if let Some(rep) = self.result.clone() {
            egui::Frame::group(ui.style())
                .fill(egui::Color32::from_rgb(232, 247, 239))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "✓ 清理完成：释放 {}（{} 个文件，跳过 {} 个）",
                            format_bytes(rep.freed_bytes),
                            rep.deleted_files,
                            rep.skipped_files
                        ))
                        .strong()
                        .size(16.0)
                        .color(egui::Color32::from_rgb(0, 120, 70)),
                    );
                    ui.label(format!(
                        "清理后剩余可回收 {}（{} 个文件）· 磁盘可用空间变化 {:+}",
                        format_bytes(rep.remaining_bytes),
                        rep.remaining_files,
                        rep.disk_free_delta_bytes
                    ));
                    for r in &rep.rules {
                        let extra = if r.message.is_empty() {
                            String::new()
                        } else {
                            format!("（{}）", r.message)
                        };
                        ui.label(format!(
                            "  · {}：{} · 释放 {}{}",
                            r.name,
                            status_label(&r.status),
                            format_bytes(r.freed_bytes),
                            extra
                        ));
                    }
                    if rep.skipped_files > 0 {
                        ui.label(
                            egui::RichText::new("被占用文件本次已跳过，下次清理会自动重试。")
                                .weak()
                                .small(),
                        );
                    }
                    if let Some(p) = &rep.log_path {
                        ui.label(
                            egui::RichText::new(format!("日志：{p}")).weak().small(),
                        );
                    }
                });
        }

        ui.add_space(4.0);
        let primary: Vec<usize> = self
            .rules
            .iter()
            .enumerate()
            .filter(|(_, r)| r.enabled)
            .map(|(i, _)| i)
            .collect();
        let more: Vec<usize> = self
            .rules
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.enabled)
            .map(|(i, _)| i)
            .collect();

        if primary.is_empty() && more.is_empty() {
            ui.label("没有规则。");
        }
        let mut categories: Vec<(String, Vec<usize>)> = Vec::new();
        for i in &primary {
            let cat = self.rules[*i].category.clone();
            if let Some((_, v)) = categories.iter_mut().find(|(c, _)| *c == cat) {
                v.push(*i);
            } else {
                categories.push((cat, vec![*i]));
            }
        }
        for (cat, indices) in categories {
            ui.label(
                egui::RichText::new(category_title(&cat))
                    .strong()
                    .size(15.0),
            );
            for i in indices {
                let rule = self.rules[i].clone();
                let rs = self
                    .scan
                    .as_ref()
                    .and_then(|rep| rep.rules.iter().find(|r| r.id == rule.id))
                    .cloned();
                self.draw_rule_row(ui, i, &rule, rs.as_ref(), ctx);
            }
            ui.add_space(2.0);
        }
        if !more.is_empty() {
            let more_data: Vec<(usize, Rule, Option<RuleScan>)> = more
                .iter()
                .map(|i| {
                    let rule = self.rules[*i].clone();
                    let rs = self
                        .scan
                        .as_ref()
                        .and_then(|rep| rep.rules.iter().find(|r| r.id == rule.id))
                        .cloned();
                    (*i, rule, rs)
                })
                .collect();
            egui::CollapsingHeader::new(format!(
                "更多项目（{} 项：默认关闭 / 较高风险 / 需要重新下载）",
                more_data.len()
            ))
            .default_open(false)
            .show(ui, |ui| {
                for (i, rule, rs) in &more_data {
                    self.draw_rule_row(ui, *i, rule, rs.as_ref(), ctx);
                }
            });
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_messages(&ctx);
        if !self.auto_started {
            self.auto_started = true;
            if self.rules_error.is_none() && !self.rules.is_empty() {
                self.start_scan(&ctx);
            }
        }
        if self.busy {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.ui_content(ui, &ctx);
                });
        });
        self.draw_about(&ctx);
        self.draw_details(&ctx);
        self.draw_confirm(&ctx);
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().map(|s| s == "--elevated-clean").unwrap_or(false) {
        run_elevated_helper(&args[1..]);
        return;
    }
    // 延后 UAC：GUI 启动不再自动提权，只有确认清理管理员规则时才请求。
    if !acquire_single_instance() {
        message_box("DiskClean", "DiskClean 已经在运行了。");
        return;
    }
    let title = format!("DiskClean {TOOL_VERSION}");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([900.0, 680.0])
            .with_min_inner_size([700.0, 500.0]),
        ..Default::default()
    };
    let _ = eframe::run_native(
        &title,
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    );
}
