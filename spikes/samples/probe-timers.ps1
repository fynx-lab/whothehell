# 提权探测：WakeTimerList 的 DueTime 是「相对剩余时间」还是「绝对中断时间」？
# 做法：同一会话里隔 15 秒查两次，看数值怎么变；同时和 powercfg /waketimers 的到期时刻对照
# 输出：D:\Side\whothehell\spikes\tmp\timers-probe.txt
param([string]$OutFile = 'D:\Side\whothehell\spikes\tmp\timers-probe.txt')

[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$root = 'D:\Side\whothehell'
$ps_ = Join-Path $root 'spikes\spike0\target\release\powerscan.exe'
$lines = New-Object System.Collections.Generic.List[string]
$lines.Add(("time0 = {0}" -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss')))
$lines.Add((& $ps_ 'timers' 2>&1 | Out-String).TrimEnd())
$lines.Add('')
$lines.Add((& powercfg.exe '/waketimers' 2>&1 | Out-String).TrimEnd())
$lines.Add('')
Start-Sleep -Seconds 15
$lines.Add(("time1 = {0}" -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss')))
$lines.Add((& $ps_ 'timers' 2>&1 | Out-String).TrimEnd())
$lines.Add('')
$lines.Add((& powercfg.exe '/waketimers' 2>&1 | Out-String).TrimEnd())
$lines.Add('')
$lines.Add('--- clock refs ---')
$lines.Add(("GetTickCount64(ms) = {0}" -f [Environment]::TickCount64))
$lines.Add(("UtcNow = {0}" -f (Get-Date).ToUniversalTime().ToString('yyyy-MM-dd HH:mm:ss')))
[System.IO.File]::WriteAllLines($OutFile, $lines, (New-Object System.Text.UTF8Encoding($false)))
