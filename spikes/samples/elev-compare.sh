#!/usr/bin/env bash
# 提权复核实验：同一路径、同一时刻，三种方式各扫一遍，对比「打不开的进程句柄」
#   1) 非提权 --scan（不弹 UAC）
#   2) --elevated-scan（ShellExecuteW runas，弹 UAC 一次）
#   3) 提权 PowerShell 里跑 --scan（Start-Process -Verb RunAs，弹 UAC 一次）
set -u
ROOT=/mnt/d/Side/whodunit
PS="/mnt/c/WINDOWS/System32/WindowsPowerShell/v1.0/powershell.exe"
BIN=$ROOT/target/release/whothehell.exe
TMP=$ROOT/spikes/tmp
mkdir -p "$TMP"
printf 'elev compare\n' > "$TMP\elev-compare.txt" 2>/dev/null || printf 'elev compare\n' > /mnt/d/Side/whodunit/spikes/tmp/elev-compare.txt
OUT3="$TMP/elev-ps.txt"
rm -f /mnt/d/Side/whodunit/spikes/tmp/elev-ps.txt

# 样本：s01 写锁，保持
nohup "$PS" -NoProfile -ExecutionPolicy Bypass -File 'D:\Side\whothehell\spikes\samples\s01-write-lock.ps1' -Path 'D:\Side\whothehell\spikes\tmp\elev-compare.txt' -HoldSeconds 240 > /tmp/elevcmp-sample.log 2>&1 &
sleep 5
echo "sample: $(tr -d '\r' < /tmp/elevcmp-sample.log | head -1)"

echo "=== 1) 非提权 --scan ==="
"$BIN" --scan 'D:\Side\whothehell\spikes\tmp\elev-compare.txt' 2>&1 | tr -d '\r' | grep -E '统计|命中|错误' | head -3

echo "=== 2) --elevated-scan（ShellExecuteW runas，UAC #1）==="
timeout 120 "$BIN" --elevated-scan 'D:\Side\whothehell\spikes\tmp\elev-compare.txt' 2>&1 | tr -d '\r' | grep -E 'worker|统计|失败|超时|提权' | head -4

echo "=== 3) 提权 PowerShell 里跑 --scan（Start-Process -Verb RunAs，UAC #2）==="
"$PS" -NoProfile -Command "Start-Process powershell.exe -Verb RunAs -ArgumentList '-NoProfile','-Command',\"& 'D:\Side\whothehell\target\release\whothehell.exe' --scan 'D:\Side\whothehell\spikes\tmp\elev-compare.txt' *> 'D:\Side\whothehell\spikes\tmp\elev-ps.txt'\" -WindowStyle Hidden" 2>&1 | tr -d '\r' | head -2
for i in $(seq 1 90); do
  if [ -s /mnt/d/Side/whodunit/spikes/tmp/elev-ps.txt ]; then break; fi
  sleep 1
done
if [ -s /mnt/d/Side/whodunit/spikes/tmp/elev-ps.txt ]; then
  tr -d '\r' < /mnt/d/Side/whodunit/spikes/tmp/elev-ps.txt | grep -E '提权|统计|命中' | head -4
else
  echo "（90 s 内没等到提权 PowerShell 的输出 —— UAC 未确认？）"
fi

p=$(tr -d '\r' < /tmp/elevcmp-sample.log | grep -o 'pid=[0-9]*' | head -1 | cut -d= -f2)
[ -n "$p" ] && cmd.exe /c "taskkill /f /pid $p" >/dev/null 2>&1 && echo "sample killed ($p)"
