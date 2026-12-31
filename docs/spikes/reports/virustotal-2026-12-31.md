# VirusTotal 发布候选扫描（2026-12-31）

## 被测文件

- 路径：`dist/whodunit.exe`
- SHA-256：`19de656dedf38a6a2cde59b92f0be22feeb3c31001a49fe82c319d6089da56b5`
- 大小：5,280,768 字节
- 类型：PE32+ console x86-64，Rust Windows 64-bit executable（trid）
- VirusTotal：https://www.virustotal.com/gui/file/19de656dedf38a6a2cde59b92f0be22feeb3c31001a49fe82c319d6089da56b5

## 结果：未通过发布门禁（2 / 74 报毒）

| 统计 | 数量 |
|---|---:|
| malicious | 2 |
| suspicious | 0 |
| undetected | 68 |
| harmless | 0 |
| timeout / failure | 0 |
| type-unsupported | 4 |

报毒引擎：

| 引擎 | 版本 / 特征更新时间 | 方法 | 结果 |
|---|---|---|---|
| Microsoft | 1.26110 / 20261231 | blacklist | `Trojan:Win32/Wacatac.B!ml` |
| APEX（SecureAge） | 6.859 / 20261228 | blacklist | `Malicious` |

同文件本机 Defender 自定义扫描（`MpCmdRun -ScanType 3 -File ... -DisableRemediation`）返回 `found no threats`。

## 对照：旧版本构建

文件：`spikes/win10-kit/bin/whodunit.exe`（2026-12-27，sha256 `34011af3f291a0acad2125a9e0288a0ca8337cfefdf7b59f49728cd2ced092b0`）

- VirusTotal：1 / 74 报毒，仅 Microsoft `Trojan:Win32/Wacatac.B!ml`；69 undetected、4 type-unsupported。
- 说明 Microsoft 的 Wacatac 判定在本次新功能之前就存在，属于典型的未签名 Rust 可执行文件 ML 泛化误报（Wacatac.B!ml 在 Rust/Go/Tauri 社区有大量同类误报记录）。
- APEX 仅在当前版本出现（旧版未报）；可能与新加入的 SetupAPI/CM 设备弹出、NtQuery 等原生 API 组合有关，不能据此认为真实恶意行为。

## 结论与处理

- 本项目无加壳、无混淆、无自解压、无驱动/注入、零联网、全开源；本机 Defender 不报，仅 VT 的 ML/黑名单引擎报，**高度疑似误报**。
- 但按发布门禁“至少 2 家在线引擎 0 误报 / Defender + 在线引擎 0 误报”，**当前版本不能直接发布**。
- 需要：
  1. 向 Microsoft Security Intelligence 提交误报申诉（附 SHA-256、GitHub 源码链接）；
  2. 向 SecureAge（APEX）提交误报（或其网站 false-positive 表单 / VirusTotal 误报反馈入口）；
  3. 完成 SignPath 签名后用签名构建复扫；如签名后仍被 ML 误报，再次提交；保留每次 VT 报告截图/链接。
- 复扫通过后更新本报告并解除门禁。

## 误报申诉信息（可直接复制）

- File name: `whodunit.exe`
- SHA-256: `19de656dedf38a6a2cde59b92f0be22feeb3c31001a49fe82c319d6089da56b5`
- Detection: Microsoft `Trojan:Win32/Wacatac.B!ml`; SecureAge APEX `Malicious`
- Product: Whodunit（谁干的）— 开源 MIT Windows 诊断小工具，用于查找占用文件/U 盘的进程、端口、电源请求、音频会话与 GPU 活动。
- Source: https://github.com/z4none/Whodunit
- 说明：Rust 静态链接小工具，零常驻/零联网/零驱动/零注入/无加壳无混淆；本机 Defender 自定义扫描 0 检出；疑似 ML 启发式误报，请复核并解除。
- Microsoft 提交入口：https://www.microsoft.com/en-us/wdsi/filesubmission
- SecureAge 误报表单：https://www.secureage.com/jet-popup/false-positive-submission
- VirusTotal 误报反馈：https://www.virustotal.com/gui/contact-us/false-positive
