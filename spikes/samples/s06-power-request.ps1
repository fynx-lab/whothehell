# S6 — 用 PowerCreateRequest 持有「保持唤醒」请求（防休眠）
# 对应 docs/research/02-winapi-feasibility.md F4 验收第 1 条：工具必须报出它 + reason
# 注意：GetPowerRequestList 需要管理员（见 docs/spikes/power.md），所以本样本要在**提权**的 powerscan 下才看得到
param(
    [int]$HoldSeconds = 120,
    [string]$Reason = "Whothehell spike B: hold system awake",
    [string]$Tag = "S6"
)

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

public static class WhothehellPowerRequest
{
    [StructLayout(LayoutKind.Explicit)]
    public struct REASON_UNION
    {
        [FieldOffset(0)] public IntPtr SimpleReasonString;
        [FieldOffset(0)] public IntPtr LocalizedReasonModule;
        [FieldOffset(8)] public uint LocalizedReasonId;
        [FieldOffset(12)] public uint ReasonStringCount;
        [FieldOffset(16)] public IntPtr ReasonStrings;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct REASON_CONTEXT
    {
        public uint Version;
        public uint Flags;
        public REASON_UNION Reason;
    }

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern IntPtr PowerCreateRequest(ref REASON_CONTEXT ctx);

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool PowerSetRequest(IntPtr h, int type);

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool PowerClearRequest(IntPtr h, int type);

    public static IntPtr Create(uint type, string reason, out int lastError)
    {
        REASON_CONTEXT ctx = new REASON_CONTEXT();
        ctx.Version = 0;      // POWER_REQUEST_CONTEXT_VERSION
        ctx.Flags = 1;        // POWER_REQUEST_CONTEXT_SIMPLE_STRING
        ctx.Reason.SimpleReasonString = Marshal.StringToHGlobalUni(reason);
        IntPtr h = PowerCreateRequest(ref ctx);
        lastError = Marshal.GetLastWin32Error();
        if (h != IntPtr.Zero && h != new IntPtr(-1))
        {
            if (!PowerSetRequest(h, (int)type)) { lastError = Marshal.GetLastWin32Error(); }
        }
        return h;
    }

    public static void Clear(IntPtr h, uint type)
    {
        if (h != IntPtr.Zero && h != new IntPtr(-1)) { PowerClearRequest(h, (int)type); }
    }
}
"@

# 1 = PowerRequestSystemRequired（防自动睡眠）
$err = 0
$h = [WhothehellPowerRequest]::Create(1, $Reason, [ref]$err)
Write-Output ("[{0}] power-req   pid={1}  type=SystemRequired handle={2} err={3} reason='{4}'" -f $Tag, $PID, $h, $err, $Reason)
$deadline = (Get-Date).AddSeconds($HoldSeconds)
while ((Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
[WhothehellPowerRequest]::Clear($h, 1)
