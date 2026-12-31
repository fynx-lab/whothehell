# UI 栈对比测量：exe 体积 + 冷启动到窗口可见 + 空闲内存（工作集/私有）
# 用法：powershell -NoProfile -ExecutionPolicy Bypass -File measure.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)   # D:\Side\whothehell
$base = Join-Path $root 'spikes\ui-bakeoff'
$apps = @(
    @{ name = 'cpui-hello';  exe = (Join-Path $base 'cpui-hello\target\release\cpui-hello.exe') },
    @{ name = 'slint-hello'; exe = (Join-Path $base 'slint-hello\target\release\slint-hello.exe') },
    @{ name = 'gpui-hello';  exe = (Join-Path $base 'gpui-hello\target\release\gpui-hello.exe') }
)

$rows = @()
foreach ($a in $apps) {
    if (-not (Test-Path $a.exe)) { Write-Output ("MISSING {0}" -f $a.exe); continue }
    $sizeKB = [math]::Round((Get-Item $a.exe).Length / 1KB)
    $times = @(); $ws = @(); $priv = @()
    for ($i = 0; $i -lt 3; $i++) {
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $p = Start-Process -FilePath $a.exe -PassThru
        $hwnd = [IntPtr]::Zero
        while ($sw.ElapsedMilliseconds -lt 15000) {
            $p.Refresh()
            if ($p.HasExited) { break }
            if ($p.MainWindowHandle -ne [IntPtr]::Zero) { $hwnd = $p.MainWindowHandle; break }
            Start-Sleep -Milliseconds 5
        }
        $sw.Stop()
        if ($hwnd -ne [IntPtr]::Zero) { $times += $sw.ElapsedMilliseconds }
        Start-Sleep -Milliseconds 1500
        try {
            $p.Refresh()
            $ws += [math]::Round($p.WorkingSet64 / 1MB, 1)
            $priv += [math]::Round($p.PrivateMemorySize64 / 1MB, 1)
        } catch { }
        try { if (-not $p.HasExited) { $p.Kill() } } catch { }
        Start-Sleep -Milliseconds 800
    }
    $rows += [pscustomobject]@{
        app      = $a.name
        exeKB    = $sizeKB
        windowMs = (($times | Measure-Object -Minimum).Minimum)
        wsMB     = (($ws | Measure-Object -Maximum).Maximum)
        privMB   = (($priv | Measure-Object -Maximum).Maximum)
    }
}
$rows | Format-Table -AutoSize
# 追加一句“时间样本/内存样本”方便判断稳定性
Write-Output ("note: windowMs = 3 次里最快的「进程启动→主窗口句柄出现」；wsMB/privMB = 启动 1.5 s 后最大值（3 次）")
