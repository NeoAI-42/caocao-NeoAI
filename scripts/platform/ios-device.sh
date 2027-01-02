#!/bin/sh
# iOS 真机（iPhone/iPad，arm64）构建与安装脚本。
# 用法：
#   sh scripts/platform/ios-device.sh build           构建未签名真机 IPA（可用爱思助手等自签工具安装）
#   sh scripts/platform/ios-device.sh signed          用 Apple 开发团队自动签名，产出 development IPA
#   sh scripts/platform/ios-device.sh install [UDID]  签名构建并安装到已连接的 iPhone（macOS 13+）
#   sh scripts/platform/ios-device.sh device          列出已连接的 iOS 设备
#   sh scripts/platform/ios-device.sh smoke [data.zip] 模拟器完整冒烟：全新安装→导入资料→读档→渲染→存档→重读
# 环境变量：
#   EKD5_IOS_TEAM（或 APPLE_DEVELOPMENT_TEAM）  Apple 开发团队 ID；未设置时从本机 Apple Development 证书推断
#   EKD5_IOS_OUT_DIR / EKD5_IOS_PREFIX     覆盖产物目录 / 文件名前缀（发版流程用）
#   EKD5_IOS_SKIP_WEB=1                    复用已有 shell/dist，不重新构建前端（发版流程用）
#   EKD5_DATA_ZIP                           smoke 使用的资料包（也可作为第二个参数传入）
# 产物默认写入 dists/iOS/。
set -e
cd "$(dirname "$0")/../.."
ROOT="$PWD"
# Homebrew（CocoaPods/libimobiledevice）与 rustup 默认不在非登录 shell 的 PATH 中
export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH"
export LANG="${LANG:-en_US.UTF-8}"

MODE="${1:-build}"
MODE_ARG="${2:-}"
OUT_DIR="${EKD5_IOS_OUT_DIR:-$ROOT/dists/iOS}"
TMP=""
VERSION=""
OUT_PREFIX=""
cleanup() { if [ -n "$TMP" ]; then rm -rf "$TMP"; fi; }
trap cleanup EXIT HUP INT TERM

info() { printf '== %s\n' "$*"; }
die() { printf '错误：%s\n' "$*" >&2; exit 1; }

need_command() {
  command -v "$1" >/dev/null 2>&1 || die "缺少 $1。$2"
}

check_tools() {
  [ "$(uname -s)" = "Darwin" ] || die "iOS 构建只能在 macOS 上进行"
  need_command xcodebuild "请安装完整 Xcode 并运行：sudo xcodebuild -license accept && sudo xcodebuild -runFirstLaunch"
  xcodebuild -version >/dev/null 2>&1 || die "Xcode 未就绪：请先同意许可并完成首次启动：sudo xcodebuild -license accept && sudo xcodebuild -runFirstLaunch"
  xcodebuild -checkFirstLaunchStatus >/dev/null 2>&1 || die "Xcode 首次启动组件未安装：sudo xcodebuild -runFirstLaunch"
  case "$(xcode-select -p 2>/dev/null || true)" in
    */Xcode*.app/Contents/Developer) ;;
    *) die "xcode-select 未指向完整 Xcode：sudo xcode-select -s /Applications/Xcode.app/Contents/Developer" ;;
  esac
  need_command xcodegen "请先安装：brew install xcodegen"
  need_command pod "请先安装 CocoaPods：brew install cocoapods"
  need_command idevicesyslog "请先安装：brew install libimobiledevice"
  need_command rustup "请先安装 Rust（https://rustup.rs）"
  need_command cargo "请先安装 Rust（https://rustup.rs）"
  need_command node "请先安装 Node 22+"
  for TARGET in aarch64-apple-ios aarch64-apple-ios-sim; do
    if ! rustup target list --installed 2>/dev/null | grep -q "^$TARGET$"; then
      info "安装 Rust iOS 目标 $TARGET"
      rustup target add "$TARGET"
    fi
  done
}

ensure_version() {
  [ -n "$VERSION" ] || VERSION="${EKD5_VERSION:-$(node scripts/platform/version.mjs show)}"
  [ -n "$OUT_PREFIX" ] || OUT_PREFIX="${EKD5_IOS_PREFIX:-曹操传原版-高清重置-v$VERSION}"
}

build_web() {
  ensure_version
  export EKD5_VERSION="$VERSION"
  if [ "${EKD5_IOS_SKIP_WEB:-0}" = "1" ]; then
    [ -f shell/dist/index.html ] || die "EKD5_IOS_SKIP_WEB=1 但 shell/dist 不存在"
    info "复用已有 shell/dist（EKD5_IOS_SKIP_WEB=1）"
    return
  fi
  info "构建前端并组装 shell/dist（版本 $VERSION）"
  sh scripts/build-web.sh
  node scripts/platform/stage.mjs
}

prepare_project() {
  if [ ! -f shell/src-tauri/gen/apple/project.yml ]; then
    info "初始化 Tauri iOS 工程（gen/apple，不进 Git）"
    (cd shell && CI=true npx tauri ios init --ci --skip-targets-install)
  fi
  [ -f shell/src-tauri/gen/apple/ekd5-app.xcodeproj/project.pbxproj ] || die "iOS 工程生成不完整，请删除 shell/src-tauri/gen/apple 后重试"
}

# 校验 IPA 内 .app 的标识、版本、最低系统与 arm64 架构
verify_ipa() {
  IPA="$1"
  SIGNED="$2"
  TMP="$(mktemp -d "${TMPDIR:-/tmp}/ekd5-ios-verify.XXXXXX")"
  unzip -q "$IPA" -d "$TMP/ipa"
  APP="$(find "$TMP/ipa/Payload" -maxdepth 1 -type d -name '*.app' | head -1)"
  [ -n "$APP" ] || die "IPA 中没有 Payload/*.app：$IPA"
  BUNDLE_ID="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP/Info.plist")"
  SHORT_VER="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$APP/Info.plist")"
  MIN_OS="$(/usr/libexec/PlistBuddy -c 'Print :MinimumOSVersion' "$APP/Info.plist" 2>/dev/null || echo '未知')"
  EXE="$APP/$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$APP/Info.plist")"
  ARCH="$(file "$EXE" | sed 's/.*: //')"
  case "$ARCH" in
    *arm64*) ;;
    *) die "可执行文件不是 arm64 真机架构：$ARCH" ;;
  esac
  SIGN_INFO="$(codesign -dv "$APP" 2>&1 || true)"
  if [ "$SIGNED" = "1" ]; then
    printf '%s\n' "$SIGN_INFO" | grep -q 'Authority=' || die "签名校验失败：IPA 未签名"
  fi
  printf 'IPA：%s\n' "$IPA"
  printf 'Bundle ID：%s  版本：%s  最低系统：%s  架构：arm64\n' "$BUNDLE_ID" "$SHORT_VER" "$MIN_OS"
  if [ "$SIGNED" = "1" ]; then printf '签名：%s\n' "$(printf '%s\n' "$SIGN_INFO" | grep 'Authority=' | head -1)"; else echo '签名：无（需用 Xcode 或自签工具签名后才能装到 iPhone）'; fi
}

collect_ipa() {
  LABEL="$1"
  IS_SIGNED="$2"
  ensure_version
  IPA="$(find shell/src-tauri/gen/apple/build -type f -name '*.ipa' | head -1)"
  [ -n "$IPA" ] || die "构建成功但未找到 IPA（gen/apple/build）"
  mkdir -p "$OUT_DIR"
  OUT="$OUT_DIR/$OUT_PREFIX-iOS-$LABEL.ipa"
  cp "$IPA" "$OUT"
  verify_ipa "$OUT" "$IS_SIGNED"
  info "已输出：$OUT"
}

resolve_team() {
  TEAM="${EKD5_IOS_TEAM:-${APPLE_DEVELOPMENT_TEAM:-}}"
  if [ -z "$TEAM" ]; then
    TEAM="$(security find-identity -v -p codesigning 2>/dev/null | sed -n 's/.*Apple Development: .*(\([A-Z0-9][A-Z0-9]*\)).*/\1/p' | head -1)"
  fi
  [ -n "$TEAM" ] || die "找不到 Apple 开发团队 ID：先在 Xcode → Settings → Accounts 登录 Apple ID 并连接 iPhone 生成开发证书，或设置 EKD5_IOS_TEAM=<Team ID>"
  printf '%s' "$TEAM"
}

build_unsigned() {
  check_tools
  prepare_project
  build_web
  info "构建未签名 iOS 真机应用（arm64，release）"
  (cd shell && CI=true npx tauri ios build --target aarch64 --no-sign --ci)
  collect_ipa "未签名" 0
}

build_signed() {
  check_tools
  TEAM="$(resolve_team)"
  prepare_project
  build_web
  info "使用开发团队 $TEAM 自动签名构建 iOS 真机应用（arm64，release）"
  (cd shell && CI=true APPLE_DEVELOPMENT_TEAM="$TEAM" npx tauri ios build --target aarch64 --export-method debugging --ci)
  collect_ipa "开发签名" 1
}

smoke_simulator() {
  check_tools
  prepare_project
  ZIP="$MODE_ARG"
  [ -n "$ZIP" ] || ZIP="${EKD5_DATA_ZIP:-}"
  if [ -z "$ZIP" ]; then
    [ -f data/DATA.E5 ] || die "缺少资料包：传入 zip（smoke <data.zip>）、设置 EKD5_DATA_ZIP，或在仓库根目录准备 data/"
    TMP="$(mktemp -d "${TMPDIR:-/tmp}/ekd5-ios-smoke.XXXXXX")"
    ZIP="$TMP/ekd5-smoke-data.zip"
    info "打包资料 data/ → $ZIP"
    (cd data && zip -qr "$ZIP" . -x '.*' 'hd_ai_src/*' 'hd_ai_out/*' 'hd_src/*' 'hd_preview/*' 'hd_codex/*' 'hd_handoff/*' 'codex_hd_test/*')
  fi
  build_web
  info "构建 iOS 模拟器应用（arm64，Debug）"
  (cd shell && CI=true npx tauri ios build --debug --target aarch64-sim --no-sign --ci)
  node scripts/platform/ios-smoke.mjs --zip "$ZIP" --label ios
}

connected_devices() {
  TMP="$(mktemp -d "${TMPDIR:-/tmp}/ekd5-ios-device.XXXXXX")"
  xcrun devicectl list devices --timeout 8 --json-output "$TMP/devices.json" >/dev/null 2>&1 || true
  [ -f "$TMP/devices.json" ] || return 0
  python3 - "$TMP/devices.json" <<'PY'
import json, sys
try:
    data = json.load(open(sys.argv[1]))
except Exception:
    sys.exit(0)
devs = data.get('devices') or data.get('result', {}).get('devices') or []
for d in devs:
    props = d.get('deviceProperties') or {}
    conn = d.get('connectionProperties') or {}
    ident = d.get('identifier') or d.get('udid') or ''
    name = props.get('name') or d.get('name') or ''
    if ident and ('iPhone' in name or 'iPad' in name) and conn.get('tunnelState') != 'unavailable':
        print(ident + '\t' + name)
PY
}

install_device() {
  check_tools
  TEAM="$(resolve_team)"
  build_signed
  APP="$(find shell/src-tauri/gen/apple/build -path '*Products/Applications/*.app' -maxdepth 8 -type d | head -1)"
  [ -n "$APP" ] || die "未找到已签名的 .app（gen/apple/build/*.xcarchive）"
  if [ -n "$MODE_ARG" ]; then
    UDID="$MODE_ARG"
  else
    LIST="$(connected_devices)"
    COUNT="$(printf '%s\n' "$LIST" | grep -c . || true)"
    if [ "$COUNT" -eq 0 ]; then
      die "未找到已连接的 iPhone/iPad：用数据线连接手机、解锁并点“信任”，再确认已开启开发者模式（设置 → 隐私与安全性 → 开发者模式）"
    fi
    if [ "$COUNT" -gt 1 ]; then
      printf '%s\n' "$LIST" | sed 's/^/  /' >&2
      die "检测到多台设备：请把 UDID 作为第二个参数传入：sh scripts/platform/ios-device.sh install <UDID>"
    fi
    UDID="$(printf '%s\n' "$LIST" | head -1 | cut -f1)"
  fi
  info "安装到设备 $UDID"
  xcrun devicectl device install app --device "$UDID" "$APP"
  info "启动应用"
  xcrun devicectl device process launch --device "$UDID" com.ekd5.remake || echo '提示：启动失败时请在手机主屏点击应用图标（首次可能需要在设置中信任开发者证书）'
}

case "$MODE" in
  build) build_unsigned ;;
  signed) build_signed ;;
  install) install_device ;;
  device) xcrun devicectl list devices ;;
  smoke) smoke_simulator ;;
  -h|--help|help)
    sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'
    ;;
  *) die "未知模式：$MODE（可用：build / signed / install / device / smoke）" ;;
esac
