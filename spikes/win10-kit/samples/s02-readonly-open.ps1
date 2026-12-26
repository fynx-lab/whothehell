# S2 — 只读打开（共享读）：典型「只读句柄」场景（资源管理器预览、编辑器打开但不改）
# 期望：通道 A（Restart Manager）报不出；通道 B 必须命中
param(
    [Parameter(Mandatory = $true)][string]$Path,
    [int]$HoldSeconds = 120,
    [string]$Tag = "S2"
)

$fs = [System.IO.File]::Open($Path, 'Open', 'Read', 'ReadWrite')
Write-Output ("[{0}] read-only   pid={1}  file={2}" -f $Tag, $PID, $Path)
$deadline = (Get-Date).AddSeconds($HoldSeconds)
while ((Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
$fs.Close()
