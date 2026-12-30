# Win10 19044 基线（第二轮：静态 CRT 后）— **通过**

> 日期：2026-12-27（第二轮报告 11:02）｜ 目标机：`WIN10-TINY-ROOM`，**Windows 10 IoT Enterprise LTSC 2021（21H2，Build 19044.3031，AMD64）**，提权运行，Defender 实时保护开启，**`C:\Windows\System32\vcruntime140.dll` = False**（没装 VC++ 运行库）
> 报告：`win10-baseline-20261227-110251.txt`（`Z:\Backup\` 拷回）｜ 套件：`spikes/win10-kit/` v2（静态 CRT）
> 对照基线：Win11 **26300.10251**（`ZI-MSI`，RTX 5080 Laptop + Intel 集显，非提权 + 提权两轮均已做）

---

## 1. 结论

- **Win10 18xxx/1904x 基线通过**：Spike A（通道 A/B 对照、句柄索引、阻塞容错）与 Spike B（电源四件套）在 **Win10 19044.3031** 上全部按预期工作，行为与 Win11 一致，没有发现跨版本差异。
- **关键跨版本事实**：`File` 类型索引 **Win10=37 / Win11=42** → 必须运行时解析（我们的做法），写死就废。
- **v1→v2 的教训（已修）**：v1 报告自研 exe 段全空 → 原因是动态 CRT（`VCRUNTIME140.dll`），那台机器没装运行库 → 加载阶段静默失败。改成 `+crt-static` 后 11 次 exe 调用全部 `[exit=0]`。**产品的「单 exe 零运行时依赖」红线必须由构建配置保证**（见 §5）。

## 2. Win10 19044 vs Win11 26300 对照表

### 2.1 Spike A — 句柄深扫

| 项 | Win10 19044（提权） | Win11 26300（提权/非提权） |
|---|---|---|
| 系统句柄总数 | **39 033**（缓冲 4096 KB） | ~280 000–320 000（12–24 MB） |
| 类型映射条目 | 67 | 73 |
| **`File` 类型索引** | **37** | **42** |
| 候选 File 句柄（find） | 1 798–1 802 | ~22 100 |
| 打不开进程 / 复制失败 | 444 / 0 | 2 235（提权）/ ≈6 000（非提权）/ 1–19 |
| 阻塞超时（线程被杀） | **1**（`powershell.exe` `0x120189`） | 56–57（非提权）/ 70（提权） |
| 熔断跳过 | 1 PID / 1 句柄 | 61–70 PID / 1 100–1 350 句柄 |
| `find` 耗时 | **371–429 ms** | 3.8–4.7 s |
| `all`（5 s 预算） | **182 ms**：File 1 311、已取名 1 030、黑名单跳 494、复制失败 278、超时 0 | 1.18 s：File 18 654、已取名 14 017、黑名单 4 388、复制失败 4 481、超时 14 |

**通道 A/B 对照（Win10 19044）**

| 场景 | 通道 A（RM） | 通道 B（句柄表） |
|---|---|---|
| s01 写锁 | ✅ rc=0 命中 powershell（**95.2 ms**） | ✅ 命中 `0x12019f`（429 ms） |
| s02 只读 | ✅ rc=0 **也命中**（54.5 ms） | ✅ 命中 `0x120089`（371 ms） |
| s03 目录 CWD | ❌ **rc=5**（12.6 ms，与文档一致） | ✅ 命中子进程 CWD `0x100020`（371 ms） |

→ 三条在 Win11 上测出的结论（只读也命中 RM、目录 rc=5、B 靠 FileId 精确命中）在 Win10 上**逐条复现**。

### 2.2 Spike B — 电源四件套（提权）

| 信息类 | Win10 19044 | Win11 26300 | 一致？ |
|---|---|---|---|
| `LastWakeTime`(14) | `0`（开机时间 2026-12-27 01:15:42 UTC） | `0` | ✅ |
| `SystemWakeSource`(35) | `Count = 0` | `Count = 0` | ✅ |
| `GetPowerRequestList`(45) | **成功，7 条**（见下） | 成功，20 条 | ✅ 结构布局一致 |
| `WakeTimerList`(50) | **成功，0 条**（全零空表被正确当空） | 成功，1 条（s07 样本） | ✅ |
| `powercfg /requests` | 五类全「无」 | SYSTEM=powershell.exe、执行=ChatGPT.exe | — |

Win10 的 7 条 `GetPowerRequestList` 全部是 **`PowerRequestCount = 0`** 的描述符（内核：Power Manager、HD Audio Device `mmres.dll #900`、\FileSystem\srvnet×2；共享服务：svchost rasman #202、spoolsv localspl #116；进程：PID 3300 `SystemSettings.exe` reason `Full window media playback`）→ 按“只显示 count>0”规则过滤后 = 空，与 `powercfg /requests` 的「全无」**一致（差异 0）**。

**新拿到的跨版本证据**：未公开信息类 45/50 在 19044 上同样返回成功、同样要管理员、`DIAGNOSTIC_BUFFER` 解析同样正确（结构体布局跨版本稳定）。

### 2.3 Spike D — 音频（非提权即可，Win10 侧）

| 项 | Win10 19044 | Win11 26300 |
|---|---|---|
| render 端点 | **2**（ACTIVE ×1 = Speakers (High Definition Audio Device)、UNPLUGGED ×1 = Headphones） | 22（ACTIVE 2、UNPLUGGED 3、DISABLED 2、其余 NOTPRESENT） |
| capture 端点 | 2（Microphone ACTIVE 默认） | 15 |
| 会话 | 1 条系统声音 Inactive | 3–5 条（chrome 播放时 Active 0.37–0.63） |

→ `audioscan` 在 Win10 上正常枚举（这台是精简虚拟机，只有一块 HD Audio）。

### 2.4 目标机其它事实（LTSC 精简环境）

- `powercfg /lastwake` = 0；`/waketimers` = 系统中不存在活动的唤醒计时器；`/requests` 全无；
- **`/devicequery wake_armed` = 无**（没有任何武装唤醒设备——与主机的 4 个设备不同）；
- 提权下仍打不开 444 个进程句柄（系统/受保护进程）→「提权≠全部」再次成立。

## 3. 修复记录（v1 报告空白 → v2 通过）

- v1 现象：4 个自研 exe 在 Win10 上无输出（`VCRUNTIME140.dll` 缺失 → `STATUS_DLL_NOT_FOUND`，加载阶段失败）。
- 修复：`.cargo/config.toml` 加 `rustflags = ["-C", "target-feature=+crt-static"]`（`spikes/spike0` 与 workspace 都生效）；`dumpbin /dependents` 复核只剩 inbox DLL。
- 套件 v2 改动：`run-baseline.ps1` 记录 `[exit=N]`、打印 `vcruntime140.dll` 是否存在与 `bin` 清单；`说明.txt` 标注 v2。

## 4. 退出条件状态（更新）

| 项 | 状态 |
|---|---|
| Spike A：通道 A/B 对照（写锁/只读/目录） | ✅ Win10 + Win11 双基线均命中 |
| Spike A：全表扫描遇阻塞句柄不挂起 | ✅ Win11（提权/非提权）；Win10 出现 1 个阻塞并正确熔断（未挂起） |
| Spike B：45/50 在双基线上是否可用 | ✅ 均需管理员、均成功；`LastWakeTime`/`SystemWakeSource` 免提权在 Win11 已测；Win10 本轮提权下 `Count=0` 与 `powercfg /lastwake` 一致 |
| Spike D：双基线音频会话枚举 | ✅ Win10 与 Win11 都能枚举端点/会话 |
| Win10 19044 双基线 | ✅ **本轮通过**（19044.3031） |
| 仍在缺 | 5 个真实用户样本；纯 Section 映射、delete-pending、网络共享、U 盘；麦克风实时占用（需带麦 app）；提权下非空唤醒历史（两台机器都没睡过）。Defender 全盘扫描不作为发布门禁（发布 exe 自定义扫描已 0 检出）。 |

## 5. 要写进构建规范的一条（已同步 03 号文档）

> **release 构建必须 `+crt-static`**，CI 加一条 `dumpbin /dependents` 门禁：产物不允许出现 `VCRUNTIME140*.dll` 与 `api-ms-win-crt-*.dll`（否则干净 Win10 上静默失败）。
> 当前 CI 还没有跑起来（Phase 0 未做 GitHub Actions），下次做 CI 时连同这条门禁一起加。

## 6. 复现

```powershell
# Win10 侧（把 dist\whodunit-win10-baseline-kit-v2.zip 解压到新目录）：
powershell -NoProfile -ExecutionPolicy Bypass -File .\run-baseline.ps1
```
