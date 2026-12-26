#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use diskclean::clean::clean_rules;
use diskclean::model::{format_bytes, CleanReport, Rule, RuleScan, ScanReport};
use diskclean::rules::{load_rules, rules_path};
use diskclean::scan::scan_rules;
use diskclean::winutil::{disk_info, is_admin, message_box, shell_execute_runas};
use eframe::egui;
use std::env;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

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
        let ctx = ctx.clone();
        thread::spawn(move || {
            let admin = is_admin();
            let _ = tx.send(WorkerMsg::Progress(format!("正在清理 {} 条规则…", ids.len())));
            let rep = clean_rules(&rules, &ids, admin, true, &rp);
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
                            self.status = format!("扫描完成：可清理 {}", format_bytes(rep.total_reclaimable_bytes));
                            self.scan = Some(rep);
                        }
                        Err(e) => self.status = format!("扫描失败: {e}"),
                    }
                }
                Ok(WorkerMsg::CleanDone(res)) => {
                    self.busy = false;
                    match res {
                        Ok(rep) => {
                            self.status = format!("清理完成：释放 {}", format_bytes(rep.freed_bytes));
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
}

fn status_color(status: &str) -> egui::Color32 {
    match status {
        "ok" => egui::Color32::from_rgb(0, 150, 90),
        "needs_admin" | "needs_close" | "partial" | "skipped_recent" => {
            egui::Color32::from_rgb(200, 120, 0)
        }
        "error" => egui::Color32::from_rgb(200, 40, 40),
        _ => egui::Color32::GRAY,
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
            ui.horizontal(|ui| {
                ui.heading("DiskClean");
                ui.label("磁盘缓存清理");
                if self.admin {
                    ui.colored_label(egui::Color32::from_rgb(0, 150, 90), "管理员");
                } else {
                    ui.colored_label(
                        egui::Color32::from_rgb(200, 120, 0),
                        "非管理员（ProgramData 规则会跳过）",
                    );
                }
            });
            ui.label(
                egui::RichText::new("AI/命令行接口: diskclean-cli.exe help · scan --json · clean --all --yes --json")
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

            let selected_count = self.selected.iter().filter(|b| **b).count();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!self.busy, egui::Button::new("扫描"))
                    .clicked()
                {
                    self.start_scan(&ctx);
                }
                let clean_btn = egui::Button::new(format!("一键清理（已选 {selected_count} 条）"));
                if ui
                    .add_enabled(!self.busy && selected_count > 0, clean_btn)
                    .on_hover_text("按已勾选的规则直接清理，被占用的文件自动跳过")
                    .clicked()
                {
                    self.start_clean(&ctx);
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
            });

            if self.busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(&self.status);
                });
            } else if !self.status.is_empty() {
                ui.label(&self.status);
            }

            if let Some(e) = &self.rules_error {
                ui.colored_label(egui::Color32::from_rgb(200, 40, 40), format!("规则错误: {e}"));
            }

            if let Some(rep) = &self.scan {
                ui.separator();
                ui.label(format!(
                    "可清理: {}（{} 个文件）",
                    format_bytes(rep.total_reclaimable_bytes),
                    rep.total_files
                ));
                ui.label(
                    egui::RichText::new(format!(
                        "规则目标合计: {} · 扫描时间: {}",
                        format_bytes(rep.total_bytes),
                        rep.scanned_at
                    ))
                    .weak()
                    .small(),
                );
            }

            ui.separator();
            let list_height = (ui.available_height() - 130.0).max(160.0);
            egui::ScrollArea::vertical()
                .max_height(list_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.rules.is_empty() {
                        ui.label("没有规则。");
                        return;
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
                                    ui.colored_label(
                                        egui::Color32::from_rgb(200, 120, 0),
                                        "需管理员",
                                    );
                                }
                            });
                            if !rule.description.is_empty() {
                                ui.label(
                                    egui::RichText::new(&rule.description).weak().small(),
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
                                        rs.status.clone()
                                    } else {
                                        format!("{} — {}", rs.status, rs.message)
                                    };
                                    ui.colored_label(status_color(&rs.status), st);
                                    if rs.skipped_recent_bytes > 0 {
                                        ui.label(format!(
                                            "跳过较新: {}",
                                            format_bytes(rs.skipped_recent_bytes)
                                        ));
                                    }
                                });
                                if rs.error_count > 0 && !rs.message.is_empty() {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "错误数: {}",
                                            rs.error_count
                                        ))
                                        .weak()
                                        .small(),
                                    );
                                }
                            }
                        });
                        self.selected[i] = checked;
                    }
                });

            if let Some(rep) = &self.result {
                ui.separator();
                ui.label(format!(
                    "上次清理: 释放 {}（{} 个文件，跳过 {} 个被占用文件）",
                    format_bytes(rep.freed_bytes),
                    rep.deleted_files,
                    rep.skipped_files
                ));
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
                                r.status,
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
        });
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
            message_box("DiskClean", &format!("需要管理员权限：{e}"));
        }
        return;
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([900.0, 680.0])
            .with_min_inner_size([700.0, 500.0]),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "DiskClean",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    );
}
