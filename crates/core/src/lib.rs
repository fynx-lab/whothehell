//! Whothehell 的 **UI 无关探测层**。
//!
//! 设计原则（见 docs/plan.md）：
//! - UI 框架可以换（当前 CPUI），探测逻辑不动；
//! - 默认免提权，拿不到就不编造；
//! - 每个探针自己报耗时，供“打开即自动初检 300 ms 预算”做门禁。
//!
//! 当前已接入：
//! - [`audio`] — M5「谁在发声」（WASAPI，免管理员，见 docs/spikes/audio.md）
//! - [`process`] — 进程名快照（Toolhelp）

pub mod audio;
pub mod elevate;
pub mod gpu;
pub mod handles;
pub mod ports;
pub mod power;
pub mod probe;
pub mod usb;
pub mod process;
