//! 「打开即自动初检」（Q5 已拍板）——只跑**廉价**探针，总预算 300 ms。
//!
//! 现在接入 2 个廉价探针（都是音频，毫秒级）：
//! - `端点`：活动 render 端点数量
//! - `谁在发声`：当前有会话的程序（Active/静音/峰值）
//!
//! 「昂贵」探针（句柄深扫，3.8–4.7 s）**不进初检**，等用户给目标（拖文件进来）才跑 —— 见 docs/spikes/handle-scan.md。

use std::time::Instant;

use crate::audio;

#[derive(Clone, Debug)]
pub struct ProbeTiming {
    pub name: &'static str,
    pub ms: f64,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct QuickCheck {
    pub total_ms: f64,
    pub endpoints_active: usize,
    pub sessions: Vec<audio::Session>,
    /// 麦克风（capture）会话：Active + peak>0 才算「有人在用麦」（PID 0 的系统声音仍是占位）
    pub capture_sessions: Vec<audio::Session>,
    pub timings: Vec<ProbeTiming>,
    pub over_budget: bool,
}

/// 初检总预算（ms）——plan 里写的 300 ms 红线
pub const BUDGET_MS: f64 = 300.0;

/// 同步执行一次初检。UI 在窗口第一帧前调用（保证“打开即有答案”）。
pub fn quick_check() -> QuickCheck {
    audio::com_init();
    let t_all = Instant::now();
    let mut timings = Vec::new();

    let t0 = Instant::now();
    let eps = audio::endpoints(audio::eRender, false);
    let ep_active = eps.len();
    timings.push(ProbeTiming {
        name: "音频端点",
        ms: t0.elapsed().as_secs_f64() * 1000.0,
        detail: format!("{ep_active} 个活动输出端点"),
    });

    let t1 = Instant::now();
    let sessions = audio::sessions(audio::eRender);
    timings.push(ProbeTiming {
        name: "谁在发声",
        ms: t1.elapsed().as_secs_f64() * 1000.0,
        detail: format!("{} 个会话", sessions.len()),
    });

    let t2 = Instant::now();
    let capture_sessions = audio::sessions(audio::eCapture);
    timings.push(ProbeTiming {
        name: "麦克风会话",
        ms: t2.elapsed().as_secs_f64() * 1000.0,
        detail: format!("{} 个 capture 会话", capture_sessions.len()),
    });

    let total_ms = t_all.elapsed().as_secs_f64() * 1000.0;
    QuickCheck {
        total_ms,
        endpoints_active: ep_active,
        sessions,
        capture_sessions,
        timings,
        over_budget: total_ms > BUDGET_MS,
    }
}
