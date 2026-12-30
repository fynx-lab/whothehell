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

- 环境：F: `REMOVABLE` exFAT Ventoy serial `0x4e210000`、BusType `7`（USB）；G: `REMOVABLE` FAT VTOYEFI（未写 G:）。先后在**提权**与**非提权** PowerShell 下各跑一次，两次均全部 PASS。
- 结果：**全部 6 项 PASS**。
  - `--volumes` 识别 F:/G: 为 USB 总线；
  - F: 文件级 `--scan` 返回 `vol=0x4e210000 legacy-index=0x1eab20/0x1eaba0`（exFAT 旧版 FileId 回退仍生效）；S1 写锁命中 `powershell.exe` handle `0x80c`/`0xa40` access `0x12019f` source `both`（RM 380/385 ms；提权总耗时约 2.9 s，非提权约 2.35 s）；
  - S1 期间卷级 `--usb-scan F:` 命中同一 PID 与测试文件，另报现有占用者：`explorer.exe`（6 条目录句柄：卷根、`\files`、`\.fseventsd`、`\.Spotlight-V100`）和 `arke.exe`（卷根目录句柄）；
  - 释放后文件级扫描返回 0 占用者（约 2.5 s，非提权约 2.33 s）；
  - S2 只读共享占用命中 `powershell.exe` handle `0xa8c`/`0xae4` access `0x120089` source `both`（RM 348/386 ms；提权约 3.3 s，非提权约 2.65 s）；
  - 临时文件已清理。
- 非提权结果：`打不开 6321～6326`、`超时 106～107`、`熔断 4 个 PID / 跳过 399 句柄`，S1/S2/卷级全部命中；与提权相比仅“打不开”数量不同，普通用户场景也成立。
- 解读：`explorer.exe` 的目录句柄可能来自打开的资源管理器窗口/缩略图/索引；`arke.exe` 是第三方压缩/归档工具，持有卷根目录句柄。它们属于“卷上有句柄”而不是“写锁测试文件”。
- 用户另做了系统安全弹出测试：**在上述 explorer.exe / arke.exe 持有卷根目录/目录句柄时，Windows 自带“安全删除硬件”仍可弹出**。因此 UI 不能把目录句柄当成硬阻挡，explorer 文案已改为“不一定会阻止弹出；若被拒绝再关窗口，不要直接结束 explorer 进程”。

### 卷级结果分组与 explorer 文案（2026-12-30）

- `Holder` 新增 `is_dir: Option<bool>`：只对匹配到的句柄追加一次受 50 ms 超时保护的 `GetFileInformationByHandle`（`WANT_DIR`）；通过 `FILE_ATTRIBUTE_DIRECTORY` 判断目录。线协议新增第 7 列 `1/0/-`，旧格式兼容。
- CLI `--usb-scan` 新增 `Kind` 列（`file`/`dir`/`-`）；UI 对卷级结果分组显示：“文件句柄（可能阻止写入/删除）”、“目录句柄（资源管理器 / 工作目录 / 索引等）”、“Restart Manager（运行中程序 / 已加载模块）”；普通文件/文件夹扫描保持单一表格。
- UI 在卷级结果出现 `explorer.exe` 时显示：目录/卷根句柄不一定会阻止弹出，若系统拒绝再关闭对应资源管理器窗口/预览，**不要直接结束 explorer 进程**；其它目录句柄提示弹出被拒绝时关闭对应程序或切换目录。
- 本机 D: 卷验证：`explorer.exe`（access `0x100081`）正确标为 `dir`；`powershell.exe` S1 句柄标为 `file`；`wslhost.exe` 的目录句柄 access `0x100020` 无读属性权限，无法判定时如实标 `-`（归入文件组但不冒充目录）。新增单测 `volume_results_are_grouped_by_file_dir_and_rm`。

## 安全弹出实现与 F: 实机验证（2026-12-30）

- 链路：打开 `\\.\F:` → `IOCTL_STORAGE_GET_DEVICE_NUMBER` 得物理磁盘号 → `SetupDiGetClassDevsW(GUID_DEVINTERFACE_DISK)` + `SetupDiGetDeviceInterfaceDetailW` 逐盘匹配 `STORAGE_DEVICE_NUMBER.DeviceNumber` → 拿磁盘 devnode；`CM_Get_Parent` 取父设备（USB 设备，与微软/Calibre 示例一致，可一次弹出整块磁盘含多分区）；最后 `CM_Request_Device_EjectW`。
- 移除策略：通过 `CM_Get_DevNode_PropertyW(DEVPKEY_Device_RemovalPolicy)` 读取并在 UI/`--volumes` 展示；本机 D: 固定盘读到 `1`（不允许意外移除）；真机 Ventoy F: 读到 `3`（快速删除，默认可直接拔出）。
- CLI：`--eject-info <盘符>` 只查询并打印磁盘/父设备链、removable/capabilities、策略和目标 devnode（不弹出）；`--eject <盘符>` 显式执行安全弹出。**固定内部磁盘直接拒绝**（已在本机 D: 验证拒绝逻辑）。
- GUI：USB 卡片显示移除策略；每个可移动/USB 卷增加“安全弹出”按钮，点击后必须先点“确认弹出”（二次确认；提示会卸载整个 USB 设备/同盘所有分区），成功/失败（含 PNP veto 类型与占用者名）写入顶部动作提示。
- `FSCTL_LOCK_VOLUME`/`FSCTL_DISMOUNT_VOLUME` 强卸仍未实现（V0.2 默认关）。

### F: 实机结果

- `--eject-info F`（只查询）：`device_number=2`；disk devnode 3 `USBSTOR\DISK&VEN_TOSHIBA&PROD_TRANSMEMORY&REV_1.00\F173408B…&0` removable=false caps=16 policy=3；parent devnode 4 `USB\VID_0930&PID_6544\F173408B…` removable=true caps=148 policy=3 → 目标选为 USB 父节点 4；移除策略 3（快速删除）。这验证了选父设备而不是磁盘节点的正确性。
- **GUI 安全弹出成功**：插着 Ventoy、存在 `explorer.exe` / `arke.exe` 目录句柄时，刷新卷列表 → 安全弹出 → 确认弹出，F:（同盘多分区）真实弹出。
- **S1 写锁时拒绝（预期）**：用 S1 样本占用后再 `--eject F`，返回 `系统拒绝弹出（设备）：STORAGE\Volume\_??_USBSTOR#Disk&Ven_TOSHIBA&…`（PNP_VetoDevice）。失败信息已修正为显示实际调用的 USB 父节点 ID，并在 PNP_VetoDevice 文案中说明“常见：卷上仍有文件被打开或写入中”。
- 固定盘 `--eject D` 拒绝路径也已验证；`dist\whodunit.exe` 已更新。

## 仍需完成

- USB 设备识别在本次 `REMOVABLE + BusTypeUsb` 已验证；**USB 固定盘（DRIVE_FIXED + BusTypeUsb）**只实现识别路径，暂无设备验证。
- 安全弹出：**F: 成功路径（GUI）与写锁拒绝路径已实测通过**；可选补充：关闭 S1 后再用 CLI `--eject F` 复验成功路径（与 GUI 共用 `eject_volume`）；跨用户/管理员对照、不同 U 盘（移动固态）仍待验。
- 移除策略数值与 Windows 磁盘策略 UI 的对应关系：D:=1（不允许意外移除）、F:=3（快速删除）已核对；策略 2（更好的性能）尚无实盘样本。
