# 对照诊断：Start-Process -Verb RunAs 拉起的提权 PowerShell 的 token 权限（会弹 UAC）
$out = 'D:\Side\whothehell\spikes\tmp\whoami-ps.txt'
Remove-Item $out -ErrorAction SilentlyContinue
$cmd = "whoami /priv *> '$out'; whoami /groups *>> '$out'"
Start-Process powershell.exe -Verb RunAs -ArgumentList @('-NoProfile', '-Command', $cmd) -WindowStyle Hidden
for ($i = 0; $i -lt 90; $i++) {
    if ((Test-Path $out) -and ((Get-Item $out).Length -gt 100)) { break }
    Start-Sleep -Milliseconds 1000
}
if (Test-Path $out) { Write-Output ("ok size=" + (Get-Item $out).Length) } else { Write-Output "no output (UAC 未确认?)" }
