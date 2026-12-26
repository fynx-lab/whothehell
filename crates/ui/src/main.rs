//! Whodunit UI 原型（CPUI，Q3 已拍板；Q5「打开即自动初检」）。
//!
//! 第一帧之前同步跑一遍**廉价探针**（当前是音频，毫秒级），所以窗口一出现就有答案；
//! 之后后台线程每 ~0.7 s 刷新一次，用 `Waker` 唤醒重绘（CPUI 的跨线程刷新方式）。
//!
//! 现在能做的：
//!   - 打开即列出「谁在发声」（M5）：进程 / 状态 / 峰值条 / 每会话静音
//!   - 拖文件或文件夹进来会显示路径（Phase 1 会接 M1 句柄深扫）
//! 还没接的：句柄深扫（昂贵探针，3.8–4.7 s，不进初检）、电源、端口。

#![allow(non_snake_case)]

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use cpui::{App, AppControl, Options, Style, Ui, Waker};

use whodunit_core::audio::{self, Session};
use whodunit_core::probe::{quick_check, QuickCheck, BUDGET_MS};

struct Whodunit {
    check: Option<QuickCheck>,
    /// 首帧前那次初检的耗时（“打开即初检”的招牌数字）
    initial_ms: f64,
    rx: Option<Receiver<QuickCheck>>,
    /// 按 session instance id 的平滑峰值（`GetPeakValue` 是瞬时值，直接显示会闪 0）
    peaks: HashMap<String, f32>,
    dropped: Vec<String>,
    /// 用户点了静音/取消静音后的最后一次操作回执
    last_action: Option<String>,
}

impl Default for Whodunit {
    fn default() -> Self {
        Whodunit {
            check: None,
            initial_ms: 0.0,
            rx: None,
            peaks: HashMap::new(),
            dropped: Vec::new(),
            last_action: None,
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
}

fn peak_of(peaks: &HashMap<String, f32>, s: &Session) -> f32 {
    peaks.get(&s.instance_id).copied().unwrap_or(s.peak)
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

        // ---- 3) 拖入的文件（Phase 1 会接句柄深扫；现在先显示路径）----
        if !ui.dropped_files().is_empty() {
            let mut fresh: Vec<String> = ui.dropped_files().iter().map(|p| p.display().to_string()).collect();
            self.dropped.append(&mut fresh);
            self.dropped.dedup();
        }

        // ---- 4) 取数据快照（避免在闭包里和 &mut self 打架）----
        let (sessions, timings, total_ms, over_budget, ep_active) = {
            let c = self.check.as_ref().expect("check 必然已初始化");
            (c.sessions.clone(), c.timings.clone(), c.total_ms, c.over_budget, c.endpoints_active)
        };
        let peaks_snapshot = self.peaks.clone();
        let dropped = self.dropped.clone();
        let last_action = self.last_action.clone();
        let mut toggle: Option<(u32, bool)> = None;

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

            // 卡片 2：还没来得及做的模块（诚实展示边界）
            ui.card().children(|ui| {
                ui.heading("接下来（Phase 1 才会接入）");
                ui.text("谁占着这个文件 / 文件夹 —— 句柄深扫（3.8–4.7 s，不进初检），等这里出现你拖进来的东西就跑。")
                    .text_sm()
                    .muted();
                if dropped.is_empty() {
                    ui.text("把文件或文件夹拖进这个窗口试试（现在只显示路径）。").text_sm().muted();
                } else {
                    for p in &dropped {
                        ui.text(format!("拖入：{p}")).text_sm().mono();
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

        // ---- 6) 静音动作（点击后立刻重跑一次初检，界面即时反映）----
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
        if app.windows().is_empty() {
            app.quit();
        }
    }
}

fn main() -> Result<(), cpui::Error> {
    audio::com_init();
    let options = Options {
        title: "Whodunit · 谁干的".into(),
        size: (760.0, 700.0),
        min_size: Some((560.0, 360.0)),
        centered: true,
        ..Options::default()
    };
    cpui::run(options, Whodunit::default())
}
