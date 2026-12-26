# S1 — 写锁（独占）：PowerShell 打开文件且不带 FileShare，等价于「Word/Excel 打开后的写锁」
# 期望：通道 A（Restart Manager）命中本脚本 PID；通道 B 也命中
param(
    [Parameter(Mandatory = $true)][string]$Path,
    [int]$HoldSeconds = 120,
    [string]$Tag = "S1"
)

$fs = [System.IO.File]::Open($Path, 'OpenOrCreate', 'ReadWrite', 'None')
Write-Output ("[{0}] write-lock  pid={1}  file={2}" -f $Tag, $PID, $Path)
$deadline = (Get-Date).AddSeconds($HoldSeconds)
while ((Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
$fs.Close()
