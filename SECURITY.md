# 安全策略

## 汇报安全问题

请**不要直接开公开 issue**。通过 GitHub 的 [Privately report a vulnerability](https://docs.github.com/en/code-security/security-advisories/guidance-on-reporting-and-writing-information-about-vulnerabilities/privately-reporting-a-security-vulnerability)
（仓库 Security → Report a vulnerability）联系维护者；或发邮件到仓库所有者 `z4none` 的 GitHub 公开邮箱。

请尽量附上：Windows 版本（`winver`）、是否管理员、复现步骤、`whodunit --scan <path>` 或 `--power` 的原始输出。
48 小时内会得到首次回复。

## 范围（什么算安全问题）

Whodunit 的设计红线是 **零常驻 · 零联网 · 零驱动 · 零注入 · 零遥测**（见 `docs/plan.md` §1.6）。
按这个前提，以下算：

- **提权路径**：`ShellExecuteW runas` 拉起 `--elevated-worker`、参数拼装、临时输出文件（`%TEMP%\whodunit-elev-*.txt`）
  的注入/竞争/越权问题（例如被本地低权限进程预置文件、参数被劫持、结果文件泄漏他人数据）。
- **信息泄漏**：工具把不该写的敏感路径/用户名写进日志、报告、命令行或临时文件。
- **拒绝服务**：深扫/提权 worker 被子进程或恶意句柄拖死、内存无界、递归/缓冲溢出。
- **杀软/EDR 误判相关**：能让工具被当成 HackTool 的行为（这是产品级风险，见 `docs/plan.md` 风险 R1）。
- **依赖**：`cargo audit` 级别的依赖漏洞（当前运行时依赖仅 `windows` 与 `cpui`）。

## 不在范围（设计如此，不是漏洞）

- 工具本身能**枚举全系统句柄、列进程、静音音频会话**——这是产品功能，不是提权/越权；它**不会**关远端句柄、
  不杀进程、不写系统配置、不装服务、不常驻、不联网。
- 默认**非管理员**运行，结果不全会在界面上如实标注；「以管理员重扫」只在用户点击时弹一次 UAC。
- 未签名的 release exe 会触发 SmartScreen —— 签名计划见 `docs/plan.md` 风险 R10。

## 提权结果文件

提权 worker 使用随机 GUID 文件名，在同目录先完整写入临时文件，再重命名发布；父进程仅接收带提权标记和结束记录的结果。报告读取后删除，异常退出可能留下临时文件。此标记用于检测误用或截断，不能代替 Windows 文件访问控制。

## 支持版本

只有 `main` 分支的最新 release 接受安全修复（当前处于 Phase 0/1 原型阶段，无长期支持版本）。
