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

---

## 5. M1「谁占着这个文件 / 文件夹」已接入（2026-12-27）

![M1 结果截图](img/ui-scan-result.png)

扫描中（子进程隔离 + 进度 + 取消）：

![M1 扫描中](img/ui-scan-pending.png)

`spikes/spike0/src/bin/handlescan.rs` 的验证过的逻辑已移植到 `crates/core/src/handles.rs`（`find_holders(path)`），并接进 GUI：

- **入口**：把文件/文件夹**拖进窗口**；或在卡片里的输入框粘路径 → 点「分析」；启动时可以 `whodunit.exe <path>` 直接自动扫。
- **子进程隔离（plan D5，2026-12-27 起）**：深扫跑在 `whodunit.exe --scan-worker <path>` 子进程里，父进程读它的行协议（`PROGRESS` / `HOLDER` / `TIMEOUT` / `STATS`）；**可取消**（取消按钮 → kill 子进程，0.66 s 内返回）、**带进度**（每 1000 个句柄报一次：`已等 1.8 s，进度 58%：197000/337375 句柄`）、**崩溃不传染**；完成后 `Waker` 唤醒重绘。
- **结果卡片**：目标路径 + FileId；占用者表（PID / 进程 / 句柄 / 访问掩码 / `\Device\…` 对象名）；统计行（候选 / 命中 / 打不开的进程 / 复制失败 / 超时 / 熔断 PID / 跳过句柄 / 耗时）。
- **两条诚实提示**（自动根据统计出现）：
  - `open_failed > 0` → 「结果可能不全：有句柄属于当前权限打不开的进程 —— 以管理员重跑可看到更多」
  - `timeouts > 0` → 「有 N 个阻塞型句柄被放弃、并熔断了 K 个 PID（这些进程的剩余句柄未检查）」，并列出前 5 个样本（句柄 + 访问掩码）
- **无窗口命令行**（自动化/回归用）：
  - `whodunit.exe --scan <path>` → 同样内容的文本报告（走同一条子进程路径；`--cancel-ms N` 可验证取消）
  - `whodunit.exe --scan-worker <path>` → 子进程侧行协议（`TARGET`/`FILEID`/`ERROR`/`HOLDER`/`TIMEOUT`/`STATS` + `PROGRESS`）
  - `whodunit.exe --types` → `TypeIndexInfo { types, file_index, handles_total }`（本机 Win11：73 / 42 / ~33 万）

### 实测（Win11 26300，未提权，发布版）

| 项 | 值 |
|---|---|
| `--scan` 单个文件（写锁样本） | **4.16–4.46 s**（子进程版 4.30–4.46 s）；命中 1（`powershell.exe` handle `0x9a8` access `0x12019f`） |
| 取消（`--cancel-ms 600`） | **0.66 s** 返回「已取消（子进程被 kill）」 |
| 候选 File 句柄 | 26 197（比 handlescan 的 ~22 k 略多，因为这次机器上多跑了一个终端/VM） |
| 打不开的进程句柄 | 6 568 → UI 自动打出「结果可能不全」提示 |
| 阻塞超时 / 熔断 | 74 次 / 74 个 PID，跳过 1 630 句柄（TGitCache、msedgewebview2、chrome、herdr-core、OpenConsole、pwsh、Proxifier …） |
| 目录扫（无占用） | 耗时 4.16 s，命中 0（正常） |
| 不存在的路径 | 立即报错：`打不开目标（GetLastError=2）`，不会卡 4 s |
| 深扫同时 GUI 内存 | WorkingSet **30.7 MB** / Private **8.4 MB**（初检后 28.0 / 6.1 → 深扫期间只多 ~3 MB） |
| 窗口出现 | 449 ms |

### 还没做的（M1 剩余）

- ~~子进程隔离（plan D5）~~ ✅ 已做（见上）；~~进度~~ / ~~取消~~ ✅ 已做。
- **拖入即扫只取了第一个文件**（多选拖入时其余只列路径，不排队扫）。
- `open_failed` 的**具体进程名单**（哪些进程打不开）还没列出，只给了数量。
- 还没做“以管理员重扫”按钮（需提权流程）。
- 子进程还没加**整体超时**（现在靠取消按钮 + 50 ms 探针超时；若子进程整个挂死，父进程循环会一直等 —— 下一步加 15 s 硬上限自动 kill）。

