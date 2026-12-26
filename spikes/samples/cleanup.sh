#!/usr/bin/env bash
pkill -f run-spike-a.sh 2>/dev/null
cmd.exe /c "taskkill /f /im handlescan.exe" >/dev/null 2>&1
for n in 1 2 3 4 5; do
  f="/tmp/spikea/s$n.log"
  if [ -f "$f" ]; then
    p=$(tr -d '\r' < "$f" | grep -o 'pid=[0-9]*' | head -1 | cut -d= -f2)
    if [ -n "$p" ]; then cmd.exe /c "taskkill /f /pid $p" >/dev/null 2>&1 && echo "killed s$n pid=$p"; fi
  fi
done
pkill -f s04-wsl-hold.sh 2>/dev/null && echo "killed s4"
echo cleaned
