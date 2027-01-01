#!/bin/sh
# 原生桌面/移动包冒烟：全新数据目录 → 导入资料包 → 进入游戏 → 存档/读档（带 fixture）.
# 用法：sh scripts/platform/smoke-app.sh <app-binary> <data.zip> [label]
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
APP_BIN=$1
DATA_ZIP=$2
LABEL=${3:-app}
if [ ! -x "$APP_BIN" ]; then echo "找不到可执行文件：$APP_BIN" >&2; exit 2; fi
if [ ! -f "$DATA_ZIP" ]; then echo "找不到资料包：$DATA_ZIP" >&2; exit 2; fi
TMP=${TMPDIR:-/tmp}
OUT="$TMP/ekd5-$LABEL-smoke-$$.json"
LOG="$TMP/ekd5-$LABEL-smoke-$$.log"
DATA_DIR="$TMP/ekd5-$LABEL-data-$$"
rm -rf "$OUT" "$LOG" "$DATA_DIR"
mkdir -p "$DATA_DIR"
FILE_FIXTURE="$ROOT/shell/tests/fixtures/camp-save.json"
EKD5_SMOKE=1 EKD5_APP_DATA_DIR="$DATA_DIR" EKD5_IMPORT_ZIP="$DATA_ZIP" EKD5_SMOKE_SAVE="$FILE_FIXTURE" EKD5_SMOKE_OUT="$OUT" "$APP_BIN" --smoke-test > "$LOG" 2>&1 &
PID=$!
OK=0
if EKD5_REQUIRE_DATA=1 EKD5_REQUIRE_FULL=1 node "$ROOT/scripts/platform/wait-smoke.mjs" "$OUT" 150; then OK=1; fi
if [ "$OK" != "1" ]; then
  echo "[$LABEL] smoke FAIL:" >&2
  cat "$LOG" >&2 || true
  kill "$PID" 2>/dev/null || true
fi
wait "$PID" 2>/dev/null || true
rm -rf "$DATA_DIR" "$OUT" "$LOG"
[ "$OK" = "1" ] || exit 1
echo "[$LABEL] smoke PASS"
