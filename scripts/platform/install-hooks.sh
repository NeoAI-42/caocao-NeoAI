#!/bin/sh
# 为当前仓库启用版本化的 Git hooks（推送 main 前自动跑核心基准）。
set -e
cd "$(dirname "$0")/../.."
git config core.hooksPath "$PWD/.githooks"
echo "Git hooks 已启用：$PWD/.githooks"
