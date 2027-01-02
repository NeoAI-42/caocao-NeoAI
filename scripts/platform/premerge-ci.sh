#!/bin/sh
# 合入 main 前的核心功能基准门禁（需要本地 data/ 原版资料）。
# 用法：sh scripts/platform/premerge-ci.sh
set -e
cd "$(dirname "$0")/../.."
export PATH="$HOME/.cargo/bin:$PATH"

# Windows 优先：配置了 Windows 构建机（.env.local / EKD5_WIN_HOST）且可达时，整套门禁转到 Windows 执行；
# 未配置或不可达自动回退本机（见 scripts/platform/win-remote.mjs），也可用 EKD5_LOCAL=1 强制本机。
if [ "${EKD5_LOCAL:-0}" != "1" ] && node scripts/platform/win-remote.mjs --probe >/dev/null 2>&1; then
  exec node scripts/platform/win-remote.mjs gate
fi

if [ ! -f data/DATA.E5 ]; then
  echo "缺少 data/DATA.E5：核心基准测试需要原版游戏资料。" >&2
  echo "请先在具备 data/ 的开发环境中运行 sh scripts/platform/premerge-ci.sh。" >&2
  exit 1
fi

if [ ! -d shell/node_modules ]; then
  npm ci --prefix shell
fi

echo "== [1/6] Rust 单元测试"
cargo test --workspace --locked

echo "== [2/6] 构建 CLI 与 Web WASM"
cargo build --release --locked -p ekd5-cli
sh scripts/build-web.sh

echo "== [3/6] 浏览器核心基准 E2E（首页按钮/开始游戏/设置/旧版存档/保存读取/高清头像、出击操作与金手指界面）"
node shell/tests/package-e2e.mjs --mode web --root web --data data --label premerge

echo "== [4/6] 引擎级本阵基准（购买/卖出/选人上场）"
CLI=./target/release/ekd5
[ -x ./target/release/ekd5.exe ] && CLI=./target/release/ekd5.exe
"$CLI" camp-baseline data shell/tests/fixtures/camp-save.json

echo "== [5/6] 前两关自动通关（三条路线）"
node scripts/platform/play-first-two.mjs --out /tmp/ekd5-premerge-first-two

echo "== [6/6] 全组合基准（原版 / 功勋 / 金手指×原版 / 金手指×功勋；全分支通关、宝物道具、人物加入）"
node scripts/platform/premerge-combos.mjs --out /tmp/ekd5-premerge-combos

echo "== 核心功能基准全部通过"
