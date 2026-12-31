# 提权版 Spike A/B 对照脚本（需以管理员身份运行）
# 目的：补上 docs/spikes/*.md 里「提权对照」待办：
#   - Spike A：提权重扫同一批样本，量化"打不开的进程句柄"是否消失
#   - Spike B：GetPowerRequestList / WakeTimerList 在提权下与 powercfg 逐条对齐
# 输出：D:\Side\whothehell\spikes\tmp\elevated.txt（UTF-8）
param(
    [string]$OutFile = 'D:\Side\whothehell\spikes\tmp\elevated.txt',
    [int]$HoldSeconds = 120
)

$ErrorActionPreference = 'Continue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)   # D:\Side\whothehell
$bin = Join-Path $root 'spikes\spike0\target\release'
$hs = Join-Path $bin 'handlescan.exe'
$ps_ = Join-Path $bin 'powerscan.exe'
$samples = $PSScriptRoot
$sdir = Join-Path $root 'spikes\tmp'
New-Item -ItemType Directory -Force -Path $sdir | Out-Null

$lines = New-Object System.Collections.Generic.List[string]
function Add-Line([string]$t) { $lines.Add($t) }
function Run([string]$exe, [string[]]$argv) {
    Add-Line ("> $exe " + ($argv -join ' '))
    try { $out = & $exe @argv 2>&1 | Out-String } catch { $out = "EXCEPTION: $_" }
    Add-Line $out.TrimEnd()
    Add-Line ''
}

$elev = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
Add-Line "===== elevated spike run ====="
Add-Line ("elevated   : {0}" -f $elev)
Add-Line ("user       : {0}" -f [Security.Principal.WindowsIdentity]::GetCurrent().Name)
Add-Line ("time       : {0}" -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'))
Add-Line ("os         : {0}" -f (Get-CimInstance Win32_OperatingSystem).Version)
Add-Line ''

# ---- 夹具 ----
Set-Content -Path (Join-Path $sdir 's1.txt') -Value 'spike sample'
Set-Content -Path (Join-Path $sdir 's2.txt') -Value 'spike sample'
Set-Content -Path (Join-Path $sdir 's4.txt') -Value 'spike sample'
$dirlock = Join-Path $sdir 'dirlock'
Remove-Item -Recurse -Force $dirlock -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $dirlock | Out-Null

$procs = @()
foreach ($s in @(
    @{ f = 's01-write-lock.ps1'; a = @('-Path', (Join-Path $sdir 's1.txt')) },
    @{ f = 's02-readonly-open.ps1'; a = @('-Path', (Join-Path $sdir 's2.txt')) },
    @{ f = 's03-dir-lock.ps1'; a = @('-Path', $dirlock) },
    @{ f = 's05-sync-pipe.ps1'; a = @() },
    @{ f = 's06-power-request.ps1'; a = @() },
    @{ f = 's07-wake-timer.ps1'; a = @() }
)) {
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $samples $s.f), '-HoldSeconds', "$HoldSeconds") + $s.a
    $procs += Start-Process -FilePath 'powershell.exe' -ArgumentList $argList -WindowStyle Hidden -PassThru
}
Start-Sleep -Seconds 12
Add-Line ("samples started: {0}" -f (($procs | ForEach-Object { $_.Id }) -join ', '))
Add-Line ''

# ---- Spike A ----
Add-Line '===== Spike A: 提权后的通道 A / 通道 B ====='
Run $hs @('rm', (Join-Path $sdir 's1.txt'))
Run $hs @('rm', $dirlock)
Run $hs @('find', (Join-Path $sdir 's1.txt'))
Run $hs @('find', $dirlock)
Run $hs @('all', '--budget-ms', '5000', '--top', '3')

# ---- Spike B ----
Add-Line '===== Spike B: 提权后的电源四件套 ====='
Run $ps_ @('all')
Run $ps_ @('requests', '--hex')
Add-Line '===== powercfg 对照 ====='
foreach ($sub in @('/requests', '/waketimers', '/lastwake', '/devicequery wake_armed')) {
    Add-Line ("> powercfg $sub")
    try { Add-Line ((& powercfg.exe $sub.Split(' ') 2>&1 | Out-String).TrimEnd()) } catch { Add-Line "EXCEPTION: $_" }
    Add-Line ''
}

# ---- 收尾 ----
foreach ($p in $procs) { try { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } catch { } }
Add-Line 'samples stopped.'

New-Item -ItemType Directory -Force -Path (Split-Path -Parent $OutFile) | Out-Null
[System.IO.File]::WriteAllLines($OutFile, $lines, (New-Object System.Text.UTF8Encoding($false)))
Write-Output ("wrote {0} ({1} lines)" -f $OutFile, $lines.Count)
