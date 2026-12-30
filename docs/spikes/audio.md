# Spike D — 音频会话（M5「谁在发声」）验证报告（Phase 0）

> 状态：**部分通过（非提权；核心链路可用，2 条验收假设被实测推翻/修正；多活动输出端点、麦克风实时占用未测；Win10 19044 已验证可枚举）**
> 日期：2026-12-26 ｜ 机器：`ZI-MSI`，Windows 11 **10.0.26300.10251**，**全程非管理员**
> 工具：`spikes/spike0/src/bin/audioscan.rs`（Rust + `windows` 0.62 crate；WASAPI）
> 样本：`s09-audio-play.ps1`（循环播放合成 440 Hz 正弦波，`SoundPlayer.PlayLooping`）
> 编排：`spikes/samples/run-spike-d.sh`、`run-spike-d-expired.sh`

---

## 1. 结论（可直接拿去用的）

| 问题 | 实测结论 |
|---|---|
| 免管理员？ | ✅ **全程非提权**跑通：端点枚举、会话枚举、峰值、静音设置 |
| 能列出所有输出端点并区分状态？ | ✅ 本机 **22 个 render 端点**：`ACTIVE` 2（Speakers (Realtek) ★默认、Speakers (ToDesk Virtual Audio)）、`UNPLUGGED` 3（含 Redmi Buds 3 蓝牙耳机、thinkplus-LP40pro）、`DISABLED` 2（Nahimic）、其余 `NOTPRESENT`。**必须枚举全部端点**这条是对的（只查默认设备会漏掉 ToDesk 虚拟声卡） |
| 会话能正确区分状态？ | ✅ `Active`（chrome.exe 峰值 0.37–0.63；S9 powershell 0.3662）/ `Inactive`（herdr-app.exe、RtkUWP.exe，峰值 0.0000，不发声）/ `Expired` 实际没观测到（见下） |
| 能归因到进程？ | ✅ `IAudioSessionControl2::GetProcessId` 给出 PID（chrome 24200、powershell 71188…），配 Toolhelp 进程名 |
| 一键静音可用？ | ✅ `ISimpleAudioVolume::SetMute(true)` 生效（`GetMute` 立刻变 true；会话状态仍是 Active） |
| **静音后 `GetPeakValue` 归零？** | ❌ **不会**！静音前后均为 0.3662（20 次采样最大值不变）。**推翻 02 号文档 F5 的验收假设** |
| Capture（麦克风）能枚举吗？ | ✅ 15 个 capture 端点、可列会话（本机空闲时只有 2 个「系统声音」Inactive）；**真实麦克风占用需要带麦的 app（Teams / 微信通话）才能验** |
| 会话消失行为 | 强杀播放进程后 3 s 内会话直接消失（`Expired` 计数 = 0）→ 不必依赖 Expired 做清理，但**别把历史残留当正在发声** |

### 1.1 被推翻/修正的两条

1. **「一键静音后 VU 条归零」不能靠 `GetPeakValue` 实现。**
   WASAPI 的电平表是**音量/静音之前**的流电平。静音后 `GetPeakValue` 仍是 0.3662（实测 20 次采样一致），`GetMute` 才是 true。
   → **UI 必须这样写**：VU 条直接显示时读 `GetPeakValue`；**静音时由 UI 主动把条压到 0（或灰掉）并以 `GetMute` 为准**，不能等 API 自己归零。文档 F5 的验收表需要改（见 §5）。
2. **`PID 0` 的「系统声音」会话也可能 Active 且有峰值**（实测 `系统声音 Active Peak=0.0876`）。
   这类会话（winmm / `PlaySound` 等非 session-aware 路径）**归因不到进程**。→ 文案不要写“Windows 提示音”，要写“系统声音（无法归因到具体程序）”。

---

## 2. 实测输出样例

```
== render(输出) 会话（活动端点） ==
  PID     Process                  State     Mute      Peak  Endpoint                     InstanceId(后10)
  0       系统声音                     Inactive  -       0.0000  Speakers (ToDesk Virtual Audio) …87B2}|1%b#
  0       系统声音                     Active    -       0.0876  Speakers (Realtek(R) Audio)  …87B2}|1%b#
  30404   RtkUWP.exe               Inactive  -       0.0000  Speakers (Realtek(R) Audio)  …077C}|1%b#
  21416   herdr-app.exe            Inactive  -       0.0000  Speakers (Realtek(R) Audio)  …}|1%b21416
  24200   chrome.exe               Active    -       0.3733  Speakers (Realtek(R) Audio)  …}|1%b24200
  Active=2 Inactive=3 Expired=0 静音会话=0
```

- `InstanceId` 尾部形如 `}|1%b<pid>`：**稳定去重键建议用 `GetSessionInstanceIdentifier`**（含 PID 与会话序号），不要把 PID 当唯一键（同进程多会话）。
- 真实场景里本机当时 **chrome.exe 正在出声（0.37–0.63）** —— 一次现成的「谁在发声」正例：不用任何样本就定位到浏览器。

### 2.1 静音实验（S9 样本，`run-spike-d.sh`）

| 步骤 | 结果 |
|---|---|
| 起 S9（powershell 71188 循环播 440Hz） | 会话 `Active`，Peak `0.3662` |
| `audioscan mute 71188 on` | `GetMute = true`（会话仍 Active） |
| 静音后 2 s 采样（20 次） | **MaxPeak 仍 0.3662**（未归零）→ 见 §1.1 |
| `audioscan mute 71188 off` | `GetMute = false`，Peak 恢复 0.3662 |
| `taskkill /f` 杀进程 | 3 s 后该会话消失，`Expired=0` |

---

## 3. 实现备注（给写产品代码的人）

- 路径：`CoCreateInstance(MMDeviceEnumerator)` → `EnumAudioEndpoints(eRender/eCapture, DEVICE_STATE_ACTIVE)` → 逐端点 `Activate(IAudioSessionManager2)` → `GetSessionEnumerator` → 每会话：
  `IAudioSessionControl::GetState`、`cast::<IAudioSessionControl2>().GetProcessId()`、`cast::<ISimpleAudioVolume>().GetMute()/SetMute()`、`cast::<IAudioMeterInformation>().GetPeakValue()`。
- **`windows` 0.62 crate 的坑（编译期就会撞）**：
  - 枚举常量是**模块级 const** 不是关联常量：`eRender`/`eCapture`/`eConsole`/`DEVICE_STATE_ACTIVE`/`AudioSessionStateActive`…（`EDataFlow::eRender` 不存在）；
  - `IAudioMeterInformation` 在 **`Win32::Media::Audio::Endpoints`** 下，要开 feature **`Win32_Media_Audio_Endpoints`**；
  - `PROPVARIANT` 的字段被 **`Win32_System_Variant`** feature 闸着（不开的话字段不存在），且 `PROPVARIANT` **没有 `to_string()`** → 友好名要自己解 `VT_LPWSTR(31)` / `VT_BSTR(8)`；
  - `ISimpleAudioVolume::SetMute(bmute: bool, *const GUID)` 第二参是裸指针（传 `null()`），不是 `Option`。
- 友好名：`device.OpenPropertyStore(STGM_READ)` → `GetValue(&PKEY_Device_FriendlyName)`（feature `Win32_UI_Shell_PropertiesSystem` + `Win32_Devices_FunctionDiscovery`）。
- `DEVICE_STATE_ACTIVE` 只给「可用端点」；想展示“未插入/被禁用”的端点要传 `DEVICE_STATE(0x0F)` 再自己按状态显示（本机 22 个 render 里只有 2 个 ACTIVE）。
- 采样节奏：`GetPeakValue` 是瞬时值 → 做 100 ms 轮询取 max（`--watch`），直接用单次读数会闪 0。
- 一个 PID 多个会话：按 `(pid, endpoint, instance_id)` 分组；静音粒度用 `ISimpleAudioVolume`（每会话），不动系统音量。

---

## 4. 还没做的（退出条件未满足部分）

- [x] **多活动输出并存（2026-12-27 用户实测通过）**：插上耳机后活动 render 端点从 2 个变成 **3 个**（Speakers (ToDesk Virtual Audio) / Speakers (Realtek) / **Headphones (Realtek)**）；**切换输出设备时能检测到切换**（会话跟着新端点走）。→ 对应需求“枚举所有活动 render 端点”达成。
- [x] **麦克风实时占用（2026-12-28 用户实测通过）**：用 `spikes/samples/mic-test.html`（getUserMedia + 电平条）开麦后，
  「麦克风（capture）会话」区从「系统声音占位」变成出现**浏览器的 capture 会话（Active + 峰值 > 0）**；
  同页的 440Hz 测试音也在输出会话里出现 Active 会话且峰值 > 0（一键静音可验 `GetMute`）；点停止后回到系统声音占位。
  → capture 会话（`audio::sessions(eCapture)`）可用于「谁在用麦」。
- [x] **静音后 VU 视觉归零（2026-12-30）**：UI 以 `GetMute` 为准，在渲染会话静音时强制 VU 条为 0 并显示「已静音」；单元测试 `muted_session_vu_is_forced_to_zero` 覆盖。
- [x] **音频归因性能（2026-12-30）**：`audio::sessions` 按会话 PID 定向查询名（`process::name_for_pid`），不再每次刷新扫整机进程表；失败时才惰性回退 Toolhelp。初检首帧从约 71 ms 降到约 10 ms，详见 `ui-prototype.md` §16。
- [ ] **同进程多会话**（浏览器多标签页/多播放器窗口）未构造：需要浏览器同时放两路音频。
- [ ] **独占模式（WASAPI exclusive）**：按文档边界，V0.1 不承诺检测（实测也没做）。
- [ ] 音量条/峰值刻度映射（真实听感的 0–100%）未做，只有原始 0..1。
- [ ] 未测 Win10 19045 基线。

---

## 5. 需要回写的文档修正（待你点头我就改）

1. `docs/research/02-winapi-feasibility.md` F5 的验收行「一键静音后 `GetPeakValue` 归零」→ 实测**不归零**，应改为「静音后 `GetMute=true`；VU 视觉归零由 UI 基于 `GetMute` 处理」。
2. 同处补一条：「`PID 0` 系统声音会话可能 Active 且有峰值，归因不到进程」。
3. `docs/research/02-winapi-feasibility.md` F1 的两处（只读打开 RM 也命中、`FileIdInfo` 也会阻塞）—— 同属上一轮 Spike A 的勘误，一并回写。
4. `docs/plan.md` M4 电源的「免提权」承诺按 Spike B 实测（`GetPowerRequestList`/`WakeTimerList` 要管理员）修正。

---

## 6. 复现

```bash
cmd.exe /c "cd /d D:\Side\whodunit\spikes\spike0 && C:\Users\zi\.cargo\bin\cargo.exe build --release"
spikes\spike0\target\release\audioscan.exe devices
spikes\spike0\target\release\audioscan.exe sessions [--watch 2000]
spikes\spike0\target\release\audioscan.exe capture
spikes\spike0\target\release\audioscan.exe mute <pid> on|off
bash spikes/samples/run-spike-d.sh          # 起 S9 播放样本 → 采样 → 静音 → 归零验证 → 取消静音
bash spikes/samples/run-spike-d-expired.sh  # 强杀播放进程后的会话消失行为
```
