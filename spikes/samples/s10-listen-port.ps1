# S10 — 监听一个 TCP 端口（M3「谁占着这个端口」样本）
# 期望：whothehell --ports <port> 报出本进程（powershell.exe）的 TCP/v4 LISTEN
param(
    [int]$Port = 5199,
    [int]$HoldSeconds = 120,
    [string]$Tag = "S10"
)

$listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Any, $Port)
$listener.Start()
Write-Output ("[{0}] tcp-listen  pid={1}  port={2}" -f $Tag, $PID, $Port)
$deadline = (Get-Date).AddSeconds($HoldSeconds)
while ((Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
$listener.Stop()
