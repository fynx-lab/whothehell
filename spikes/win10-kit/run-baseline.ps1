# Whothehell — Win10 19045 基线测试套件（一键跑完，产出报告文件）
# 用法（在 Win10 机器上，普通 PowerShell 即可；想跑提权项就用“以管理员身份运行”）：
#   powershell -NoProfile -ExecutionPolicy Bypass -File .\run-baseline.ps1
# 结果写到脚本同目录的 win10-baseline-<时间>.txt，把它发回即可。
param([string]$OutFile = "")

$ErrorActionPreference = 'Continue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$root = $PSScriptRoot
$bin = Join-Path $root 'bin'
$samples = Join-Path $root 'samples'
$tmp = Join-Path $root 'tmp'
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
if ($OutFile -eq "") {
    $OutFile = Join-Path $root ("win10-baseline-{0}.txt" -f (Get-Date -Format 'yyyyMMdd-HHmmss'))
}

$L = New-Object System.Collections.Generic.List[string]
function Say([string]$t) { $L.Add($t); Write-Host $t }
function Section([string]$t) { Say ""; Say ("===== " + $t + " =====") }
function Run([string]$exe, [string[]]$argv) {
    Say ("> " + (Split-Path -Leaf $exe) + " " + ($argv -join ' '))
    if (-not (Test-Path $exe)) { Say "  !! 找不到 exe：$exe"; return }
    try {
        $out = & $exe @argv 2>&1 | Out-String
        $code = $LASTEXITCODE
        Say $out.TrimEnd()
        Say ("  [exit=" + $code + "]")
    } catch { Say ("EXCEPTION: " + $_) }
}

# ---------------------------------------------------------------- 0. 环境
Section "0. 环境 / 版本"
$cv = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
Say ("ComputerName   : " + $env:COMPUTERNAME)
Say ("User           : " + [Security.Principal.WindowsIdentity]::GetCurrent().Name)
$elev = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
Say ("Elevated       : " + $elev)
Say ("ProductName    : " + $cv.ProductName)
Say ("DisplayVersion : " + $cv.DisplayVersion)
Say ("CurrentBuild   : " + $cv.CurrentBuildNumber + "." + $cv.UBR + "  (BuildBranch=" + $cv.BuildBranch + ")")
Say ("OSVersion      : " + [System.Environment]::OSVersion.Version.ToString())
Say ("Arch           : " + $env:PROCESSOR_ARCHITECTURE + " / " + $env:PROCESSOR_IDENTIFIER)
$rel = $cv.CurrentBuildNumber
if ("$rel" -eq "19045") { Say "==> 版本判定：Windows 10 22H2 (19045) ✅ 本次基线目标" }
elseif ("$rel" -match '^19044$') { Say "==> 版本判定：Windows 10 21H2 / LTSC 2021 (19044) ✅ 可以当基线（与 19045 同属 19041 平台）" }
elseif ("$rel" -match '^190(41|42|43)$') { Say "==> 版本判定：Windows 10 19041/19042/19043（同属 19041 平台，也能跑；但不计作 19044/19045 基线，除非升到 22H2）" }
elseif ([int]"$rel" -ge 22000) { Say "==> 版本判定：这是 Windows 11，不是 Win10 基线" }
else { Say "==> 版本判定：build $rel（非 1904x）" }
Say ("Defender 实时保护: " + (Get-MpComputerStatus -ErrorAction SilentlyContinue | Select-Object -ExpandProperty RealTimeProtectionEnabled))
Say ("vcruntime140.dll: " + (Test-Path 'C:\Windows\System32\vcruntime140.dll') + "   (False = 没装 VC++ 运行库；静态 CRT 的 kit 不再需要它)")
Say ("bin 内容       : " + ((Get-ChildItem $bin | ForEach-Object { $_.Name + "(" + [math]::Round($_.Length / 1KB) + "KB)" }) -join ", "))

# ---------------------------------------------------------------- 1. 类型索引（Spike A 关键指标）
Section "1. handlescan types（关键：File 类型索引在 Win10 上是否仍是 42）"
Run (Join-Path $bin 'handlescan.exe') @('types')

# ---------------------------------------------------------------- 2. 通道 A/B 对照
Section "2. 通道 A(RM) / 通道 B(句柄表) 对照：写锁 / 只读 / 目录"
$sdir = $tmp
Set-Content -Path (Join-Path $sdir 's1.txt') -Value 'whothehell baseline sample'
Set-Content -Path (Join-Path $sdir 's2.txt') -Value 'whothehell baseline sample'
$dirlock = Join-Path $sdir 'dirlock'
Remove-Item -Recurse -Force $dirlock -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $dirlock | Out-Null

$procs = @()
foreach ($s in @(
    @{ f = 's01-write-lock.ps1';    a = @('-Path', (Join-Path $sdir 's1.txt')) },
    @{ f = 's02-readonly-open.ps1'; a = @('-Path', (Join-Path $sdir 's2.txt')) },
    @{ f = 's03-dir-lock.ps1';      a = @('-Path', $dirlock) }
)) {
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $samples $s.f), '-HoldSeconds', '70') + $s.a
    $procs += Start-Process -FilePath 'powershell.exe' -ArgumentList $argList -WindowStyle Hidden -PassThru
}
Start-Sleep -Seconds 12
Say ("samples pids: " + (($procs | ForEach-Object { $_.Id }) -join ', '))

Run (Join-Path $bin 'handlescan.exe') @('rm', (Join-Path $sdir 's1.txt'))
Run (Join-Path $bin 'handlescan.exe') @('rm', (Join-Path $sdir 's2.txt'))
Run (Join-Path $bin 'handlescan.exe') @('rm', $dirlock)
Run (Join-Path $bin 'handlescan.exe') @('find', (Join-Path $sdir 's1.txt'))
Run (Join-Path $bin 'handlescan.exe') @('find', (Join-Path $sdir 's2.txt'))
Run (Join-Path $bin 'handlescan.exe') @('find', $dirlock)

Section "3. handlescan all（全表取名 + 预算 5 s）"
Run (Join-Path $bin 'handlescan.exe') @('all', '--budget-ms', '5000', '--top', '3')

foreach ($p in $procs) { try { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } catch { } }

# ---------------------------------------------------------------- 4. 电源（Spike B）
Section "4. powerscan（Spike B）：lastwake / wake / requests / timers"
Run (Join-Path $bin 'powerscan.exe') @('all')
foreach ($sub in @('/lastwake', '/waketimers', '/requests', '/devicequery wake_armed')) {
    Say ("> powercfg " + $sub)
    try { Say ((& powercfg.exe $sub.Split(' ') 2>&1 | Out-String).TrimEnd()) } catch { Say "EXCEPTION: $_" }
}

# ---------------------------------------------------------------- 5. 音频（Spike D）
Section "5. audioscan：端点 / 会话"
Run (Join-Path $bin 'audioscan.exe') @('devices')
Run (Join-Path $bin 'audioscan.exe') @('sessions')

# ---------------------------------------------------------------- 6. 结果文件
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $OutFile) | Out-Null
[System.IO.File]::WriteAllLines($OutFile, $L, (New-Object System.Text.UTF8Encoding($false)))
Write-Host ""
Write-Host ("===== 报告已写入：" + $OutFile + "（共 " + $L.Count + " 行）—— 把这个文件发回即可 =====")
