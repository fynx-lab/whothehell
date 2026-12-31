#!/usr/bin/env bash
# 追加验证：播放进程被强杀后，WASAPI 会话是否残留为 Expired
set -u
ROOT=/mnt/d/Side/whodunit
PS="/mnt/c/WINDOWS/System32/WindowsPowerShell/v1.0/powershell.exe"
BIN=$ROOT/spikes/spike0/target/release/audioscan.exe
LOGD=/tmp/spiked
mkdir -p "$LOGD"
("$PS" -NoProfile -ExecutionPolicy Bypass -File 'D:\Side\whothehell\spikes\samples\s09-audio-play.ps1' -HoldSeconds 60 > "$LOGD/s9b.log" 2>&1 &)
sleep 7
PID9=$(tr -d '\r' < "$LOGD/s9b.log" | grep -o 'pid=[0-9]*' | head -1 | cut -d= -f2)
echo "S9 pid=$PID9 播放中："
"$BIN" sessions | tr -d '\r' | grep -E 'PID|powershell|Active='
echo
cmd.exe /c "taskkill /f /pid $PID9" >/dev/null 2>&1 && echo "已强杀 s9 pid=$PID9"
sleep 3
echo "强杀后（该 PID 的会话状态应为 Expired）："
"$BIN" sessions | tr -d '\r' | grep -E 'PID|powershell|Active='
