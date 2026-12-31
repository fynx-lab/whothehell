#!/usr/bin/env bash
# Spike B 验证编排（非提权视角也能跑；提权部分见 run-spike-b-elevated.ps1）
set -u
ROOT=/mnt/d/Side/whodunit
PS="/mnt/c/WINDOWS/System32/WindowsPowerShell/v1.0/powershell.exe"
BIN=$ROOT/spikes/spike0/target/release/powerscan.exe
LOGD=/tmp/spikeb
mkdir -p "$LOGD"
python3 - <<'PY'
import glob
for f in glob.glob('/mnt/d/Side/whodunit/spikes/samples/*.ps1'):
    b=open(f,'rb').read()
    if not b.startswith(b'\xef\xbb\xbf'):
        open(f,'wb').write(b'\xef\xbb\xbf'+b); print('BOM +', f.split('/')[-1])
PY

echo "===== 起电源样本（S6 保持唤醒 / S7 定时唤醒器） ====="
"$PS" -NoProfile -ExecutionPolicy Bypass -File 'D:\Side\whothehell\spikes\samples\s06-power-request.ps1' -HoldSeconds 60 > "$LOGD/s6.log" 2>&1 &
"$PS" -NoProfile -ExecutionPolicy Bypass -File 'D:\Side\whothehell\spikes\samples\s07-wake-timer.ps1' -HoldSeconds 60 > "$LOGD/s7.log" 2>&1 &
sleep 12
tr -d '\r' < "$LOGD/s6.log" | head -3
tr -d '\r' < "$LOGD/s7.log" | head -3

echo
echo "===== powerscan（当前权限：$(cmd.exe /c 'net session >nul 2>&1 && echo ELEVATED || echo NOT-ELEVATED' | tr -d '\r')） ====="
"$BIN" all | tr -d '\r'

echo
echo "===== powercfg 对照 ====="
for sub in "/lastwake" "/waketimers" "/requests" "/devicequery wake_armed"; do
  echo "-- powercfg $sub"
  cmd.exe /c "powercfg $sub" 2>&1 | tr -d '\r' | head -12
done

for n in 6 7; do
  p=$(tr -d '\r' < "$LOGD/s$n.log" | grep -o 'pid=[0-9]*' | head -1 | cut -d= -f2)
  [ -n "$p" ] && cmd.exe /c "taskkill /f /pid $p" >/dev/null 2>&1 && echo "killed s$n pid=$p"
done
