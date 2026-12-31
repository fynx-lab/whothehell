# Whothehell U 盘实测脚本：真实 U 盘插上后，用 -Drive F（按实际盘符改）
# 只在一个可写分区创建临时文件，测试结束自动删除；不会写入 EFI 分区，也不会执行弹出。
# 用法：
#   powershell -NoProfile -ExecutionPolicy Bypass -File .\spikes\samples\run-usb-test.ps1 -Drive F
# 可选 -TestDirectory 指定盘上目录（默认盘符根目录，例如 D:\Side\whothehell\spikes\tmp 用于非 U 盘自测）
param(
    [string]$Drive = 'F',
    [string]$Exe = 'D:\Side\whothehell\dist\whothehell.exe',
    [string]$TestDirectory = ''
)
$ErrorActionPreference = 'Stop'
try { [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false) } catch { }

$Drive = $Drive.TrimEnd(':', '\', '/').ToUpperInvariant()
if (-not (Test-Path -LiteralPath $Exe)) { throw "找不到 whothehell.exe：$Exe" }
if (-not (Test-Path -LiteralPath "${Drive}:\")) { throw "盘符不存在：${Drive}:" }
if ($TestDirectory -eq '') { $TestDirectory = "${Drive}:\" }
if (-not (Test-Path -LiteralPath $TestDirectory)) { throw "测试目录不存在：$TestDirectory" }

$fileName = "whothehell-usb-$([guid]::NewGuid().ToString('N').Substring(0, 10)).txt"
$file = Join-Path $TestDirectory $fileName
$expectProcess = if ($PSVersionTable.PSEdition -eq 'Core') { 'pwsh' } else { 'powershell' }
$fail = 0

function Show-Result([string]$Name, [bool]$Ok, [string]$Detail = '') {
    if ($Ok) { Write-Host ("PASS  {0} {1}" -f $Name, $Detail) }
    else { Write-Host ("FAIL  {0} {1}" -f $Name, $Detail); $script:fail++ }
}
function Read-Utf8([string]$Text) { return ($Text -replace "`r", '') }
function Has-Holder([string]$Output, [int]$HolderPid) {
    return [bool]($Output -match ("(?m)^\s*{0}\s+(powershell|pwsh)\.exe\b" -f $HolderPid))
}

Write-Host "== Whothehell USB test =="
Write-Host "exe=$Exe  drive=${Drive}:  holderPid=$PID  file=$file"

# 1) 卷识别
$volOut = Read-Utf8 (& $Exe --volumes 2>&1 | Out-String)
Write-Host "`n--- --volumes ---"
Write-Host $volOut
$driveLine = ($volOut -split "`n" | Where-Object { $_ -match ("^{0}:\s" -f $Drive) } | Select-Object -First 1)
$isUsb = ($driveLine -match 'USB 总线|可移动')
Show-Result '-Volumes 看到盘符' ([bool]$driveLine) ($driveLine -replace '\s+', ' ')
Show-Result '-Volumes 识别 USB/可移动' $isUsb

[System.IO.File]::WriteAllText($file, "whothehell usb test $fileName")
try {
    # 2) S1 独占写锁：文件级 --scan
    $fs = [System.IO.File]::Open($file, 'Open', 'ReadWrite', 'None')
    try {
        $out1 = Read-Utf8 (& $Exe --scan $file 2>&1 | Out-String)
        Write-Host "`n--- --scan (S1 WriteLock) ---"
        Write-Host $out1
        Show-Result '文件级 S1 命中本轮 PowerShell PID' (Has-Holder $out1 $PID)

        # 3) 卷级 --usb-scan：应命中同一 PID 且对象名包含测试文件名
        $out2 = Read-Utf8 (& $Exe --usb-scan "${Drive}:" 2>&1 | Out-String)
        Write-Host "`n--- --usb-scan ${Drive}: (S1 WriteLock) ---"
        Write-Host $out2
        $volHit = (Has-Holder $out2 $PID) -and ($out2 -match [regex]::Escape($fileName))
        Show-Result '卷级 S1 命中测试文件句柄' $volHit
    } finally {
        $fs.Dispose()
    }

    # 4) 释放后重扫应消失
    $out3 = Read-Utf8 (& $Exe --scan $file 2>&1 | Out-String)
    Write-Host "`n--- --scan (S1 已释放) ---"
    Write-Host $out3
    Show-Result '释放后文件级不再报本 PID' (-not (Has-Holder $out3 $PID))

    # 5) S2 只读共享占用：验证 exFAT 旧版 FileId 回退与只读句柄
    $fs2 = [System.IO.File]::Open($file, 'Open', 'Read', 'ReadWrite')
    try {
        $out4 = Read-Utf8 (& $Exe --scan $file 2>&1 | Out-String)
        Write-Host "`n--- --scan (S2 ReadOnly) ---"
        Write-Host $out4
        Show-Result '文件级 S2 只读命中本轮 PowerShell PID' (Has-Holder $out4 $PID)
    } finally {
        $fs2.Dispose()
    }
} finally {
    Remove-Item -LiteralPath $file -Force -ErrorAction SilentlyContinue
}
$still = Test-Path -LiteralPath $file
Show-Result '临时文件已清理' (-not $still)
if ($fail -gt 0) { Write-Host "`n结果：$fail 项 FAIL"; exit 1 }
Write-Host "`n结果：全部 PASS"
