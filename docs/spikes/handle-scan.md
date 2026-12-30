# Spike A — 句柄深扫验证报告（Phase 0）

> 状态：**部分通过（Win11 非提权+提权、Win10 19044 双基线已做，4 路并行后约 2.2–2.5 s；发布 exe Defender 自定义扫描 0 检出；仍缺 5 个真实用户样本；整盘扫描不作为门禁）**
> 日期：2026-12-26 ｜ 机器：`ZI-MSI`，Windows 11 **10.0.26300.10251**（x64）
> 权限：先后跑了**非提权**与**提权**（UAC，`ZI-MSI\zi`）两轮；**Win10 19044.3031 基线已通过**（见 `win10-baseline.md`）
> 工具：`spikes/spike0`（Rust 1.96 / `x86_64-pc-windows-msvc`，零外部依赖，纯 `extern "system"` FFI）
> 样本：`spikes/samples/s01..s05`，编排脚本 `spikes/samples/run-spike-a.sh`

---

## 1. 结论（能直接拿去用的事实）

| 问题 | 实测结论 |
|---|---|
| `NtQuerySystemInformation(SystemExtendedHandleInformation=64)` 可取全表？ | ✅ 可。本机 **281k–288k 个句柄**，缓冲 4 MB 起步按 `STATUS_INFO_LENGTH_MISMATCH` 动态扩容到 **11–22 MB**（波动大，随机器负载变化） |
| `ObjectTypeIndex` 能动态映射成类型名？ | ✅ 73 个类型；**Win11 `File` 索引 = 42，Win10 19044 = 37**（索引是机器/版本相关，必须运行时解析，不能写死 —— 双基线已证实） |
| 通道 B 能命中「谁占着这个文件/目录」？ | ✅ 用 `(卷序列号 + FileId)` 精确匹配，4 个样本全部命中（写锁 / 只读 / 目录 CWD / WSL 持有），**不做字符串比路径** |
| 会遇到阻塞并挂起吗？ | ⚠️ **会，而且比 02 号文档写的更多一类**（见 §4 新坑）。用「工作线程 + 50 ms 超时 + 杀线程重建 + 按 PID 熔断」后**全程未挂起** |
| 每次深扫代价 | **≈ 3.8 s**（非管理员，22k 候选 File 句柄，其中 ~56 个阻塞句柄各吃 1 次 50 ms 超时） |
| 非管理员能看到多少 | 22 108 个候选 File 句柄里，**约 6 000 个属于打不开的进程**（服务 / 其他用户 / 受保护进程）→ 非管理员结果**必然不全**，必须如实提示 |
| 通道 A（Restart Manager）够用吗？ | ❌ 不够，但**比文档预期强**：写锁命中、**只读打开也命中**（见 §3.1，与 02 号文档 §F1 的假设相反）；**目录直接 rc=5** |
| 通道 A + B 组合 | ✅ 互补成立：A 快（0.33–0.66 s，官方 API）但**不支持目录**；B 慢（~3.8 s）但目录/只读/WSL 都能定位 |
| 提权后提升多少？ | 中间的：**打不开的进程句柄从 ≈ 6 000 降到 2 235**（仍不是 0），但单次耗时反而升到 **4.7 s**（可见进程更多 → 候选与阻塞句柄更多） |
| Defender 扫自己的 exe | ✅ 非提权的自定义扫描（`MpCmdRun -Scan -ScanType 3 -File`）两个 exe 均 **found no threats**；2026-12-30 对 `dist\whodunit.exe` 再次自定义扫描 **found no threats**；整盘扫描不作为发布门禁 |

---

## 2. 实现要点（`spikes/spike0/src/bin/handlescan.rs`）

```
handlescan types              类型索引表（自检用）
handlescan rm <path>...       通道 A：RmStartSession/RmRegisterResources/RmGetList（rstrtmgr.dll，动态解析）
handlescan find <path>...     通道 B：按 FileId 精确匹配占用者
handlescan all --budget-ms N  通道 B：全表取名（含预算截断 / 超时 / 熔断统计）
```

- **结构体 x64 布局自检**：启动即校验 `SYSTEM_HANDLE_TABLE_ENTRY_INFO_EX`=40、`OBJECT_TYPE_INFORMATION`=104、`FILE_ID_INFO`=24、`PROCESSENTRY32W`=568、`UNICODE_STRING`=16 —— 布局错会直接 `exit(2)`，避免拿垃圾数据当结论。**踩过一次**：`PROCESSENTRY32W` 我先按 556 写了，真值 568（尾部对齐填充）。这类错误不校验就静默错。
- **ntdll / rstrtmgr 全部 `LoadLibraryW + GetProcAddress` 动态解析**，kernel32 才静态链接 → 天然具备"API 缺失降级"能力。
- **阻塞隔离**：所有可能阻塞的调用（`GetFileInformationByHandleEx(FileIdInfo)`、`NtQueryObject(ObjectNameInformation)`）都送进独立工作线程，主线程 `recv_timeout(50 ms)`，超时即 `TerminateThread` + 重建线程（spike 级方案；**生产版按 plan D5 用子进程隔离**）。
- **按 PID 熔断**：同一 PID 超时达到阈值（`find` 用 1 次/进程，`all` 用 1 次/进程）后**跳过它剩下的全部句柄**并计入「熔断跳过」。没有熔断时 `find` 一次要 **30.5 s**（143 次超时 × 200 ms）；加了熔断 + 50 ms 超时降到 **3.8 s**。
- **预算截断**：`all` 模式有总预算（回合计时），截断时明确输出「结果不全」。

---

## 3. 样本对照结果（`spikes/samples/run-spike-a.sh`，2026-12-26）

样本（脚本均为 UTF-8 **带 BOM**，PowerShell 5.1 必须）：

| 样本 | 做什么 |
|---|---|
| `s01-write-lock.ps1` | `FileShare.None` 写锁（等价 Excel/Word 打开） |
| `s02-readonly-open.ps1` | 只读 + `FileShare.ReadWrite`（资源管理器预览类） |
| `s03-dir-lock.ps1` | 子进程工作目录 = 目标目录（持有目录句柄，模拟 VS/build 目录锁） |
| `s04-wsl-hold.sh` | WSL 里 `exec 3< /mnt/d/...` 持有 Windows 盘文件 |
| `s05-sync-pipe.ps1` | 同步命名管道 + 写满挂起（阻塞地雷复现） |

### 3.1 通道 A vs 通道 B

| 场景 | 通道 A（RM） | 通道 B（句柄表） |
|---|---|---|
| S1 写锁 `.txt` | ✅ 命中 powershell（**329 ms**） | ✅ 命中（access `0x12019f`，3.8 s） |
| S2 只读打开 | ✅ **也命中**（360 ms）！ | ✅ 命中（access `0x120089`） |
| S3 目录锁 `dirlock\` | ❌ **rc=5**（ERROR_ACCESS_DENIED，7 ms） | ✅ 命中子进程 CWD 句柄（access `0x100020`） |
| S4 WSL 持有 `s4.txt` | ✅ 命中 `dllhost.exe` pid 31084（350 ms） | ✅ 命中同一个 `dllhost.exe`（access `0x120089`） |
| S5 同步管道挂起写入存在时全表扫描 | — | ✅ **不挂起**（`all` 预算 5 s，实跑 **1.18 s**） |

**与调研文档不一致、需要更新认识的两条：**

1. **`只读打开` Restart Manager 也报得出来**（02 号文档 §F1 写的是"只读共享句柄看不见"）。实测 `FileAccess=Read, FileShare=ReadWrite` 的句柄 RM 照样返回该 PID。推论：**"RM 只覆盖写锁"这个假设不成立**，通道 A 覆盖面比预期大；通道 B 的价值主要在**目录**与**精确到句柄/访问掩码**上。后续要用更多样本（例如只读映射、内存映射文件、删除挂起）再钉一次边界。
2. **WSL 持文件的占用者是 `dllhost.exe`（COM Surrogate）**，不是 `wslhost.exe`/`vmmem`（9p 访问宿主在 Windows 侧以 COM Surrogate 代理出现）。**UX 含义**：报"dllhost.exe 占着你的文件"对用户毫无意义，必须配"这是 WSL / Linux 子系统的文件代理，请到 WSL 里结束对应进程"这类解释；不要直接展示裸进程名了事。

### 3.2 通道 B 的量化数据（`find`，非管理员）

| 指标 | 数值（反复 8 次运行的范围） |
|---|---|
| 系统句柄总数 | 281k – 288k |
| `File` 类型句柄（PID>0） | 18.6k – 23.3k |
| 候选（过滤后） | ≈ 22.1k |
| 复制失败（DuplicateHandle 失败） | 1 – 19 |
| 打不开的目标进程（OpenProcess 拒绝） | 约 5.9k – 6.1k 个句柄 |
| 探测超时（阻塞句柄，线程被杀） | 56 – 57（稳定在 56 附近） |
| 熔断跳过句柄 | ≈ 1 070 |
| **单次耗时** | **3.76 – 3.90 s** |
| 命中 | 每个场景 1 条（正确） |

### 3.3 `all`（全表取名 + 预算）

```
File 类型句柄（PID>0） : 18654      已取名 : 14017
无名（已关闭/无权限）  : 142        黑名单跳过 : 4388
复制失败              : 4481       超时（线程被杀）: 14
熔断跳过句柄          : 105        预算截断 : 否
耗时 : 1179 ms（预算 5000 ms）
```
（样本 S5 正在持有「写满的同步管道」时跑的，**没有挂起**。）

### 3.4 提权对照（同日，`run-elevated-spike.ps1` → `spikes/tmp/elevated.txt`）

| 指标 | 非提权 | 提权 |
|---|---|---|
| 打不开的目标进程（无权限） | ≈ 6 000 | **2 235** |
| 候选 File 句柄 | ≈ 22 100 | 22 491 |
| 复制失败 | 1 – 19 | 8 – 14 |
| 探测超时（阻塞句柄） | 56 – 57 | **70** |
| 熔断 PID / 跳过句柄 | 61 / ≈ 1 100 | 70 / 1 350 |
| `find` 单次耗时 | 3.8 – 3.9 s | **4.7 – 4.7 s** |
| `all`（5 s 预算） | 1.18 s（18 654 句柄） | 1.75 s（19 219 句柄，已取名 17 537，复制失败 1 534，超时 21，熔断 200） |

- **提权不归零**：仍有 2 235 个句柄属于打不开的进程（受保护进程 / PPL / 会话隔离）——「以管理员重扫可补全」这句话是“更多”而不是“全部”。
- ⚠️ **提权还必须启用 `SeDebugPrivilege`**（2026-12-27 补）：提权 token 默认把这个特权放在“已禁用”状态；不启用时
  打不开的句柄几乎不降（实测 6080 → 5754）；启用后才是 **~6 100 → ~2 400**。
  详见 `ui-prototype.md` §10。（当天 17:58 的提权对照之所以拿到 2235，是因为那个提权 PowerShell 上下文里 SeDebug 是启用的。）
- **提权下阻塞句柄反而更多**（70 vs 57）：新增的可见来源包括 `MSIAPService.exe`(`0x12019f`)、`tailscaled.exe`(`0x120189`)、`NVDisplay.Container.exe`(`0x12019f`)、`iGoSwServer.exe`(`0x12019f`)。→ **预算要按提权下的 4.7 s 来定**，不能按非提权的 3.8 s。
- 目录锁场景提权下命中 2 条（其中一条是上轮残留的子进程）—— 夹具卫生问题：样本子进程要在收尾时一并杀。
- 结构体/管线在提权下行为一致（同一份 `handlescan.exe` 无分支）。

### 3.5 新测的占用形态：内存映射（S8，`s08-mmap.ps1`）

- 早期 .NET `MemoryMappedFile`（`leaveOpen=false`）样本阶段：**进程仍持有一个 File 句柄**（`0x12019f`），所以通道 A（RM，264 ms）和通道 B（命中）都看得到。
- 2026-12-30 重写 `s08-mmap.ps1` 为 Win32 `CreateFileW` → `CreateFileMappingW` → `MapViewOfFile` → **立刻 `CloseHandle(file)`**，进程只留 Section 句柄 + 视图，无 File 句柄。
  - Whodunit 深扫：目标文件路径存在时返回 **0 个占用者**（只查 File 类型确实看不到纯 Section）。
  - 但在这个本地样本中，映射期间用 .NET `File.Delete` **仍能删除成功**（路径消失，映射仍持有）；因此普通数据文件映射不一定会阻塞“删除”。运行中的 exe / DLL 则确实删不掉，现已由通道 A 覆盖。
  - 结论：纯 Section 占用仍是深扫的已知覆盖边界（未实现 Section 到文件路径/ID 的归因）；删除失败的常见场景不依赖它。
- 另一个踩到的坑：`MemoryMappedFile.CreateFromFile` 带 `null` 名字时，PowerShell 5.1 的 `Add-Type` 会因重载歧义编译失败 → 名字必须给非 null 字符串。

### 3.6 产品化：补回通道 A（Restart Manager）并与深扫合并（2026-12-30）

- 产品代码里发现**漏接了通道 A**：`crates/core/src/handles.rs` 之前只有句柄深扫（通道 B）。后果：把正在运行的 `whodunit.exe` 复制一份并启动后，对它 `--scan` 返回“占用者（无）”，耗时约 7.2 s，但实际上程序在运行、文件无法覆盖/删除。
- 已实现：`restart_manager()` 动态加载 `rstrtmgr.dll`（`RmStartSession` / `RmRegisterResources` / `RmGetList` / `RmEndSession`），先于深扫运行；结果按 PID 与句柄结果合并去重，`HolderSource` 区分 `Handle` / `RestartManager` / `Both`，行协议新增第 6 列 source 和 `RMCHECK` 元数据行（旧格式无 source 时默认为 Handle）。
- 实测（Win11 26300，非管理员；每次深扫约 6.6–7.1 s，RM 约 350–380 ms）：

| 场景 | RM 结果 | 合并后显示 |
|---|---|---|
| 复制并启动的 `running-whodunit.exe` | 命中 PID（类型 Console） | `source=rm`，handle/access 为 `-`，说明“Restart Manager：运行中的程序或已加载模块”；修复前为 0 占用者 |
| S1 写锁文件 | 命中 powershell | 同一 PID 标为 `both`，保留深扫句柄 `0x974` / access `0x12019f` |
| S2 只读打开 | 命中 powershell | 同一 PID 标为 `both`，保留深扫句柄 `0x928` / access `0x120089` |
| S3 目录工作目录锁 | 目录不支持（RM 跳过） | `source=handle`，子进程 handle `0x60` / access `0x100020` |

- **GUI 快路径**：深扫子进程启动的同时，后台先用 `find_holders_restart_manager()` 跑通道 A；有命中则发出 `ScanEvent::Partial`，界面在深扫仍进行时先展示 RM 命中（实测深扫进度 1.7 s、尚未完成时已显示目标/FileId/表头，约 0.4 s 后 RM 数据已到）；深扫完成后以合并结果覆盖。若深扫被取消/超时/失败，保留已经展示的 RM 真实命中，不用空失败报告覆盖（单测 `cancelled_deep_scan_keeps_restart_manager_partial`）。
- 顺带修复：子进程行协议解析器之前漏解 `OPENFAIL`，导致 GUI/CLI 拿不到“打不开的进程示例”；现已补上并有 wire roundtrip 单测。
- 新增单测：`restart_manager_reports_current_test_exe`（真实调用 RM 并断言报告当前测试进程）、`wire_roundtrip_preserves_sources_and_restart_manager_metadata`。

### 3.7 并行深扫：4 路按 PID 分桶，2.2–2.5 s 回到 3 s 门槛内（2026-12-30）

- 串行瓶颈：非管理员深扫约 6.6–7.1 s，其中约 100 次阻塞 probe × 50 ms 就占了约 5 s。
- 实现：`scan_bucket()` 按 PID 分桶，将每个 PID 的全部 File 候选句柄分到同一工作线程（4 个 `SCAN_WORKERS`），保留同 PID 超时 3 次熔断的语义，避免多线程重复探测同一阻塞 PID；按 PID 句柄数贪心平衡负载。
- 主线程每 30 ms 上报 `done/total` 进度；工作线程通过 channel 回传局部结果，主线程合并并排序（PID→句柄→access），超时样本/打不开进程列表去重后截断。若工作线程 panic 则 `join()` 捕获并给出“结果可能不全”错误，避免无限等待。
- 实测（Win11 26300，非管理员，同一机器）：

| 场景 | 串行（前） | 4 路并行（后） |
|---|---:|---:|
| `--scan README.md` ×3 | 约 6.6–7.1 s | **2150 / 2209 / 2498 ms** |
| `--usb-scan D:` 卷级 | 约 6.6–7.0 s | **2135 ms**，占用者 212 条 |
| S1 写锁样本 | 约 6.9 s | **2262 ms**（`both` 仍命中 `0x960` / `0x12019f`） |
| 运行中的 `running-whodunit.exe` | 约 7.1 s | **2496 ms**（RM `source=rm` 命中） |

- 统计量级保持一致：候选约 30 000、打不开约 6 400、超时约 100、熔断 3 个 PID / 跳过约 398 句柄；不再串行等待后达到产品计划的 3 s 硬门槛。CI 真句柄回归与全部单测通过。

---

## 4. 新踩到的坑（务必写进生产实现）

1. **`GetFileInformationByHandleEx(FileIdInfo)` 本身就会永久阻塞**，不只是 `NtQueryObject(ObjectNameInformation)`。
   实测阻塞的句柄样本（非管理员，进程名 / 句柄 / access）：
   `TGitCache.exe 0x318 0x12019f`、`msedgewebview2.exe 0x15c 0x1a019f`、`chrome.exe 0x104 0x1a019f`、
   `herdr-core.exe 0x23c 0x120189`、`OpenConsole.exe 0x278 0x120189`、`pwsh.exe 0x68 0x12019f`、`Proxifier.exe 0x333c 0x12019f`。
   → 任何"先探 FileId 再说"的写法都必须放进可超时/可放弃的执行体。**02 号文档 F1 只提了 NtQueryObject，需要补这条。**
2. **不能按 `GrantedAccess` 黑名单过滤候选**：`0x12019F`（写锁）和 `0x120089`（只读）既是阻塞句柄的掩码，**也是真实文件句柄的掩码**。S1 写锁样本正是 `0x12019f` —— 早期按黑名单跳过直接导致**漏报**（命中从 1 变 0）。黑名单只能当 `all` 这种"纯优化"场景的加速手段，不能进 `find` 的必经路径。
3. **按 PID 熔断是必需的**（上面 §3.2 的数字）：单进程（如 TortoiseGit 缓存）就可能贡献上百个阻塞句柄。
4. **PowerShell 5.1 脚本必须 UTF-8 with BOM**：无 BOM 时中文注释被按 GBK 解读，`param(...)` 直接解析失败（`UnexpectedToken`）。
5. `NtQueryObject(ObjectTypesInformation)` 的条目 stride = `104 + align8(TypeName.MaximumLength)`，起始偏移 8（ULONG 后 4 字节对齐填充）；用 `TypeIndex` 字段反查验证过（`File`→42 与句柄统计自洽）。
6. **`MpCmdRun.exe -Scan -ScanType 3 -File <exe> -DisableRemediation` 可以非提权跑自定义扫描**（结果输出 `Scanning ... found no threats`），适合当 CI 的杀软门禁原语；2026-12-30 对 `dist\whodunit.exe` 实测 found no threats。整盘扫描不作为门禁。
7. **测试夹具要记子进程**：`s03-dir-lock.ps1` 会用 `Start-Process` 拉子进程，杀父不杀孙会留下“幽灵占用者”（本报告提权轮里就看到了）。

---

## 5. 预算与工程取值建议（给 Phase 1 MVP）

- **通道 A 永远先跑**（< 0.7 s，含 RM 会话开销）；目录直接跳过通道 A（已知 rc=5）。
- **通道 B 权限**：默认非管理员，结果区必须显示"另有约 N 个句柄属于无权查看的进程，以管理员重扫可补全"（N 从统计里取，本机约 6 000）。
- **超时取值**：单次 probe 超时 **50 ms**（正常 probe 是微秒级，50 ms 已是 3 个数量级余量；更小会误杀、更大浪费）。
- **熔断阈值**：2026-12-30 实测由 1 调到 **3 次/进程**。GitHub Actions runner 上真实 PowerShell 进程的 2 个句柄 probe 超时排在目标句柄之前，阈值 1 时直接跳余下句柄造成漏报（`--diagnose-pid-file` 验证 92 个 File 句柄中确有 1 个匹配）。
  - 本机 Win11 非管理员对照：阈值 1 约 4.3–4.4 s（熔断 65 PID / 跳过约 1 658 句柄）；阈值 3 串行约 6.5–7.1 s（熔断 3 PID / 跳过约 383–398 句柄，超时约 100 次）。多花约 2 s 换取少静默漏报；仍受子进程 15 s 上限保护。
  - **2026-12-30 并行化后**：同一阈值 3 + 4 工作线程降到约 **2.2–2.5 s**（见 §3.7），不再需要为速度回退阈值。
- **总预算**：`find` 目标 **≤ 5 s**；2026-12-30 本机实测非管理员约 2.2–2.5 s（并行 4 worker，含 RM 约 40–60 ms）；`all` 默认 5 s 预算可覆盖（提权 1.75 s / 非提权 1.18 s）。
- **生产版隔离**：按 plan D5 用**子进程**做深扫（可取消/可进度/崩溃不传染）；本 spike 的"杀线程"只用于验证机制可行，不进产品。
- 想再快：当前已把候选探测并行到 4 个 worker 并把阻塞窗口摊薄（§3.7）；如仍需更快，可把并行度做成随 CPU/预算自适应，或缩短单次 probe 超时（需重测误杀率）。

---

## 6. 还没做的（退出条件未满足部分）

- [x] **管理员对照**（2026-12-26 已做，见 §3.4；提权需 UAC 确认，用 `run-elevated-spike.ps1` + `launch-elevated.sh` 一键启动）
- [x] **Defender 自定义扫描**（非提权，`MpCmdRun -ScanType 3` 两个 exe 均 0 检出；2026-12-30 `dist\whodunit.exe` 再次 found no threats）；整盘扫描不作为发布门禁
- [x] **Win10 19044 基线**（2026-12-27 通过，19044.3031 / IoT LTSC 2021 / 提权）：`File` 索引 = **37**（Win11=42）、通道 A/B 三条对照逐条复现、1 个阻塞句柄被熔断未挂起、耗时 0.37–0.43 s（小机器句柄只有 3.9 万）—— 详见 `win10-baseline.md`
- [ ] **5 个真实用户样本**（≥90% 命中率）—— 需要真人，脚本替代不了。
- [ ] 更多占用形态：**纯 Section（内存映射）**（2026-12-30 已构造：深扫确实 0 命中，见 §3.5；本地删除仍成功，优先级降低）、删除挂起（delete-pending）、网络共享句柄、U 盘（F2）。
- [ ] `find` 的“熔断”已知仍可能造成漏报：阈值 1 已在 CI 实际漏报，现改为 3 次/进程；被熔断的 PID 里若恰好有真占用者仍会漏 —— 结果已给出熔断统计，仍需把“未能检查的进程列表”做成 UI 可操作提示。

## 7. 复现

```bash
# 构建（Windows 侧 cargo）
cmd.exe /c "cd /d D:\Side\whodunit\spikes\spike0 && C:\Users\zi\.cargo\bin\cargo.exe build --release"
# 一键跑 Spike A（起样本 → 通道 A/B → 全表 → 收尾）
bash spikes/samples/run-spike-a.sh
# 收尾（若中途打断）
bash spikes/samples/cleanup.sh
```
