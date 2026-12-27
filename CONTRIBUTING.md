# 参与 Whodunit

先说清楚这个项目是什么、不是什么（详见 `docs/plan.md`）：

- **是**：Windows 上的「元凶定位器」——文件删不掉 / U 盘拔不出 / 端口起不来 / 电脑不睡 / 不知道谁在出声，
  打开就告诉你**谁干的 + 为什么 + 怎么处理**。
- **不是**：电脑管家、常驻监控、清理工具。**零常驻 · 零联网 · 零驱动 · 零注入 · 零遥测**是红线。

## 开发环境

- Windows 10 1904x 或 Windows 11（x64）；Rust stable（≥ 1.89，当前 CI 用最新 stable）
- 构建：`cargo build --release --workspace` → `target/release/whodunit.exe`（单文件、静态 CRT）
- CLI 自检：`whodunit.exe --types` / `--scan <path>` / `--ports <port>` / `--power` / `--listening`

## 必须遵守的三条硬约束

1. **静态 CRT**：仓库根的 `.cargo/config.toml` 已经设了 `+crt-static`，**不要去掉**。
   release 构建不允许依赖 `VCRUNTIME140.dll` / `api-ms-win-crt-*.dll`（CI 有 `dumpbin` 门禁；
   背景：2026-12-27 在干净的 Win10 IoT LTSC 上，动态 CRT 的 exe 加载阶段静默失败，整份基线报告空白）。
2. **不静默提权**：提权只在用户点击「以管理员重扫 / 刷新」时弹一次 UAC；被拒绝要说清楚，不反复弹。
   提权后的 worker 要自己启用 `SeDebugPrivilege`（否则等于白提权，见 `docs/spikes/ui-prototype.md` §10）。
3. **拿不到就说拿不到**：非管理员打不开的进程、阻塞被熔断的 PID、被过滤掉的零计数电源请求……
   都要如实显示数字，不编、不猜、不把“可能不全”说成“全部”。

## 目录

| 路径 | 内容 |
|---|---|
| `crates/core` | UI 无关的探测层：`handles`（句柄深扫）、`audio`（WASAPI 会话）、`ports`、`power`、`elevate` |
| `crates/ui` | CPUI 界面（`whodunit.exe`：GUI + CLI 同体） |
| `spikes/` | Phase 0 验证代码与样本（`spike0` 命令行验证、`samples` 复现脚本、`win10-kit` Win10 基线套件） |
| `docs/plan.md` | 决策总纲；`docs/research/*` 调研；`docs/spikes/*` 实测报告 |

## 提交前

```powershell
cargo build --release --workspace
cargo test --workspace --release
# 若改了探测逻辑：跑一遍对应的样本（spikes/samples/*.ps1）并在会话语境里对照 CLI 输出
```

`.ps1` 脚本必须是 **UTF-8 with BOM**（Windows PowerShell 5.1 否则按 GBK 解析中文注释，直接语法错）。

## 报告问题

- Bug / 需求：开 issue，附 Windows 版本（`winver`）+ 是否管理员 + 复现步骤 + `whodunit --scan` 的原始输出。
- 安全：见 `SECURITY.md`。
