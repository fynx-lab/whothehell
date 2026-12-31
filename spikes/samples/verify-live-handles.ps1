# CI: 当前 PowerShell 进程持有真实文件句柄；独立的 Whothehell 子进程必须找到它，
# 释放句柄后必须消失。避免 Start-Job 在不同 runner 上引入额外 token/进程隔离差异。
$ErrorActionPreference = 'Stop'
$exe = Join-Path (Split-Path -Parent (Split-Path -Parent $PSScriptRoot)) 'target\release\whothehell.exe'
$scratch = Join-Path $env:TEMP ('whothehell-handle-' + [guid]::NewGuid().ToString('N') + '.txt')
$file = $null
try {
    [System.IO.File]::WriteAllText($scratch, 'Whothehell live handle regression')
    $file = [System.IO.File]::Open($scratch, 'Open', 'Read', 'ReadWrite')
    $holderPid = $PID
    $during = & $exe --scan $scratch 2>&1 | Out-String
    if ($during -notmatch "(?m)^\s*$holderPid\s+(pwsh|powershell)\.exe") {
        Write-Host "诊断：当前 PowerShell PID $holderPid，进程 $((Get-Process -Id $holderPid).ProcessName)"
        & $exe --diagnose-pid-file $holderPid $scratch | Write-Host
        throw "深扫未找到当前进程 PID $holderPid。输出：`n$during"
    }
    Write-Host "占用期间命中 PID $holderPid"

    $file.Dispose()
    $file = $null
    $after = & $exe --scan $scratch 2>&1 | Out-String
    if ($after -match "(?m)^\s*$holderPid\s+(pwsh|powershell)\.exe") {
        throw "释放句柄后仍报 PID $holderPid。输出：`n$after"
    }
    Write-Host "释放后 PID $holderPid 不再出现"
} finally {
    if ($file) { $file.Dispose() }
    Remove-Item -LiteralPath $scratch -Force -ErrorAction SilentlyContinue
}
