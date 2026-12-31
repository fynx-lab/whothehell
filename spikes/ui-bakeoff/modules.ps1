# 探测三个 UI 样例会加载哪些图形栈 DLL（判断它是否走 GPU）
$base = 'D:\Side\whothehell\spikes\ui-bakeoff'
$apps = @(
    @{ name = 'cpui-hello';  exe = "$base\cpui-hello\target\release\cpui-hello.exe" },
    @{ name = 'slint-hello'; exe = "$base\slint-hello\target\release\slint-hello.exe" },
    @{ name = 'gpui-hello';  exe = "$base\gpui-hello\target\release\gpui-hello.exe" }
)
$pat = 'd3d11|d3d12|dxgi|dcomp|opengl32|libEGL|libGLES|vulkan|d2d1|dwrite|dwmapi|gdi32|softbuffer|nvoglv|nvwgf2|igd'
foreach ($a in $apps) {
    $p = Start-Process -FilePath $a.exe -PassThru
    Start-Sleep -Milliseconds 2500
    $mods = @()
    try { $mods = $p.Modules | ForEach-Object { $_.ModuleName } } catch { }
    $hit = $mods | Where-Object { $_ -match $pat } | Sort-Object -Unique
    Write-Output ("{0,-12} {1}" -f $a.name, ($hit -join ', '))
    try { if (-not $p.HasExited) { $p.Kill() } } catch { }
    Start-Sleep -Milliseconds 600
}
