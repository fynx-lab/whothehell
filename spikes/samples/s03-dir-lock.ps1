# S3 — 目录锁：模拟「VS / 构建工具把 build 目录当工作目录或枚举它」
# 做法：拉起一个子进程，把它的工作目录设为目标目录 → 该进程的 PEB 会长期持有这个目录的句柄
#       （PowerShell 的 Set-Location 不改进程工作目录，所以必须用 Start-Process -WorkingDirectory）
# 期望：通道 A（Restart Manager）对目录返回 rc=5（不支持目录）；通道 B 必须命中该子进程
param(
    [Parameter(Mandatory = $true)][string]$Path,
    [int]$HoldSeconds = 120,
    [string]$Tag = "S3"
)

$dir = (Resolve-Path $Path).Path
$child = Start-Process -FilePath "powershell.exe" `
    -ArgumentList @('-NoProfile', '-Command', "Start-Sleep -Seconds $HoldSeconds") `
    -WorkingDirectory $dir -WindowStyle Hidden -PassThru
Write-Output ("[{0}] dir-cwd      pid={1}  dir={2}" -f $Tag, $child.Id, $dir)
Start-Sleep -Seconds ($HoldSeconds + 2)
