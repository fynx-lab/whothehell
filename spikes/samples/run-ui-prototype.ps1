# 启动 whothehell.exe，量内存/初检耗时，并截一张窗口图（验证 CPUI 渲染 + 中文）
# 可选 -Target <路径>：启动时就把该路径交给应用自动深扫（用于截“谁占着这个文件”的结果图）
# 可选 -WaitMs：窗口出现后再等多久才截图/量内存（深扫 4 s 左右，结果图请给 9000）
param(
    [string]$Exe = 'D:\Side\whothehell\target\release\whothehell.exe',
    [string]$Shot = 'D:\Side\whothehell\spikes\tmp\whothehell-ui.png',
    [string]$Target = '',
    [int]$WaitMs = 2500,
    [string]$Extra = ''
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class W32 {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
}
"@
$sw = [System.Diagnostics.Stopwatch]::StartNew()
if ($Target -ne '' -and $Extra -ne '') {
    $p = Start-Process -FilePath $Exe -ArgumentList @($Target, $Extra) -PassThru
} elseif ($Target -ne '') {
    $p = Start-Process -FilePath $Exe -ArgumentList @($Target) -PassThru
} elseif ($Extra -ne '') {
    $p = Start-Process -FilePath $Exe -ArgumentList @($Extra) -PassThru
} else {
    $p = Start-Process -FilePath $Exe -PassThru
}
$hwnd = [IntPtr]::Zero
while ($sw.ElapsedMilliseconds -lt 15000) {
    $p.Refresh()
    if ($p.HasExited) { break }
    if ($p.MainWindowHandle -ne [IntPtr]::Zero) { $hwnd = $p.MainWindowHandle; break }
    Start-Sleep -Milliseconds 5
}
$sw.Stop()
Write-Output ("window visible after {0} ms (pid {1})" -f $sw.ElapsedMilliseconds, $p.Id)
Start-Sleep -Milliseconds $WaitMs
$p.Refresh()
Write-Output ("WorkingSet {0:N1} MB / Private {1:N1} MB" -f ($p.WorkingSet64 / 1MB), ($p.PrivateMemorySize64 / 1MB))

$r = New-Object W32+RECT
for ($k = 0; $k -lt 25; $k++) {
    $p.Refresh()
    $hwnd = $p.MainWindowHandle
    if ($hwnd -ne [IntPtr]::Zero) {
        [W32]::GetWindowRect($hwnd, [ref]$r) | Out-Null
        if (($r.R - $r.L) -gt 200) { break }
    }
    Start-Sleep -Milliseconds 200
}
if ($hwnd -ne [IntPtr]::Zero) {
    [W32]::SetForegroundWindow($hwnd) | Out-Null
    Start-Sleep -Milliseconds 500
    [W32]::GetWindowRect($hwnd, [ref]$r) | Out-Null
    $w = $r.R - $r.L; $h = $r.B - $r.T
    if ($w -gt 0 -and $h -gt 0) {
        $bmp = New-Object System.Drawing.Bitmap $w, $h
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        $hdc = $g.GetHdc()
        $ok = [W32]::PrintWindow($hwnd, $hdc, 2)
        $g.ReleaseHdc($hdc)
        if (-not $ok) { $g.CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size) }
        $bmp.Save($Shot, [System.Drawing.Imaging.ImageFormat]::Png)
        $g.Dispose(); $bmp.Dispose()
        Write-Output ("shot: {0} ({1}x{2})" -f $Shot, $w, $h)
    }
}
try { if (-not $p.HasExited) { $p.Kill() } } catch { }
