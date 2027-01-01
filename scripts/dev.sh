#!/bin/sh
# 构建 WASM 后启动本地 Web 服务器（默认端口 8080：PORT=3000 ./scripts/dev.sh）
set -e
cd "$(dirname "$0")/.."

# 多工作环境同步：追踪文件无更改时，启动前自动更新到最新提交
if [ -d .git ] && git fetch origin main >/dev/null 2>&1; then
  if ! git merge-base --is-ancestor origin/main HEAD 2>/dev/null; then
    if [ -z "$(git status --porcelain --untracked-files=no)" ]; then
      echo "自动更新远程(origin/main)最新提交 (git pull --ff-only)..."
      git pull --ff-only origin main
    else
      echo "警告: 远程(origin/main)有新提交，但本地有修改，已跳过自动 pull。" >&2
    fi
  fi
fi

if [ ! -f data/DATA.E5 ]; then
  echo "警告: 缺少 data/DATA.E5。请先执行 ./scripts/setup.sh 准备游戏资料。" >&2
fi

./scripts/build-web.sh
PORT="${PORT:-8080}"
echo ""
echo "启动本地开发服务器（含存档同步 API）→ http://localhost:$PORT"
echo "(按 Ctrl+C 结束；同步存档存放在 sync-data/saves/)"
exec python3 scripts/sync_server.py "$PORT"
