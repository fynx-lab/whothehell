#!/usr/bin/env bash
# S8 单场景：MemoryMappedFile 占用能否被通道 B 发现
set -u
ROOT=/mnt/d/Side/whodunit
PS="/mnt/c/WINDOWS/System32/WindowsPowerShell/v1.0/powershell.exe"
BIN=$ROOT/spikes/spike0/target/release/handlescan.exe
TMPW='D:\Side\whodunit\spikes\tmp'
mkdir -p "$ROOT/spikes/tmp"
printf 'mmap sample\n' > "$ROOT/spikes/tmp/s8.txt"
python3 - <<'PY'
f='/mnt/d/Side/whodunit/spikes/samples/s08-mmap.ps1'
b=open(f,'rb').read()
if not b.startswith(b'\xef\xbb\xbf'): open(f,'wb').write(b'\xef\xbb\xbf'+b); print('BOM + s08')
PY
("$PS" -NoProfile -ExecutionPolicy Bypass -File 'D:\Side\whodunit\spikes\samples\s08-mmap.ps1' -Path "$TMPW\\s8.txt" -HoldSeconds 60 > /tmp/s8.log 2>&1 &)
sleep 6
echo "--- sample s8 ---"; tr -d '\r' < /tmp/s8.log | head -3
echo "--- 通道 A: rm s8.txt ---"; "$BIN" rm "$TMPW\\s8.txt" | tr -d '\r'
echo "--- 通道 B: find s8.txt ---"; "$BIN" find "$TMPW\\s8.txt" | tr -d '\r' | grep -v '^    !' | sed -n '1,16p'
p=$(tr -d '\r' < /tmp/s8.log | grep -o 'pid=[0-9]*' | head -1 | cut -d= -f2)
[ -n "$p" ] && cmd.exe /c "taskkill /f /pid $p" >/dev/null 2>&1 && echo "killed s8 pid=$p"
