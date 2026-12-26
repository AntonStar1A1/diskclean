#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use diskclean::clean::{clean_rules_with_progress, log_dir, CleanProgressEvent};
use diskclean::model::{
    format_bytes, new_request_id, CleanReport, Rule, RuleFile, RuleScan, ScanReport, TOOL_VERSION,
};
use diskclean::rules::{default_rules, load_rules, rules_path, save_rules};
use diskclean::scan::scan_rules;
use diskclean::winutil::{
    acquire_single_instance, disk_info, is_admin, list_processes, message_box, shell_execute_runas,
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
const UAC_WAIT_TIMEOUT_SECS: u64 = 900;
const ADMIN_CLEAN_WAIT_TIMEOUT_SECS: u64 = 6 * 3600;

// ---- Visual tokens (single source of truth for the GUI) ----
const COLOR_BG: egui::Color32 = egui::Color32::from_rgb(243, 246, 249);
const COLOR_PANEL: egui::Color32 = egui::Color32::from_rgb(255, 255, 255);
const COLOR_TEXT: egui::Color32 = egui::Color32::from_rgb(31, 41, 51);
const COLOR_MUTED: egui::Color32 = egui::Color32::from_rgb(100, 116, 139);
const COLOR_BORDER: egui::Color32 = egui::Color32::from_rgb(220, 228, 235);
const COLOR_PRIMARY: egui::Color32 = egui::Color32::from_rgb(0, 122, 118);
const COLOR_PRIMARY_SOFT: egui::Color32 = egui::Color32::from_rgb(231, 246, 244);
const COLOR_SUCCESS: egui::Color32 = egui::Color32::from_rgb(0, 128, 82);
const COLOR_SUCCESS_BG: egui::Color32 = egui::Color32::from_rgb(232, 247, 239);
const COLOR_WARNING: egui::Color32 = egui::Color32::from_rgb(180, 105, 0);
const COLOR_WARNING_BG: egui::Color32 = egui::Color32::from_rgb(255, 247, 232);
const COLOR_DANGER: egui::Color32 = egui::Color32::from_rgb(190, 40, 40);
const COLOR_DANGER_BG: egui::Color32 = egui::Color32::from_rgb(253, 239, 239);
const MAX_CONTENT_WIDTH: f32 = 1320.0;
const SIDE_PANEL_WIDTH: f32 = 300.0;
const WIDE_LAYOUT_THRESHOLD: f32 = 1100.0;
const ROW_RIGHT_WIDTH: f32 = 120.0;

fn apply_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.text_styles.insert(
            egui::TextStyle::Heading,
            egui::FontId::proportional(20.0),
        );
        style.text_styles.insert(
            egui::TextStyle::Body,
            egui::FontId::proportional(13.0),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            egui::FontId::proportional(13.0),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            egui::FontId::proportional(11.5),
        );
        style.visuals.panel_fill = COLOR_BG;
        style.visuals.window_fill = COLOR_PANEL;
        style.visuals.extreme_bg_color = COLOR_PANEL;
        style.visuals.window_stroke = egui::Stroke::new(1.0, COLOR_BORDER);
        style.visuals.hyperlink_color = COLOR_PRIMARY;
        style.visuals.selection.bg_fill = COLOR_PRIMARY_SOFT;
        style.visuals.selection.stroke = egui::Stroke::new(1.0, COLOR_PRIMARY);
        style.visuals.widgets.noninteractive.bg_fill = COLOR_PANEL;
        style.visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, COLOR_TEXT);
        style.visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(237, 242, 245);
        style.visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, COLOR_TEXT);
        style.visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(226, 236, 239);
        style.visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, COLOR_TEXT);
        style.visuals.widgets.active.bg_fill = egui::Color32::from_rgb(214, 229, 230);
        style.visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, COLOR_TEXT);
    });
}

fn panel_frame(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::group(ui.style())
        .fill(COLOR_PANEL)
        .stroke(egui::Stroke::new(1.0, COLOR_BORDER))
        .corner_radius(8.0)
        .inner_margin(12.0)
}

fn section_title(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .strong()
            .size(14.0)
            .color(COLOR_TEXT),
    );
}

fn status_pill(ui: &mut egui::Ui, text: &str, fg: egui::Color32, bg: egui::Color32) {
    egui::Frame::group(ui.style())
        .fill(bg)
        .stroke(egui::Stroke::NONE)
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(11.5).color(fg));
        });
}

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
    #[serde(default)]
    progress_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct WindowState {
    maximized: bool,
    width: Option<f32>,
    height: Option<f32>,
}

fn window_state_path() -> PathBuf {
    if let Some(dir) = env::var_os("LOCALAPPDATA") {
        PathBuf::from(dir).join("DiskClean").join("window_state.json")
    } else {
        rules_path().with_file_name("window_state.json")
    }
}

fn load_window_state() -> WindowState {
    let mut state: WindowState = fs::read_to_string(window_state_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    match (state.width, state.height) {
        (Some(w), Some(h))
            if w.is_finite() && h.is_finite() && w >= 700.0 && h >= 500.0 =>
        {
            state.width = Some(w);
            state.height = Some(h);
        }
        _ => {
            state.width = None;
            state.height = None;
        }
    }
    state
}

enum WorkerMsg {
    ScanDone(Result<ScanReport, String>),
    CleanPhase(CleanPhase),
    CleanProgress {
        admin: bool,
        current_rule: Option<String>,
        completed: usize,
        total: usize,
    },
    CleanDone(Result<CleanReport, String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaskState {
    Idle,
    Scanning,
    Cleaning,
    VerifyingAfterClean,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CleanPhase {
    Preparing,
    WaitingAdmin,
    Running,
    RunningAdmin,
}

#[derive(Debug, Clone)]
struct VerifySummary {
    remaining_bytes: u64,
    remaining_files: u64,
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
struct ElevatedProgress {
    current_rule: Option<String>,
    completed: usize,
    total: usize,
}

struct App {
    rules: Vec<Rule>,
    rules_path: PathBuf,
    selected: Vec<bool>,
    scan: Option<ScanReport>,
    result: Option<CleanReport>,
    task_state: TaskState,
    task_started: Option<Instant>,
    clean_phase: CleanPhase,
    clean_total: usize,
    clean_completed: usize,
    clean_current_rule: Option<String>,
    clean_failure: Option<String>,
    verification: Option<VerifySummary>,
    notice: Option<String>,
    tx: Sender<WorkerMsg>,
    rx: Receiver<WorkerMsg>,
    auto_started: bool,
    rules_error: Option<String>,
    admin: bool,
    auto_close: bool,
    confirm_open: bool,
    scan_at: Option<Instant>,
    show_about: bool,
    details_id: Option<String>,
    window_state: WindowState,
    window_state_dirty: bool,
    last_window_state_save: Option<Instant>,
    window_started: Instant,
    saw_maximized: bool,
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
        "app-cache" => "应用缓存",
        "shader" => "显卡 / 着色器缓存",
        "system-cache" => "系统缓存",
        "programdata" => "系统级 / ProgramData",
        _ => "其他",
    }
}

fn status_display(status: &str, bytes: u64) -> String {
    if status == "ok" && bytes == 0 {
        "当前无可清理内容".to_string()
    } else {
        status_label(status).to_string()
    }
}

fn status_color(status: &str) -> egui::Color32 {
    match status {
        "ok" => COLOR_SUCCESS,
        "needs_admin" | "needs_close" | "partial" | "skipped_recent"
        | "skipped_needs_admin" | "skipped_needs_close" => COLOR_WARNING,
        "error" => COLOR_DANGER,
        _ => COLOR_MUTED,
    }
}

fn status_bg(status: &str) -> egui::Color32 {
    match status {
        "ok" => COLOR_SUCCESS_BG,
        "needs_admin" | "needs_close" | "partial" | "skipped_recent"
        | "skipped_needs_admin" | "skipped_needs_close" => COLOR_WARNING_BG,
        "error" => COLOR_DANGER_BG,
        _ => egui::Color32::from_rgb(241, 245, 249),
    }
}

fn open_folder(path: &Path) {
    let _ = Command::new("explorer").arg(path).spawn();
}

fn open_file(path: &Path) {
    let _ = Command::new("notepad").arg(path).spawn();
}

fn format_signed_bytes(value: i64) -> String {
    if value > 0 {
        format!("+{}", format_bytes(value as u64))
    } else if value < 0 {
        format!("-{}", format_bytes(value.unsigned_abs()))
    } else {
        "0 B".to_string()
    }
}

fn format_elapsed(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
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

fn write_atomic(path: &Path, text: &str) {
    let tmp = path.with_extension("tmp");
    let _ = fs::write(&tmp, text);
    let _ = fs::rename(&tmp, path);
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.as_os_str()
        .to_string_lossy()
        .eq_ignore_ascii_case(&b.as_os_str().to_string_lossy())
}

/// Validate the elevated helper's file arguments before trusting them.
/// Request, result and progress files must be the request's own files in a
/// dedicated directory directly below the user's temp directory.
fn validate_elevated_paths(req_path: &Path, res_path: &Path, nonce: &str) -> Option<PathBuf> {
    let request_dir = fs::canonicalize(req_path.parent()?).ok()?;
    if !request_dir
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.starts_with("diskclean-gui-elev-"))
        .unwrap_or(false)
    {
        return None;
    }
    if req_path.file_name().and_then(|n| n.to_str()) != Some(format!("request-{nonce}.json").as_str()) {
        return None;
    }
    if res_path.file_name().and_then(|n| n.to_str()) != Some(format!("result-{nonce}.json").as_str()) {
        return None;
    }
    let res_parent = fs::canonicalize(res_path.parent()?).ok()?;
    if !same_path(&res_parent, &request_dir) {
        return None;
    }
    Some(request_dir)
}

/// Best-effort detection of the hidden elevated child process. Returns None
/// when the process snapshot itself failed and callers must not guess.
fn helper_process_running() -> Option<bool> {
    let exe_name = env::current_exe()
        .ok()
        .and_then(|p| {
            p.file_stem()
                .map(|s| s.to_string_lossy().to_string())
        })
        .unwrap_or_else(|| "diskclean".to_string());
    let procs = list_processes();
    if procs.is_empty() {
        return None;
    }
    let current_pid = process::id();
    Some(
        procs
            .iter()
            .any(|p| p.pid != current_pid && p.name.eq_ignore_ascii_case(&exe_name)),
    )
}

/// Child mode: clean as administrator for the GUI and write the report file.
fn run_elevated_helper(args: &[String]) {
    if args.len() < 3 {
        process::exit(2);
    }
    let req_path = PathBuf::from(&args[0]);
    let res_path = PathBuf::from(&args[1]);
    let nonce = args[2].clone();
    let Some(request_dir) = validate_elevated_paths(&req_path, &res_path, &nonce) else {
        process::exit(2);
    };
    let write_err = |msg: &str| -> ! {
        let v = serde_json::json!({
            "ok": false,
            "request_id": nonce,
            "tool_version": TOOL_VERSION,
            "error": { "code": "elevated_failed", "message": msg }
        });
        write_atomic(&res_path, &v.to_string());
        process::exit(0)
    };
    let req: GuiElevatedRequest = match fs::read_to_string(&req_path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
    {
        Some(r) => r,
        None => write_err("无法读取提权请求"),
    };
    if !req.nonce.is_empty() && req.nonce != nonce {
        write_err("提权请求 nonce 不匹配");
    }
    let rp = PathBuf::from(&req.rules_path);
    let rf = match load_rules(&rp) {
        Ok(rf) => rf,
        Err(e) => write_err(&e),
    };
    let progress_path = if req.progress_path.is_empty() {
        None
    } else {
        let expected_name = format!("progress-{nonce}.json");
        let raw = Path::new(&req.progress_path);
        let valid = raw.file_name().and_then(|n| n.to_str()) == Some(expected_name.as_str())
            && raw
                .parent()
                .and_then(|p| fs::canonicalize(p).ok())
                .map(|p| same_path(&p, &request_dir))
                .unwrap_or(false);
        if !valid {
            write_err("提权进度文件路径校验失败");
        }
        Some(request_dir.join(expected_name))
    };
    let mut progress = ElevatedProgress::default();
    let mut rep = clean_rules_with_progress(
        &rf.rules,
        &req.rule_ids,
        is_admin(),
        req.auto_close,
        req.write_log,
        &rp,
        |event| {
            match event {
                CleanProgressEvent::Started { total } => {
                    progress.total = total;
                    progress.current_rule = None;
                    progress.completed = 0;
                }
                CleanProgressEvent::RuleStarted {
                    completed,
                    total,
                    rule_name,
                } => {
                    progress.completed = completed;
                    progress.total = total;
                    progress.current_rule = Some(rule_name);
                }
                CleanProgressEvent::RuleFinished {
                    completed,
                    total,
                    ..
                } => {
                    progress.completed = completed;
                    progress.total = total;
                    progress.current_rule = None;
                }
            }
            if let Some(path) = &progress_path {
                if let Ok(text) = serde_json::to_string(&progress) {
                    write_atomic(path, &text);
                }
            }
        },
    );
    rep.request_id = if req.nonce.is_empty() {
        nonce.clone()
    } else {
        req.nonce.clone()
    };
    // The envelope reports whether the helper itself succeeded. The inner
    // CleanReport keeps its own `ok` flag, which is false when individual
    // rules were partial/error; that is a valid result and must be returned
    // to the GUI instead of being treated as an elevation failure.
    let envelope = serde_json::json!({
        "ok": true,
        "request_id": nonce.clone(),
        "tool_version": TOOL_VERSION,
        "report": rep,
    });
    match serde_json::to_string_pretty(&envelope) {
        Ok(text) => write_atomic(&res_path, &text),
        Err(e) => write_err(&e.to_string()),
    }
    process::exit(0);
}

fn forward_clean_progress(
    tx: &Sender<WorkerMsg>,
    event: CleanProgressEvent,
    admin: bool,
) {
    match event {
        CleanProgressEvent::Started { total } => {
            let _ = tx.send(WorkerMsg::CleanProgress {
                admin,
                current_rule: None,
                completed: 0,
                total,
            });
        }
        CleanProgressEvent::RuleStarted {
            completed,
            total,
            rule_name,
        } => {
            let _ = tx.send(WorkerMsg::CleanProgress {
                admin,
                current_rule: Some(rule_name),
                completed,
                total,
            });
        }
        CleanProgressEvent::RuleFinished {
            completed,
            total,
            ..
        } => {
            let _ = tx.send(WorkerMsg::CleanProgress {
                admin,
                current_rule: None,
                completed,
                total,
            });
        }
    }
}

/// Run one clean in a worker; if selected rules need elevation, raise UAC only now.
fn clean_with_delayed_elevation(
    rules_path: &Path,
    rules: &[Rule],
    ids: &[String],
    auto_close: bool,
    tx: &Sender<WorkerMsg>,
) -> Result<CleanReport, String> {
    let admin_now = is_admin();
    let need_admin = !admin_now
        && rules.iter().any(|r| {
            ids.iter().any(|id| id.eq_ignore_ascii_case(&r.id)) && r.requires_admin
        });
    if !need_admin {
        let _ = tx.send(WorkerMsg::CleanPhase(CleanPhase::Running));
        let tx_progress = tx.clone();
        return Ok(clean_rules_with_progress(
            rules,
            ids,
            admin_now,
            auto_close,
            true,
            rules_path,
            |event| forward_clean_progress(&tx_progress, event, false),
        ));
    }
    let nonce = new_request_id();
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
    let request_dir = env::temp_dir().join(format!(
        "diskclean-gui-elev-{}-{}",
        process::id(),
        stamp
    ));
    fs::create_dir_all(&request_dir)
        .map_err(|e| format!("创建提权临时目录失败: {e}"))?;
    let req_path = request_dir.join(format!("request-{nonce}.json"));
    let res_path = request_dir.join(format!("result-{nonce}.json"));
    let progress_path = request_dir.join(format!("progress-{nonce}.json"));
    let req = GuiElevatedRequest {
        rules_path: rules_path.to_string_lossy().to_string(),
        rule_ids: ids.to_vec(),
        auto_close,
        write_log: true,
        nonce: nonce.clone(),
        progress_path: progress_path.to_string_lossy().to_string(),
    };
    let req_text = serde_json::to_string_pretty(&req).map_err(|e| e.to_string())?;
    if let Err(e) = fs::write(&req_path, req_text) {
        let _ = fs::remove_dir_all(&request_dir);
        return Err(format!("写入提权请求失败: {e}"));
    }
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let params = format!(
        "--elevated-clean \"{}\" \"{}\" {}",
        req_path.display(),
        res_path.display(),
        nonce
    );
    let _ = tx.send(WorkerMsg::CleanPhase(CleanPhase::WaitingAdmin));
    if let Err(e) = shell_execute_runas(&exe, &params, false) {
        let _ = fs::remove_dir_all(&request_dir);
        return Err(format!("未获得管理员权限：{e}"));
    }
    let uac_deadline = Instant::now() + Duration::from_secs(UAC_WAIT_TIMEOUT_SECS);
    let mut clean_started = false;
    let mut clean_deadline: Option<Instant> = None;
    let mut last_liveness_check = Instant::now();
    let mut missing_helper_checks = 0u8;
    let mut last_progress: Option<ElevatedProgress> = None;
    loop {
        if progress_path.exists() {
            if let Ok(text) = fs::read_to_string(&progress_path) {
                if let Ok(progress) = serde_json::from_str::<ElevatedProgress>(&text) {
                    if !clean_started {
                        clean_started = true;
                        clean_deadline =
                            Some(Instant::now() + Duration::from_secs(ADMIN_CLEAN_WAIT_TIMEOUT_SECS));
                    }
                    if last_progress.as_ref() != Some(&progress) {
                        last_progress = Some(progress.clone());
                        let _ = tx.send(WorkerMsg::CleanProgress {
                            admin: true,
                            current_rule: progress.current_rule,
                            completed: progress.completed,
                            total: progress.total,
                        });
                    }
                }
            }
        }
        if res_path.exists() {
            thread::sleep(Duration::from_millis(120));
            let text = fs::read_to_string(&res_path).unwrap_or_default();
            let _ = fs::remove_dir_all(&request_dir);
            let val: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| format!("管理员结果无效: {e}"))?;
            if val.get("request_id").and_then(|v| v.as_str()) != Some(nonce.as_str()) {
                return Err("管理员结果校验失败（nonce 不匹配）".into());
            }
            if val.get("ok").and_then(|v| v.as_bool()) == Some(true) {
                let report_val = val
                    .get("report")
                    .cloned()
                    .ok_or_else(|| "管理员结果缺少 report".to_string())?;
                let rep: CleanReport = serde_json::from_value(report_val)
                    .map_err(|e| format!("管理员清理结果无效: {e}"))?;
                if rep.request_id != nonce {
                    return Err("管理员清理结果校验失败（nonce 不匹配）".into());
                }
                return Ok(rep);
            }
            let msg = val
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(|m| m.as_str())
                .unwrap_or("管理员提权子进程失败（未返回错误详情）")
                .to_string();
            return Err(msg);
        }
        let now = Instant::now();
        if !clean_started && now >= uac_deadline {
            match helper_process_running() {
                Some(true) => {
                    clean_started = true;
                    clean_deadline =
                        Some(now + Duration::from_secs(ADMIN_CLEAN_WAIT_TIMEOUT_SECS));
                    let _ = tx.send(WorkerMsg::CleanPhase(CleanPhase::RunningAdmin));
                }
                Some(false) => {
                    let _ = fs::remove_dir_all(&request_dir);
                    return Err(
                        "等待管理员授权超时（清理尚未开始；请确认 UAC 窗口后重试）".into(),
                    );
                }
                None => {
                    let _ = fs::remove_dir_all(&request_dir);
                    return Err("等待管理员授权超时，且无法确认管理员清理进程是否启动；请检查任务管理器/日志后重试".into());
                }
            }
        }
        if let Some(deadline) = clean_deadline {
            if now >= deadline {
                let msg = match helper_process_running() {
                    Some(true) => {
                        "管理员清理结果超时：清理已启动且管理员子进程仍在运行，执行状态未确认；请先检查日志/任务管理器，不要立即重试。"
                    }
                    Some(false) => {
                        "管理员清理结果超时：清理已启动但管理员子进程已退出或结果未返回，执行状态未确认；请先检查日志，不要立即重试。"
                    }
                    None => {
                        "管理员清理结果超时：清理已启动但无法确认管理员子进程状态，执行状态未确认；请先检查日志/任务管理器，不要立即重试。"
                    }
                };
                let _ = fs::remove_dir_all(&request_dir);
                return Err(msg.into());
            }
        }
        if clean_started && last_liveness_check.elapsed() >= Duration::from_secs(2) {
            last_liveness_check = Instant::now();
            match helper_process_running() {
                Some(false) => {
                    missing_helper_checks = missing_helper_checks.saturating_add(1);
                    if missing_helper_checks >= 2 {
                        thread::sleep(Duration::from_millis(200));
                        if !res_path.exists() {
                            let _ = fs::remove_dir_all(&request_dir);
                            return Err("管理员清理进程已退出但未返回结果，执行状态未确认；请先检查日志，不要立即重试。".into());
                        }
                    }
                }
                Some(true) => missing_helper_checks = 0,
                None => {}
            }
        }
        thread::sleep(Duration::from_millis(150));
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_fonts(&cc.egui_ctx);
        apply_style(&cc.egui_ctx);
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
            task_state: TaskState::Idle,
            task_started: None,
            clean_phase: CleanPhase::Preparing,
            clean_total: 0,
            clean_completed: 0,
            clean_current_rule: None,
            clean_failure: None,
            verification: None,
            notice: None,
            tx,
            rx,
            auto_started: false,
            rules_error,
            admin: is_admin(),
            auto_close: false,
            confirm_open: false,
            scan_at: None,
            show_about: false,
            details_id: None,
            window_state: load_window_state(),
            window_state_dirty: false,
            last_window_state_save: Some(Instant::now()),
            window_started: Instant::now(),
            saw_maximized: false,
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
                self.notice = Some("规则已重新加载".into());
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
                    self.notice = Some(format!("已备份旧规则到 {}", b.display()));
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

    fn save_window_state(&mut self) {
        let path = window_state_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.window_state) {
            let _ = fs::write(path, text);
        }
        self.window_state_dirty = false;
        self.last_window_state_save = Some(Instant::now());
    }

    fn track_window_state(&mut self, ctx: &egui::Context) {
        let vp = ctx.input(|i| i.viewport().clone());
        let mut changed = false;
        let settled = self.window_started.elapsed() > Duration::from_secs(2);

        // Ignore a transient `maximized = false` during startup while the
        // window manager is applying the saved maximized state.
        if let Some(maximized) = vp.maximized {
            if maximized {
                self.saw_maximized = true;
                if !self.window_state.maximized {
                    self.window_state.maximized = true;
                    changed = true;
                }
            } else if self.window_state.maximized && (self.saw_maximized || settled) {
                self.window_state.maximized = false;
                changed = true;
            }
        }

        let is_normal = vp.maximized != Some(true)
            && vp.minimized != Some(true)
            && vp.fullscreen != Some(true);
        if is_normal {
            if let Some(rect) = vp.inner_rect {
                let w = rect.width();
                let h = rect.height();
                if w.is_finite() && h.is_finite() && w >= 700.0 && h >= 500.0 {
                    let size_changed = match (self.window_state.width, self.window_state.height) {
                        (Some(sw), Some(sh)) => {
                            (sw - w).abs() > 0.5 || (sh - h).abs() > 0.5
                        }
                        _ => true,
                    };
                    if size_changed {
                        self.window_state.width = Some(w);
                        self.window_state.height = Some(h);
                        changed = true;
                    }
                }
            }
        }

        if changed {
            self.window_state_dirty = true;
        }
        if vp.close_requested() {
            self.save_window_state();
            return;
        }
        if self.window_state_dirty {
            let due = self
                .last_window_state_save
                .map(|t| t.elapsed() >= Duration::from_millis(500))
                .unwrap_or(true);
            if due {
                self.save_window_state();
            }
        }
    }

    fn is_idle(&self) -> bool {
        self.task_state == TaskState::Idle
    }

    fn spawn_scan(&mut self, ctx: &egui::Context) {
        let tx = self.tx.clone();
        let rules = self.rules.clone();
        let rp = self.rules_path.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let admin = is_admin();
            let rep = scan_rules(&rules, admin, &rp);
            let _ = tx.send(WorkerMsg::ScanDone(Ok(rep)));
            ctx.request_repaint();
        });
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        if !self.is_idle() {
            return;
        }
        self.notice = None;
        self.task_state = TaskState::Scanning;
        self.task_started = Some(Instant::now());
        self.spawn_scan(ctx);
    }

    fn start_scan_after_clean(&mut self, ctx: &egui::Context) {
        self.task_state = TaskState::VerifyingAfterClean;
        self.task_started = Some(Instant::now());
        self.clean_current_rule = None;
        self.spawn_scan(ctx);
    }

    fn start_clean(&mut self, ctx: &egui::Context) {
        if !self.is_idle() {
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
            self.notice = Some("请至少勾选一条规则".to_string());
            return;
        }
        if self.scan.is_none() || self.scan_stale() {
            self.start_scan(ctx);
            return;
        }
        self.confirm_open = false;
        self.notice = None;
        self.clean_failure = None;
        self.verification = None;
        self.result = None;
        self.task_state = TaskState::Cleaning;
        self.task_started = Some(Instant::now());
        self.clean_phase = CleanPhase::Preparing;
        self.clean_total = ids.len();
        self.clean_completed = 0;
        self.clean_current_rule = None;
        let tx = self.tx.clone();
        let rules = self.rules.clone();
        let rp = self.rules_path.clone();
        let auto_close = self.auto_close;
        let ctx = ctx.clone();
        thread::spawn(move || {
            let res = clean_with_delayed_elevation(&rp, &rules, &ids, auto_close, &tx);
            let _ = tx.send(WorkerMsg::CleanDone(res));
            ctx.request_repaint();
        });
    }

    fn drain_messages(&mut self, ctx: &egui::Context) {
        loop {
            match self.rx.try_recv() {
                Ok(WorkerMsg::ScanDone(res)) => {
                    let was_verifying = self.task_state == TaskState::VerifyingAfterClean;
                    self.task_state = TaskState::Idle;
                    self.task_started = None;
                    self.clean_current_rule = None;
                    match res {
                        Ok(rep) => {
                            let total_bytes = rep.total_bytes;
                            let total_files = rep.total_files;
                            self.scan_at = Some(Instant::now());
                            self.scan = Some(rep);
                            if was_verifying {
                                self.verification = Some(VerifySummary {
                                    remaining_bytes: total_bytes,
                                    remaining_files: total_files,
                                    error: None,
                                });
                            }
                        }
                        Err(e) => {
                            if was_verifying {
                                self.verification = Some(VerifySummary {
                                    remaining_bytes: 0,
                                    remaining_files: 0,
                                    error: Some(e),
                                });
                            } else {
                                self.notice = Some(format!("扫描失败: {e}"));
                            }
                        }
                    }
                }
                Ok(WorkerMsg::CleanPhase(phase)) => {
                    if self.task_state == TaskState::Cleaning {
                        self.clean_phase = phase;
                    }
                }
                Ok(WorkerMsg::CleanProgress {
                    admin,
                    current_rule,
                    completed,
                    total,
                }) => {
                    if self.task_state == TaskState::Cleaning {
                        self.clean_phase = if admin {
                            CleanPhase::RunningAdmin
                        } else {
                            CleanPhase::Running
                        };
                        self.clean_completed = completed;
                        self.clean_total = total;
                        self.clean_current_rule = current_rule;
                    }
                }
                Ok(WorkerMsg::CleanDone(res)) => {
                    match res {
                        Ok(rep) => {
                            self.result = Some(rep);
                            self.clean_failure = None;
                            self.verification = None;
                            self.start_scan_after_clean(ctx);
                        }
                        Err(e) => {
                            self.task_state = TaskState::Idle;
                            self.task_started = None;
                            self.clean_current_rule = None;
                            self.clean_phase = CleanPhase::Preparing;
                            self.clean_failure = Some(e);
                        }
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
                        status_display(&rs.status, rs.bytes),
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
        if !self.is_idle() {
            self.confirm_open = false;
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
            .filter(|(_, rs)| {
                rs.as_ref()
                    .map(|r| (r.status == "ok" || r.status == "needs_admin") && r.bytes > 0)
                    .unwrap_or(false)
            })
            .collect();
        let skipped: Vec<&(Rule, Option<RuleScan>)> = selected_info
            .iter()
            .filter(|(_, rs)| {
                !rs.as_ref()
                    .map(|r| (r.status == "ok" || r.status == "needs_admin") && r.bytes > 0)
                    .unwrap_or(false)
            })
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
                        COLOR_WARNING,
                        "扫描结果已过期，不能直接清理，请先重新扫描。",
                    );
                } else {
                    ui.colored_label(
                        COLOR_DANGER,
                        "以下内容将被永久删除（不进入回收站，无法恢复）：",
                    );
                }
                ui.label(egui::RichText::new(format!("可执行项（{}）", executable.len())).strong());
                if executable.is_empty() {
                    ui.label("（无可执行项）");
                }
                for (rule, rs) in &executable {
                    let bytes = rs.as_ref().map(|r| r.bytes).unwrap_or(0);
                    let st = rs
                        .as_ref()
                        .map(|r| status_display(&r.status, r.bytes))
                        .unwrap_or_else(|| "未扫描".to_string());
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
                        let st = rs
                            .as_ref()
                            .map(|r| status_display(&r.status, r.bytes))
                            .unwrap_or_else(|| "未扫描".to_string());
                        let msg = rs.as_ref().map(|r| r.message.clone()).unwrap_or_default();
                        ui.label(format!(
                            "  · {} — {}{}",
                            rule.name,
                            st,
                            if msg.is_empty() {
                                String::new()
                            } else {
                                format!("（{msg}）")
                            }
                        ));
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
                                    "确认永久删除 {} 项 · 预计释放 {}",
                                    executable.len(),
                                    format_bytes(total)
                                ))
                                .color(COLOR_DANGER)
                                .strong(),
                            )
                            .fill(COLOR_DANGER_BG),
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
        let bytes = rs.as_ref().map(|r| r.bytes).unwrap_or(0);
        let status_text = if status.is_empty() {
            "未扫描".to_string()
        } else {
            status_display(&status, bytes)
        };
        let size_text = rs
            .as_ref()
            .map(|r| format_bytes(r.bytes))
            .unwrap_or_else(|| "—".to_string());
        let impact = short_impact(&rule);
        let description = rule.description.clone();
        let rebuild_note = rule.rebuild_note.clone();
        let idle = self.is_idle();
        let scan_stale = idle && self.scan_stale();
        let has_scan = self.scan.is_some();
        let (status_fg, status_bg_color) = if status == "ok" && bytes == 0 {
            (
                COLOR_MUTED,
                egui::Color32::from_rgb(241, 245, 249),
            )
        } else {
            (status_color(&status), status_bg(&status))
        };
        let status_hint = match status.as_str() {
            "needs_admin" => "需要管理员权限；勾选后确认清理时会请求 UAC。",
            "needs_close" => "相关应用正在运行；关闭应用窗口后点“已处理重扫”。",
            "partial" => "部分目标被跳过或失败；点“详情”查看哪些目标未处理。",
            "error" => "扫描或清理过程中出错；点“详情”查看原因。",
            "skipped_recent" => "目标文件较新，本次跳过；稍后可重新扫描。",
            _ => "",
        };
        ui.add_enabled_ui(idle, |ui| {
            ui.horizontal_top(|ui| {
                let full_w = ui.available_width();
                let right_w = ROW_RIGHT_WIDTH.min((full_w * 0.36).max(96.0));
                let left_w = (full_w - right_w - 12.0).max(160.0);
                ui.allocate_ui_with_layout(
                egui::vec2(left_w, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut checked, "");
                        ui.label(
                            egui::RichText::new(&rule.name)
                                .strong()
                                .color(COLOR_TEXT),
                        );
                    });
                    if !description.is_empty() {
                        ui.label(
                            egui::RichText::new(description)
                                .small()
                                .color(COLOR_MUTED),
                        );
                    }
                    ui.label(
                        egui::RichText::new(format!("影响：{impact}"))
                            .small()
                            .color(COLOR_MUTED),
                    )
                    .on_hover_text(rebuild_note);
                    if !status_hint.is_empty() {
                        ui.label(
                            egui::RichText::new(status_hint).small().color(if status == "error" {
                                COLOR_DANGER
                            } else {
                                COLOR_WARNING
                            }),
                        );
                    }
                },
                );
                ui.allocate_ui_with_layout(
                egui::vec2(right_w, 0.0),
                egui::Layout::top_down(egui::Align::RIGHT),
                |ui| {
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::TOP),
                        |ui| {
                            ui.label(
                                egui::RichText::new(size_text)
                                    .monospace()
                                    .strong()
                                    .color(COLOR_TEXT),
                            );
                        },
                    );
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::TOP),
                        |ui| {
                            status_pill(
                                ui,
                                &status_text,
                                status_fg,
                                status_bg_color,
                            );
                        },
                    );
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::TOP),
                        |ui| {
                            if status == "needs_admin" {
                                let enabled = !scan_stale && has_scan;
                                let resp = ui
                                    .add_enabled(enabled, egui::Button::new("提权"))
                                    .on_hover_text(if !enabled {
                                        "扫描结果已过期，请先重新扫描"
                                    } else if !checked {
                                        "请先勾选该规则；不会自动替你勾选"
                                    } else {
                                        "打开确认窗口；确认后才请求管理员权限"
                                    });
                                if resp.clicked() {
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
                        },
                    );
                },
                );
            });
        });
        ui.add_space(2.0);
        ui.separator();
        self.selected[i] = checked;
        match action {
            Some("admin") => {
                if !scan_stale && has_scan {
                    if checked {
                        self.confirm_open = true;
                    } else {
                        self.notice = Some("请先勾选该规则，再点击清理；不会自动替你勾选".into());
                    }
                } else {
                    self.notice = Some("扫描结果已过期，请先重新扫描".into());
                    self.start_scan(ctx);
                }
            }
            Some("rescan") => self.start_scan(ctx),
            Some("details") => self.details_id = Some(rule.id.clone()),
            _ => {}
        }
    }

    fn ui_topbar(&mut self, ui: &mut egui::Ui) {
        let full_w = ui.available_width();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2((full_w - 150.0).max(200.0), 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("DiskClean")
                                .size(20.0)
                                .strong()
                                .color(COLOR_TEXT),
                        );
                        ui.label(
                            egui::RichText::new(TOOL_VERSION)
                                .size(12.0)
                                .color(COLOR_MUTED),
                        );
                        ui.label(
                            egui::RichText::new("规则驱动的 Windows 缓存清理")
                                .size(12.0)
                                .color(COLOR_MUTED),
                        );
                    });
                },
            );
            ui.allocate_ui_with_layout(
                egui::vec2(150.0, 0.0),
                egui::Layout::top_down(egui::Align::RIGHT),
                |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("帮助").clicked() {
                            self.show_about = true;
                        }
                        if self.admin {
                            status_pill(ui, "管理员", COLOR_SUCCESS, COLOR_SUCCESS_BG);
                        } else {
                            status_pill(ui, "非管理员", COLOR_WARNING, COLOR_WARNING_BG);
                        }
                    });
                },
            );
        });
        ui.separator();
    }

    fn ui_scan_overview(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let idle = self.is_idle();
        let stale = idle && self.scan_stale();
        let has_scan = self.scan.is_some();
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
        let state_text = match self.task_state {
            TaskState::Idle => {
                if !has_scan {
                    "尚未扫描".to_string()
                } else if stale {
                    "扫描已过期，需要重新扫描".to_string()
                } else {
                    "扫描完成".to_string()
                }
            }
            TaskState::Scanning => "正在扫描，扫描完成后可继续".to_string(),
            TaskState::Cleaning => match self.clean_phase {
                CleanPhase::Preparing => "正在准备清理".to_string(),
                CleanPhase::WaitingAdmin => "等待管理员确认".to_string(),
                CleanPhase::Running => "正在清理".to_string(),
                CleanPhase::RunningAdmin => "正在清理（管理员权限）".to_string(),
            },
            TaskState::VerifyingAfterClean => "正在复查清理结果".to_string(),
        };
        panel_frame(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let full_w = ui.available_width();
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2((full_w - 110.0).max(180.0), 0.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        section_title(ui, "扫描概况");
                        ui.label(
                            egui::RichText::new(format!("上次扫描：{scan_time}"))
                                .color(COLOR_TEXT)
                                .small(),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "{} 可用 {} / 总计 {}",
                                disk.drive,
                                format_bytes(disk.free_bytes),
                                format_bytes(disk.total_bytes)
                            ))
                            .small()
                            .color(COLOR_MUTED),
                        );
                        ui.label(
                            egui::RichText::new(format!("扫描状态：{state_text}"))
                                .small()
                                .color(if !idle {
                                    COLOR_PRIMARY
                                } else if stale {
                                    COLOR_WARNING
                                } else {
                                    COLOR_MUTED
                                }),
                        );
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(110.0, 0.0),
                    egui::Layout::top_down(egui::Align::RIGHT),
                    |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                            if ui
                                .add_enabled(
                                    idle,
                                    egui::Button::new("重新扫描")
                                        .min_size(egui::vec2(96.0, 30.0)),
                                )
                                .clicked()
                            {
                                self.start_scan(ctx);
                            }
                        });
                    },
                );
            });
            if idle && stale && has_scan {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.colored_label(
                        COLOR_WARNING,
                        "扫描结果已超过 5 分钟，当前不能直接清理。",
                    );
                    if ui.button("立即重新扫描").clicked() {
                        self.start_scan(ctx);
                    }
                });
            }
            if idle {
                if let Some(notice) = &self.notice {
                    if !notice.is_empty() {
                        ui.label(
                            egui::RichText::new(notice)
                                .small()
                                .color(COLOR_MUTED),
                        );
                    }
                }
            }
        });
    }

    fn task_action_label(&self) -> String {
        match self.task_state {
            TaskState::Idle => String::new(),
            TaskState::Scanning => "正在扫描…".to_string(),
            TaskState::Cleaning => match self.clean_phase {
                CleanPhase::Preparing => "正在准备清理…".to_string(),
                CleanPhase::WaitingAdmin => "等待管理员确认…".to_string(),
                CleanPhase::Running => "正在清理…".to_string(),
                CleanPhase::RunningAdmin => "正在清理（管理员权限）…".to_string(),
            },
            TaskState::VerifyingAfterClean => "正在复查清理结果…".to_string(),
        }
    }

    fn ui_task_progress(&mut self, ui: &mut egui::Ui) {
        if self.task_state == TaskState::Idle {
            return;
        }
        let elapsed = self
            .task_started
            .map(|t| t.elapsed())
            .unwrap_or_default();
        let (title, step, waiting) = match self.task_state {
            TaskState::Scanning => (
                "正在扫描",
                "正在扫描规则目标…",
                false,
            ),
            TaskState::Cleaning => match self.clean_phase {
                CleanPhase::Preparing => ("正在准备清理", "正在准备清理任务…", false),
                CleanPhase::WaitingAdmin => (
                    "等待管理员确认",
                    "请在 UAC 窗口中选择“是”；取消后会显示清理失败原因。",
                    true,
                ),
                CleanPhase::Running => ("正在清理", "正在按规则清理缓存…", false),
                CleanPhase::RunningAdmin => (
                    "正在清理（管理员权限）",
                    "管理员子进程正在按规则清理缓存…",
                    false,
                ),
            },
            TaskState::VerifyingAfterClean => (
                "正在复查清理结果",
                "清理已完成，正在重新扫描以确认最终剩余量…",
                false,
            ),
            TaskState::Idle => return,
        };
        let (fill, border, title_color) = if waiting {
            (
                COLOR_WARNING_BG,
                egui::Color32::from_rgb(240, 210, 160),
                COLOR_WARNING,
            )
        } else {
            (
                COLOR_PRIMARY_SOFT,
                egui::Color32::from_rgb(190, 220, 218),
                COLOR_PRIMARY,
            )
        };
        egui::Frame::group(ui.style())
            .fill(fill)
            .stroke(egui::Stroke::new(1.0, border))
            .corner_radius(8.0)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        egui::RichText::new(title)
                            .strong()
                            .size(15.0)
                            .color(title_color),
                    );
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "已用时间 {}",
                                    format_elapsed(elapsed)
                                ))
                                .small()
                                .color(COLOR_MUTED),
                            );
                        },
                    );
                });
                ui.label(
                    egui::RichText::new(step)
                        .small()
                        .color(COLOR_TEXT),
                );
                if self.task_state == TaskState::Cleaning {
                    let total = self.clean_total;
                    let completed = self.clean_completed.min(total);
                    if let Some(rule) = &self.clean_current_rule {
                        ui.label(
                            egui::RichText::new(format!(
                                "正在处理：{} · 已完成 {} / {} 项",
                                rule, completed, total
                            ))
                            .small()
                            .color(COLOR_TEXT),
                        );
                    } else if total > 0 {
                        ui.label(
                            egui::RichText::new(format!(
                                "规则进度：已完成 {} / {} 项",
                                completed, total
                            ))
                            .small()
                            .color(COLOR_TEXT),
                        );
                    }
                    if total > 0
                        && matches!(
                            self.clean_phase,
                            CleanPhase::Running | CleanPhase::RunningAdmin
                        )
                    {
                        let fraction = completed as f32 / total as f32;
                        ui.add(
                            egui::ProgressBar::new(fraction.clamp(0.0, 1.0))
                                .desired_width(ui.available_width())
                                .text(format!("{} / {} 条规则", completed, total)),
                        );
                        ui.label(
                            egui::RichText::new("进度按已完成的规则数计算，不代表文件百分比。")
                                .small()
                                .color(COLOR_MUTED),
                        );
                    }
                }
            });
    }

    fn ui_clean_failure(&mut self, ui: &mut egui::Ui) {
        let Some(error) = self.clean_failure.clone() else {
            return;
        };
        egui::Frame::group(ui.style())
            .fill(COLOR_DANGER_BG)
            .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(240, 190, 190)))
            .corner_radius(8.0)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    egui::RichText::new("清理失败")
                        .strong()
                        .color(COLOR_DANGER)
                        .size(15.0),
                );
                ui.label(
                    egui::RichText::new(error)
                        .small()
                        .color(COLOR_TEXT),
                );
            });
    }

    fn ui_rules_error(&mut self, ui: &mut egui::Ui) {
        let Some(err) = self.rules_error.clone() else {
            return;
        };
        egui::Frame::group(ui.style())
            .fill(COLOR_WARNING_BG)
            .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(240, 210, 160)))
            .corner_radius(8.0)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    egui::RichText::new(format!("规则文件错误：{err}"))
                        .color(COLOR_WARNING)
                        .strong(),
                );
                ui.add_enabled_ui(self.is_idle(), |ui| {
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
                });
            });
    }

    fn ui_result_panel(&mut self, ui: &mut egui::Ui) {
        let Some(rep) = self.result.clone() else {
            return;
        };
        let partial = !rep.ok;
        let verification = self.verification.clone();
        let (title, title_color, fill, border) = if partial {
            (
                "部分完成",
                COLOR_WARNING,
                COLOR_WARNING_BG,
                egui::Color32::from_rgb(240, 210, 160),
            )
        } else {
            (
                "✓ 清理完成",
                COLOR_SUCCESS,
                COLOR_SUCCESS_BG,
                egui::Color32::from_rgb(180, 220, 200),
            )
        };
        egui::Frame::group(ui.style())
            .fill(fill)
            .stroke(egui::Stroke::new(1.0, border))
            .corner_radius(8.0)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(title)
                            .strong()
                            .color(title_color)
                            .size(14.0),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "释放 {} · 删除 {} 个文件 · 跳过 {} 个文件",
                            format_bytes(rep.freed_bytes),
                            rep.deleted_files,
                            rep.skipped_files
                        ))
                        .strong()
                        .color(COLOR_TEXT),
                    );
                });
                ui.label(
                    egui::RichText::new(format!(
                        "清理后剩余可回收 {}（{} 个文件）；系统实测磁盘可用空间变化 {}（可能与逻辑删除量不同，或包含其他程序变化）",
                        format_bytes(rep.remaining_bytes),
                        rep.remaining_files,
                        format_signed_bytes(rep.disk_free_delta_bytes)
                    ))
                    .small()
                    .color(COLOR_MUTED),
                );
                if partial {
                    ui.label(
                        egui::RichText::new("部分规则未完全清理；失败或跳过原因见下方规则结果和日志。")
                            .small()
                            .color(COLOR_WARNING),
                    );
                }
                if let Some(verify) = &verification {
                    if let Some(error) = &verify.error {
                        ui.label(
                            egui::RichText::new(format!("复查失败：{error}"))
                                .small()
                                .color(COLOR_WARNING),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new(format!(
                                "复查完成：剩余可回收 {}（{} 个文件）",
                                format_bytes(verify.remaining_bytes),
                                verify.remaining_files
                            ))
                            .small()
                            .color(COLOR_MUTED),
                        );
                    }
                }
                for r in &rep.rules {
                    let no_content = r.status == "ok"
                        && r.freed_bytes == 0
                        && (r.message.is_empty() || r.message == "没有可清理项");
                    if no_content {
                        ui.label(
                            egui::RichText::new(format!("  · {}：无可清理项", r.name))
                                .small()
                                .color(COLOR_MUTED),
                        );
                        continue;
                    }
                    let extra = if r.message.is_empty() {
                        String::new()
                    } else {
                        format!("（{}）", r.message)
                    };
                    let skipped = if r.skipped_files > 0 {
                        format!(" · 跳过 {} 个文件", r.skipped_files)
                    } else {
                        String::new()
                    };
                    ui.label(
                        egui::RichText::new(format!(
                            "  · {}：{} · 释放 {}{}{}",
                            r.name,
                            status_label(&r.status),
                            format_bytes(r.freed_bytes),
                            skipped,
                            extra
                        ))
                        .small()
                        .color(COLOR_TEXT),
                    );
                    if !r.errors.is_empty() {
                        for e in r.errors.iter().take(2) {
                            ui.label(
                                egui::RichText::new(format!("      {e}"))
                                    .small()
                                    .color(COLOR_WARNING),
                            );
                        }
                        if r.errors.len() > 2 {
                            ui.label(
                                egui::RichText::new(format!(
                                    "      …… 另有 {} 个错误，详见日志",
                                    r.errors.len() - 2
                                ))
                                .small()
                                .color(COLOR_WARNING),
                            );
                        }
                    }
                }
                if rep.skipped_files > 0 {
                    ui.label(
                        egui::RichText::new("被占用文件本次已跳过，下次清理会自动重试。")
                            .small()
                            .color(COLOR_MUTED),
                    );
                }
                if let Some(p) = &rep.log_path {
                    ui.label(
                        egui::RichText::new(format!("日志：{p}"))
                            .small()
                            .color(COLOR_MUTED),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("打开日志文件夹").clicked() {
                        let _ = fs::create_dir_all(log_dir());
                        open_folder(&log_dir());
                    }
                    if let Some(p) = &rep.log_path {
                        if ui.button("打开本次日志").clicked() {
                            open_file(Path::new(p));
                        }
                    }
                });
            });
    }

    fn ui_summary(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        let (selected_count, selected_bytes, selected_files) = self.selected_summary();
        let idle = self.is_idle();
        let stale = idle && self.scan_stale();
        let has_scan = self.scan.is_some();
        let task_label = self.task_action_label();
        let needs_elevate = !self.admin
            && self.rules.iter().enumerate().any(|(i, r)| {
                self.selected.get(i).copied().unwrap_or(false) && r.requires_admin
            });
        panel_frame(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            section_title(ui, "清理摘要");
            ui.label(
                egui::RichText::new(format!(
                    "已选 {} 项 · {} 个文件",
                    selected_count, selected_files
                ))
                .color(COLOR_TEXT),
            );
            let bytes_color = if selected_count > 0 && selected_bytes == 0 {
                COLOR_MUTED
            } else {
                COLOR_TEXT
            };
            ui.label(
                egui::RichText::new(format!(
                    "预计可释放 {}",
                    format_bytes(selected_bytes)
                ))
                .strong()
                .size(15.0)
                .color(bytes_color),
            );
            if selected_count > 0 && selected_bytes == 0 && has_scan {
                ui.label(
                    egui::RichText::new("当前所选项目没有可清理内容。")
                        .small()
                        .color(COLOR_WARNING),
                );
            }
            if stale && has_scan {
                ui.label(
                    egui::RichText::new("扫描结果已过期，请重新扫描。")
                        .small()
                        .color(COLOR_WARNING),
                );
            }
            if idle && needs_elevate {
                ui.label(
                    egui::RichText::new("所选项目需要管理员权限；确认清理时将请求 UAC。")
                        .small()
                        .color(COLOR_WARNING),
                );
            }
            ui.add_space(4.0);
            let label = if !idle {
                task_label
            } else if selected_count == 0 {
                "请先选择清理项目".to_string()
            } else if !has_scan || stale {
                "扫描已过期，请重新扫描".to_string()
            } else if selected_bytes == 0 {
                "当前无可清理内容".to_string()
            } else {
                format!(
                    "清理已选项目 · 预计释放 {}",
                    format_bytes(selected_bytes)
                )
            };
            let enabled =
                idle && selected_count > 0 && has_scan && !stale && selected_bytes > 0;
            let btn = egui::Button::new(
                egui::RichText::new(label)
                    .strong()
                    .color(egui::Color32::WHITE),
            )
            .fill(COLOR_PRIMARY)
            .min_size(egui::vec2(ui.available_width(), 36.0));
            if ui
                .add_enabled(enabled, btn)
                .on_hover_text("先打开确认窗口；确认后才永久删除")
                .clicked()
            {
                self.confirm_open = true;
            }
            ui.add_space(4.0);
            ui.separator();
            ui.label(
                egui::RichText::new("高级设置")
                    .strong()
                    .size(12.5)
                    .color(COLOR_TEXT),
            );
            ui.add_enabled_ui(idle, |ui| {
                ui.checkbox(&mut self.auto_close, "清理前自动结束后台进程");
            });
            ui.label(
                egui::RichText::new(
                    "只会在你勾选此项时结束无可见窗口的后台进程；有窗口的应用始终跳过，关键系统进程不会结束。",
                )
                .small()
                .color(COLOR_MUTED),
            );
        });
    }

    fn ui_rules(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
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
        let mut categories: Vec<(String, Vec<(usize, Rule, Option<RuleScan>)>)> = Vec::new();
        for i in primary {
            let rule = self.rules[i].clone();
            let rs = self
                .scan
                .as_ref()
                .and_then(|rep| rep.rules.iter().find(|r| r.id == rule.id))
                .cloned();
            if let Some((_, rows)) = categories.iter_mut().find(|(c, _)| *c == rule.category) {
                rows.push((i, rule, rs));
            } else {
                categories.push((rule.category.clone(), vec![(i, rule, rs)]));
            }
        }
        let more_data: Vec<(usize, Rule, Option<RuleScan>)> = more
            .into_iter()
            .map(|i| {
                let rule = self.rules[i].clone();
                let rs = self
                    .scan
                    .as_ref()
                    .and_then(|rep| rep.rules.iter().find(|r| r.id == rule.id))
                    .cloned();
                (i, rule, rs)
            })
            .collect();
        panel_frame(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            section_title(ui, "清理项目");
            ui.label(
                egui::RichText::new("按类别显示；默认只显示低风险项，其余在“更多项目”中。")
                    .small()
                    .color(COLOR_MUTED),
            );
            ui.add_space(2.0);
            if categories.is_empty() && more_data.is_empty() {
                ui.label("没有规则。");
            }
            for (cat, rows) in &categories {
                ui.label(
                    egui::RichText::new(category_title(cat))
                        .strong()
                        .size(12.5)
                        .color(COLOR_TEXT),
                );
                for (i, rule, rs) in rows {
                    self.draw_rule_row(ui, *i, rule, rs.as_ref(), ctx);
                }
                ui.add_space(2.0);
            }
            if !more_data.is_empty() {
                egui::CollapsingHeader::new(format!(
                    "更多项目（{} 项：默认关闭 / 较高风险 / 需要重新下载）",
                    more_data.len()
                ))
                .default_open(false)
                .show(ui, |ui| {
                    let idle = self.is_idle();
                    let selected_more = more_data
                        .iter()
                        .filter(|(i, _, _)| self.selected.get(*i).copied().unwrap_or(false))
                        .count();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "更多项目已选 {}/{}",
                                selected_more,
                                more_data.len()
                            ))
                            .small()
                            .color(COLOR_MUTED),
                        );
                        if ui
                            .add_enabled(idle, egui::Button::new("全选更多项目"))
                            .clicked()
                        {
                            for (i, _, _) in &more_data {
                                self.selected[*i] = true;
                            }
                        }
                        if ui
                            .add_enabled(idle, egui::Button::new("全不选"))
                            .clicked()
                        {
                            for (i, _, _) in &more_data {
                                self.selected[*i] = false;
                            }
                        }
                    });
                    ui.add_space(2.0);
                    for (i, rule, rs) in &more_data {
                        self.draw_rule_row(ui, *i, rule, rs.as_ref(), ctx);
                    }
                });
            }
        });
    }

    fn ui_content(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.ui_topbar(ui);
        ui.add_space(8.0);
        self.ui_task_progress(ui);
        if !self.is_idle() {
            ui.add_space(8.0);
        }
        self.ui_scan_overview(ui, ctx);
        ui.add_space(8.0);
        self.ui_clean_failure(ui);
        if self.clean_failure.is_some() {
            ui.add_space(8.0);
        }
        self.ui_rules_error(ui);
        if self.rules_error.is_some() {
            ui.add_space(8.0);
        }
        self.ui_result_panel(ui);
        if self.result.is_some() {
            ui.add_space(8.0);
        }
        let content_avail = ui.available_width();
        if content_avail >= WIDE_LAYOUT_THRESHOLD {
            ui.horizontal_top(|ui| {
                let left_w = (content_avail - SIDE_PANEL_WIDTH - 16.0).max(420.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(left_w, 0.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        self.ui_rules(ui, ctx);
                    },
                );
                ui.add_space(16.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(SIDE_PANEL_WIDTH, 0.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        self.ui_summary(ui, ctx);
                    },
                );
            });
        } else {
            self.ui_summary(ui, ctx);
            ui.add_space(8.0);
            self.ui_rules(ui, ctx);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.track_window_state(&ctx);
        self.drain_messages(&ctx);
        if !self.auto_started {
            self.auto_started = true;
            if self.rules_error.is_none() && !self.rules.is_empty() {
                self.start_scan(&ctx);
            }
        }
        if !self.is_idle() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let avail = ui.available_width();
                    let content_w = (avail - 40.0).max(200.0).min(MAX_CONTENT_WIDTH);

                    ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(content_w, 0.0),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                self.ui_content(ui, &ctx);
                            },
                        );
                    });
                });
        });
        self.draw_about(&ctx);
        self.draw_details(&ctx);
        self.draw_confirm(&ctx);
    }

    fn on_exit(&mut self) {
        self.save_window_state();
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
    let window_state = load_window_state();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([
            window_state.width.unwrap_or(900.0),
            window_state.height.unwrap_or(680.0),
        ])
        .with_min_inner_size([700.0, 500.0]);
    if window_state.maximized {
        viewport = viewport.with_maximized(true);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let _ = eframe::run_native(
        &title,
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    );
}
