#!/bin/sh
# 构建 WASM → web/ekd5_web.wasm。数据位于 web/data（指向由 `ekd5 extract` 从本地原版安装目录提取的 data/ 的文件夹链接）
set -e
cd "$(dirname "$0")/.."
if [ -f "$HOME/.cargo/env" ]; then
  . "$HOME/.cargo/env"
else
  export PATH="$HOME/.cargo/bin:$PATH"
fi
cargo build --release --target wasm32-unknown-unknown -p ekd5-web
cp target/wasm32-unknown-unknown/release/ekd5_web.wasm web/
[ -e web/data ] || [ -L web/data ] || ln -s ../data web/data
ls -la web/ekd5_web.wasm

# 本机有资料时预生成游戏内攻略数据（web/guide-data.js，已忽略、不提交）
if [ -d data ] || [ -L data ]; then python3 scripts/guide-data.py >/dev/null || echo "guide-data: 生成失败（忽略）"; fi
