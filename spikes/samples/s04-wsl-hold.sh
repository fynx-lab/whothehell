#!/usr/bin/env bash
# S4 — WSL 侧进程持有 Windows 盘上的文件（/mnt/d/...）
# 期望：通道 B 能命中持有该文件的 Windows 侧宿主进程（WSL 的 9p 文件访问经 wslhost/vmmem 走 Windows 句柄）
# 用法：s04-wsl-hold.sh <winpath-via-/mnt> [holdSeconds]
set -u
f="$1"
secs="${2:-120}"
exec 3< "$f"
echo "[S4] wsl-hold    pid=$$  file=$f (hold ${secs}s)"
sleep "$secs"
