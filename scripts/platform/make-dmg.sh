#!/bin/sh
# 不依赖 Finder AppleScript 的 DMG 制作（CI/无界面会话下更稳定）
set -e
APP="$1"
OUT="$2"
VOL="${3:-ekd5}"
if [ -z "$APP" ] || [ -z "$OUT" ]; then echo "usage: make-dmg.sh <app> <out.dmg> [volname]" >&2; exit 2; fi
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
cp -R "$APP" "$TMP/$(basename "$APP")"
ln -s /Applications "$TMP/Applications"
mkdir -p "$(dirname "$OUT")"
rm -f "$OUT"
hdiutil create -volname "$VOL" -srcfolder "$TMP" -ov -format UDZO "$OUT" >/dev/null
echo "dmg: $OUT"
