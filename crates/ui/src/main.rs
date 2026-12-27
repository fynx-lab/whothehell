//! Whodunit UI 原型（CPUI，Q3 已拍板；Q5「打开即自动初检」）。
//!
//! 第一帧之前同步跑一遍**廉价探针**（音频，毫秒级），所以窗口一出现就有答案；
//! 之后后台线程每 ~0.7 s 刷新，用 `Waker` 唤醒重绘。
//!
//! 本版新增 **M1「谁占着这个文件 / 文件夹」**（句柄表深扫，3.8–4.7 s，**不进初检**）：
//!   - 把文件/文件夹拖进窗口，或在输入框里粘路径 → 点「分析」→ 后台线程深扫 → 展示占用者与统计
//!   - 也可命令行直接跑（无窗口，给自动化和回归用）：
//!       whodunit.exe --scan <path>
//!       whodunit.exe --types
//! 还没接的：电源（M4）、端口（M3）、U 盘（M2）；句柄深扫的子进程隔离（plan D5）留到 Phase 1。

#![allow(non_snake_case)]

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use cpui::{App, AppControl, Options, Style, Ui, Waker};

use whodunit_core::audio::{self, Session};
use whodunit_core::handles::{self, FindReport};
use whodunit_core::probe::{quick_check, QuickCheck, BUDGET_MS};

struct Whodunit {
    check: Option<QuickCheck>,
    /// 首帧前那次初检的耗时（“打开即初检”的招牌数字）
    initial_ms: f64,
    rx: Option<Receiver<QuickCheck>>,
    /// 按 session instance id 的平滑峰值（`GetPeakValue` 是瞬时值，直接显示会闪 0）
    peaks: HashMap<String, f32>,
    dropped: Vec<String>,
    last_action: Option<String>,

    // ---- M1 句柄深扫 ----
    path_input: String,
    scan_pending: bool,
    scan_started: Option<Instant>,
    scan_target: String,
    scan_report: Option<FindReport>,
    scan_tx: Sender<FindReport>,
    scan_rx: Receiver<FindReport>,
    /// 命令行传入的初始扫描目标（`whodunit.exe <path>`）
    initial_scan_target: Option<String>,
    initial_scan_started: bool,
}

impl Default for Whodunit {
    fn default() -> Self {
        let (scan_tx, scan_rx) = channel();
        Whodunit {
            check: None,
            initial_ms: 0.0,
            rx: None,
            peaks: HashMap::new(),
            dropped: Vec::new(),
            last_action: None,
            path_input: String::new(),
            scan_pending: false,
            scan_started: None,
            scan_target: String::new(),
            scan_report: None,
            scan_tx,
            scan_rx,
            initial_scan_target: None,
            initial_scan_started: false,
        }
    }
}

impl Whodunit {
    fn merge_peaks(&mut self, c: &QuickCheck) {
        for s in &c.sessions {
            let cur = s.peak;
            let e = self.peaks.entry(s.instance_id.clone()).or_insert(0.0);
            *e = (*e * 0.75).max(cur);
        }
    }

    fn refresh_now(&mut self) {
        let c = quick_check();
        self.merge_peaks(&c);
        self.check = Some(c);
    }

    /// 启动一次句柄深扫（后台线程；完成后通过 self.scan_tx 送回，由 Waker 唤醒重绘）
    fn start_scan(&mut self, target: String, waker: Waker) {
        self.scan_target = target.clone();
        self.scan_report = None;
        self.scan_pending = true;
        self.scan_started = Some(Instant::now());
        let tx = self.scan_tx.clone();
        std::thread::spawn(move || {
            let rep = handles::find_holders(&target);
            let _ = tx.send(rep);
            waker.wake();
        });
    }

    fn drain_scan(&mut self) {
        while let Ok(rep) = self.scan_rx.try_recv() {
            self.scan_report = Some(rep);
            self.scan_pending = false;
        }
    }
}

fn peak_of(peaks: &HashMap<String, f32>, s: &Session) -> f32 {
    peaks.get(&s.instance_id).copied().unwrap_or(s.peak)
}

fn hex(v: usize) -> String {
    format!("{v:#x}")
}

impl App for Whodunit {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        // ---- 1) 打开即自动初检：第一帧之前同步跑完（预算 300 ms）----
        if self.check.is_none() {
            let c = quick_check();
            self.initial_ms = c.total_ms;
            self.merge_peaks(&c);
            self.check = Some(c);
        }

        // ---- 2) 后台刷新线程（每 0.7 s 一次，Waker 唤醒重绘）----
        if self.rx.is_none() {
            let (tx, rx) = channel();
            let waker: Waker = ui.waker();
            std::thread::spawn(move || {
                audio::com_init();
                loop {
                    std::thread::sleep(Duration::from_millis(700));
                    let c = quick_check();
                    if tx.send(c).is_err() {
                        break;
                    }
                    waker.wake();
                }
            });
            self.rx = Some(rx);
        }

        // ---- 3) 拖入的文件 → 自动开始深扫（Phase 1 接子进程隔离；现在后台线程跑）----
        if !ui.dropped_files().is_empty() {
            let fresh: Vec<String> = ui.dropped_files().iter().map(|p| p.display().to_string()).collect();
            for p in &fresh {
                if !self.dropped.contains(p) {
                    self.dropped.push(p.clone());
                }
            }
            if let Some(first) = fresh.first() {
                let waker = ui.waker();
                self.start_scan(first.clone(), waker);
            }
        }
        // 命令行传入的初始目标
        if !self.initial_scan_started {
            if let Some(t) = self.initial_scan_target.clone() {
                self.initial_scan_started = true;
                let waker = ui.waker();
                self.start_scan(t, waker);
            } else {
                self.initial_scan_started = true;
            }
        }
        self.drain_scan();

        // ---- 4) 数据快照 ----
        let (sessions, timings, total_ms, over_budget, ep_active) = {
            let c = self.check.as_ref().expect("check 必然已初始化");
            (c.sessions.clone(), c.timings.clone(), c.total_ms, c.over_budget, c.endpoints_active)
        };
        let peaks_snapshot = self.peaks.clone();
        let dropped = self.dropped.clone();
        let last_action = self.last_action.clone();
        let scan_report = self.scan_report.clone();
        let scan_target = self.scan_target.clone();
        let scan_pending = self.scan_pending;
        let scan_elapsed = self.scan_started.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
        let mut toggle: Option<(u32, bool)> = None;
        let mut want_scan: Option<String> = None;

        // ---- 5) 界面 ----
        ui.container(Style::column().p(20).gap(14).w_fill().h_fill()).children(|ui| {
            // 顶栏
            ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                ui.heading("Whodunit · 谁干的");
                ui.badge(format!("初检 {:.1} ms", self.initial_ms));
                if over_budget {
                    ui.badge(format!("超预算 >{:.0} ms", BUDGET_MS));
                }
                ui.badge("免管理员");
            });
            ui.text("打开即初检 · 零常驻 · 零联网 · 零驱动 · 零遥测 · MIT").text_sm().muted();
            if let Some(a) = &last_action {
                ui.text(a.clone()).text_sm().muted();
            }

            // 卡片 1：谁在发声（M5，V0.1 亮点）
            ui.card().children(|ui| {
                ui.heading(format!(
                    "谁在发声 — {} 个会话 / {} 个活动输出端点（本次初检 {:.1} ms）",
                    sessions.len(),
                    ep_active,
                    total_ms
                ));
                if sessions.is_empty() {
                    ui.text("当前没有程序在出声").muted();
                }
                for s in &sessions {
                    let p = peak_of(&peaks_snapshot, s);
                    let who = if s.system_sounds {
                        "系统声音（归因不到进程）".to_string()
                    } else {
                        format!("{}  (PID {})", s.process, s.pid)
                    };
                    ui.key(s.instance_id.as_str(), |ui| {
                        ui.container(Style::row().gap(12).items_center().w_fill()).children(|ui| {
                            ui.text(who.clone()).font_medium();
                            ui.text(format!("{} · {}", s.state, s.endpoint)).text_sm().muted();
                            ui.progress(f64::from(p));
                            ui.text(format!("{:.3}", p)).text_sm().muted().mono();
                            let label = if s.muted { "取消静音" } else { "静音" };
                            if ui.button(label).clicked() {
                                toggle = Some((s.pid, !s.muted));
                            }
                        });
                    });
                }
                ui.text("峰值是音量/静音之前的流电平：静音后数值不会归零，以「已静音 / 静音」按钮为准。")
                    .text_sm()
                    .muted();
            });

            // 卡片 2：谁占着这个文件 / 文件夹（M1）
            ui.card().children(|ui| {
                ui.heading("谁占着这个文件 / 文件夹");
                ui.text("把文件或文件夹拖进窗口，或在这里粘路径 → 点「分析」。深扫 0.4–5 秒，等它跑完。")
                    .text_sm()
                    .muted();
                ui.container(Style::row().gap(8).items_center().w_fill()).children(|ui| {
                    ui.text_input(&mut self.path_input).placeholder("例如 D:\\Downloads\\报告.docx 或某个文件夹");
                    if ui.button("分析").primary().clicked() {
                        let t = self.path_input.trim().to_string();
                        if !t.is_empty() {
                            want_scan = Some(t);
                        }
                    }
                });

                if scan_pending {
                    ui.text(format!("正在深扫 {} …（已等 {:.1} s）", scan_target, scan_elapsed)).text_sm();
                }

                if let Some(rep) = &scan_report {
                    if let Some(err) = &rep.error {
                        ui.text(format!("失败：{err}")).text_sm();
                    } else {
                        ui.text(format!("目标：{}  ·  FileId {}", rep.target, rep.file_id)).text_sm().mono();
                        if rep.holders.is_empty() {
                            ui.text("没有发现持有者（可能：句柄属于打不开的进程，见下方统计；或占用来自映射/内核，见待办）")
                                .text_sm()
                                .muted();
                        } else {
                            ui.container(Style::row().gap(12).w_fill()).children(|ui| {
                                ui.text("PID").text_sm().muted();
                                ui.text("进程").text_sm().muted();
                                ui.text("句柄").text_sm().muted();
                                ui.text("访问掩码").text_sm().muted();
                                ui.text("对象名").text_sm().muted();
                            });
                            for h in &rep.holders {
                                ui.key((h.pid, h.handle), |ui| {
                                    ui.container(Style::row().gap(12).items_center().w_fill()).children(|ui| {
                                        ui.text(format!("{}", h.pid)).mono();
                                        ui.text(h.process.clone()).font_medium();
                                        ui.text(hex(h.handle)).text_sm().mono();
                                        ui.text(format!("{:#x}", h.access)).text_sm().mono();
                                        ui.text(h.object_name.clone()).text_sm().mono();
                                    });
                                });
                            }
                        }
                        ui.text(format!(
                            "候选 File 句柄 {} · 命中 {} · 打不开的进程 {} · 复制失败 {} · 深扫超时 {}（熔断 {} 个 PID，跳过 {} 句柄）· 耗时 {:.0} ms",
                            rep.candidates, rep.holders.len(), rep.open_failed, rep.dup_failed, rep.timeouts,
                            rep.circuit_pids, rep.circuit_skipped, rep.elapsed_ms
                        ))
                        .text_sm()
                        .muted();
                        if rep.open_failed > 0 {
                            ui.text("⚠ 结果可能不全：有句柄属于当前权限打不开的进程 —— 以管理员重跑可看到更多。")
                                .text_sm()
                                .muted();
                        }
                        if rep.timeouts > 0 {
                            let who: Vec<String> = rep
                                .timeout_samples
                                .iter()
                                .take(5)
                                .map(|(pid, name, h, acc)| format!("{name}(PID {pid}) handle {:#x} access {:#x}", h, acc))
                                .collect();
                            ui.text(format!(
                                "⚠ 有 {} 个阻塞型句柄被放弃、并熔断了 {} 个 PID（这些进程的剩余句柄未检查）：{}",
                                rep.timeouts, rep.circuit_pids, who.join("；")
                            ))
                            .text_sm()
                            .muted();
                        }
                    }
                }
                if !dropped.is_empty() && scan_report.is_none() && !scan_pending {
                    for p in &dropped {
                        ui.text(format!("已拖入：{p}")).text_sm().mono();
                    }
                }
            });

            // 卡片 3：初检明细（证明 300 ms 预算）
            ui.card().children(|ui| {
                ui.heading("初检明细（预算 300 ms）");
                for t in &timings {
                    ui.text(format!("{}：{:.2} ms — {}", t.name, t.ms, t.detail)).text_sm();
                }
            });
        });

        // ---- 6) 动作（在闭包外做，避免 &mut self 冲突）----
        if let Some(t) = want_scan {
            let waker = ui.waker();
            self.start_scan(t, waker);
            ui.request_repaint();
        }
        if let Some((pid, mute)) = toggle {
            let n = audio::set_mute_for_pid(pid, mute);
            self.last_action = Some(format!(
                "已{} PID {} 的 {} 个会话（GetMute 已确认）",
                if mute { "静音" } else { "取消静音" },
                pid,
                n
            ));
            self.refresh_now();
            ui.request_repaint();
        }
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if let Some(rx) = &self.rx {
            let mut latest: Option<QuickCheck> = None;
            while let Ok(c) = rx.try_recv() {
                latest = Some(c);
            }
            if let Some(c) = latest {
                self.merge_peaks(&c);
                self.check = Some(c);
            }
        }
        self.drain_scan();
        if app.windows().is_empty() {
            app.quit();
        }
    }
}

// ---------------------------------------------------------------------------
// 无窗口命令行（自动化 / 回归用）：--scan <path> / --types
// ---------------------------------------------------------------------------

fn print_report(rep: &FindReport) {
    println!("目标   : {}", rep.target);
    println!("FileId : {}", rep.file_id);
    if let Some(e) = &rep.error {
        println!("错误   : {e}");
        return;
    }
    if rep.holders.is_empty() {
        println!("占用者 : （无）");
    } else {
        println!("占用者 :");
        println!("  {:<7} {:<24} {:<10} {:<10} {}", "PID", "Process", "Handle", "Access", "ObjectName");
        for h in &rep.holders {
            println!("  {:<7} {:<24} {:<10} {:<10} {}", h.pid, h.process, hex(h.handle), format!("{:#x}", h.access), h.object_name);
        }
    }
    println!(
        "统计   : 候选 {} · 命中 {} · 打不开 {} · 复制失败 {} · 超时 {} · 熔断 {} 个 PID / 跳过 {} 句柄 · {:.0} ms",
        rep.candidates, rep.holders.len(), rep.open_failed, rep.dup_failed, rep.timeouts,
        rep.circuit_pids, rep.circuit_skipped, rep.elapsed_ms
    );
}

fn main() -> Result<(), cpui::Error> {
    audio::com_init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("--scan") => {
            if let Some(p) = args.get(1) {
                print_report(&handles::find_holders(p));
            } else {
                eprintln!("用法：whodunit --scan <path>");
            }
            return Ok(());
        }
        Some("--types") => {
            println!("{:?}", handles::type_index_info());
            return Ok(());
        }
        _ => {}
    }
    let initial_target = args.into_iter().find(|a| !a.starts_with("--"));
    let options = Options {
        title: "Whodunit · 谁干的".into(),
        size: (860.0, 760.0),
        min_size: Some((640.0, 420.0)),
        centered: true,
        ..Options::default()
    };
    let mut app = Whodunit::default();
    app.initial_scan_target = initial_target;
    cpui::run(options, app)
}
