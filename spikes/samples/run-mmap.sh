#!/usr/bin/env bash
# S8 单场景：真正的纯 Section 持有（CreateFileMapping + 关闭 file 句柄）
# 当前产品只深扫 File 类型句柄，因此预期命中 0；运行中的 exe / DLL 由 Restart Manager 覆盖。
set -u
ROOT=/mnt/d/Side/whodunit
PS="/mnt/c/WINDOWS/System32/WindowsPowerShell/v1.0/powershell.exe"
BIN=$ROOT/target/release/whothehell.exe
TMPW='D:\Side\whothehell\spikes\tmp'
mkdir -p "$ROOT/spikes/tmp"
printf 'mmap sample\n' > "$ROOT/spikes/tmp/s8.txt"
("$PS" -NoProfile -ExecutionPolicy Bypass -File 'D:\Side\whothehell\spikes\samples\s08-mmap.ps1' -Path "$TMPW\\s8.txt" -HoldSeconds 30 > /tmp/s8.log 2>&1 &)
sleep 3
echo "--- sample s8 (pure Section) ---"
tr -d '\r' < /tmp/s8.log | head -2
echo "--- whothehell --scan s8.txt ---"
"$BIN" --scan "$TMPW\\s8.txt" | tr -d '\r' | tail -10
rm -f "$ROOT/spikes/tmp/s8.txt"
