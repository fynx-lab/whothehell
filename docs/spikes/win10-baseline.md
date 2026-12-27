# Win10 19044 基线首轮：报告空白 → 查出「动态 CRT」硬依赖（v2 待重测）

> 日期：2026-12-27 ｜ 目标机：`WIN10-TINY-ROOM`，**Windows 10 IoT Enterprise LTSC 2021（21H2，Build 19044.3031，AMD64）**，提权运行，Defender 实时保护开启
> 首轮报告：`win10-baseline-20261227-003950.txt`（用户从 Z:\Backup 拷回）
> 测试套件：`spikes/win10-kit/`（v1 → **v2 静态 CRT**）

---

## 1. 结论

**首轮 Win10 基线没能测成：报告里所有自研 exe 段都是空的，只有系统自带的 `powercfg` 有输出。**
原因不是 Win10 行为不同，而是**我们自己的构建配置有问题**：

> Rust 的 `x86_64-pc-windows-msvc` 默认使用**动态 CRT**，产物硬依赖 `VCRUNTIME140.dll` +
> `api-ms-win-crt-*.dll`。那台 Win10 是干净的 IoT LTSC 2021，**没装 VC++ 运行库** → 4 个 exe
> 在加载阶段直接失败（`STATUS_DLL_NOT_FOUND`，无声退出、无输出），PowerShell 下就是"什么都没打印"。

本机（Win11 + VS + 各种运行库）一直测不出来，是因为 `C:\Windows\System32\vcruntime140.dll` 存在。
→ **这条直接撞产品红线「单 exe 零运行时依赖」：必须 `+crt-static`。**

## 2. 证据链

1. 首轮报告（Win10，提权）内容：§1/§2/§3/§4(powerscan)/§5 全部空白；只有 `powercfg /lastwake`、`/waketimers`、`/requests`、`/devicequery wake_armed` 正常输出（系统自带 exe，不受影响）。
   顺带记两个 Win10 LTSC 上的事实：`powercfg /lastwake` = 「唤醒历史记录计数 - 0」；`/devicequery wake_armed` = **无**（这台机器没有武装唤醒设备，LTSC 精简过的宿主机）。
2. `dumpbin /dependents` 看 v1 的 4 个 exe：

```
handlescan.exe : KERNEL32.dll, ntdll.dll, bcryptprimitives.dll, api-ms-win-core-synch-l1-2-0.dll,
                 VCRUNTIME140.dll, api-ms-win-crt-runtime/math/stdio/locale/heap-l1-1-0.dll
powerscan.exe  : 同上（无 VCRUNTIME 以外的新东西）
audioscan.exe  : + ole32.dll, combase.dll
whodunit.exe   : + user32/gdi32/shell32/comctl32/uiautomationcore/oleaut32/comdlg32/dwmapi/imm32/advapi32/uxtheme
```

3. 修复：在仓库根加 `.cargo/config.toml`（Cargo 配置会向上找到仓库根，`spikes/spike0` 也生效）：

```toml
[target.x86_64-pc-windows-msvc]
rustflags = ["-C", "target-feature=+crt-static"]
```

重建后 `dumpbin /dependents` 复核：

```
handlescan.exe -> bcryptprimitives.dll, KERNEL32.dll, ntdll.dll, api-ms-win-core-synch-l1-2-0.dll   （全部是 Windows 自带的 inbox DLL）
whodunit.exe   -> user32/.../uxtheme 等 inbox DLL，无 VCRUNTIME140.dll、无 api-ms-win-crt-*
```

体积变化：`handlescan.exe` 302 KB → **414 KB**（静态 CRT 变大一点）；`whodunit.exe` 5.08 MB → **5.20 MB**。

## 3. 套件 v2 的改动

- 4 个 exe 全部 `+crt-static` 重出。
- `run-baseline.ps1`：
  - 每条 exe 调用**记录 `[exit=N]`**、找不到 exe 会明说（v1 静默吞掉"没启动/启动失败"的情况）；
  - §0 增加两行：`vcruntime140.dll` 是否存在、`bin` 四个 exe 的大小（一眼确认 kit 是新版）。
- `说明.txt` 顶部标注 v2 与原因。
- 本机（Win11）自测 v2：11 次 exe 调用全部 `[exit=0]`、六段齐全。

## 4. 待做 / 下一步

- [ ] **拿 v2 在 Win10 上重跑**（用户侧再执行一次 `run-baseline.ps1`），产出新的 `win10-baseline-*.txt`
- [ ] 拿到后回填本文件：`File` 类型索引（是否仍 42）、打不开进程数 / 超时 / 熔断 / 耗时、
      通道 A/B 行为、`powerscan` 的 14/35/45/50 在 19044 上是否与 Win11 一致
- [ ] 把这条写进 03 号文档的构建规范：「所有 release 构建必须 `+crt-static`，CI 加一条 dumpbin 门禁（不允许 VCRUNTIME140/api-ms-win-crt-*）」
- [ ] `whodunit.exe`（CPUI 版）也要在 Win10 上目测一次（字体/DPI/中文）

## 5. 已确认的 Win10 侧事实（来自首轮报告，可先用）

| 项 | Win10 IoT LTSC 2021（19044.3031） |
|---|---|
| 版本/平台 | 21H2，vb_release 分支，19044 → **与 19045 同属 19041 平台，可作基线** |
| 提权状态 | 是（`Elevated: True`） |
| Defender | 实时保护开启 |
| 唤醒武装设备 | **无**（`/devicequery wake_armed` 空） |
| 上次唤醒 | 无记录（`/lastwake` = 0） |
| 活动唤醒定时器 | 无（`/waketimers`） |
| 电源请求 | `/requests` 五类全「无」 |
