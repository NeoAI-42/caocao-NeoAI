#!/bin/sh
# 在新电脑上 git clone 后一次性准备好开发、运行环境的脚本。
#
# 用法:
#   ./scripts/setup.sh                                      # 检查工具链、构建 CLI/WASM；缺少 data/ 时交互式从本地原版安装目录提取
#   ./scripts/setup.sh --from-disk "<安装文件夹>" [CD.ccd]  # 直接从原版安装文件夹（+可选 CD）提取资料
#   ./scripts/setup.sh --skip-data                          # 仅准备工具与构建，跳过资料
set -e
cd "$(dirname "$0")/.."

# 启用仓库自带的 Git hooks（推送到 main 前自动运行核心功能基准）
if [ -d .git ] || [ -f .git ]; then
  git config core.hooksPath "$PWD/.githooks"
fi

MODE="auto"
DISK_DIR=""
CD_FILE=""

while [ $# -gt 0 ]; do
  case "$1" in
    --from-disk)
      MODE="disk"
      DISK_DIR="${2:-}"
      if [ -z "$DISK_DIR" ]; then
        echo "错误: 请在 --from-disk 后指定原版安装文件夹路径。" >&2
        exit 1
      fi
      shift 2
      if [ $# -gt 0 ] && [ "${1#--}" = "$1" ]; then
        CD_FILE="$1"
        shift
      fi
      ;;
    --skip-data)
      MODE="skip"
      shift
      ;;
    -h|--help)
      sed -n '2,7p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "未知选项: $1（请参考 --help）" >&2
      exit 1
      ;;
  esac
done

echo "=== [1/3] 检查必需开发工具 ==="
if ! command -v python3 >/dev/null 2>&1; then
  echo "错误: 需要 python3。请先安装 Python 3。" >&2
  exit 1
fi
echo "  ✓ python3: $(python3 --version 2>&1)"

if [ -f "$HOME/.cargo/env" ]; then
  . "$HOME/.cargo/env"
else
  export PATH="$HOME/.cargo/bin:$PATH"
fi
if ! command -v cargo >/dev/null 2>&1; then
  echo "  ! 未安装 Rust (cargo/rustup)。"
  if [ "${EKD5_AUTO_INSTALL:-0}" = "1" ]; then
    INSTALL_RUST="y"
  elif [ -t 0 ]; then
    printf "现在用 rustup 自动安装 Rust 吗？ [Y/n]: "
    read -r INSTALL_RUST
  else
    INSTALL_RUST="n"
  fi
  case "${INSTALL_RUST:-y}" in
    y|Y|"")
      curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
      if [ -f "$HOME/.cargo/env" ]; then
        . "$HOME/.cargo/env"
      else
        export PATH="$HOME/.cargo/bin:$PATH"
      fi
      ;;
    *)
      echo "请先从 https://rustup.rs 安装 Rust 后重新运行。" >&2
      exit 1
      ;;
  esac
fi
echo "  ✓ rustc: $(rustc --version)"

if command -v rustup >/dev/null 2>&1; then
  if ! rustup target list --installed | grep -q '^wasm32-unknown-unknown$'; then
    echo "  → 正在添加 wasm32-unknown-unknown 目标..."
    rustup target add wasm32-unknown-unknown
  fi
  echo "  ✓ wasm32-unknown-unknown 目标已就绪"
fi

if [ -s "$HOME/.nvm/nvm.sh" ]; then
  set +e
  . "$HOME/.nvm/nvm.sh" >/dev/null 2>&1
  set -e
fi
if command -v node >/dev/null 2>&1; then
  echo "  ✓ node: $(node --version)"
else
  echo "  ! 提示: 未检测到 Node.js。构建桌面/移动外壳或运行浏览器测试时需要 Node.js 22+。"
fi

echo ""
echo "=== [2/3] 构建 CLI 工具与 WASM 引擎 ==="
cargo build --release -p ekd5-cli
sh scripts/build-web.sh

echo ""
echo "=== [3/3] 准备游戏资料 data/ ==="
if [ "$MODE" = "skip" ]; then
  echo "  → 已指定 --skip-data：跳过资料准备。"
elif [ "$MODE" = "disk" ]; then
  ./target/release/ekd5 extract "$DISK_DIR" data
  if [ -n "$CD_FILE" ]; then
    python3 -I scripts/extract-cd.py "$CD_FILE" data
  fi
elif [ -f data/DATA.E5 ]; then
  echo "  ✓ 已有的 data/ 文件夹已就绪。"
elif [ -t 0 ]; then
  printf "原版《曹操传》安装文件夹路径（内含 EKD5.EXE；留空跳过）: "
  read -r SRC_DIR
  if [ -n "$SRC_DIR" ]; then
    ./target/release/ekd5 extract "$SRC_DIR" data
    printf "（可选）CD 映像(.ccd) 路径（无则按 Enter）: "
    read -r SRC_CD
    if [ -n "$SRC_CD" ]; then
      python3 -I scripts/extract-cd.py "$SRC_CD" data
    fi
  else
    echo "  → 已跳过 data/ 准备，稍后可重新执行 ./scripts/setup.sh。"
  fi
else
  echo "  ! 缺少 data/。请执行 ./scripts/setup.sh --from-disk \"<原版安装目录>\" 准备资料。"
fi

echo ""
echo "=== 运行检查 ==="
if [ -f data/DATA.E5 ]; then
  SMOKE_DIR=$(mktemp -d)
  ./target/release/ekd5 shots data "$SMOKE_DIR" 60 60 >/dev/null
  rm -rf "$SMOKE_DIR"
  echo "  ✓ 引擎无头运行及数据读取正常！"
else
  echo "  ! 尚未准备好 data/，已跳过引擎运行检查。"
fi

echo ""
echo "准备完成！常用命令:"
echo "  - 本地浏览器运行: sh scripts/dev.sh（http://localhost:8080）"
echo "  - 构建 Web:      sh scripts/build-web.sh"
echo "  - 继续 AI 工作:  在此文件夹中运行 claude 或 agy（自动识别 CLAUDE.md · AGENTS.md）"