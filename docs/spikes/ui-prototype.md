# UI 原型（CPUI）—「打开即自动初检」跑通记录

> 日期：2026-12-26 ｜ 机器：Win11 26300 ｜ 框架：**CPUI 0.4.3**（Q3 已拍板改用 CPUI，见 plan D8）
> 代码：`crates/core`（UI 无关探测层）+ `crates/ui`（CPUI 应用），workspace 根 `Cargo.toml`
> 截图：`docs/spikes/img/ui-prototype.png`

![原型截图](img/ui-prototype.png)

## 1. 已跑通的东西

| 项 | 状态 | 实测 |
|---|---|---|
| **打开即自动初检**（Q5） | ✅ 第一帧之前同步跑完，窗口出现即有答案 | 初检 **20–27 ms**（预算 300 ms）；**窗口出现 302–362 ms**（含 PowerShell `Start-Process` 开销） |
| 「谁在发声」（M5，V0.1 亮点） | ✅ 列出全部活动输出端点上的会话：进程 / PID / 状态 / 端点 / 平滑峰值条 / **每会话静音按钮** | 无播放时 3–5 个 Inactive 会话；chrome 出声时 Active 且峰值 0.37–0.63 |
| 静音 / 取消静音 | ✅ `ISimpleAudioVolume::SetMute`，按 `GetMute` 确认；文案已按实测写（“峰值不归零，以按钮为准”） | 点一下立刻重跑初检并刷新 |
| 后台刷新 | ✅ 线程每 ~0.7 s 跑一次初检，`Waker` 唤醒重绘（CPUI 的跨线程刷新方式） | — |
| 中文渲染 | ✅ 标题/正文/按钮中文全部正常（CPU 光栅 + 系统字体） | 见截图 |
| 拖放文件 | ✅ `ui.dropped_files()` 能拿到路径并列出（Phase 1 接句柄深扫） | 只显示路径，未扫描 |
| `PID 0` 系统声音 | ✅ 如实显示「系统声音（归因不到进程）」 | 与 Spike D 结论一致 |
| 内存 | ✅ | **WorkingSet 28.0–28.7 MB / Private 6.0–6.5 MB**（含音频会话 + 轮询线程） |
| exe 体积 | — | **5.08 MB**（CPUI 4.0 MB + core + windows-rs 音频特性） |

## 2. 代码结构（UI 与探测解耦）

```
Cargo.toml                workspace（crates/core, crates/ui）
crates/core/
  src/process.rs          Toolhelp 进程名快照（免提权）
  src/audio.rs            WASAPI：端点 / 会话 / 峰值 / SetMute（Spike D 的结论已写进注释）
  src/probe.rs            初检（2 个廉价探针，总预算 BUDGET_MS = 300.0）
crates/ui/
  src/main.rs             CPUI App：初检 → 卡片；后台刷新；静音；拖放占位
```

- **换 UI 框架只动 `crates/ui`**：`core` 不依赖任何 UI 类型。
- “昂贵探针”（句柄深扫 3.8–4.7 s）**不进初检**，留给用户给目标（拖文件）后才跑 —— 这是保住 300 ms 预算的关键。

## 3. 已知限制 / 下一步

- **句柄深扫（M1）还没接进来**：拖入文件目前只显示路径。下一步把 `spikes/spike0` 的 `handlescan` 逻辑收进 `crates/core::handles`（子进程隔离 + 50 ms 超时 + 按 PID 熔断），UI 上加“分析中”进度与预算提示。
- 峰值只是 0..1 原始值，还没映射到 0–100% 刻度；静音后按实测由 UI 把条压灰（当前由 `GetMute` 文案体现）。
- 多输出设备（HDMI/蓝牙）**同时**有会话的场景还没插设备测；麦克风（capture）会话未接进 UI。
- 未引 i18n（CPUI 自带 `set_language`/locale 能力，后续接双语）。
- 未做 `cpui::Options::icon`、安装/单文件打包、代码签名。
- `crates/ui` 目前用默认主题（深色）；CPUI 的深浅色切换与 125%/150% DPI 也需要在真机上验一遍。

## 4. 复现

```bash
cmd.exe /c "cd /d D:\Side\whodunit && C:\Users\zi\.cargo\bin\cargo.exe build --release"
# 启动 + 量内存/启动耗时 + 自动截图（PrintWindow）
powershell -NoProfile -ExecutionPolicy Bypass -File spikes\samples\run-ui-prototype.ps1
# 或直接跑
target\release\whodunit.exe
```
