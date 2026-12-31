# 提权探测：WakeTimerList 的 DueTime 语义（相对剩余时间 vs 绝对中断时间）
# 在一个提权会话里：先让 s07 样本武装一个 30 分钟唤醒定时器 → 连查两次（隔 15 s）→ 与 powercfg /waketimers 的绝对到期时刻对照
param([string]$OutFile = 'D:\Side\whothehell\spikes\tmp\timers-probe2.txt')

[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$root = 'D:\Side\whothehell'
$bin = Join-Path $root 'spikes\spike0\target\release\powerscan.exe'
$samples = Join-Path $root 'spikes\samples'
$lines = New-Object System.Collections.Generic.List[string]
function Add-Line([string]$t) { $lines.Add($t) }

$p = Start-Process -FilePath 'powershell.exe' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $samples 's07-wake-timer.ps1'), '-HoldSeconds', '120', '-DueMinutes', '30') -WindowStyle Hidden -PassThru
Start-Sleep -Seconds 5

Add-Line ("t0 local = {0}  (uptime {1:N0} ms)" -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), [Environment]::TickCount64)
Add-Line ((& $bin 'timers' 2>&1 | Out-String).TrimEnd())
Add-Line ((& powercfg.exe '/waketimers' 2>&1 | Out-String).TrimEnd())
Add-Line ''
Start-Sleep -Seconds 15
Add-Line ("t1 local = {0}  (uptime {1:N0} ms)" -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), [Environment]::TickCount64)
Add-Line ((& $bin 'timers' 2>&1 | Out-String).TrimEnd())
Add-Line ((& powercfg.exe '/waketimers' 2>&1 | Out-String).TrimEnd())
Add-Line ''
Start-Sleep -Seconds 15
Add-Line ("t2 local = {0}  (uptime {1:N0} ms)" -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), [Environment]::TickCount64)
Add-Line ((& $bin 'timers' 2>&1 | Out-String).TrimEnd())

try { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } catch { }
[System.IO.File]::WriteAllLines($OutFile, $lines, (New-Object System.Text.UTF8Encoding($false)))
