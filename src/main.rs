#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use diskclean::clean::{clean_rules, log_dir};
use diskclean::model::{
    format_bytes, CleanReport, Rule, RuleFile, RuleScan, ScanReport, TOOL_VERSION,
};
use diskclean::rules::{default_rules, load_rules, rules_path, save_rules};
use diskclean::scan::scan_rules;
use diskclean::winutil::{
    acquire_single_instance, disk_info, is_admin, message_box, message_box_yes_no,
    shell_execute_runas,
};
use eframe::egui;
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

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

fn status_color(status: &str) -> egui::Color32 {
    match status {
        "ok" => egui::Color32::from_rgb(0, 150, 90),
        "needs_admin" | "needs_close" | "partial" | "skipped_recent"
        | "skipped_needs_admin" | "skipped_needs_close" => {
            egui::Color32::from_rgb(200, 120, 0)
        }
        "error" => egui::Color32::from_rgb(200, 40, 40),
        _ => egui::Color32::GRAY,
    }
}

fn open_folder(path: &Path) {
    let _ = Command::new("explorer").arg(path).spawn();
}

fn open_file(path: &Path) {
    let _ = Command::new("notepad").arg(path).spawn();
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
        }
    }

    fn reload_rules(&mut self) {
        match load_rules(&self.rules_path) {
            Ok(rf) => {
                self.rules = rf.rules;
                self.selected = self.rules.iter().map(|r| r.enabled).collect();
                self.rules_error = None;
                self.scan = None;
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
        self.busy = true;
        self.status = "正在清理…".to_string();
        let tx = self.tx.clone();
        let rules = self.rules.clone();
        let rp = self.rules_path.clone();
        let auto_close = self.auto_close;
        let ctx = ctx.clone();
        thread::spawn(move || {
            let admin = is_admin();
            let _ = tx.send(WorkerMsg::Progress(format!("正在清理 {} 条规则…", ids.len())));
            let rep = clean_rules(&rules, &ids, admin, auto_close, true, &rp);
            let _ = tx.send(WorkerMsg::CleanDone(Ok(rep)));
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
                            self.status = format!(
                                "扫描完成：已选规则可清理 {}",
                                format_bytes(rep.total_reclaimable_bytes)
                            );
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
                    if rs.status == "ok" {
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
        egui::Window::new("关于 / 帮助")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.heading(format!("DiskClean {}", TOOL_VERSION));
                ui.label("规则驱动的 Windows 缓存清理工具（GUI + CLI/AI JSON 接口）");
                ui.label(format!(
                    "当前权限：{}",
                    if admin { "管理员" } else { "非管理员（管理员规则会跳过）" }
                ));
                ui.separator();
                ui.label(format!("规则文件：{}", rules_path.display()));
                ui.label(format!("日志目录：{}", logs_path.display()));
                ui.separator();
                ui.label("CLI: diskclean-cli.exe help");
                ui.label("AI 接口：scan --json / scan --suggest --json / clean --all --yes --json");
                ui.label("更新：到 GitHub Releases 重新下载新版；本程序不联网、不上传数据。");
                ui.label("误删/保护绕过请参考仓库 SECURITY.md 和 Issue 模板。");
            });
        if !open {
            self.show_about = false;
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
        let mut cancel = false;
        let mut confirm = false;
        egui::Window::new("确认清理")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.colored_label(
                    egui::Color32::from_rgb(200, 40, 40),
                    "以下内容将被永久删除（不进入回收站，无法恢复）：",
                );
                let mut total = 0u64;
                for (rule, rs) in &selected_info {
                    let (bytes, status) = match rs {
                        Some(rs) => (rs.bytes, status_label(&rs.status).to_string()),
                        None => (0, "未扫描".to_string()),
                    };
                    total += bytes;
                    ui.label(format!(
                        "· {}（{}）— {} — {}",
                        rule.name,
                        rule.id,
                        format_bytes(bytes),
                        status
                    ));
                    if auto_close && rule.auto_close_background {
                        if let Some(rs) = rs {
                            if !rs.running_processes.is_empty() {
                                ui.label(format!(
                                    "   将结束后台进程：{}",
                                    rs.running_processes.join(", ")
                                ));
                            }
                        }
                    }
                }
                ui.label(format!("预计释放：{}", format_bytes(total)));
                ui.label("点击“确认永久删除”后开始清理，被占用文件会自动跳过。");
                ui.horizontal(|ui| {
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                    if ui
                        .button(egui::RichText::new("确认永久删除").color(egui::Color32::from_rgb(200, 40, 40)))
                        .clicked()
                    {
                        confirm = true;
                    }
                });
            });
        if cancel {
            self.confirm_open = false;
        }
        if confirm {
            self.confirm_open = false;
            self.start_clean(ctx);
        }
    }

    fn ui_content(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal_wrapped(|ui| {
            ui.heading(format!("DiskClean {}", TOOL_VERSION));
            ui.label("磁盘缓存清理");
            if self.admin {
                ui.colored_label(egui::Color32::from_rgb(0, 150, 90), "管理员");
            } else {
                ui.colored_label(
                    egui::Color32::from_rgb(200, 120, 0),
                    "非管理员（ProgramData 规则会跳过）",
                );
            }
            if ui.button("关于/帮助").clicked() {
                self.show_about = true;
            }
        });
        ui.label(
            egui::RichText::new(format!(
                "规则文件：{}",
                self.rules_path.display()
            ))
            .weak()
            .small(),
        );
        ui.add_space(4.0);

        let disk = self
            .scan
            .as_ref()
            .map(|s| s.disk.clone())
            .unwrap_or_else(disk_info);
        ui.label(format!(
            "{}: 可用 {} / 总计 {}",
            disk.drive,
            format_bytes(disk.free_bytes),
            format_bytes(disk.total_bytes)
        ));

        let (selected_count, selected_bytes, selected_files) = self.selected_summary();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.busy, egui::Button::new("扫描"))
                .clicked()
            {
                self.start_scan(ctx);
            }
            let clean_btn = egui::Button::new(format!("一键清理（已选 {selected_count} 条）"));
            if ui
                .add_enabled(!self.busy && selected_count > 0, clean_btn)
                .on_hover_text("先弹出确认窗口，列出将清理的规则和预计释放量")
                .clicked()
            {
                if self.scan.is_none() {
                    self.status = "请先完成扫描，再确认清理".into();
                    self.start_scan(ctx);
                } else {
                    self.confirm_open = true;
                }
            }
            if ui
                .add_enabled(!self.busy, egui::Button::new("全选"))
                .clicked()
            {
                for b in &mut self.selected {
                    *b = true;
                }
            }
            if ui
                .add_enabled(!self.busy, egui::Button::new("全不选"))
                .clicked()
            {
                for b in &mut self.selected {
                    *b = false;
                }
            }
            if ui.button("打开日志文件夹").clicked() {
                let _ = std::fs::create_dir_all(log_dir());
                open_folder(&log_dir());
            }
            if ui.button("编辑规则").clicked() {
                open_file(&self.rules_path);
            }
        });

        ui.checkbox(
            &mut self.auto_close,
            "清理前自动结束后台进程（仅无窗口进程；有可见窗口的应用始终跳过）",
        );
        ui.label(
            egui::RichText::new("默认只勾选低风险缓存（npm、Temp、Edge、Firefox）；其他规则请先确认再勾选。")
                .weak()
                .small(),
        );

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
            ui.colored_label(egui::Color32::from_rgb(200, 40, 40), format!("规则错误: {e}"));
            ui.horizontal(|ui| {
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

        if let Some(rep) = &self.scan {
            ui.separator();
            ui.label(format!(
                "已选 {} 条规则，预计清理 {}（{} 个文件）",
                selected_count,
                format_bytes(selected_bytes),
                selected_files
            ));
            ui.label(
                egui::RichText::new(format!(
                    "全部规则目标合计: {} · 扫描时间: {}",
                    format_bytes(rep.total_bytes),
                    rep.scanned_at
                ))
                .weak()
                .small(),
            );
            if self
                .scan_at
                .map(|t| t.elapsed() > Duration::from_secs(300))
                .unwrap_or(false)
            {
                ui.colored_label(
                    egui::Color32::from_rgb(200, 120, 0),
                    "扫描结果已超过 5 分钟，建议先重新扫描再清理。",
                );
            }
        }

        ui.separator();
        if self.rules.is_empty() {
            ui.label("没有规则。");
        }
        for i in 0..self.rules.len() {
            let rule = self.rules[i].clone();
            let rs: Option<RuleScan> = self
                .scan
                .as_ref()
                .and_then(|rep| rep.rules.iter().find(|r| r.id == rule.id))
                .cloned();
            let mut checked = self.selected.get(i).copied().unwrap_or(false);
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut checked, egui::RichText::new(&rule.name).strong());
                    ui.label(egui::RichText::new(format!("({})", rule.id)).weak().small());
                    if rule.requires_admin {
                        ui.colored_label(egui::Color32::from_rgb(200, 120, 0), "需管理员");
                    }
                    if !rule.risk.is_empty() {
                        ui.label(
                            egui::RichText::new(format!("风险: {}", risk_label(&rule.risk)))
                                .weak()
                                .small(),
                        );
                    }
                });
                if !rule.description.is_empty() {
                    ui.label(egui::RichText::new(&rule.description).weak().small());
                }
                if !rule.rebuild_note.is_empty() {
                    ui.label(
                        egui::RichText::new(format!("删除后：{}", rule.rebuild_note))
                            .weak()
                            .small(),
                    );
                }
                if let Some(rs) = &rs {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "{} · {} 个文件",
                            format_bytes(rs.bytes),
                            rs.files
                        ));
                        let st = if rs.message.is_empty() {
                            status_label(&rs.status).to_string()
                        } else {
                            format!("{} — {}", status_label(&rs.status), rs.message)
                        };
                        ui.colored_label(status_color(&rs.status), st);
                        if rs.skipped_recent_bytes > 0 {
                            ui.label(format!(
                                "跳过较新: {}",
                                format_bytes(rs.skipped_recent_bytes)
                            ));
                        }
                    });
                    if !rs.overlaps_with.is_empty() {
                        ui.label(
                            egui::RichText::new(format!(
                                "与规则重叠: {}",
                                rs.overlaps_with.join(", ")
                            ))
                            .weak()
                            .small(),
                        );
                    }
                    if !rs.targets.is_empty() {
                        egui::CollapsingHeader::new(format!(
                            "目标路径（{}）",
                            rs.targets.len()
                        ))
                        .default_open(false)
                        .show(ui, |ui| {
                            for t in rs.targets.iter().take(50) {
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
                            if rs.targets.len() > 50 {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "…… 另有 {} 个目标",
                                        rs.targets.len() - 50
                                    ))
                                    .weak()
                                    .small(),
                                );
                            }
                        });
                    }
                }
            });
            self.selected[i] = checked;
        }

        if let Some(rep) = &self.result {
            ui.separator();
            ui.label(format!(
                "上次清理：释放 {}（{} 个文件，跳过 {} 个被占用文件），清理后剩余可回收 {}",
                format_bytes(rep.freed_bytes),
                rep.deleted_files,
                rep.skipped_files,
                format_bytes(rep.remaining_bytes)
            ));
            if rep.skipped_files > 0 {
                ui.label(
                    egui::RichText::new("被占用文件本次已跳过，下次清理会自动重试。")
                        .weak()
                        .small(),
                );
            }
            ui.label(
                egui::RichText::new(format!(
                    "磁盘可用空间变化: {:+}",
                    rep.disk_free_delta_bytes
                ))
                .weak()
                .small(),
            );
            for r in &rep.rules {
                if r.status != "ok" || !r.errors.is_empty() || !r.message.is_empty() {
                    let extra = if r.message.is_empty() {
                        r.errors.first().cloned().unwrap_or_default()
                    } else {
                        r.message.clone()
                    };
                    ui.label(
                        egui::RichText::new(format!(
                            "  {} · {} · 释放 {} {}",
                            r.id,
                            status_label(&r.status),
                            format_bytes(r.freed_bytes),
                            extra
                        ))
                        .weak()
                        .small(),
                    );
                }
            }
            if let Some(p) = &rep.log_path {
                ui.label(egui::RichText::new(format!("日志: {p}")).weak().small());
            }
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
        self.draw_confirm(&ctx);
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let no_elevate = args.iter().any(|a| a == "--no-elevate");
    let elevated = args.iter().any(|a| a == "--elevated");
    if !is_admin() && !no_elevate && !elevated {
        let Ok(exe) = env::current_exe() else {
            return;
        };
        if let Err(e) = shell_execute_runas(&exe, "--elevated", true) {
            if !message_box_yes_no(
                "DiskClean",
                &format!(
                    "无法获取管理员权限：{e}\n\n是否以非管理员模式继续运行？\n（标记为“需管理员”的规则会被跳过）"
                ),
            ) {
                return;
            }
        } else {
            return;
        }
    }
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
