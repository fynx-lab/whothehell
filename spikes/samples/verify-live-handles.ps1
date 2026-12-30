# CI: 在真实子进程中持有共享只读文件句柄，验证深扫命中及释放后消失。
# 在 Windows PowerShell 5.1 中使用 UTF-8 BOM 保存本文件。
$ErrorActionPreference = 'Stop'
$exe = Join-Path (Split-Path -Parent (Split-Path -Parent $PSScriptRoot)) 'target\release\whodunit.exe'
$scratch = Join-Path $env:TEMP ('whodunit-handle-' + [guid]::NewGuid().ToString('N') + '.txt')
$holder = $null
try {
    [System.IO.File]::WriteAllText($scratch, 'Whodunit live handle regression')
    $holder = Start-Job -ArgumentList $scratch -ScriptBlock {
        param($path)
        $file = [System.IO.File]::Open($path, 'Open', 'Read', 'ReadWrite')
        try {
            Write-Output "READY $PID"
            Start-Sleep -Seconds 30
        } finally {
            $file.Dispose()
        }
    }
    $holderPid = $null
    for ($i = 0; $i -lt 60; $i++) {
        $ready = Receive-Job $holder -Keep | Out-String
        if ($ready -match 'READY (\d+)') {
            $holderPid = [int]$Matches[1]
            break
        }
        Start-Sleep -Milliseconds 200
    }
    if (-not $holderPid) { throw '占用样本未成功启动' }
    $during = & $exe --scan $scratch 2>&1 | Out-String
    if ($during -notmatch "(?m)^\s*$holderPid\s+(pwsh|powershell)\.exe") {
        throw "深扫未找到样本 PID $holderPid。输出：`n$during"
    }
    Write-Host "占用期间命中 PID $holderPid"

    Stop-Job $holder
    Remove-Job $holder -Force
    $holder = $null
    $after = & $exe --scan $scratch 2>&1 | Out-String
    if ($after -match "(?m)^\s*$holderPid\s+(pwsh|powershell)\.exe") {
        throw "样本退出后仍报 PID $holderPid。输出：`n$after"
    }
    Write-Host "释放后 PID $holderPid 不再出现"
} finally {
    if ($holder) {
        Stop-Job $holder -ErrorAction SilentlyContinue
        Remove-Job $holder -Force -ErrorAction SilentlyContinue
    }
    Remove-Item -LiteralPath $scratch -Force -ErrorAction SilentlyContinue
}
