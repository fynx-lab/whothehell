# Spike C — GPU 归因（谁在用独显）验证报告（Phase 0）

> 状态：**通过（本机双显卡 Win11 26300，免管理员）**；2026-12-30 已接入 Running Time 差分与进程专用显存占用
> 日期：2026-12-27，运行时间/显存扩充 2026-12-30 ｜ 机器：RTX 5080 Laptop GPU（vendor `0x10de`，16003 MB）+ Intel(R) Graphics（`0x8086`，128 MB）
> 工具：`crates/core/src/gpu.rs`（PDH `\GPU Engine(*)\Utilization Percentage` + DXGI `EnumAdapters1`/`GetDesc1`）
> CLI：`whodunit.exe --gpu [秒数]`（默认 2.0 s）；UI 卡片「谁在用 GPU（独显 / 核显）」

---

## 1. 结论

- **路线成立（plan D4：PDH + DXGI，弃 NVML）**：PDH 引擎计数器实例名里直接带
  `pid_<PID>_luid_0x<high>_0x<low>_phys_0_eng_N_engtype_<类型>` → PID + 适配器 LUID + 引擎类型一把拿到；
  DXGI `IDXGIFactory1::EnumAdapters1` + `GetDesc1` 给 LUID → 型号/显存/vendor；**全程免管理员**。
- **LUID → 型号映射正确**：NVIDIA = `luid 0x00000000:0x00015594`、Intel = `…:0x000127c7`，与活动归因一一对上。
- **按 PID 归因正确**，而且一次采样就抓到了真场景：用户正在玩 Overwatch → `Overwatch.exe` 在
  **独显 3D 36.6% / Copy 14.6%**；`QQ.exe` 在独显 Copy 3.4%；`FlClash.exe`/`herdr-app.exe`/`explorer.exe` 在核显；
  `System`(pid 4) 在独显 Copy 0.4%。
- 采样窗口 2.0 s，实测总耗时 2.2–3.4 s（含 PDH 首采基线 + 400 ms 步进）；GUI 里放后台线程，**不进 300 ms 初检**。
- **Running Time 差分（2026-12-30）**：`\GPU Engine(*)\Running Time` 单位为 100 ns，两次 collect 做差后除以 10,000 得毫秒；实测与利用率量级一致（dwm 33.5% 窗口内 559 ms；kyna_player 16.9% → 326 ms；Overwatch 7.1% → 119 ms）。
  - 实测个别引擎返回 `1.8446744e19`（u64 溢出附近）或单间隔跳变远大于墙钟时间：代码排除 ≥1e14 的垃圾值，并把单引擎 delta 限制在「间隔×10^7×2 + 余量」内，否则会出现 Chrome 1 秒活跃 145 秒之类的假值。
- **进程专用显存（2026-12-30）**：`\GPU Process Memory(*)\Dedicated Usage` 实例名 `pid_<pid>_luid_<high>_<low>_phys_0`，值单位为字节；按 (pid, LUID) 取窗口内最大值。
  - 实测抓到真实场景：ComfyUI 的 `python.exe`（pid 69048）无 GPU 引擎活动，但占着 **11,887.6 MB（约 11.6 GB）独显专用显存**；Overwatch 闲置时也保留约 348–722 MB 显存。因此只列 Util 百分比会漏掉“显存被占着”的情况。
  - 为避刷屏，**仅有显存占用、无引擎活动**的进程需 ≥32 MiB 才单独列入；有引擎活动的进程无论显存大小都保留并附带其显存值。
  - 排序：有活动（利用率>0或活跃时间>0）优先，按最大利用率降序；其次仅显存占用按显存降序；再按 PID。

## 2. 实测输出

```
whodunit --gpu 2.5
适配器（DXGI）:
  Intel(R) Graphics                  luid=0x00000000:0x000127c7  vram=128 MB   vendor=0x8086  integrated
  NVIDIA GeForce RTX 5080 Laptop GPU luid=0x00000000:0x00015594  vram=16003 MB vendor=0x10de  DISCRETE（独显）
活动（采样 2.5 s，按最大利用率降序）:
  pid=78948  Overwatch.exe     NVIDIA GeForce RTX 5080 Laptop GPU   3D 36.6% / Copy 14.6%  max 36.6%
  pid=24328  QQ.exe            NVIDIA GeForce RTX 5080 Laptop GPU   Copy 3.4% / 3D 1.1%    max 3.4%
  pid=26780  FlClash.exe       Intel(R) Graphics                    3D 1.7%                max 1.7%
  pid=21416  herdr-app.exe     Intel(R) Graphics                    3D 1.6%                max 1.6%
  pid=4      System            NVIDIA GeForce RTX 5080 Laptop GPU   Copy 0.4%              max 0.4%
  pid=12860  explorer.exe      Intel(R) Graphics                    3D 0.3%                max 0.3%
耗时 3414 ms
```

## 3. 实现备注（给写产品代码的人）

- **PDH**：`PdhOpenQueryW` → `PdhAddEnglishCounterW("\GPU Engine(*)\Utilization Percentage")`
  （用 **English** 版的名字，本地化系统也认）→ `PdhCollectQueryData` 首采基线 → 每 400 ms collect 一次 →
  `PdhGetFormattedCounterArrayW(PDH_FMT_DOUBLE)`（先问 size，`PDH_MORE_DATA` 再取数组）→ 取窗口内**最大值**。
  - `PDH_FMT_COUNTERVALUE_ITEM_W` x64 布局：`szName(8) + CStatus(4)+pad(4) + double(8)` = 24 字节（`repr(C)` 可直接读）。
- **实例名解析**：按 `_` 切：`pid` → PID；`luid` 后两个 hex 分别是 **HighPart、LowPart**；`engtype` 后是引擎名
  （`3D`、`Copy`、`VideoDecode`、`VideoEncode`、`VideoProcessing`…）。解析失败的实例直接跳过（如 `_Total`）。
- **DXGI**：`CreateDXGIFactory1::<IDXGIFactory1>()`（windows crate 0.62 是无参泛型）→ `EnumAdapters1(i)` 直到报错；
  `desc.Flags & 2 != 0` 是软件适配器（Basic Render Driver），过滤掉。
- **离散/集成判定**：`vendor != 0x8086 && DedicatedVideoMemory ≥ 1 GB` → 旧称“独显”（本机 2 张卡分得干净）。
- **措辞红线（plan R8）**：只说「独显上有活动（进程/引擎/%）」，不说“被唤醒”；`System`/无窗口进程如实标。

## 4. 还没做 / 未验

- [x] **“浏览器刷网页时独显无活动”**（2026-12-27 补采）：Overwatch 关掉后的 3 s 采样里：
  `chrome.exe 只在核显（3D 2.1%，无独显条目）` → 浏览器自己确实不碰独显；
  但同机仍有 `QQ.exe 独显 Copy 11.0% / 3D 2.2%`、`System(pid 4) Copy 0.1%` 在独显上有活动；
  其余（dwm 3D 38.7%、kyna_player 3D 13.6%/VideoDecode 7.9%、herdr-app 19.4%、FlClash 2.4%、explorer 0.4%）全在核显。
  → 证明了「逐进程 + 逐适配器」归因是必要的：独显有活动时能指名道姓，不会误伤浏览器。
- [x] `Running Time` 差分（比瞬时利用率更能区分“持续占用”与“刷一下”）**2026-12-30 已接**，见 §1/§2。
- [x] 显存占用（`\GPU Process Memory(*)\Dedicated Usage`）**2026-12-30 已接**；CLI 每行输出 `vram=… MB active=… ms`，GUI 每行显示显存 / GPU 活跃毫秒。
- [ ] Win10 19044 上的 GPU Engine 计数器未验（Win10 有 `GPU Engine` 计数器，但引擎名集合可能更少；Running Time / GPU Process Memory 在 Win10 是否全可用也待验；缺某个计数器时采样会给出 warning 而不是整体失败）。
- [ ] 多 GPU 同时在跑时的排序/呈现（现在是平铺按 max% 降序）未打磨。
- [ ] `--gpu` 采样时 GUI 内存从 ~30 MB 升到 ~38 MB（PDH 缓冲 + 适配器对象），待看是否可回收。

## 5. 复现

```powershell
whodunit.exe --gpu 2.5          # 适配器 + 2.5 s 采样活动
# 或 GUI 看卡片「谁在用 GPU（独显 / 核显）」（后台采样 2 s，有「刷新 GPU 采样」按钮）
```
