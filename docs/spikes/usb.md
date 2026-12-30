# Ventoy U 盘实测（F: exFAT / G: FAT）

2026-12-29，Windows 11 26300，本机普通用户。测试期间只在 F: 创建并删除临时文件；G:（VTOYEFI）仅做只读枚举和卷级扫描。没有调用弹出或强制卸载。

## 设备识别

`whodunit.exe --volumes` 报告：F: `REMOVABLE`、exFAT、Ventoy、卷序列号 `0x4e210000`、BusType `7`（USB）、设备路径 `\Device\HarddiskVolume10`；G: `REMOVABLE`、FAT、VTOYEFI、卷序列号 `0x223cf3f8`、BusType `7`（USB）、设备路径 `\Device\HarddiskVolume11`。同一 U 盘有两个分区，测试文件只放 F:。

## 发现并修复的漏报

初版 `--usb-scan F:` 在 S1 写锁运行时报告 0 条匹配。即使换成 S2 只读共享句柄，对 F: 上目标文件执行 `--scan` 也报「取 FileId 失败」；记录到 Windows 错误 **87（ERROR_INVALID_PARAMETER）**。本机 NTFS 上可用的 `GetFileInformationByHandleEx(FileIdInfo)`，在这只 U 盘的 exFAT 上不可用。

修复：当扩展 FileId API 返回 87 / 50 / 1 时，在原来的**有超时的句柄探测线程**里回退 `GetFileInformationByHandle`，从 `BY_HANDLE_FILE_INFORMATION` 取得 32 位卷序列号和 64 位文件索引。扩展 ID 和旧版 ID 使用不同类型，避免把两种格式误作相等；卷级匹配取各自的卷序列号。旧版文件索引为 0 时不宣称能精确匹配文件。其他错误不额外调用后备 API，以免对管道增加阻塞风险。

## 修复后对照

| 场景 | 结果 |
|---|---|
| F: 无测试占用（修复前只读扫描） | 0 命中；不能证明 U 盘扫描有效 |
| F: S1 独占写锁（修复后） | **命中** `powershell.exe` PID 93540，handle `0x920`，access `0x12019f`，路径 `\Device\HarddiskVolume10\whodunit-usb-….txt`；卷级总命中 4（含其他现有句柄），耗时约 4.27 s |
| S1 进程自然退出后重扫 F: | 测试文件对应句柄**消失**；其他现有句柄仍有 3 条，符合卷级扫描的含义；临时文件已删除 |
| F: S2 只读共享占用 | `--scan F:\whodunit-read-….txt` 返回 `vol=0x4e210000 legacy-index=0x1eaaa0`，**命中** `powershell.exe` PID 79312 / access `0x120089`，耗时约 4.22 s；临时文件已删除 |
| G: FAT/VTOYEFI | `--usb-scan G:` 可运行但无占用命中；**没有构造 G: 文件句柄，也没有修改该分区** |

这证实了 exFAT 的文件级与卷级扫描都能工作；普通权限下仍有约 6300 个句柄打不开、约 64 个阻塞 PID 被熔断，**结果可能不全**，不能把 0 命中理解为「可直接拔盘」。

## 复测脚本（2026-12-30）

真实 U 盘插上后（选**可写的数据分区**，Ventoy 不要选 VTOYEFI/EFI 分区）运行：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\spikes\samples\run-usb-test.ps1 -Drive F
```

脚本不弹出盘、不写 EFI 分区，只在目标分区根目录创建一个临时文件并自动删除；它会依次检查：

1. `--volumes` 能看到盘符且标记为 USB 总线/可移动盘；
2. 独占写锁（S1）时文件级 `--scan` 命中当前 PowerShell PID；
3. 同一把写锁下卷级 `--usb-scan F:` 命中该 PID 且对象名包含测试文件；
4. 释放后重扫不再报该 PID；
5. 只读共享占用（S2）时文件级仍命中（验证 exFAT/FAT 的旧版 FileId 回退）。

如 U 盘根目录不可写，可加 `-TestDirectory F:\某个可写文件夹`。脚本已用 D:（NTFS）做逻辑自测：除“USB/可移动”一项按预期 FAIL 外，其余 5 项全部 PASS。

GUI 手工验证：先开一个 PowerShell 持有写锁：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\spikes\samples\s01-write-lock.ps1 -Path F:\whodunit-hold.txt -HoldSeconds 120
```

再运行 `dist\whodunit.exe` → “U 盘 / 移动盘为何拔不出”卡片点“刷新卷列表” → 点 U 盘行“查占用者”；结果应出现在上方“谁占着这个文件 / 文件夹”卡片。关闭持有进程后再查一次，占用应消失。

“运行中的程序 / 已加载模块”类占用由 Restart Manager 命中（`source=rm`）；目录工作目录锁仍由句柄深扫命中（`source=handle`）。

### 2026-12-30 实盘复测（Ventoy F: exFAT）

- 环境：F: `REMOVABLE` exFAT Ventoy serial `0x4e210000`、BusType `7`（USB）；G: `REMOVABLE` FAT VTOYEFI（未写 G:）。测试在**提权 PowerShell** 下运行（输出“提权: 是”）。
- 结果：**全部 6 项 PASS**。
  - `--volumes` 识别 F:/G: 为 USB 总线；
  - F: 文件级 `--scan` 返回 `vol=0x4e210000 legacy-index=0x1eab20`（exFAT 旧版 FileId 回退仍生效）；S1 写锁命中 `powershell.exe` PID 44952 handle `0x80c` access `0x12019f` source `both`（RM 380 ms，总耗时约 2.9 s）；
  - S1 期间卷级 `--usb-scan F:` 命中同一 PID 与测试文件，另报现有占用者：`explorer.exe`（6 条目录句柄：卷根、`\files`、`\.fseventsd`、`\.Spotlight-V100`）和 `arke.exe`（卷根目录句柄）；
  - 释放后文件级扫描返回 0 占用者（约 2.5 s）；
  - S2 只读共享占用命中 `powershell.exe` PID 44952 handle `0xa8c` access `0x120089` source `both`（RM 348 ms，总耗时约 3.3 s）；
  - 临时文件已清理。
- 解读：`explorer.exe` 的目录句柄可能来自打开的资源管理器窗口/缩略图/索引；`arke.exe` 是第三方压缩/归档工具，持有卷根目录句柄。它们属于“卷上有句柄”而不是“写锁测试文件”，也说明卷级结果需要后续按目录句柄/文件句柄/运行中程序分组（见“仍需完成”）。
- 仍建议用**非提权** PowerShell 再跑一次同一脚本，确认普通权限下（打不开约 6300 个句柄）仍全部 PASS。

## 仍需完成

- USB 设备识别在本次 `REMOVABLE + BusTypeUsb` 已验证；**USB 固定盘（DRIVE_FIXED + BusTypeUsb）**只实现识别路径，暂无设备验证。
- 安全弹出 `CM_Request_Device_Eject` 尚未实现，也**未做真实弹出测试**；系统弹出前还需检查文件写入/缓存状态。当前请使用 Windows 自带的“安全删除硬件”。
- 快速删除策略、占用来源解释和跨用户/管理员对照仍需验证。
- GUI 和 CLI 的卷级深扫均复用同一子进程及 15 s 整体超时；本次修复前 CLI 曾直接扫描，现已统一。
