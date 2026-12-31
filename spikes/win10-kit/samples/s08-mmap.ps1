# S8 — 内存映射（MemoryMappedFile）+ 关闭文件句柄，只留 Section 句柄
# 目的：验证通道 B（只查 File 类型句柄）能否看见"映射持有"这种占用形态
# 期望（待验证）：可能**看不见** —— Windows 上映射文件的句柄类型是 Section，不是 File
# 用法：s08-mmap.ps1 -Path <文件> [-HoldSeconds 120]
param(
    [Parameter(Mandatory = $true)][string]$Path,
    [int]$HoldSeconds = 120,
    [string]$Tag = "S8"
)

Add-Type -TypeDefinition @"
using System;
using System.IO;
using System.IO.MemoryMappedFiles;

public static class WhothehellMmap
{
    public static MemoryMappedFile Map(string path)
    {
        // leaveOpen=false：映射建立后立刻关掉 FileStream 的 File 句柄，只剩 Section 句柄
        // 注意：name 必须给非 null 值，否则 CreateFromFile 重载在 PowerShell 5.1 下解析失败
        FileStream fs = new FileStream(path, FileMode.Open, FileAccess.ReadWrite, FileShare.ReadWrite);
        return MemoryMappedFile.CreateFromFile(fs, "whothehell_s8_map", 0, MemoryMappedFileAccess.ReadWrite, HandleInheritability.None, false);
    }
}
"@

$mmf = [WhothehellMmap]::Map($Path)
Write-Output ("[{0}] mmap        pid={1}  file={2} (Section 句柄持有中)" -f $Tag, $PID, $Path)
$deadline = (Get-Date).AddSeconds($HoldSeconds)
while ((Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
$mmf.Dispose()
