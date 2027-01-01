#!/bin/sh
# （可选）重新生成原版 EKD5.EXE 逆向参考用 Ghidra 反编译转储(re/out/) 的脚本。
# 正常游玩、构建、部署不需要，仅在重新对照原版函数(FUN_xxxxxxxx)时使用。
#
# 用法: GHIDRA_INSTALL_DIR=/path/to/ghidra ./scripts/setup-re.sh "<EKD5.EXE 路径>"
set -e
cd "$(dirname "$0")/.."

EXE_PATH="${1:-}"
if [ -z "$EXE_PATH" ] || [ ! -f "$EXE_PATH" ]; then
  echo "用法: GHIDRA_INSTALL_DIR=/path/to/ghidra ./scripts/setup-re.sh \"<EKD5.EXE 路径>\"" >&2
  exit 1
fi

GHIDRA="${GHIDRA_INSTALL_DIR:-}"
if [ -z "$GHIDRA" ]; then
  for d in "$HOME"/tools/ghidra_* /Applications/ghidra_* /opt/ghidra*; do
    if [ -x "$d/support/analyzeHeadless" ]; then
      GHIDRA="$d"
      break
    fi
  done
fi

if [ -z "$GHIDRA" ] || [ ! -x "$GHIDRA/support/analyzeHeadless" ]; then
  echo "错误: 未找到 Ghidra 的 analyzeHeadless。请设置 GHIDRA_INSTALL_DIR 环境变量。" >&2
  exit 1
fi

mkdir -p re/out
TMP_PROJ=$(mktemp -d)
trap 'rm -rf "$TMP_PROJ"' EXIT

echo "正在进行 Ghidra 无头分析并生成 re/out/ 转储...（需数分钟）"
"$GHIDRA/support/analyzeHeadless" "$TMP_PROJ" ekd5 \
  -import "$EXE_PATH" \
  -scriptPath "$(pwd)/re/scripts" \
  -postScript DumpAll.java "$(pwd)/re/out" \
  -postScript VmHandlers.java "$(pwd)/re/out"

echo "完成: re/out/ (decompiled.c, strings.txt, imports.txt, vm_handlers.c, vm_table.txt)"
