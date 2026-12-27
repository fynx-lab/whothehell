# 技术栈 / 体积性能 / 签名 / 杀软风险 / 分发渠道

> 证据等级同前。凡来自第三方基准的数字都标了来源，且**不当作跨机器绝对排名**（原基准作者自己也这么写）。

---

## 一、Windows 原生 GUI 栈：第三方实测数据

### 1.1 数据源 A：`qiu7824/zsui` 的 Windows 性能矩阵（Win11 26200，Rust 1.94，5 次启动/6 次内存采样）

同档位横向对比（**"Full Native App" 档**，最接近我们的复杂度；单位：MiB / ms）：

| 框架 | 二进制 | 首次帧 | 暖启动首帧 | 页面 RSS | 峰值 RSS | Private RSS | 空闲 CPU | 重绘 CPU |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| ZSUI（Win32 自绘 + DirectWrite） | 1.27 | 77 | 65 | 18.23 | 18.38 | 4.94 | 0.227% | 0.028% |
| Iced | 4.09 | 115 | 101 | 21.00 | 21.00 | 6.72 | 0% | 0.456% |
| **Slint** | **9.84** | **118** | **70** | **24.69** | **24.70** | **5.89** | **0%** | **0.228%** |
| eframe/egui | 5.63 | 594 | 553 | 100.32 | 112.35 | 70.83 | 0% | 6.726% |
| Tauri 2 / WebView2 | 2.65* | 899 | 421 | 347.27 | 363.90 | 82.31 | 0.051% | 0.973% |

`*` Tauri 的二进制不含系统安装的 WebView2 运行时；其内存包含完整 WebView2 进程树（1 应用进程 + 6 子进程）。该文件明确记录：Windows 无 PSS 等价量，所以只给 RSS / Private RSS。

### 1.2 数据源 B：`aufkrawall/taskman` 的 BENCHMARKS（Win11 5700X，最小代表性应用，best-of-5）

| 框架 / 后端 | 二进制 | 进程启动→可见窗口 | 工作集 |
|---|---:|---:|---:|
| egui 0.36 + glow(OpenGL) | 6.1 MB | 277–286 ms | ~12 MB |
| egui 0.36 + wgpu | 12.3 MB | 279–296 ms | ~14 MB |
| iced 0.14 + wgpu | 9.5 MB | 273–285 ms | ~14 MB |
| **slint 1.17 + femtovg** | **10.9 MB** | **277–286 ms** | **~13 MB** |

该文件的两条重要结论：
- **启动时间"打平手"**：所有原生 GPU 后端都在 ~275–320 ms 出窗，瓶颈在进程启动与驱动初始化，不在框架选择；
- **Slint 的代价是编译时间**（release 构建约 2 m 45 s，egui 约 22 s）。

### 1.3 两份数据的矛盾点（必须写清楚，不然会误导决策）

- 同样"空窗口/小页面"，taskman 测得 egui 工作集约 **12–17 MB**，zsui 测得 egui **页面 RSS 约 100 MB**。差异来自基准实现（字体/布局/渲染后端配置）、采样方式与页面复杂度。
- **因此：不要拿第三方数字互相排名，只拿它排除量级明显不合格者，最终数字用自己的 Phase 0 spike 在目标机上测。**

### 1.4 可以由两份数据共同支撑的判断

1. **Tauri / WebView2 出局**（量级差距，不是百分比差距）：页面 RSS 约 **330–365 MB**（含 6 个 WebView2 子进程）、首次帧 **400–900 ms**、且二进制不含运行时、行为依赖系统 WebView2 版本。这直接坐实原草案"不走浏览器套壳"的红线，而且现在有数字了。
2. **Win32 自绘最省**（ZSUI 1.27 MiB / 18 MB RSS / 65 ms），但那是别人家的框架，或等于自研 UI 层（`wholock` 走的就是纯 Win32 自绘 C++ 路线）。
3. **Slint 是本项目量级上最匹配的成熟框架**：10 MB 级二进制、20–25 MB RSS、Private RSS 仅约 6 MB、暖启动 70–130 ms、空闲 CPU ≈ 0。
4. iced 也可行（4 MB / 21 MB RSS），作者自评"表格与菜单的人机工程不如 egui"。

---

## 二、技术栈建议（含许可与退路）

### 2.1 建议

| 方案 | 结论 | 理由 |
|---|---|---|
| **A. Rust + Slint（首选）** | ✅ 推荐 | 内存安全（句柄枚举/指针结构解析最容易出 UB）；量级达标（见上表）；单一 exe + 静态 CRT，无运行时依赖；CLI 与 GUI 可共用一个 core crate；`windows` crate 覆盖本项目全部 API |
| **B. C++ + Slint** | ✅ 次选（若 Kyna Player 已是 C++/Slint） | 与既有产品栈一致、可直接复用代码与构建流水线；Slint 官方一等支持 C++；`/MT` 静态链接可达"单 exe、零依赖"（wholock 已验证） |
| **C. C++/Rust + Win32 自绘** | ⚠️ 退路 | 体积/启动最优；但 UI 迭代速度与无障碍/DPI 细节成本高。仅当 A/B 的许可或体积不达标时启用 |
| **D. Tauri / Electron / WebView 系** | ❌ 排除 | 数据见 1.1/1.4，违反"秒开 + 低内存 + 不走浏览器套壳" |
| **E. WinUI 3 / Windows App SDK (C#)** | ❌ 排除 | 打包与运行时依赖复杂（单文件免安装难）；NativeAOT 与 WinUI 3 组合仍不成熟；启动与体积不占优 |
| **F. egui/eframe** | ❌ 排除 | 两份基准互相矛盾但都指向"内存与重绘 CPU 偏高"，且 UI 观感离"现代 Windows 应用"最远 |
| **G. Avalonia / .NET NativeAOT** | ⚠️ 备选 | 可行但引入 .NET 工具链，与既有产品栈无复用 |

### 2.2 Slint 许可事实（已核实）

- Slint 采用**三选一**授权：① **Royalty-free**（Desktop/Mobile/Web Applications License 2.0）② **GNU GPLv3** ③ 商业许可。
- 官方 FAQ 明确：**无论选哪种，你自己写的源码可以继续用 MIT/Apache-2.0 之类的宽松许可**；组合产物的授权方式随你选的 Slint 许可而定。
- Royalty-free 许可文本存在（slint.dev/legal/royalty-free/2.0/），定价页另列了免费档位与"专有桌面/移动/Web 应用"档位。
- **行动项**：若走方案 A/B，发布前必须**逐条读一遍 royalty-free 2.0 的署名/使用限制条款**，并把署名文字落到"关于"页（这也正好是我们要放 Fynx 主页的位置）；若要走 SignPath 免费签名（见 §四），需注意其对许可的要求（见下）。

### 2.3 自设性能红线（进 CI 门禁）

| 指标 | 目标 | 硬门槛 |
|---|---|---|
| 发布二进制（单 exe，含图标/清单） | ≤ 12 MB | ≤ 20 MB |
| 冷启动 → 可交互（点卡片能响应） | ≤ 400 ms | ≤ 800 ms |
| 空窗工作集 | ≤ 40 MB | ≤ 80 MB |
| 空闲 CPU（无扫描时） | ≈ 0% | ≤ 0.5% |
| **单项查询 p95 耗时（3 秒承诺）** | ≤ 1.5 s | ≤ 3 s |
| 常驻进程数 | 0 | 0（红线） |
| 联网请求 | 0（默认） | 0（红线） |

> 说明："3 秒揪出元凶"是**承诺**，必须做成可测量的 p95 指标并在应用内本地记录（不上传），而不是口号。

---

## 三、杀软 / Defender 误报：这是本项目的第一号风险

### 3.1 现实证据（已核实）

- Trend Micro 对 **Process Explorer** 有正式威胁条目 `HackTool.Win32.ProcExp.A`（分类：Hacking Tool）。
- Joe Sandbox 上有 `handle.exe` 的自动化分析报告；微软 Q&A 上有多起"官方 Sysinternals 下载被 VirusTotal 多家引擎判为木马/恶意"的用户提问（2023、2026 各一起）。
- 结论：**"句柄枚举 + 结束进程 + 关句柄"这类行为组合本身就是启发式的高危特征**，与你写得多干净无关。

### 3.2 缓解清单（工程约束，写进代码规范）

**禁止**
1. 不写内核驱动、不安装服务、不建全局钩子 / DLL 注入 / AppInit / IME 劫持。
2. 不使用加壳/压缩（UPX 等）、不自解压、不混淆字符串。
3. 不修改系统文件、不写 `System32`、不静默改注册表 Run 项。
4. 不读取浏览器 cookie/密码库、不抓剪贴板内容、不联网上报。
5. V0.1 **不实现"关闭远程进程句柄"**（`DuplicateHandle` + `CloseHandle` 是 `handle.exe -c` 的行为，也是微软自己都警告"可能致目标程序崩溃"的动作）。U 盘/文件锁场景优先"结束进程"或"优雅关闭窗口"。
6. 不在用户未确认时执行任何破坏性动作；所有处置动作二次确认 + 保护名单（PID≤4、System、csrss、wininit、winlogon、lsass、smss、services、explorer(默认拦)、本进程）。

**必做**
7. **代码签名**：Defender 官方开发者 FAQ 明确"不接受开发者申请白名单"，但指出**用可信根证书一致地签名**能让研究者快速识别来源并沿用既有判定。→ 签名是唯一可持续手段。
8. 每次 release 用 VirusTotal API 跑一遍在册引擎并记录结果（作为发布门禁，不是事后补救）。
9. 误报一旦出现：走微软的误报提交入口（Microsoft Security Intelligence 文件提交 / Defender 门户）申诉，并在 issue 里公开处理进度——**误报本身处理得好就是信任资产**。
10. 可复现构建 + 附 SHA-256 + 附 `docs/` 说明"本程序为什么需要枚举句柄"（提前回答"它是不是黑客工具"）。

---

## 四、签名与分发渠道

### 4.1 签名选项（成本已核实的部分）

| 方案 | 成本 | 适用性 |
|---|---|---|
| **Azure Artifact Signing（原 Trusted Signing）** | Basic **$9.99/月**，含 5,000 次签名；超出 $0.005/次 | ⚠️ **个人开发者的公共信任证书目前仅限美国与加拿大**（社区文章与 Microsoft Q&A 均如此表述）；机构需可验证的 3 年经营历史。中国大陆个人开发者大概率不可用 |
| **SignPath Foundation（开源免费签名）** | 免费 | ✅ 条件：OSI 认可的开源许可、**不接受商业双授权**、无恶意行为。→ 与"纯开源"决策天然匹配 |
| 传统 OV/EV 代码签名证书 | 数百美元/年（EV 更贵） | 备选；EV 可更快拿到 SmartScreen 信誉，但成本与个人主体门槛是问题 |
| 不签名 | 0 | 会持续触发 SmartScreen"未知发布者"警告——对一个"要用户放心运行、还要查句柄杀进程"的工具是致命的第一印象问题 |

**推论**：**如果决定开源（强烈建议），就走 SignPath Foundation；如果想用 Azure Artifact Signing，需要先确认主体资格（资格问题建议单独确认后再定）。**

### 4.2 分发渠道（按转化/传播效率排序）

1. **GitHub Releases**（主渠道；附 SHA-256、源码、构建脚本、CHANGELOG）。
2. **winget-pkgs**（`winget install ...` 一行装；对开发者是硬通货；需提交 manifest，指向 GitHub Release 的直链）。
3. **Scoop**（`scoop install`，极客/开发者圈子渗透率高，manifest 极简）。
4. **Microsoft Store（MSIX/EXE）**：Store 会重签包 → SmartScreen 无警告，是"零警告安装"的最省事路径；代价是打包改造与审核。可作为 V0.2 的信任增强项。
5. **PortableApps / awesome-windows 类清单**（长尾曝光）。
6. **HelloGitHub 投稿**（中文开源圈单点爆量渠道，月报每期“C 项目/工具”栏目常收录此类小工具）。
7. **小众软件（appinn）**、**V2EX 分享创造**、**少数派**（中文首发主力）。
8. **Reddit**: r/windows、r/software、r/sysadmin（后者对"杀进程"类工具最挑剔，必须有签名与开源）、r/Windows10、r/pcgaming（独显主题）。
9. **Hacker News (Show HN)** 与 **Product Hunt**（英文增量，需英文 README 与英文 UI）。

> 前置条件：**中英双语 UI + 英文 README + 英文 CHANGELOG**。只做中文会直接放弃 4.2 里 4 个最大渠道。

---

## 五、Windows 版本基线

- Windows 10 已于 **2025-10-14** 结束支持（消费者 ESU 至 **2026-10-13**）。到本项目发布时，Win10 已属"仅存量"市场。
- 但存量仍然巨大，且**未公开 API（`NtPowerInformation` 信息类、句柄结构）在 Win10/Win11 上行为不同**是最大的技术不确定点。
- 建议基线：**Windows 10 19045（22H2）+ Windows 11 22H2 及以上**；所有 Phase 0 spike 必须在 **Win10 19045 与 Win11 26200 各跑一遍**。不支持 Win7/8（UCRT、Core Audio 会话、GPU Engine 计数器都不成立）。
- 明确不追 ARM64 V0.1（可列 V0.2），但架构上别把 x64 写死。

### 5.1 构建硬约束（2026-12-27 实测追加）

- **所有 release 构建必须 `+crt-static`**（`.cargo/config.toml`：`[target.x86_64-pc-windows-msvc] rustflags = ["-C", "target-feature=+crt-static"]`）。
  原因：Rust MSVC 默认动态 CRT → 产物硬依赖 `VCRUNTIME140.dll` + `api-ms-win-crt-*.dll`，在**没装 VC++ 运行库的干净 Win10**（如 IoT LTSC 2021）上加载阶段直接失败（`STATUS_DLL_NOT_FOUND`，PowerShell 下静默无输出）—— 2026-12-27 Win10 基线首轮报告全部空白就是它。
- **CI 门禁（待建）**：对每个 release exe 跑 `dumpbin /dependents`，不允许出现 `VCRUNTIME140*.dll` / `api-ms-win-crt-*.dll`（只允许 inbox DLL）。
- **双基线已实测**：Win10 **19044.3031**（IoT LTSC 2021）与 Win11 **26300** 均通过 Spike A/B/D；未公开 API 无跨版本差异，但 `File` 类型索引不同（**Win10=37 / Win11=42**，已按运行时解析处理）。详见 `../spikes/win10-baseline.md`。
- 基线口径：**Win10 1904x（19044/19045 同属 19041 平台，任一即可）+ Win11 26xxx**。
