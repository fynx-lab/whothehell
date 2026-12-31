//! Whothehell UI 原型（CPUI，Q3 已拍板；Q5「打开即自动初检」）。
//!
//! 第一帧之前同步跑一遍**输出侧廉价探针**（约 10 ms），所以窗口一出现就有答案；
//! 麦克风（capture）会话随后在独立后台线程探测并补进界面，不阻塞首帧。
//! 输出侧与麦克风之后各自每 ~0.7 s 刷新，用 `Waker` 唤醒重绘。
//!
//! 已接入：M1 文件/文件夹深扫（子进程隔离）、M2 U 盘卷占用、M3 端口、M4 电源、
//! M5 谁在发声/谁在用麦、M6 GPU，以及 C5 一键提权重扫。无窗口 CLI 与 GUI 同一 exe。

#![allow(non_snake_case)]

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cpui::{
    App, AppControl, ColorStop, FillRule, Font, GradientShape, LineCap, Options, Painter, Path, Rect,
    Sizing, StrokeStyle, Style, Ui, Waker,
};

use whothehell_core::audio::{self, Session};
use whothehell_core::gpu;
use whothehell_core::handles::{self, FindReport};
use whothehell_core::ports::{self, PortEntry};
use whothehell_core::elevate;
use whothehell_core::power::{self, PowerReport};
use whothehell_core::usb;
use whothehell_core::probe::{capture_check, quick_check, CaptureCheck, QuickCheck, BUDGET_MS};

#[derive(Clone, Debug)]
enum ElevMsg {
    Scan(u64, FindReport),
    Power(PowerReport),
    Failed(String, String, u64),
}

#[derive(Clone, Debug)]
enum ScanEvent {
    Progress(u64, usize, usize),
    /// Restart Manager 先给出的快速结果：深扫仍在进行，界面可先展示。
    Partial(u64, FindReport),
    Done(u64, FindReport),
}

struct Whothehell {
    check: Option<QuickCheck>,
    /// 首帧前那次初检的耗时（“打开即初检”的招牌数字）
    initial_ms: f64,
    rx: Option<Receiver<QuickCheck>>,
    /// 麦克风（capture）会话：首帧后独立后台探测，不阻塞初检
    capture: Option<CaptureCheck>,
    capture_rx: Option<Receiver<CaptureCheck>>,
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
    scan_tx: Sender<ScanEvent>,
    scan_rx: Receiver<ScanEvent>,
    scan_progress: (usize, usize),
    scan_cancel: Option<Arc<AtomicBool>>,
    scan_generation: u64,
    /// 命令行传入的初始扫描目标（`whothehell.exe <path>`）
    initial_scan_target: Option<String>,
    initial_scan_started: bool,

    // ---- M3 端口 ----
    port_input: String,
    port_report: Option<(u16, Vec<PortEntry>)>,
    initial_port: Option<u16>,

    /// 当前激活的标签页（0=总览，1=声音，2=文件，3=端口，4=U盘，5=电源，6=GPU，7=初检）
    active_tab: usize,
    sound_history: VecDeque<f32>,

    // ---- M2 U 盘 ----
    volumes: Vec<usb::Volume>,
    volume_rx: Option<Receiver<Vec<usb::Volume>>>,
    volume_loading: bool,
    volume_loaded: bool,
    /// 用户在 GUI 里点了“安全弹出”后等待二次确认的盘符
    eject_confirm: Option<String>,

    // ---- M6 GPU ----
    gpu: Option<gpu::GpuReport>,
    gpu_rx: Option<Receiver<gpu::GpuReport>>,
    gpu_started: bool,

    // ---- M4 电源 ----
    power: Option<PowerReport>,
    power_rx: Option<Receiver<PowerReport>>,
    power_started: bool,

    // ---- 权限礼仪 C5：一键提权重扫 / 刷新 ----
    elevated: bool,
    elevate_pending: Option<String>,
    elevate_error: Option<String>,
    scan_elevated: bool,
    elev_tx: Sender<ElevMsg>,
    elev_rx: Receiver<ElevMsg>,
}

impl Default for Whothehell {
    fn default() -> Self {
        let (scan_tx, scan_rx) = channel();
        let (elev_tx, elev_rx) = channel();
        Whothehell {
            check: None,
            initial_ms: 0.0,
            rx: None,
            capture: None,
            capture_rx: None,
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
            scan_progress: (0, 0),
            scan_cancel: None,
            scan_generation: 0,
            initial_scan_target: None,
            initial_scan_started: false,
            port_input: String::new(),
            port_report: None,
            initial_port: None,
            volumes: Vec::new(),
            volume_rx: None,
            volume_loading: false,
            volume_loaded: false,
            eject_confirm: None,
            active_tab: 0,
            sound_history: VecDeque::new(),
            gpu: None,
            gpu_rx: None,
            gpu_started: false,
            power: None,
            power_rx: None,
            power_started: false,
            elevated: elevate::is_elevated(),
            elevate_pending: None,
            elevate_error: None,
            scan_elevated: false,
            elev_tx,
            elev_rx,
        }
    }
}

impl Whothehell {
    fn refresh_volumes(&mut self, waker: Waker) {
        if self.volume_loading {
            return;
        }
        self.volume_loading = true;
        let (tx, rx) = channel();
        self.volume_rx = Some(rx);
        std::thread::spawn(move || {
            let volumes = usb::volumes();
            let _ = tx.send(volumes);
            waker.wake();
        });
    }

    fn merge_session_peaks(&mut self, sessions: &[Session]) {
        for s in sessions {
            let cur = s.peak;
            let e = self.peaks.entry(s.instance_id.clone()).or_insert(0.0);
            *e = (*e * 0.75).max(cur);
        }
    }

    fn merge_peaks(&mut self, c: &QuickCheck) {
        self.merge_session_peaks(&c.sessions);
    }

    fn refresh_now(&mut self) {
        let c = quick_check();
        self.merge_peaks(&c);
        self.push_sound_sample(sound_level(&c));
        self.check = Some(c);
    }

    fn push_sound_sample(&mut self, level: f32) {
        let prev = self.sound_history.back().copied().unwrap_or(0.0);
        let smoothed = level.clamp(0.0, 1.0).max(prev * 0.82);
        self.sound_history.push_back(smoothed);
        while self.sound_history.len() > 90 {
            self.sound_history.pop_front();
        }
    }

    /// 启动一次句柄深扫：**子进程隔离**（plan D5）—— 跑 whothehell.exe --scan-worker <path>，
    /// 可取消（kill 子进程）、带进度、崩溃不传染。后台线程读子进程输出并通过 Waker 唤醒重绘。
    fn start_scan(&mut self, target: String, waker: Waker) {
        self.cancel_scan();
        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        self.scan_elevated = false;
        if self.elevate_pending.as_deref() == Some("scan") {
            self.elevate_pending = None;
        }
        self.scan_target = target.clone();
        self.scan_report = None;
        self.scan_pending = true;
        self.scan_progress = (0, 0);
        self.scan_started = Some(Instant::now());
        let cancel = Arc::new(AtomicBool::new(false));
        self.scan_cancel = Some(cancel.clone());
        let tx = self.scan_tx.clone();
        std::thread::spawn(move || {
            // 通道 A（Restart Manager）先跑：约 0.4 s 内给出运行中的 exe / 已加载模块，
            // 让界面在 7 s 深扫还没结束前就有答案；随后深扫结果会完整覆盖/合并。
            if !target.starts_with("vol:") && !cancel.load(Ordering::SeqCst) {
                let fast = handles::find_holders_restart_manager(&target);
                if !fast.holders.is_empty() && !cancel.load(Ordering::SeqCst) {
                    let _ = tx.send(ScanEvent::Partial(generation, fast));
                    waker.wake();
                }
            }
            let mut last_wake = Instant::now();
            let rep = handles::find_holders_subprocess(&target, &cancel, &mut |done, total| {
                let _ = tx.send(ScanEvent::Progress(generation, done, total));
                if last_wake.elapsed() >= Duration::from_millis(120) {
                    waker.wake();
                    last_wake = Instant::now();
                }
            });
            let _ = tx.send(ScanEvent::Done(generation, rep));
            waker.wake();
        });
    }

    /// 一键提权（C5）：ShellExecuteW runas 拉起 --elevated-worker，后台等 outfile 再解析。
    fn start_elevated(&mut self, kind: &str, arg: &str, waker: Waker) {
        self.elevate_pending = Some(kind.to_string());
        self.elevate_error = None;
        let tx = self.elev_tx.clone();
        let kind_s = kind.to_string();
        let generation = self.scan_generation;
        let arg_s = arg.to_string();
        let out = elevate::temp_outfile(kind);
        std::thread::spawn(move || {
            let res: Result<String, String> = (|| {
                elevate::run_elevated_worker(&kind_s, &arg_s, &out)?;
                elevate::wait_for_outfile(&out, 90_000)
            })();
            match res {
                Ok(text) => {
                    let message = elevate::verify_elevated_result(&text).map(|_| {
                        if kind_s == "scan" {
                            ElevMsg::Scan(generation, handles::parse_wire_text(&text))
                        } else {
                            ElevMsg::Power(power::parse_wire_text(&text))
                        }
                    });
                    let _ = tx.send(message.unwrap_or_else(|e| ElevMsg::Failed(kind_s.clone(), e, generation)));
                }
                Err(e) => {
                    let _ = tx.send(ElevMsg::Failed(kind_s.clone(), e, generation));
                }
            }
            waker.wake();
        });
    }

    fn drain_elev(&mut self) {
        while let Ok(msg) = self.elev_rx.try_recv() {
            // 旧扫描的 UAC 结果不能覆盖用户随后选择的新路径。
            match &msg {
                ElevMsg::Scan(generation, _) if *generation != self.scan_generation => continue,
                ElevMsg::Failed(kind, _, generation)
                    if kind == "scan" && *generation != self.scan_generation => continue,
                _ => {}
            }
            self.elevate_pending = None;
            match msg {
                ElevMsg::Scan(generation, rep) if generation == self.scan_generation => {
                    self.scan_report = Some(rep);
                    self.scan_pending = false;
                    self.scan_elevated = true;
                }
                ElevMsg::Power(p) => {
                    self.power = Some(p);
                }
                ElevMsg::Failed(kind, e, _) => {
                    self.elevate_error = Some(format!("{kind}: {e}"));
                }
                _ => {}
            }
        }
    }

    fn cancel_scan(&mut self) {
        if let Some(c) = &self.scan_cancel {
            c.store(true, Ordering::SeqCst);
        }
    }

    fn drain_scan(&mut self) {
        while let Ok(ev) = self.scan_rx.try_recv() {
            match ev {
                ScanEvent::Progress(generation, done, total) if generation == self.scan_generation => {
                    self.scan_progress = (done, total);
                }
                ScanEvent::Partial(generation, rep) if generation == self.scan_generation => {
                    if self.scan_pending {
                        self.scan_report = Some(rep);
                    }
                }
                ScanEvent::Done(generation, mut rep) if generation == self.scan_generation => {
                    // 如果深扫被取消/超时/失败，保留 Restart Manager 已经给出的真实命中，
                    // 不要用一份空的失败报告覆盖用户已经看到的答案。
                    if rep.holders.is_empty() && rep.error.is_some() {
                        if let Some(prev) = self.scan_report.take() {
                            if !prev.holders.is_empty() || prev.rm_checked {
                                rep.holders = prev.holders;
                                if rep.file_id.is_empty() {
                                    rep.file_id = prev.file_id;
                                }
                                rep.target = prev.target;
                                rep.rm_checked = prev.rm_checked;
                                rep.rm_hits = prev.rm_hits;
                                rep.rm_ms = prev.rm_ms;
                                rep.rm_error = prev.rm_error;
                            }
                        }
                    }
                    self.scan_report = Some(rep);
                    self.scan_pending = false;
                    self.scan_cancel = None;
                }
                _ => {}
            }
        }
    }
}

fn peak_of(peaks: &HashMap<String, f32>, s: &Session) -> f32 {
    peaks.get(&s.instance_id).copied().unwrap_or(s.peak)
}

/// VU 的显示电平：WASAPI 的 GetPeakValue 是静音前的流电平，静音后不会归零，
/// 因此以 GetMute 为准把静音会话压到 0。
fn display_peak(peaks: &HashMap<String, f32>, s: &Session) -> f32 {
    if s.muted { 0.0 } else { peak_of(peaks, s) }
}

fn sound_level(c: &QuickCheck) -> f32 {
    c.sessions
        .iter()
        .filter(|s| s.active && !s.muted)
        .map(|s| s.peak)
        .fold(0.0f32, f32::max)
        .clamp(0.0, 1.0)
}

/// Compact live line/area chart for the overview page.
fn draw_sound_chart(p: &mut Painter<'_>, values: &[f32]) {
    let (w, h) = p.size();
    if w < 140.0 || h < 36.0 {
        return;
    }
    let accent = p.theme().accent;
    let muted_fg = p.theme().muted_foreground;
    let border = p.theme().border;
    let plot = Rect::new(32.0, 6.0, w - 42.0, h - 20.0);
    if plot.w <= 20.0 || plot.h <= 10.0 {
        return;
    }
    for (label, level) in [("1.0", 1.0f32), ("0.5", 0.5), ("0.0", 0.0)] {
        let y = plot.y + plot.h * (1.0 - level);
        p.line((plot.x, y), (plot.x + plot.w, y), 1.0, border.alpha(0.55));
        p.text(Font::mono(9.0), (2.0, y - 5.0), label, muted_fg);
    }
    if values.is_empty() {
        p.text(Font::ui(11.0), (plot.x + 8.0, plot.y + plot.h / 2.0 - 6.0), "等待声音采样…", muted_fg);
        return;
    }
    let y_of = |v: f32| plot.y + plot.h * (1.0 - v.clamp(0.0, 1.0));
    let points: Vec<(f32, f32)> = if values.len() == 1 {
        let y = y_of(values[0]);
        vec![(plot.x, y), (plot.x + plot.w, y)]
    } else {
        values
            .iter()
            .enumerate()
            .map(|(i, &v)| (plot.x + plot.w * i as f32 / (values.len() - 1) as f32, y_of(v)))
            .collect()
    };
    let mut line = Path::new();
    let mut area = Path::new();
    for (i, &(x, y)) in points.iter().enumerate() {
        if i == 0 {
            line.move_to(x, y);
            area.move_to(x, plot.y + plot.h);
            area.line_to(x, y);
        } else {
            line.line_to(x, y);
            area.line_to(x, y);
        }
    }
    if let Some(&(lx, _)) = points.last() {
        area.line_to(lx, plot.y + plot.h).close();
    }
    let stops = [ColorStop::new(accent.alpha(0.35), 0.0), ColorStop::new(accent.alpha(0.02), 1.0)];
    p.fill_path_gradient(&area, FillRule::NonZero, GradientShape::Linear(180.0), &stops, plot);
    p.stroke_path(&line, StrokeStyle::new(2.0).cap(LineCap::Round), accent);
    if let Some(&(lx, ly)) = points.last() {
        p.rounded(Rect::new(lx - 2.5, ly - 2.5, 5.0, 5.0), 2.5, accent);
    }
}

/// Horizontal bar chart for top GPU processes (percent or VRAM relative value).
fn draw_gpu_bars(p: &mut Painter<'_>, rows: &[(String, f32, String)]) {
    let (w, h) = p.size();
    if rows.is_empty() || w < 180.0 || h < 18.0 {
        return;
    }
    let fg = p.theme().foreground;
    let muted_fg = p.theme().muted_foreground;
    let track = p.theme().muted;
    let accent = p.theme().accent;
    let label_w = (w * 0.28).clamp(110.0, 190.0);
    let value_w = 62.0;
    let bar_x = label_w + 8.0;
    let bar_w = (w - bar_x - value_w - 8.0).max(20.0);
    let row_h = h / rows.len() as f32;
    let font = Font::ui(11.0);
    let vfont = Font::mono(10.0);
    for (i, (name, frac, value)) in rows.iter().enumerate() {
        let y = i as f32 * row_h;
        let mut label = name.clone();
        if p.measure(font, &label) > label_w {
            while label.chars().count() > 1 && p.measure(font, &format!("{}…", label)) > label_w {
                label.pop();
            }
            label.push('…');
        }
        p.text(font, (0.0, y + (row_h - 14.0) / 2.0), label, fg);
        let ty = y + (row_h - 10.0) / 2.0;
        p.rounded(Rect::new(bar_x, ty, bar_w, 10.0), 5.0, track);
        let fill_w = bar_w * (frac.clamp(0.0, 100.0) / 100.0);
        if fill_w > 0.5 {
            p.rounded(Rect::new(bar_x, ty, fill_w.max(2.0), 10.0), 5.0, accent);
        }
        let vw = p.measure(vfont, value);
        p.text(vfont, (w - vw, y + (row_h - 13.0) / 2.0), value.as_str(), muted_fg);
    }
}

fn hex(v: usize) -> String {
    format!("{v:#x}")
}

fn format_bytes(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * MIB;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GB", b / GIB)
    } else {
        format!("{:.0} MB", b / MIB)
    }
}

/// 卷级扫描把结果分成“文件句柄 / 目录句柄 / Restart Manager”三类；
/// 普通路径扫描保持单一表格。
fn holder_groups(rep: &FindReport) -> Vec<(&'static str, Vec<&handles::Holder>)> {
    if !rep.target.starts_with("vol:") {
        return if rep.holders.is_empty() {
            Vec::new()
        } else {
            vec![("", rep.holders.iter().collect())]
        };
    }
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    let mut rm = Vec::new();
    for h in &rep.holders {
        if h.source == handles::HolderSource::RestartManager {
            rm.push(h);
        } else if h.is_dir == Some(true) {
            dirs.push(h);
        } else {
            files.push(h);
        }
    }
    let mut out = Vec::new();
    if !files.is_empty() {
        out.push(("文件句柄（可能阻止写入/删除）", files));
    }
    if !dirs.is_empty() {
        out.push(("目录句柄（资源管理器 / 工作目录 / 索引等）", dirs));
    }
    if !rm.is_empty() {
        out.push(("Restart Manager（运行中程序 / 已加载模块）", rm));
    }
    out
}

impl App for Whothehell {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        // ---- 1) 打开即自动初检：第一帧之前同步跑完（预算 300 ms）----
        if self.check.is_none() {
            let c = quick_check();
            self.initial_ms = c.total_ms;
            self.merge_peaks(&c);
            self.push_sound_sample(sound_level(&c));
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

        // 麦克风（capture）枚举约 50 ms，放到后台独立线程：首帧先出来，结果随后补上。
        if self.capture_rx.is_none() {
            let (tx, rx) = channel();
            let waker: Waker = ui.waker();
            std::thread::spawn(move || {
                audio::com_init();
                loop {
                    let cap = capture_check();
                    if tx.send(cap).is_err() {
                        break;
                    }
                    waker.wake();
                    std::thread::sleep(Duration::from_millis(700));
                }
            });
            self.capture_rx = Some(rx);
        }

        // ---- 1b) M6 GPU：后台采样 2 s（PDH 计数器需要 400ms×多次，不进初检）----
        if !self.gpu_started {
            self.gpu_started = true;
            let (tx, rx) = channel();
            let waker: Waker = ui.waker();
            std::thread::spawn(move || {
                let r = gpu::sample(2.0);
                let _ = tx.send(r);
                waker.wake();
            });
            self.gpu_rx = Some(rx);
        }

        // 盘符查询可能等待网络盘/设备返回；保持第一帧不被它拖住。
        if !self.volume_loaded && !self.volume_loading {
            self.refresh_volumes(ui.waker());
        }

        // ---- 2b) M4 电源报告：后台查一次（powercfg 子进程 ~0.2 s，不进初检）----
        if !self.power_started {
            self.power_started = true;
            let (tx, rx) = channel();
            let waker: Waker = ui.waker();
            std::thread::spawn(move || {
                let r = power::report();
                let _ = tx.send(r);
                waker.wake();
            });
            self.power_rx = Some(rx);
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

        if let Some(p) = self.initial_port.take() {
            self.port_input = p.to_string();
            self.port_report = Some((p, ports::port_holders(p, None)));
        }

        // ---- 4) 数据快照 ----
        let capture = self.capture.clone();
        let (sessions, timings, total_ms, over_budget, ep_active) = {
            let c = self.check.as_ref().expect("check 必然已初始化");
            (c.sessions.clone(), c.timings.clone(), c.total_ms, c.over_budget, c.endpoints_active)
        };
        let peaks_snapshot = self.peaks.clone();
        let sound_history: Vec<f32> = self.sound_history.iter().copied().collect();
        let dropped = self.dropped.clone();
        let last_action = self.last_action.clone();
        let scan_report = self.scan_report.clone();
        let scan_target = self.scan_target.clone();
        let scan_pending = self.scan_pending;
        let scan_elapsed = self.scan_started.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
        let scan_progress = self.scan_progress;
        let mut toggle: Option<(u32, bool)> = None;
        let mut want_scan: Option<String> = None;
        let mut cancel_scan_clicked = false;
        let mut want_port: Option<u16> = None;
        let mut want_elev_scan = false;
        let mut want_vol_refresh = false;
        let mut want_gpu_refresh = false;
        let mut want_usb_scan: Option<u32> = None;
        let mut ask_eject: Option<String> = None;
        let mut cancel_eject_prompt = false;
        let mut do_eject: Option<String> = None;
        let mut want_elev_power = false;
        let port_report = self.port_report.clone();
        let power_rep = self.power.clone();
        let gpu_rep = self.gpu.clone();
        let volumes_snapshot = self.volumes.clone();
        let volume_loading = self.volume_loading;
        let eject_confirm = self.eject_confirm.clone();
        let elevated_now = self.elevated;
        let elevate_pending = self.elevate_pending.clone();
        let elevate_error = self.elevate_error.clone();
        let scan_elevated = self.scan_elevated;

        // ---- 5) 界面 ----
        let mut active_tab = self.active_tab;
        let tab_items = [
            (0usize, "总览"), (1, "声音"), (2, "文件 / 文件夹"), (3, "端口"),
            (4, "U 盘"), (5, "电源"), (6, "GPU"), (7, "初检"),
        ];
        ui.container(Style::column().w_fill().h_fill()).children(|ui| {
            ui.container(Style::column().p(20).pb(4).gap(8).w_fill()).children(|ui| {
            // 顶栏
            ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                ui.heading("Whothehell · 谁干的");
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
            if let Some(e) = &elevate_error {
                ui.text(format!("提权失败/取消：{e}")).text_sm();
            }

                ui.tabs(&mut active_tab, &tab_items).line();
            });
            ui.scroll().w_fill().h_fill().children(|ui| {
                ui.container(Style::column().p(20).pt(8).gap(14).w_fill()).children(|ui| {
                    match active_tab {
                        0 => {
                            let mut active_sessions: Vec<&Session> = sessions.iter().filter(|s| s.active).collect();
                            active_sessions.sort_by(|a, b| {
                                display_peak(&peaks_snapshot, b)
                                    .partial_cmp(&display_peak(&peaks_snapshot, a))
                                    .unwrap_or(std::cmp::Ordering::Equal)
                            });
                            let mut gpu_rows: Vec<(String, f32, String)> = Vec::new();
                            let mut gpu_chart_note = String::new();
                            if let Some(g) = &gpu_rep {
                                if g.error.is_none() {
                                    let active: Vec<&gpu::GpuActivity> = g
                                        .activities
                                        .iter()
                                        .filter(|a| !a.engines.is_empty())
                                        .take(5)
                                        .collect();
                                    if !active.is_empty() {
                                        let max = active.iter().map(|a| a.max_pct).fold(0.0_f64, f64::max);
                                        let scale = ((max / 10.0).ceil() * 10.0).clamp(10.0, 100.0);
                                        gpu_chart_note = format!("利用率 · 相对量程 {:.0}%", scale);
                                        for a in active {
                                            gpu_rows.push((
                                                format!("{} ({})", a.process, if a.is_discrete { "独显" } else { "核显" }),
                                                (a.max_pct / scale * 100.0) as f32,
                                                format!("{:.1}%", a.max_pct),
                                            ));
                                        }
                                    } else {
                                        let mem: Vec<&gpu::GpuActivity> = g
                                            .activities
                                            .iter()
                                            .filter(|a| a.dedicated_bytes > 0)
                                            .take(5)
                                            .collect();
                                        if let Some(max_bytes) = mem.iter().map(|a| a.dedicated_bytes).max() {
                                            gpu_chart_note = "专用显存 · 相对比例".to_string();
                                            for a in mem {
                                                gpu_rows.push((
                                                    a.process.clone(),
                                                    (a.dedicated_bytes as f64 / max_bytes as f64 * 100.0) as f32,
                                                    format_bytes(a.dedicated_bytes),
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                            ui.card().children(|ui| {
                                ui.heading("一目了然");
                                ui.text("只显示最关键状态；完整列表在对应标签页。").text_sm().muted();
                                ui.separator();
                                ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                                    ui.text("正在发声").font_medium();
                                    if let Some(s) = active_sessions.first() {
                                        let p = display_peak(&peaks_snapshot, s);
                                        let who = if s.system_sounds {
                                            "系统声音（无法归因进程）".to_string()
                                        } else {
                                            format!("{}（PID {}）", s.process, s.pid)
                                        };
                                        ui.text(format!("{who} · {} · 峰值 {:.3}", s.endpoint, p)).text_sm();
                                        if !s.system_sounds {
                                            let label = if s.muted { "取消静音" } else { "静音" };
                                            if ui.button(label).clicked() {
                                                toggle = Some((s.pid, !s.muted));
                                            }
                                        }
                                        if active_sessions.len() > 1 {
                                            ui.text(format!("等 {} 个活动会话", active_sessions.len())).text_sm().muted();
                                        }
                                    } else {
                                        ui.text("当前没有程序在发声").text_sm().muted();
                                    }
                                    if ui.button("详情").clicked() { active_tab = 1; }
                                });
                                ui.separator();
                                ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                                    ui.text("睡眠 / 唤醒").font_medium();
                                    let text = match &power_rep {
                                        None => "正在检查电源请求…".to_string(),
                                        Some(p) => {
                                            if p.denied.iter().any(|d| d.contains("GetPowerRequestList")) {
                                                "需要管理员才能查看阻止睡眠的请求".to_string()
                                            } else if p.requests.is_empty() {
                                                "未发现阻止睡眠的活动请求".to_string()
                                            } else {
                                                let names: Vec<String> = p.requests.iter().take(2).map(|r| {
                                                    let kinds: Vec<String> = r.kinds.iter().map(|(k, n)| format!("{k}×{n}")).collect();
                                                    format!("{}（{}）", r.who, kinds.join("+"))
                                                }).collect();
                                                format!("{} 条活动请求：{}", p.requests.len(), names.join("、"))
                                            }
                                        }
                                    };
                                    ui.text(text).text_sm();
                                    if ui.button("详情").clicked() { active_tab = 5; }
                                });
                                ui.separator();
                                ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                                    ui.text("移动盘").font_medium();
                                    let candidates: Vec<&usb::Volume> = volumes_snapshot.iter().filter(|v| v.removable || v.usb_bus).collect();
                                    let text = if candidates.is_empty() {
                                        if volume_loading { "正在读取卷列表…".to_string() } else { "未检测到可移动盘 / USB 盘".to_string() }
                                    } else {
                                        let drives: Vec<String> = candidates
                                            .iter()
                                            .map(|v| format!("{} {}", v.drive, if v.label.is_empty() { &v.file_system } else { &v.label }))
                                            .collect();
                                        let policy = candidates
                                            .iter()
                                            .find_map(|v| v.removal_policy)
                                            .map(|p| format!(" · 移除策略：{}", usb::policy_label(p)))
                                            .unwrap_or_default();
                                        format!("{} 个分区：{}{}", candidates.len(), drives.join("、"), policy)
                                    };
                                    ui.text(text).text_sm();
                                    if ui.button("详情").clicked() { active_tab = 4; }
                                });
                                ui.separator();
                                ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                                    ui.text("GPU 活动").font_medium();
                                    let text = match &gpu_rep {
                                        None => "正在采样 GPU…".to_string(),
                                        Some(g) if g.error.is_some() => format!("采样失败：{}", g.error.as_deref().unwrap_or("")),
                                        Some(g) if g.activities.is_empty() => "没有 GPU 引擎活动或 ≥32 MiB 专用显存占用".to_string(),
                                        Some(g) => {
                                            let a = &g.activities[0];
                                            if a.engines.is_empty() {
                                                format!("{}（PID {}）仅占显存 {}", a.process, a.pid, format_bytes(a.dedicated_bytes))
                                            } else {
                                                format!("最活跃：{}（PID {}）{:.1}% · {}", a.process, a.pid, a.max_pct, a.adapter)
                                            }
                                        }
                                    };
                                    ui.text(text).text_sm();
                                    if ui.button("详情").clicked() { active_tab = 6; }
                                });
                            });
                            let current_level = sound_history.last().copied().unwrap_or(0.0);
                            let peak_level = sound_history.iter().copied().fold(0.0_f32, f32::max);
                            ui.card().children(|ui| {
                                ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                                    ui.heading("声音活动");
                                    ui.text(format!(
                                        "当前 {:.3} · 采样峰值 {:.3} · {} 点（约 {:.0} 秒）",
                                        current_level,
                                        peak_level,
                                        sound_history.len(),
                                        sound_history.len() as f32 * 0.7
                                    ))
                                    .text_sm()
                                    .muted();
                                });
                                let vals = sound_history.clone();
                                ui.canvas(Sizing::FILL, 84.0).paint(move |p| draw_sound_chart(p, &vals));
                            });
                            ui.card().children(|ui| {
                                ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                                    ui.heading("GPU 进程占用 Top 5");
                                    if !gpu_chart_note.is_empty() {
                                        ui.text(gpu_chart_note.clone()).text_sm().muted();
                                    }
                                });
                                if gpu_rows.is_empty() {
                                    ui.text(match &gpu_rep {
                                        None => "正在采样 GPU…",
                                        Some(g) if g.error.is_some() => "GPU 采样失败",
                                        _ => "当前没有 GPU 活动或 ≥32 MiB 专用显存占用",
                                    })
                                    .text_sm()
                                    .muted();
                                } else {
                                    let rows = gpu_rows.clone();
                                    ui.canvas(Sizing::FILL, rows.len() as f32 * 22.0 + 6.0)
                                        .paint(move |p| draw_gpu_bars(p, &rows));
                                }
                            });
                            ui.container(Style::row().gap(8).items_center().w_fill()).children(|ui| {
                                if ui.button("文件 / 文件夹被谁占用").clicked() { active_tab = 2; }
                                if ui.button("端口被谁占用").clicked() { active_tab = 3; }
                                if ui.button("U 盘为何拔不出").clicked() { active_tab = 4; }
                            });
                            ui.text("首帧初检只跑廉价探针；详细探针耗时与后台刷新信息在「初检」标签页。").text_sm().muted();
                        }
                        1 => {
            // 卡片 1：谁在发声（M5，V0.1 亮点）
            ui.card().children(|ui| {
                ui.heading(format!(
                    "谁在发声 — {} 个会话 / {} 个活动输出端点（最近刷新 {:.1} ms）",
                    sessions.len(),
                    ep_active,
                    total_ms
                ));
                if sessions.is_empty() {
                    ui.text("当前没有程序在出声").muted();
                }
                for s in &sessions {
                    // WASAPI GetPeakValue 是静音前的流电平：VU 的视觉归零由 UI 按 GetMute 处理。
                    let p = display_peak(&peaks_snapshot, s);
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
                            if s.muted {
                                ui.text("已静音").text_sm().muted();
                            } else {
                                ui.text(format!("{:.3}", p)).text_sm().muted().mono();
                            }
                            let label = if s.muted { "取消静音" } else { "静音" };
                            if ui.button(label).clicked() {
                                toggle = Some((s.pid, !s.muted));
                            }
                        });
                    });
                }
                ui.text("VU 显示静音后的有效电平：GetMute 为真时归零（WASAPI 原始 GetPeakValue 在静音后不会归零）。")
                    .text_sm()
                    .muted();

                ui.separator();
                match &capture {
                    None => {
                        ui.text("麦克风（capture）会话：正在后台枚举…（不阻塞首帧初检）").text_sm().muted();
                    }
                    Some(cap) => {
                        ui.text(format!(
                            "麦克风（capture）会话：{} 个（后台探测 {:.1} ms{}）—— 只有 Active 且峰值 > 0 才算「有人在用麦」；空的时候通常只有系统声音占位。",
                            cap.sessions.len(),
                            cap.ms,
                            if cap.over_budget { "，超过 300 ms 预算" } else { "" }
                        ))
                        .text_sm();
                        for s in &cap.sessions {
                            let p = peak_of(&peaks_snapshot, s);
                            let who = if s.system_sounds {
                                "系统声音（占位，归因不到进程）".to_string()
                            } else {
                                format!("{}  (PID {})", s.process, s.pid)
                            };
                            ui.key(format!("cap-{}", s.instance_id), |ui| {
                                ui.container(Style::row().gap(12).items_center().w_fill()).children(|ui| {
                                    ui.text(who.clone()).text_sm();
                                    ui.text(format!("{} · {}", s.state, s.endpoint)).text_sm().muted();
                                    ui.progress(f64::from(p));
                                    ui.text(format!("{:.3}", p)).text_sm().muted().mono();
                                });
                            });
                        }
                    }
                }
            });

                        }
                        2 => {
            // 卡片 2：谁占着这个文件 / 文件夹（M1）
            ui.card().children(|ui| {
                ui.heading("谁占着这个文件 / 文件夹");
                ui.text("把文件或文件夹拖进窗口，或在这里粘路径 → 点「分析」。深扫约 2–3 秒（系统忙时更久），等它跑完。")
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
                    let (done, total) = scan_progress;
                    let pct = if total > 0 { 100.0 * done as f32 / total as f32 } else { 0.0 };
                    ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                        ui.text(format!("正在深扫 {} …（已等 {:.1} s，进度 {:.0}%：{done}/{total} 句柄，子进程隔离）", scan_target, scan_elapsed, pct)).text_sm();
                        if ui.button("取消").clicked() {
                            cancel_scan_clicked = true;
                        }
                    });
                }

                if let Some(rep) = &scan_report {
                    if let Some(err) = &rep.error {
                        ui.text(format!("失败：{err}")).text_sm();
                    } else {
                        ui.text(format!("目标：{}  ·  FileId {}{}", rep.target, rep.file_id, if scan_elevated { "  ·  【管理员结果】" } else { "" })).text_sm().mono();
                        if rep.holders.is_empty() {
                            ui.text("没有发现持有者（可能：句柄属于打不开的进程，见下方统计；或占用来自映射/内核，见待办）")
                                .text_sm()
                                .muted();
                        } else {
                            for (title, rows) in holder_groups(rep) {
                                if !title.is_empty() {
                                    ui.text(format!("{title} — {} 条", rows.len())).text_sm().font_medium();
                                }
                                ui.container(Style::row().gap(12).w_fill()).children(|ui| {
                                    ui.text("PID").text_sm().muted();
                                    ui.text("进程").text_sm().muted();
                                    ui.text("句柄").text_sm().muted();
                                    ui.text("访问掩码").text_sm().muted();
                                    ui.text("对象名").text_sm().muted();
                                });
                                for h in rows {
                                    ui.key((h.pid, h.handle), |ui| {
                                        ui.container(Style::row().gap(12).items_center().w_fill()).children(|ui| {
                                            ui.text(format!("{}", h.pid)).mono();
                                            ui.text(h.process.clone()).font_medium();
                                            if h.source == handles::HolderSource::RestartManager {
                                                ui.text("-").text_sm().muted();
                                                ui.text("-").text_sm().muted();
                                            } else {
                                                ui.text(hex(h.handle)).text_sm().mono();
                                                ui.text(format!("{:#x}", h.access)).text_sm().mono();
                                            }
                                            let obj = if h.source == handles::HolderSource::Both {
                                                format!("{}  · Restart Manager 也命中", h.object_name)
                                            } else {
                                                h.object_name.clone()
                                            };
                                            ui.text(obj).text_sm().mono();
                                        });
                                    });
                                }
                            }
                            if rep.target.starts_with("vol:") {
                                let has_explorer = rep.holders.iter().any(|h| h.process.eq_ignore_ascii_case("explorer.exe"));
                                if has_explorer {
                                    ui.text("资源管理器（explorer.exe）持有的是目录/卷根句柄：目录句柄不一定会阻止弹出；若系统拒绝弹出，关闭对应资源管理器窗口/预览后再试，不要直接结束 explorer 进程。")
                                        .text_sm()
                                        .muted();
                                }
                                let has_other_dir = rep
                                    .holders
                                    .iter()
                                    .any(|h| h.is_dir == Some(true) && !h.process.eq_ignore_ascii_case("explorer.exe"));
                                if has_other_dir {
                                    ui.text("其他目录句柄通常来自打开该盘的窗口、工作目录、索引或归档/解压工具；若弹出被拒绝，请关闭对应程序或切换目录后再试。")
                                        .text_sm()
                                        .muted();
                                }
                            }
                        }
                        ui.text(format!(
                            "候选 File 句柄 {} · 占用者 {} · 打不开的进程 {} · 复制失败 {} · 深扫超时 {}（熔断 {} 个 PID，跳过 {} 句柄）· 总耗时 {:.0} ms",
                            rep.candidates, rep.holders.len(), rep.open_failed, rep.dup_failed, rep.timeouts,
                            rep.circuit_pids, rep.circuit_skipped, rep.elapsed_ms
                        ))
                        .text_sm()
                        .muted();
                        if rep.rm_checked {
                            ui.text(format!(
                                "Restart Manager：{} 个进程（{:.0} ms）—— 可报出运行中的 exe / 已加载模块，已与句柄深扫合并去重。",
                                rep.rm_hits, rep.rm_ms
                            ))
                            .text_sm()
                            .muted();
                        } else if let Some(e) = &rep.rm_error {
                            ui.text(format!("Restart Manager：{e}")).text_sm().muted();
                        }
                        if rep.open_failed > 0 {
                            let who: Vec<String> = rep.open_failed_pids.iter().take(8).map(|(pid, name)| format!("{name}(PID {pid})")).collect();
                            ui.text(format!(
                                "⚠ 结果可能不全：有 {} 个句柄属于当前权限打不开的进程（示例：{}）—— 以管理员重跑可看到更多。",
                                rep.open_failed,
                                who.join("、")
                            ))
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
                if elevate_pending.as_deref() != Some("scan") && !elevated_now && scan_report.is_some() && !scan_pending {
                    ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                        if ui.button("以管理员重扫").clicked() {
                            want_elev_scan = true;
                        }
                        ui.text("会弹 UAC；提权后的子进程重扫同一路径，结果覆盖上面（保留当前上下文）。").text_sm().muted();
                    });
                }
                if elevate_pending.as_deref() == Some("scan") {
                    ui.text("等待 UAC 确认 / 提权重扫中…（提权子进程写回结果后自动刷新）").text_sm();
                }
                if !dropped.is_empty() && scan_report.is_none() && !scan_pending {
                    for p in &dropped {
                        ui.text(format!("已拖入：{p}")).text_sm().mono();
                    }
                }
            });

                        }
                        3 => {
            // 卡片 3：谁占着这个端口（M3）
            ui.card().children(|ui| {
                ui.heading("谁占着这个端口");
                ui.text("TCP/UDP、IPv4/IPv6 全查（免管理员；进程路径/命令行归因需提权，本版未接）。")
                    .text_sm()
                    .muted();
                ui.container(Style::row().gap(8).items_center().w_fill()).children(|ui| {
                    ui.text_input(&mut self.port_input).placeholder("端口号，例如 5173 / 8080 / 445");
                    if ui.button("查端口").primary().clicked() {
                        if let Ok(p) = self.port_input.trim().parse::<u16>() {
                            want_port = Some(p);
                        }
                    }
                });
                if let Some((p, entries)) = &port_report {
                    if entries.is_empty() {
                        let hit = ports::reserved_for_port(*p);
                        if hit.is_empty() {
                            ui.text(format!("端口 {p}：没有进程占用，也不在系统保留段（可能是瞬时占用 / 被防火墙拦截 / 服务没起来）。")).text_sm();
                        } else {
                            for r in &hit {
                                ui.text(format!(
                                    "端口 {p} 落在系统保留段：{}/{} {}-{}{} —— 没有进程占用，这就是它起不来的原因（Hyper-V / WinNAT 等）；改端口或 netsh 释放。",
                                    r.proto, r.family, r.start, r.end, if r.system_managed { "（系统管理段 *）" } else { "" }
                                ))
                                .text_sm()
                                .font_medium();
                            }
                        }
                    } else {
                        ui.container(Style::row().gap(12).w_fill()).children(|ui| {
                            ui.text("协议").text_sm().muted();
                            ui.text("本地地址").text_sm().muted();
                            ui.text("状态").text_sm().muted();
                            ui.text("PID").text_sm().muted();
                            ui.text("进程").text_sm().muted();
                        });
                        for e in entries {
                            ui.key((e.proto, e.family, e.local_ip.clone(), e.pid), |ui| {
                                ui.container(Style::row().gap(12).items_center().w_fill()).children(|ui| {
                                    ui.text(format!("{}/{}", e.proto, e.family)).mono();
                                    ui.text(format!("{}:{}", e.local_ip, e.local_port)).mono();
                                    ui.text(e.state).text_sm();
                                    ui.text(format!("{}", e.pid)).mono();
                                    ui.text(e.process.clone()).font_medium();
                                });
                            });
                        }
                    }
                }
            });

                        }
                        4 => {
            // 卡片 3b：U 盘 / 移动盘为何拔不出（M2 · 目前只做“谁占着这个卷”）
            ui.card().children(|ui| {
                ui.heading("U 盘 / 移动盘为何拔不出");
                ui.text("盘符 → 卷（QueryDosDevice + 卷序列号）→ 扫「句柄落在这个卷上」的进程；并显示磁盘移除策略。安全弹出需点击并二次确认，会卸载整个 USB 设备（含同一磁盘上的所有分区）。")
                    .text_sm()
                    .muted();
                let candidates: Vec<&usb::Volume> = volumes_snapshot.iter().filter(|v| v.removable || v.usb_bus).collect();
                ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                    ui.text(format!("检测到 {} 个卷（其中可移动或 USB 总线 {} 个）", volumes_snapshot.len(), candidates.len())).text_sm();
                    if ui.button("刷新卷列表").clicked() {
                        want_vol_refresh = true;
                    }
                });
                if volume_loading {
                    ui.text("正在读取卷列表…").text_sm().muted();
                }
                if candidates.is_empty() && !volume_loading {
                    ui.text("当前未识别到可移动盘或 USB 总线磁盘。部分设备无法读取总线类型，插入后可刷新卷列表。").text_sm().muted();
                    for v in volumes_snapshot.iter().filter(|v| v.drive_type == "REMOTE") {
                        ui.text(format!("（网络盘 {} {} {} — 不在本模块范围）", v.drive, v.file_system, v.device_path)).text_sm().muted();
                    }
                } else {
                    for v in candidates {
                        let confirming = eject_confirm.as_deref() == Some(v.drive.as_str());
                        ui.container(Style::column().gap(4).w_fill()).children(|ui| {
                            ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                                ui.text(format!("{}  {}  {}  {}  卷序列号 {:#010x}  {}", v.drive, v.label, v.file_system, if v.usb_bus { "USB 总线" } else { "可移动盘" }, v.serial, v.device_path)).mono();
                                if v.serial != 0 {
                                    if ui.button("查占用者").clicked() {
                                        want_usb_scan = Some(v.serial);
                                    }
                                } else {
                                    ui.text("无法读取卷序列号，不能进行卷级扫描").text_sm().muted();
                                }
                            });
                            ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                                let policy = match v.removal_policy {
                                    Some(p) => format!("移除策略：{p} · {}", usb::policy_label(p)),
                                    None => "移除策略：未知（设备不支持查询）".to_string(),
                                };
                                ui.text(policy).text_sm().muted();
                                if confirming {
                                    if ui.button("确认弹出").primary().clicked() {
                                        do_eject = Some(v.drive.clone());
                                    }
                                    if ui.button("取消").clicked() {
                                        cancel_eject_prompt = true;
                                    }
                                } else if ui.button("安全弹出").clicked() {
                                    ask_eject = Some(v.drive.clone());
                                }
                            });
                            if confirming {
                                ui.text(format!("确认安全弹出 {}？会卸载整个 USB 设备（含同一磁盘上的所有分区）。", v.drive)).text_sm();
                            }
                        });
                    }
                    ui.text("「查占用者」的结果会出现在上面「谁占着这个文件 / 文件夹」卡片里（目标显示为 vol:序列号）。").text_sm().muted();
                }
            });

                        }
                        5 => {
            // 卡片 4：谁阻止了睡眠 / 谁唤醒了它（M4）
            ui.card().children(|ui| {
                ui.heading("谁阻止了睡眠 / 谁唤醒了它");
                ui.text("LastWakeTime(14) / SystemWakeSource(35) 与 wake_armed 免管理员；谁在阻止睡眠(45) 与唤醒定时器(50) 需管理员（与 powercfg 一致）。")
                    .text_sm()
                    .muted();
                match &power_rep {
                    None => {
                        ui.text("正在查询电源报告…").text_sm().muted();
                    }
                    Some(p) => {
                        match power::wake_time_utc(p.last_wake_raw) {
                            None => {
                                ui.text("上次唤醒：自本次开机以来没有唤醒记录（LastWakeTime = 0）").text_sm();
                            }
                            Some((when, is_boot)) => {
                                if is_boot {
                                    ui.text(format!("上次唤醒：自本次开机以来没有唤醒记录（LastWakeTime 换算 = 开机时刻 {when}）")).text_sm();
                                } else {
                                    ui.text(format!("上次唤醒：{when}（中断时间 {:.1} s）", p.last_wake_raw as f64 / 1e7)).text_sm();
                                }
                            }
                        }
                        if p.wake_sources.is_empty() {
                            ui.text("唤醒来源：无记录").text_sm();
                        } else {
                            for w in &p.wake_sources {
                                ui.text(format!("唤醒来源：{w}")).text_sm();
                            }
                        }
                        if p.wake_armed.is_empty() {
                            ui.text("被武装的可唤醒设备：无（没有任何设备能唤醒这台机器）").text_sm();
                        } else {
                            ui.text(format!("被武装的可唤醒设备（{} 个）：{}", p.wake_armed.len(), p.wake_armed.join(" · "))).text_sm();
                        }
                        if p.denied.iter().any(|d| d.contains("GetPowerRequestList")) {
                            ui.text("谁在阻止睡眠：需要管理员（非管理员下 NtPowerInformation(45) 返回 STATUS_ACCESS_DENIED）")
                                .text_sm();
                        } else if p.requests.is_empty() {
                            ui.text(format!(
                                "正在阻止睡眠的请求：无（GetPowerRequestList 返回 {} 条，全部是零计数的内核/驱动登记簿；与 powercfg /requests 一致）",
                                p.requests_total_entries
                            ))
                            .text_sm();
                        } else {
                            ui.text(format!(
                                "正在阻止睡眠的请求（{} 条有效 / 共 {} 条，零计数登记簿已过滤）：",
                                p.requests.len(),
                                p.requests_total_entries
                            ))
                            .text_sm();
                            for r in &p.requests {
                                let kinds: Vec<String> = r.kinds.iter().map(|(k, n)| format!("{k}×{n}")).collect();
                                let rs = if r.reason.is_empty() { String::new() } else { format!(" | reason: {}", r.reason) };
                                ui.text(format!("  {}  {}  ({}){rs}", kinds.join(","), r.who, r.total)).text_sm().mono();
                            }
                        }
                        if p.denied.iter().any(|d| d.contains("WakeTimerList")) {
                            ui.text("唤醒定时器：需要管理员（NtPowerInformation(50) 返回 STATUS_ACCESS_DENIED）").text_sm();
                        } else if p.timers.is_empty() {
                            ui.text("唤醒定时器：无").text_sm();
                        } else {
                            for t in &p.timers {
                                ui.text(format!("唤醒定时器：{t}")).text_sm();
                            }
                        }
                        ui.text(format!("查询耗时 {:.0} ms{}{}", p.elapsed_ms, if elevated_now { "（已提权）" } else { "（未提权）" }, if p.denied.is_empty() { "" } else { " · 有子项因权限被拒，见上" })).text_sm().muted();
                        if elevate_pending.as_deref() != Some("power") && !elevated_now && !p.denied.is_empty() {
                            ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                                if ui.button("以管理员刷新电源").clicked() {
                                    want_elev_power = true;
                                }
                                ui.text("会弹 UAC；提权后 45/50（谁在阻止睡眠 / 唤醒定时器）才能读。").text_sm().muted();
                            });
                        }
                        if elevate_pending.as_deref() == Some("power") {
                            ui.text("等待 UAC 确认 / 提权查询中…").text_sm();
                        }
                    }
                }
            });

                        }
                        6 => {
            // 卡片 5：谁在唤醒独立显卡（M6 / Spike C）
            ui.card().children(|ui| {
                ui.heading("谁在用 GPU（独显 / 核显）");
                ui.text("PDH GPU Engine 利用率 / Running Time + GPU Process Memory 专用显存 + DXGI LUID→型号（免管理员）。措辞红线：只说“有活动”，不说“被唤醒”。")
                    .text_sm()
                    .muted();
                ui.container(Style::row().gap(10).items_center().w_fill()).children(|ui| {
                    if ui.button("刷新 GPU 采样").clicked() {
                        want_gpu_refresh = true;
                    }
                    ui.text("（采样 2 秒）").text_sm().muted();
                });
                match &gpu_rep {
                    None => {
                        ui.text("正在采样 GPU 引擎利用率（约 2–3 秒）…").text_sm().muted();
                    }
                    Some(g) => {
                        for a in &g.adapters {
                            ui.text(format!(
                                "适配器：{}  （{} MB 显存，luid {:#010x}:{:#010x}，{}）",
                                a.name, a.dedicated_mb, a.luid_high, a.luid_low, if a.is_discrete { "独显" } else { "核显/集成" }
                            ))
                            .text_sm()
                            .mono();
                        }
                        for w in &g.warnings {
                            ui.text(format!("提示：{w}")).text_sm().muted();
                        }
                        if let Some(e) = &g.error {
                            ui.text(format!("采样失败：{e}")).text_sm();
                        } else if g.activities.is_empty() {
                            ui.text("采样窗口内没有任何 GPU 引擎活动，也没有 ≥32 MiB 的专用显存占用。").text_sm();
                        } else {
                            for a in &g.activities {
                                let activity = if a.engines.is_empty() {
                                    "仅占显存（无引擎活动）".to_string()
                                } else {
                                    let eng: Vec<String> = a.engines.iter().take(3).map(|(k, v)| format!("{k} {:.1}%", v)).collect();
                                    format!("{} max {:.1}%", eng.join(" / "), a.max_pct)
                                };
                                let mut extra = String::new();
                                if a.dedicated_bytes > 0 {
                                    extra.push_str(&format!("  显存 {}", format_bytes(a.dedicated_bytes)));
                                }
                                if a.running_ms > 0.01 {
                                    extra.push_str(&format!("  活跃 {:.0} ms", a.running_ms));
                                }
                                ui.text(format!(
                                    "  pid {:<6} {:<22} {} {}{}",
                                    a.pid,
                                    a.process,
                                    if a.is_discrete { "【独显】" } else { "核显" },
                                    activity,
                                    extra
                                ))
                                .text_sm()
                                .mono();
                            }
                            ui.text(format!("（采样 {:.1} s，耗时 {:.0} ms；活跃时间来自 Running Time 窗口差额）", g.sample_seconds, g.elapsed_ms)).text_sm().muted();
                        }
                    }
                }
            });

                        }
                        7 => {
            // 卡片 3：初检明细（证明 300 ms 预算）
            ui.card().children(|ui| {
                ui.heading("初检明细（预算 300 ms）");
                for t in &timings {
                    ui.text(format!("{}：{:.2} ms — {}", t.name, t.ms, t.detail)).text_sm();
                }
                if let Some(cap) = &capture {
                    ui.text(format!(
                        "麦克风会话（后台，不计入首帧）：{:.2} ms — {} 个 capture 会话",
                        cap.ms,
                        cap.sessions.len()
                    ))
                    .text_sm();
                }
            });
                        }
                        _ => {}
                    }
                });
            });
        });
        self.active_tab = active_tab;

        // ---- 6) 动作（在闭包外做，避免 &mut self 冲突）----
        if cancel_scan_clicked {
            self.cancel_scan();
        }
        if let Some(p) = want_port {
            self.port_report = Some((p, ports::port_holders(p, None)));
            ui.request_repaint();
        }
        if want_gpu_refresh {
            let (tx, rx) = channel();
            let waker = ui.waker();
            std::thread::spawn(move || {
                let r = gpu::sample(2.0);
                let _ = tx.send(r);
                waker.wake();
            });
            self.gpu_rx = Some(rx);
            self.gpu = None;
            ui.request_repaint();
        }
        if want_vol_refresh {
            self.refresh_volumes(ui.waker());
            ui.request_repaint();
        }
        if let Some(serial) = want_usb_scan {
            let waker = ui.waker();
            self.start_scan(format!("vol:{serial}"), waker);
            ui.request_repaint();
        }
        if let Some(d) = ask_eject {
            self.eject_confirm = Some(d);
            ui.request_repaint();
        }
        if cancel_eject_prompt {
            self.eject_confirm = None;
            ui.request_repaint();
        }
        if let Some(d) = do_eject {
            self.eject_confirm = None;
            match usb::eject_volume(&d) {
                Ok(info) => {
                    self.last_action = Some(format!("已请求安全弹出 {}（设备 {}）", d, info.target_node().instance_id));
                    self.volumes.clear();
                    self.volume_loaded = false;
                }
                Err(e) => {
                    self.last_action = Some(format!("安全弹出失败：{e}"));
                }
            }
            ui.request_repaint();
        }
        if want_elev_scan {
            if let Some(rep) = self.scan_report.clone() {
                let waker = ui.waker();
                self.start_elevated("scan", &rep.target, waker);
                ui.request_repaint();
            }
        }
        if want_elev_power {
            let waker = ui.waker();
            self.start_elevated("power", "", waker);
            ui.request_repaint();
        }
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
            let mut got: Vec<QuickCheck> = Vec::new();
            while let Ok(c) = rx.try_recv() {
                got.push(c);
            }
            for c in got {
                self.push_sound_sample(sound_level(&c));
                self.merge_peaks(&c);
                self.check = Some(c);
            }
        }
        if let Some(rx) = &self.capture_rx {
            let mut latest: Option<CaptureCheck> = None;
            while let Ok(c) = rx.try_recv() {
                latest = Some(c);
            }
            if let Some(c) = latest {
                self.merge_session_peaks(&c.sessions);
                self.capture = Some(c);
            }
        }
        if let Some(rx) = &self.volume_rx {
            while let Ok(volumes) = rx.try_recv() {
                self.volumes = volumes;
                self.volume_loading = false;
                self.volume_loaded = true;
            }
        }
        if let Some(rx) = &self.gpu_rx {
            while let Ok(r) = rx.try_recv() {
                self.gpu = Some(r);
            }
        }
        if let Some(rx) = &self.power_rx {
            while let Ok(r) = rx.try_recv() {
                self.power = Some(r);
            }
        }
        self.drain_scan();
        self.drain_elev();
        if app.windows().is_empty() {
            app.quit();
        }
    }
}

// ---------------------------------------------------------------------------
// 无窗口命令行（自动化 / 回归用）：--scan <path> / --types
// ---------------------------------------------------------------------------

fn print_report(rep: &FindReport) {
    println!("提权   : {}", if elevate::is_elevated() { "是" } else { "否" });
    println!("目标   : {}", rep.target);
    println!("FileId : {}", rep.file_id);
    if rep.cancelled {
        println!("状态   : 已取消（子进程被 kill）");
    }
    if let Some(e) = &rep.error {
        println!("错误   : {e}");
        if rep.cancelled {
            println!("统计   : 候选 {} · 已扫到 {} 句柄 · {:.0} ms", rep.candidates, rep.candidates, rep.elapsed_ms);
        }
        return;
    }
    if rep.holders.is_empty() {
        println!("占用者 : （无）");
    } else {
        println!("占用者 :");
        println!("  {:<7} {:<24} {:<10} {:<10} {:<6} {:<4} {}", "PID", "Process", "Handle", "Access", "Source", "Kind", "ObjectName");
        for h in &rep.holders {
            let source = match h.source {
                handles::HolderSource::Handle => "handle",
                handles::HolderSource::RestartManager => "rm",
                handles::HolderSource::Both => "both",
            };
            let kind = match h.is_dir {
                Some(true) => "dir",
                Some(false) => "file",
                None => "-",
            };
            let handle = if h.source == handles::HolderSource::RestartManager { "-".to_string() } else { hex(h.handle) };
            let access = if h.source == handles::HolderSource::RestartManager { "-".to_string() } else { format!("{:#x}", h.access) };
            println!("  {:<7} {:<24} {:<10} {:<10} {:<6} {:<4} {}", h.pid, h.process, handle, access, source, kind, h.object_name);
        }
    }
    if rep.rm_checked {
        println!("RM     : 命中 {} 个进程（{:.0} ms，已与句柄深扫合并去重）", rep.rm_hits, rep.rm_ms);
    } else if let Some(e) = &rep.rm_error {
        println!("RM     : {e}");
    }
    println!(
        "统计   : 候选 {} · 占用者 {} · 打不开 {} · 复制失败 {} · 超时 {} · 熔断 {} 个 PID / 跳过 {} 句柄 · {:.0} ms",
        rep.candidates, rep.holders.len(), rep.open_failed, rep.dup_failed, rep.timeouts,
        rep.circuit_pids, rep.circuit_skipped, rep.elapsed_ms
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previous_scan_cannot_replace_current_result() {
        let mut app = Whothehell::default();
        app.scan_generation = 2;
        app.scan_pending = true;
        app.scan_tx.send(ScanEvent::Done(1, FindReport { target: "old".into(), ..Default::default() })).unwrap();
        app.drain_scan();
        assert!(app.scan_pending);
        assert!(app.scan_report.is_none());
        app.scan_tx.send(ScanEvent::Done(2, FindReport { target: "new".into(), ..Default::default() })).unwrap();
        app.drain_scan();
        assert_eq!(app.scan_report.as_ref().unwrap().target, "new");
        assert!(!app.scan_pending);
    }

    #[test]
    fn stale_elevated_result_cannot_replace_new_path() {
        let mut app = Whothehell::default();
        app.scan_generation = 4;
        app.elevate_pending = Some("scan".into());
        app.elev_tx.send(ElevMsg::Scan(3, FindReport { target: "previous".into(), ..Default::default() })).unwrap();
        app.drain_elev();
        assert!(app.scan_report.is_none());
        assert_eq!(app.elevate_pending.as_deref(), Some("scan"));
    }

    fn sample_session(muted: bool) -> Session {
        Session {
            endpoint: "Speakers".into(),
            pid: 42,
            process: "sample.exe".into(),
            active: true,
            state: "Active",
            muted,
            peak: 0.37,
            instance_id: "sample-session".into(),
            system_sounds: false,
        }
    }

    #[test]
    fn cancelled_deep_scan_keeps_restart_manager_partial() {
        let mut app = Whothehell::default();
        app.scan_generation = 7;
        app.scan_pending = true;
        let partial = FindReport {
            target: "D:/tmp/running.exe".into(),
            file_id: "id=1".into(),
            holders: vec![handles::Holder {
                pid: 123,
                process: "running.exe".into(),
                handle: 0,
                access: 0,
                object_name: "Restart Manager".into(),
                source: handles::HolderSource::RestartManager,
                is_dir: None,
            }],
            rm_checked: true,
            rm_hits: 1,
            rm_ms: 300.0,
            ..Default::default()
        };
        app.scan_tx.send(ScanEvent::Partial(7, partial)).unwrap();
        app.drain_scan();
        assert!(app.scan_pending);
        assert_eq!(app.scan_report.as_ref().unwrap().holders.len(), 1);

        let cancelled = FindReport {
            target: "D:/tmp/running.exe".into(),
            error: Some("已取消".into()),
            cancelled: true,
            ..Default::default()
        };
        app.scan_tx.send(ScanEvent::Done(7, cancelled)).unwrap();
        app.drain_scan();
        assert!(!app.scan_pending);
        let rep = app.scan_report.as_ref().unwrap();
        assert!(rep.cancelled);
        assert_eq!(rep.holders.len(), 1);
        assert_eq!(rep.holders[0].source, handles::HolderSource::RestartManager);
        assert_eq!(rep.file_id, "id=1");
        assert!(rep.rm_checked);
    }

    #[test]
    fn volume_results_are_grouped_by_file_dir_and_rm() {
        let mk = |pid: u32, process: &str, source, is_dir| handles::Holder {
            pid,
            process: process.into(),
            handle: pid as usize * 16,
            access: 0x100081,
            object_name: format!(r"\Device\HarddiskVolume14\{process}"),
            source,
            is_dir,
        };
        let rep = FindReport {
            target: "vol:1310785536".into(),
            holders: vec![
                mk(1, "explorer.exe", handles::HolderSource::Handle, Some(true)),
                mk(2, "arke.exe", handles::HolderSource::Handle, Some(true)),
                mk(3, "powershell.exe", handles::HolderSource::Both, Some(false)),
                mk(4, "game.exe", handles::HolderSource::RestartManager, None),
            ],
            ..Default::default()
        };
        let groups = holder_groups(&rep);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].1.len(), 1);
        assert_eq!(groups[0].1[0].process, "powershell.exe");
        assert_eq!(groups[1].1.len(), 2);
        assert_eq!(groups[2].1.len(), 1);
        assert_eq!(groups[2].1[0].process, "game.exe");

        let file_rep = FindReport {
            target: r"D:\tmp\a.txt".into(),
            holders: vec![mk(1, "explorer.exe", handles::HolderSource::Handle, Some(true))],
            ..Default::default()
        };
        let flat = holder_groups(&file_rep);
        assert_eq!(flat.len(), 1);
        assert_eq!(flat[0].0, "");
    }

    #[test]
    fn muted_session_vu_is_forced_to_zero() {
        let s = sample_session(false);
        let mut peaks = HashMap::new();
        peaks.insert(s.instance_id.clone(), 0.8);
        assert_eq!(display_peak(&peaks, &s), 0.8);
        assert_eq!(display_peak(&HashMap::new(), &s), 0.37);
        assert_eq!(display_peak(&peaks, &sample_session(true)), 0.0);
    }
}

fn main() -> Result<(), cpui::Error> {
    audio::com_init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("--elevated-worker") => {
            // 提权子进程（由 ShellExecuteW runas 拉起）：把结果按行协议写进 outfile
            let kind = args.get(1).map(|s| s.as_str()).unwrap_or("");
            let arg = args.get(2).cloned().unwrap_or_default();
            let out = args.get(3).cloned().unwrap_or_default();
            if out.is_empty() {
                eprintln!("用法：whothehell --elevated-worker <scan|power> <arg> <outfile>");
                return Ok(());
            }
            // 提权 worker 自己启用 SeDebugPrivilege（ShellExecuteW runas 的 token 里它是“已禁用”的，
            // 不启用就等于白提权 —— 实测「打不开」5780 vs 启用后的 ~2350）
            let _ = elevate::enable_debug_privilege();
            match kind {
                "scan" => {
                    // 高权限主进程只负责协调，真正可能阻塞的句柄探测仍在受 15s 上限
                    // 保护的子进程内完成；vol:<serial> 也由同一 worker 处理。
                    let cancel = AtomicBool::new(false);
                    let rep = handles::find_holders_subprocess(&arg, &cancel, &mut |_, _| {});
                    if let Err(e) = handles::write_wire_file(&rep, &out) {
                        eprintln!("写入提权扫描结果失败：{e}");
                    }
                }
                "power" => {
                    let p = power::report();
                    let result = format!("ELEVATED\t{}\n{}", if elevate::is_elevated() { 1 } else { 0 }, power::wire_text(&p));
                    if let Err(e) = elevate::write_result_file(&out, &result) {
                        eprintln!("写入提权电源结果失败：{e}");
                    }
                }
                "whoami" => {
                    // 诊断用：把提权 worker 的 token 权限/完整性级别写进 outfile
                    let mut txt = String::new();
                    if let Ok(o) = std::process::Command::new("whoami").args(["/priv"]).output() {
                        txt.push_str(&String::from_utf8_lossy(&o.stdout));
                    }
                    txt.push_str("---groups---
");
                    if let Ok(o) = std::process::Command::new("whoami").args(["/groups"]).output() {
                        txt.push_str(&String::from_utf8_lossy(&o.stdout));
                    }
                    if let Err(e) = elevate::write_result_file(&out, &txt) {
                        eprintln!("写入提权诊断结果失败：{e}");
                    }
                }
                _ => eprintln!("未知 worker 类型：{kind}"),
            }
            return Ok(());
        }
        Some("--elevated-scan") => {
            if let Some(p) = args.get(1) {
                let out = elevate::temp_outfile("scan");
                match elevate::run_elevated_worker("scan", p, &out) {
                    Ok(()) => match elevate::wait_for_outfile(&out, 90_000) {
                        Ok(text) => match elevate::verify_elevated_result(&text) {
                            Ok(()) => print_report(&handles::parse_wire_text(&text)),
                            Err(e) => eprintln!("提权扫描结果无效：{e}"),
                        },
                        Err(e) => println!("提权结果读取失败：{e}"),
                    },
                    Err(e) => println!("{e}"),
                }
            } else {
                eprintln!("用法：whothehell --elevated-scan <path>");
            }
            return Ok(());
        }
        Some("--elevated-whoami") => {
            let out = elevate::temp_outfile("whoami");
            match elevate::run_elevated_worker("whoami", "", &out) {
                Ok(()) => match elevate::wait_for_outfile(&out, 90_000) {
                    Ok(text) => println!("{text}"),
                    Err(e) => println!("{e}"),
                },
                Err(e) => println!("{e}"),
            }
            return Ok(());
        }
        Some("--elevated-power") => {
            let out = elevate::temp_outfile("power");
            match elevate::run_elevated_worker("power", "", &out) {
                Ok(()) => match elevate::wait_for_outfile(&out, 90_000) {
                    Ok(text) => match elevate::verify_elevated_result(&text) {
                        Ok(()) => {
                            let p = power::parse_wire_text(&text);
                        println!("elevated_power: requests={} timers={} denied={:?}", p.requests.len(), p.timers.len(), p.denied);
                        for r in &p.requests {
                            let kinds: Vec<String> = r.kinds.iter().map(|(k, n)| format!("{k}x{n}")).collect();
                            println!("  [{}] {}  {}", kinds.join(","), r.who, r.reason);
                        }
                        for t in &p.timers {
                            println!("  timer: {t}");
                        }
                        }
                        Err(e) => eprintln!("提权电源结果无效：{e}"),
                    }
                    Err(e) => println!("提权结果读取失败：{e}"),
                },
                Err(e) => println!("{e}"),
            }
            return Ok(());
        }
        Some("--scan-worker") => {
            if let Some(p) = args.get(1) {
                handles::run_scan_worker(p);
            }
            return Ok(());
        }
        Some("--gpu") => {
            let secs: f32 = args.get(1).and_then(|v| v.parse().ok()).unwrap_or(2.0);
            let r = gpu::sample(secs);
            println!("适配器（DXGI）:");
            for a in &r.adapters {
                println!("  {}  luid={:#010x}:{:#010x}  vram={} MB  vendor={:#06x}  {}", a.name, a.luid_high, a.luid_low, a.dedicated_mb, a.vendor_id, if a.is_discrete { "DISCRETE（独显）" } else { "integrated" });
            }
            if let Some(e) = &r.error {
                println!("错误: {e}");
            } else {
                for w in &r.warnings {
                    println!("提示: {w}");
                }
                println!("活动 / 显存占用（采样 {:.1} s，按活动优先、其次显存降序）:", r.sample_seconds);
                if r.activities.is_empty() {
                    println!("  （窗口内未采到任何 GPU 引擎活动，也没有 ≥32 MiB 的专用显存占用）");
                }
                for a in &r.activities {
                    let eng: Vec<String> = a.engines.iter().map(|(k, v)| format!("{k} {:.1}%", v)).collect();
                    let eng_txt = if eng.is_empty() { "仅显存（无引擎活动）".to_string() } else { eng.join(" / ") };
                    println!(
                        "  pid={:<6} {:<28} {:<36} {}  max {:.1}%  vram={:.1} MB  active={:.0} ms",
                        a.pid,
                        a.process,
                        a.adapter,
                        eng_txt,
                        a.max_pct,
                        a.dedicated_bytes as f64 / (1024.0 * 1024.0),
                        a.running_ms
                    );
                }
            }
            println!("耗时 {:.0} ms", r.elapsed_ms);
            return Ok(());
        }
        Some("--eject-info") => {
            if let Some(d) = args.get(1) {
                match usb::ejection_info(d) {
                    Ok(info) => {
                        println!("盘符 {}  device_number={}  target_devnode={}", info.drive, info.device_number, info.target_devnode);
                        for (role, n) in std::iter::once(("disk", &info.disk)).chain(info.ancestors.iter().map(|n| ("parent", n))) {
                            println!(
                                "  [{}] devnode={} id={} removable={} caps={:?} policy={:?}",
                                role, n.devnode, n.instance_id, n.removable, n.capabilities, n.removal_policy
                            );
                        }
                        if let Some(p) = info.removal_policy() {
                            println!("移除策略：{}（{}）", p, usb::policy_label(p));
                        }
                    }
                    Err(e) => eprintln!("查询失败：{e}"),
                }
            } else {
                eprintln!("用法：whothehell --eject-info <盘符，如 F>");
            }
            return Ok(());
        }
        Some("--eject") => {
            if let Some(d) = args.get(1) {
                match usb::eject_volume(d) {
                    Ok(info) => {
                        println!("已请求安全弹出 {}（目标节点 {}）", info.drive, info.target_node().instance_id);
                    }
                    Err(e) => {
                        eprintln!("安全弹出失败：{e}");
                        std::process::exit(1);
                    }
                }
            } else {
                eprintln!("用法：whothehell --eject <盘符，如 F>");
            }
            return Ok(());
        }
        Some("--volumes") => {
            for v in usb::volumes() {
                let policy = v
                    .removal_policy
                    .map(|p| format!(" policy={p}({})", usb::policy_label(p)))
                    .unwrap_or_default();
                println!(
                    "{}  {:<9} {:<6} {:<8} serial={:#010x}  bus={:?}{}  {}  {}",
                    v.drive, v.drive_type, v.file_system, v.label, v.serial, v.bus_type, policy, v.device_path,
                    if v.usb_bus { "<== USB 总线" } else if v.removable { "<== 可移动" } else { "" }
                );
            }
            return Ok(());
        }
        Some("--usb-scan") => {
            if let Some(d) = args.get(1) {
                match usb::volume_by_drive(d) {
                    None => println!("找不到盘符 {d} 对应的卷"),
                    Some(v) if v.serial == 0 => {
                        eprintln!("卷 {} 的卷序列号不可用，不能准确匹配句柄", v.drive);
                    }
                    Some(v) => {
                        println!(
                            "卷 {} · {} · {} · serial={:#010x} · {} · removable={}",
                            v.drive, v.drive_type, v.file_system, v.serial, v.device_path, v.removable
                        );
                        let target = format!("vol:{}", v.serial);
                        let cancel = AtomicBool::new(false);
                        let rep = handles::find_holders_subprocess(&target, &cancel, &mut |_, _| {});
                        print_report(&rep);
                    }
                }
            } else {
                eprintln!("用法：whothehell --usb-scan <盘符，如 E 或 E:>");
            }
            return Ok(());
        }
        Some("--scan") => {
            if let Some(p) = args.get(1) {
                // 与 GUI 同一条路：子进程隔离；--cancel-ms N 用于验证取消
                let cancel = Arc::new(AtomicBool::new(false));
                if let Some(pos) = args.iter().position(|a| a == "--cancel-ms") {
                    let ms: u64 = args.get(pos + 1).and_then(|v| v.parse().ok()).unwrap_or(0);
                    let c = cancel.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(ms));
                        c.store(true, Ordering::SeqCst);
                    });
                }
                let mut last = Instant::now();
                let rep = handles::find_holders_subprocess(p, &cancel, &mut |done, total| {
                    if last.elapsed() >= Duration::from_millis(400) {
                        println!("  …进度 {done}/{total}");
                        last = Instant::now();
                    }
                });
                print_report(&rep);
            } else {
                eprintln!("用法：whothehell --scan <path> [--cancel-ms N]");
            }
            return Ok(());
        }
        Some("--diagnose-pid-file") => {
            if let (Some(pid), Some(path)) = (args.get(1).and_then(|p| p.parse::<u32>().ok()), args.get(2)) {
                println!("{}", handles::diagnose_pid_file(pid, path));
            }
            return Ok(());
        }
        Some("--types") => {
            println!("{:?}", handles::type_index_info());
            return Ok(());
        }
        Some("--ports") => {
            if let Some(p) = args.get(1).and_then(|v| v.parse::<u16>().ok()) {
                let entries = ports::port_holders(p, None);
                if entries.is_empty() {
                    let hit = ports::reserved_for_port(p);
                    if hit.is_empty() {
                        println!("端口 {p}: 没有进程占用，也不在系统保留段");
                    } else {
                        for r in hit {
                            println!("端口 {p}: 没有进程占用，但在系统保留段 {}/{} {}-{} {}", r.proto, r.family, r.start, r.end, if r.system_managed { "(*)" } else { "" });
                        }
                    }
                } else {
                    for e in entries {
                        println!("{}/{} {}:{} {} pid={} {}", e.proto, e.family, e.local_ip, e.local_port, e.state, e.pid, e.process);
                    }
                }
            } else {
                eprintln!("用法：whothehell --ports <port>");
            }
            return Ok(());
        }
        Some("--excluded") => {
            for r in ports::excluded_ranges() {
                println!("{}/{} {}-{}{}", r.proto, r.family, r.start, r.end, if r.system_managed { "  *" } else { "" });
            }
            return Ok(());
        }
        Some("--probe") => {
            let c = quick_check();
            println!("首帧初检：{:.2} ms{}", c.total_ms, if c.over_budget { "（超过 300 ms 预算）" } else { "" });
            for t in &c.timings {
                println!("  {}：{:.2} ms — {}", t.name, t.ms, t.detail);
            }
            println!("  活动输出端点：{} · 输出会话：{}", c.endpoints_active, c.sessions.len());
            let cap = capture_check();
            println!("后台麦克风探测：{:.2} ms — {} 个 capture 会话", cap.ms, cap.sessions.len());
            for s in &cap.sessions {
                println!("  {:<7} {:<24} {:<9} peak={:.4}  {}", s.pid, s.process, s.state, s.peak, s.endpoint);
            }
            return Ok(());
        }
        Some("--capture") => {
            audio::com_init();
            let rows = audio::sessions(audio::eCapture);
            println!("capture（麦克风）会话 {} 个：", rows.len());
            for s in &rows {
                println!("  {:<7} {:<24} {:<9} peak={:.4}  {}", s.pid, s.process, s.state, s.peak, s.endpoint);
            }
            return Ok(());
        }
        Some("--power") => {
            let p = power::report();
            match power::wake_time_utc(p.last_wake_raw) {
                None => println!("last_wake: 0（自本次开机以来没有唤醒记录）"),
                Some((when, is_boot)) => println!(
                    "last_wake: {} (100ns) = {:.1}s -> {} ({})",
                    p.last_wake_raw,
                    p.last_wake_raw as f64 / 1e7,
                    when,
                    if is_boot { "= 开机时刻，即无唤醒记录" } else { "非开机时刻" }
                ),
            }
            println!("wake_sources: {}", if p.wake_sources.is_empty() { "无".to_string() } else { p.wake_sources.join(" ; ") });
            println!("wake_armed: {}", if p.wake_armed.is_empty() { "无".to_string() } else { p.wake_armed.join(" ; ") });
            if p.denied.iter().any(|d| d.contains("GetPowerRequestList")) {
                println!("power_requests: 需要管理员（STATUS_ACCESS_DENIED）");
            } else {
                println!("power_requests: {} 条有效 / 共 {} 条", p.requests.len(), p.requests_total_entries);
                for r in &p.requests {
                    let kinds: Vec<String> = r.kinds.iter().map(|(k, n)| format!("{k}x{n}")).collect();
                    println!("  [{}] {}  {}", kinds.join(","), r.who, r.reason);
                }
            }
            if p.denied.iter().any(|d| d.contains("WakeTimerList")) {
                println!("wake_timers: 需要管理员（STATUS_ACCESS_DENIED）");
            } else {
                println!("wake_timers: {}", if p.timers.is_empty() { "无".to_string() } else { p.timers.join(" ; ") });
            }
            println!("elapsed: {:.0} ms", p.elapsed_ms);
            return Ok(());
        }
        Some("--listening") => {
            for e in ports::listening().into_iter().take(60) {
                println!("{}/{} {}:{} {} pid={} {}", e.proto, e.family, e.local_ip, e.local_port, e.state, e.pid, e.process);
            }
            return Ok(());
        }
        _ => {}
    }
    // 位置参数 = 第一个既不是 --flag、也不是 --flag 的取值的参数
    let mut initial_target: Option<String> = None;
    let mut skip_next = false;
    for a in &args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if a == "--port" || a == "--cancel-ms" || a == "--scan" || a == "--scan-worker" {
            skip_next = true;
            continue;
        }
        if a.starts_with("--") {
            continue;
        }
        initial_target = Some(a.clone());
        break;
    }
    let options = Options {
        title: "Whothehell · 谁干的".into(),
        size: (860.0, 760.0),
        min_size: Some((640.0, 420.0)),
        centered: true,
        ..Options::default()
    };
    let mut app = Whothehell::default();
    app.initial_scan_target = initial_target;
    if let Some(pos) = args.iter().position(|a| a == "--port") {
        app.initial_port = args.get(pos + 1).and_then(|v| v.parse().ok());
    }
    cpui::run(options, app)
}
