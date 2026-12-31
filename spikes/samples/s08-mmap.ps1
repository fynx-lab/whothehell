# S8 — 真正的纯 Section 句柄占用：CreateFileMapping + MapViewOfFile，然后立刻 CloseHandle(file)。
# 这样进程句柄表里只有 Section 句柄（以及映射视图），没有 File 类型句柄。
# 用途：验证 Whothehell 当前“只查 File 类型句柄”的深扫会不会漏掉映射持有。
# 用法：s08-mmap.ps1 -Path <文件> [-HoldSeconds 120]
param(
    [Parameter(Mandatory = $true)][string]$Path,
    [int]$HoldSeconds = 120,
    [string]$Tag = "S8"
)

Add-Type -TypeDefinition @"
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;

public static class WhothehellPureSection
{
    static IntPtr file = IntPtr.Zero;
    static IntPtr mapping = IntPtr.Zero;
    static IntPtr view = IntPtr.Zero;

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr CreateFileW(string name, uint access, uint share, IntPtr security, uint disposition, uint flags, IntPtr template);

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr CreateFileMappingW(IntPtr file, IntPtr security, uint protect, uint maxHigh, uint maxLow, string name);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern IntPtr MapViewOfFile(IntPtr mapping, uint access, uint offHigh, uint offLow, UIntPtr bytes);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool UnmapViewOfFile(IntPtr address);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool CloseHandle(IntPtr handle);

    public static string Map(string path)
    {
        const uint GENERIC_READ_WRITE = 0xC0000000;
        const uint SHARE_READ_WRITE = 3; // 不含 FILE_SHARE_DELETE：映射期间删除应失败
        const uint OPEN_EXISTING = 3;
        const uint FILE_ATTRIBUTE_NORMAL = 0x80;
        const uint PAGE_READWRITE = 0x04;
        const uint FILE_MAP_ALL_ACCESS = 0xF001F;
        const uint INVALID_HANDLE_VALUE = 0xFFFFFFFF;

        file = CreateFileW(path, GENERIC_READ_WRITE, SHARE_READ_WRITE, IntPtr.Zero, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, IntPtr.Zero);
        if (file == new IntPtr(INVALID_HANDLE_VALUE) || file == IntPtr.Zero)
            throw new Win32Exception(Marshal.GetLastWin32Error(), "CreateFileW failed: " + path);

        mapping = CreateFileMappingW(file, IntPtr.Zero, PAGE_READWRITE, 0, 0, "whothehell_s8_pure");
        int mapError = Marshal.GetLastWin32Error();
        // 关键：映射对象已经引用文件，立即关闭原始 File 句柄；进程只剩 Section 句柄 + 视图。
        if (file != IntPtr.Zero) { CloseHandle(file); file = IntPtr.Zero; }
        if (mapping == IntPtr.Zero || mapping == new IntPtr(INVALID_HANDLE_VALUE))
            throw new Win32Exception(mapError, "CreateFileMappingW failed");

        view = MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, UIntPtr.Zero);
        if (view == IntPtr.Zero)
            throw new Win32Exception(Marshal.GetLastWin32Error(), "MapViewOfFile failed");
        return "section";
    }

    public static void Release()
    {
        if (view != IntPtr.Zero) { UnmapViewOfFile(view); view = IntPtr.Zero; }
        if (mapping != IntPtr.Zero) { CloseHandle(mapping); mapping = IntPtr.Zero; }
    }
}
"@

[WhothehellPureSection]::Map($Path) | Out-Null
Write-Output ("[{0}] pure-section pid={1}  file={2} (Section 句柄持有中，无 File 句柄)" -f $Tag, $PID, $Path)
$deadline = (Get-Date).AddSeconds($HoldSeconds)
while ((Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
[WhothehellPureSection]::Release()
