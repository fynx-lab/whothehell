# 启动 whothehell.exe 并把内容滚到底部后截图（给「谁占着这个端口」结果图用）
param(
    [string]$Exe = 'D:\Side\whothehell\target\release\whothehell.exe',
    [string]$Shot = 'D:\Side\whothehell\spikes\tmp\ui-scrolled.png',
    [string]$Arg = '--port 18082',
    [int]$PageDowns = 3,
    [int]$WaitMs = 1500
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class W32b {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
}
"@
$p = Start-Process -FilePath $Exe -ArgumentList @($Arg) -PassThru
$hwnd = [IntPtr]::Zero
for ($k = 0; $k -lt 80; $k++) {
    $p.Refresh()
    if ($p.HasExited) { break }
    if ($p.MainWindowHandle -ne [IntPtr]::Zero) { $hwnd = $p.MainWindowHandle; break }
    Start-Sleep -Milliseconds 50
}
Start-Sleep -Milliseconds $WaitMs
$r = New-Object W32b+RECT
for ($j = 0; $j -lt 30; $j++) {
    $p.Refresh()
    $hwnd = $p.MainWindowHandle
    if ($hwnd -ne [IntPtr]::Zero) {
        [W32b]::GetWindowRect($hwnd, [ref]$r) | Out-Null
        if (($r.R - $r.L) -gt 200) { break }
    }
    Start-Sleep -Milliseconds 200
}
[W32b]::SetForegroundWindow($hwnd) | Out-Null
Start-Sleep -Milliseconds 400
for ($i = 0; $i -lt $PageDowns; $i++) { [System.Windows.Forms.SendKeys]::SendWait("{PGDN}"); Start-Sleep -Milliseconds 350 }
Start-Sleep -Milliseconds 600
[W32b]::GetWindowRect($hwnd, [ref]$r) | Out-Null
$w = $r.R - $r.L; $h = $r.B - $r.T
$bmp = New-Object System.Drawing.Bitmap $w, $h
$g = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $g.GetHdc()
$ok = [W32b]::PrintWindow($hwnd, $hdc, 2)
$g.ReleaseHdc($hdc)
if (-not $ok) { $g.CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size) }
$bmp.Save($Shot, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose(); $bmp.Dispose()
Write-Output ("shot: {0} ({1}x{2})" -f $Shot, $w, $h)
try { if (-not $p.HasExited) { $p.Kill() } } catch { }
