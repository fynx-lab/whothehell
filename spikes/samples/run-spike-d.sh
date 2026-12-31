#!/usr/bin/env bash
# Spike D 验证编排：S9 播放样本 → 会话列表 → 静音 → 峰值归零 → 取消静音
set -u
ROOT=/mnt/d/Side/whodunit
PS="/mnt/c/WINDOWS/System32/WindowsPowerShell/v1.0/powershell.exe"
BIN=$ROOT/spikes/spike0/target/release/audioscan.exe
LOGD=/tmp/spiked
mkdir -p "$LOGD"
python3 - <<'PY'
f='/mnt/d/Side/whodunit/spikes/samples/s09-audio-play.ps1'
b=open(f,'rb').read()
if not b.startswith(b'\xef\xbb\xbf'):
    open(f,'wb').write(b'\xef\xbb\xbf'+b); print('BOM + s09')
PY

echo "===== 启动 S9（循环播放 440Hz 正弦波） ====="
("$PS" -NoProfile -ExecutionPolicy Bypass -File 'D:\Side\whothehell\spikes\samples\s09-audio-play.ps1' -HoldSeconds 90 > "$LOGD/s9.log" 2>&1 &)
sleep 8
tr -d '\r' < "$LOGD/s9.log" | head -3
PID9=$(tr -d '\r' < "$LOGD/s9.log" | grep -o 'pid=[0-9]*' | head -1 | cut -d= -f2)
echo "S9 pid=$PID9"

echo
echo "===== 1) 会话列表 + 2 秒采样 ====="
"$BIN" sessions --watch 2000 | tr -d '\r'

echo
echo "===== 2) 静音 S9（audioscan mute $PID9 on） ====="
"$BIN" mute "$PID9" on | tr -d '\r'

echo
echo "===== 3) 静音后再采样 2 秒（期望该会话 MaxPeak 归零 / Mute=MUTE） ====="
"$BIN" sessions --watch 2000 | tr -d '\r' | grep -E 'PID|MaxPeak|powershell|Active=|采样 '

echo
echo "===== 4) 取消静音 ====="
"$BIN" mute "$PID9" off | tr -d '\r'

echo
echo "===== 5) 取消静音后再采样（期望恢复非零峰值） ====="
"$BIN" sessions --watch 2000 | tr -d '\r' | grep -E 'MaxPeak|powershell|采样 '

[ -n "$PID9" ] && cmd.exe /c "taskkill /f /pid $PID9" >/dev/null 2>&1 && echo "killed s9 pid=$PID9"
