# S7 — 创建一个可唤醒系统的定时器（WakeTimerList 样本）
# 用 CreateWaitableTimer + SetWaitableTimer(fResume=TRUE)：注册一个 30 分钟后的唤醒定时器
# 期望：提权下 powerscan timers / powercfg /waketimers 能看到它
param(
    [int]$HoldSeconds = 120,
    [int]$DueMinutes = 30,
    [string]$Tag = "S7"
)

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

public static class WhothehellWakeTimer
{
    [StructLayout(LayoutKind.Sequential)]
    public struct LARGE_INTEGER { public long QuadPart; }

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern IntPtr CreateWaitableTimer(IntPtr attrs, bool manualReset, string name);

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool SetWaitableTimer(IntPtr h, ref LARGE_INTEGER dueTime, int period,
        IntPtr completionRoutine, IntPtr arg, bool fResume);

    public static IntPtr Arm(int dueMinutes, out int err)
    {
        IntPtr h = CreateWaitableTimer(IntPtr.Zero, false, null);
        if (h == IntPtr.Zero) { err = Marshal.GetLastWin32Error(); return h; }
        LARGE_INTEGER due = new LARGE_INTEGER();
        due.QuadPart = -((long)dueMinutes * 60L * 10000000L); // 相对时间，100ns，负数
        bool ok = SetWaitableTimer(h, ref due, 0, IntPtr.Zero, IntPtr.Zero, true);
        err = ok ? 0 : Marshal.GetLastWin32Error();
        return h;
    }
}
"@

$err = 0
$h = [WhothehellWakeTimer]::Arm($DueMinutes, [ref]$err)
Write-Output ("[{0}] wake-timer  pid={1}  handle={2} dueIn={3}min err={4}" -f $Tag, $PID, $h, $DueMinutes, $err)
$deadline = (Get-Date).AddSeconds($HoldSeconds)
while ((Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
