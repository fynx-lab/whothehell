#!/usr/bin/env bash
# 通过 UAC 启动指定的提权 PowerShell 脚本并等它产出文件
# 用法：launch-elevated.sh <script.ps1 文件名（在 samples 目录里）> <输出文件名（在 spikes/tmp 里）> [等待秒数]
set -u
PS="/mnt/c/WINDOWS/System32/WindowsPowerShell/v1.0/powershell.exe"
SAMPLES=/mnt/d/Side/whodunit/spikes/samples
TMP=/mnt/d/Side/whodunit/spikes/tmp
SCRIPT="${1:-run-elevated-spike.ps1}"
OUTNAME="${2:-elevated.txt}"
WAIT="${3:-240}"
OUT="$TMP/$OUTNAME"
mkdir -p "$TMP"
rm -f "$OUT"

python3 - "$SCRIPT" <<'PY'
import sys
f='/mnt/d/Side/whodunit/spikes/samples/'+sys.argv[1]
b=open(f,'rb').read()
if not b.startswith(b'\xef\xbb\xbf'):
    open(f,'wb').write(b'\xef\xbb\xbf'+b); print('BOM +', sys.argv[1])
PY

"$PS" -NoProfile -Command "Start-Process powershell.exe -Verb RunAs -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','D:\\Side\\whothehell\\spikes\\samples\\$SCRIPT' -WindowStyle Hidden" 2>&1 | tr -d '\r'

i=0
while [ "$i" -lt "$WAIT" ]; do
  if [ -f "$OUT" ]; then echo "ready after ${i}s: $OUT"; exit 0; fi
  sleep 1; i=$((i+1))
done
echo "TIMEOUT: ${WAIT}s 内没等到 $OUT（UAC 未确认？）"
exit 1
