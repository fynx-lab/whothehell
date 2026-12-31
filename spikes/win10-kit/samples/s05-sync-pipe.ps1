# S5 — 同步命名管道 + 挂起写入（NtQueryObject 阻塞地雷的复现样本）
# 做法：创建同步命名管道服务端；另一个客户端连上并不断写入直到管道缓冲写满（写入线程阻塞）
# 期望：全表扫描期间**不得挂起**；阻塞型句柄应被超时机制放弃并计入"超时"统计
param(
    [string]$Name = "whothehell-spike-pipe",
    [int]$HoldSeconds = 120,
    [int]$BufferKB = 64,
    [string]$Tag = "S5"
)

Add-Type -TypeDefinition @"
using System;
using System.IO.Pipes;
using System.Threading;

public static class WhothehellPipeHold
{
    public static NamedPipeServerStream Server;
    public static NamedPipeClientStream Client;
    public static Thread Writer;

    public static void Start(string name, int bufferKB)
    {
        Server = new NamedPipeServerStream(name, PipeDirection.InOut, 1, PipeTransmissionMode.Byte, PipeOptions.None, bufferKB * 1024, bufferKB * 1024);
        Client = new NamedPipeClientStream(".", name, PipeDirection.Out, PipeOptions.None);
        var t = new Thread(() => { try { Server.WaitForConnection(); } catch { } });
        t.IsBackground = true;
        t.Start();
        Client.Connect(3000);
        Writer = new Thread(() =>
        {
            var buf = new byte[4096];
            // 一直写到把管道缓冲灌满：Write 会阻塞在 pending I/O 上，这正是触发句柄查询阻塞的状态
            while (true) { Client.Write(buf, 0, buf.Length); }
        });
        Writer.IsBackground = true;
        Writer.Start();
    }
}
"@

[WhothehellPipeHold]::Start($Name, $BufferKB)
Write-Output ("[{0}] sync-pipe   pid={1}  name=\\.\pipe\{2} (buffer {3} KB)" -f $Tag, $PID, $Name, $BufferKB)
$deadline = (Get-Date).AddSeconds($HoldSeconds)
while ((Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
