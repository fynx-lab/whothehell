//! 「打开即自动初检」（Q5 已拍板）——只跑**廉价**探针，总预算 300 ms。
//!
//! 首帧前同步只跑「输出侧」探针（通常 20–30 ms）：
//! - `端点`：活动 render 端点数量
//! - `谁在发声`：当前有 render 会话的程序（Active/静音/峰值）
//!
//! 麦克风（capture）枚举会额外初始化音频栈，约 50 ms；它由 UI 在首帧后放到后台线程探测，
//! 不拖慢「打开即初检」；结果出来后再更新麦克风区。
//!
//! 「昂贵」探针（句柄深扫，6.5 s 左右）**不进初检**，等用户给目标（拖文件进来）才跑 —— 见 docs/spikes/handle-scan.md。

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
    pub timings: Vec<ProbeTiming>,
    pub over_budget: bool,
}

/// 麦克风（capture）会话的独立后台探测结果：不计入首帧初检耗时。
#[derive(Clone, Debug)]
pub struct CaptureCheck {
    pub sessions: Vec<audio::Session>,
    pub ms: f64,
    pub over_budget: bool,
}

/// 初检总预算（ms）——plan 里写的 300 ms 红线
pub const BUDGET_MS: f64 = 300.0;

/// 首帧前同步执行：只做输出（render）侧廉价探针。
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

    let total_ms = t_all.elapsed().as_secs_f64() * 1000.0;
    QuickCheck {
        total_ms,
        endpoints_active: ep_active,
        sessions,
        timings,
        over_budget: total_ms > BUDGET_MS,
    }
}

/// 后台执行：枚举麦克风（capture）会话。不要放在首帧前同步路径里。
pub fn capture_check() -> CaptureCheck {
    audio::com_init();
    let t = Instant::now();
    let sessions = audio::sessions(audio::eCapture);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    CaptureCheck {
        sessions,
        ms,
        over_budget: ms > BUDGET_MS,
    }
}
