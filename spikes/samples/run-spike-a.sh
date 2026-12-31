#!/usr/bin/env bash
# Spike A 验证编排：起样本 → 通道 A/B 各查一遍 → 收尾
# 用法：bash spikes/samples/run-spike-a.sh
set -u
ROOT=/mnt/d/Side/whodunit
PS="/mnt/c/WINDOWS/System32/WindowsPowerShell/v1.0/powershell.exe"
BIN=$ROOT/spikes/spike0/target/release/handlescan.exe
TMPW='D:\Side\whothehell\spikes\tmp'
TMP=$ROOT/spikes/tmp
LOGD=/tmp/spikea
mkdir -p "$TMP" "$LOGD"
printf 'spike A sample file\n' > "$TMP/s1.txt"
printf 'spike A sample file\n' > "$TMP/s2.txt"
printf 'spike A sample file\n' > "$TMP/s4.txt"
rm -rf "$TMP/dirlock"; mkdir -p "$TMP/dirlock"

pid_of() { # pid_of <logfile>
  for i in $(seq 1 40); do
    p=$(tr -d '\r' < "$1" 2>/dev/null | grep -o 'pid=[0-9]*' | head -1 | cut -d= -f2)
    [ -n "$p" ] && { echo "$p"; return; }
    sleep 0.25
  done
}

echo "===== 启动样本 ====="
"$PS" -NoProfile -ExecutionPolicy Bypass -File 'D:\Side\whothehell\spikes\samples\s01-write-lock.ps1'   -Path 'D:\Side\whothehell\spikes\tmp\s1.txt' -HoldSeconds 90 > "$LOGD/s1.log" 2>&1 &
"$PS" -NoProfile -ExecutionPolicy Bypass -File 'D:\Side\whothehell\spikes\samples\s02-readonly-open.ps1' -Path 'D:\Side\whothehell\spikes\tmp\s2.txt' -HoldSeconds 90 > "$LOGD/s2.log" 2>&1 &
"$PS" -NoProfile -ExecutionPolicy Bypass -File 'D:\Side\whothehell\spikes\samples\s03-dir-lock.ps1'      -Path 'D:\Side\whothehell\spikes\tmp\dirlock' -HoldSeconds 90 > "$LOGD/s3.log" 2>&1 &
"$PS" -NoProfile -ExecutionPolicy Bypass -File 'D:\Side\whothehell\spikes\samples\s05-sync-pipe.ps1'      -HoldSeconds 90 > "$LOGD/s5.log" 2>&1 &
bash "$ROOT/spikes/samples/s04-wsl-hold.sh" "$TMP/s4.txt" 90 > "$LOGD/s4.log" 2>&1 &
sleep 12
for n in 1 2 3 4 5; do echo "--- sample s$n ---"; tr -d '\r' < "$LOGD/s$n.log" | head -4; done

echo
echo "===== 通道 A（Restart Manager） ====="
echo "-- s1.txt（写锁）"; "$BIN" rm "$TMPW\\s1.txt" | tr -d '\r'
echo "-- s2.txt（只读）"; "$BIN" rm "$TMPW\\s2.txt" | tr -d '\r'
echo "-- dirlock（目录）"; "$BIN" rm "$TMPW\\dirlock" | tr -d '\r'
echo "-- s4.txt（WSL 持有）"; "$BIN" rm "$TMPW\\s4.txt" | tr -d '\r'

echo
echo "===== 通道 B（句柄表深扫） ====="
for t in s1.txt s2.txt s4.txt dirlock; do
  echo "-- find $t"
  "$BIN" find "$TMPW\\$t" | tr -d '\r' | grep -v '^\[t\]'
done

echo
echo "===== 通道 B：全表取名 + 预算截断（此时管道样本正持有挂起写入） ====="
"$BIN" all --budget-ms 5000 --top 5 | tr -d '\r' | tail -14

echo
echo "===== 收尾：结束样本 ====="
for n in 1 2 3 4 5; do
  p=$(pid_of "$LOGD/s$n.log")
  if [ -n "$p" ]; then cmd.exe /c "taskkill /f /pid $p" > /dev/null 2>&1 && echo "killed s$n pid=$p"; fi
done
pkill -f 's04-wsl-hold.sh' 2>/dev/null && echo "killed s4 (wsl bash)"
