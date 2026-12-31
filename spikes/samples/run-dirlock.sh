#!/usr/bin/env bash
# 单场景复测：目录锁 S3
set -u
ROOT=/mnt/d/Side/whodunit
PS="/mnt/c/WINDOWS/System32/WindowsPowerShell/v1.0/powershell.exe"
BIN=$ROOT/spikes/spike0/target/release/handlescan.exe
TMPW='D:\Side\whothehell\spikes\tmp'
rm -rf "$ROOT/spikes/tmp/dirlock"; mkdir -p "$ROOT/spikes/tmp/dirlock"

("$PS" -NoProfile -ExecutionPolicy Bypass -File 'D:\Side\whothehell\spikes\samples\s03-dir-lock.ps1' -Path "$TMPW\\dirlock" -HoldSeconds 60 > /tmp/s3.log 2>&1 &)
sleep 6
echo "--- sample s3 ---"; tr -d '\r' < /tmp/s3.log | head -3
echo "--- 通道 A: rm dirlock ---"; "$BIN" rm "$TMPW\\dirlock" | tr -d '\r'
echo "--- 通道 B: find dirlock ---"; "$BIN" find "$TMPW\\dirlock" | tr -d '\r' | grep -v '^    !' | head -30
echo "--- 通道 B: find dirlock\\build.lock（子进程内无文件句柄，预期无命中） ---"
: > "$ROOT/spikes/tmp/dirlock/build.lock" 2>/dev/null || true
"$BIN" find "$TMPW\\dirlock\\build.lock" | tr -d '\r' | grep -v '^    !' | sed -n '1,12p'

p=$(tr -d '\r' < /tmp/s3.log | grep -o 'pid=[0-9]*' | head -1 | cut -d= -f2)
[ -n "$p" ] && cmd.exe /c "taskkill /f /pid $p" >/dev/null 2>&1 && echo "killed s3 pid=$p"
