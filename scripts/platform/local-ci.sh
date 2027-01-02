#!/bin/sh
# 本机自动化构建与冒烟测试（不依赖任何云端 CI，也不上传 GitHub）。
# 用法：sh scripts/platform/local-ci.sh
# 可选环境变量：
#   EKD5_DATA_ZIP=/path/data.zip    测试用资料包（不设置时自动打包本地 data/）
#   EKD5_SKIP_ANDROID=1             跳过 Android 构建
#   EKD5_SKIP_IOS=1                 跳过 macOS 上的 iOS 构建与模拟器完整冒烟
#   EKD5_TEST_BUILD=1               强制按测试包构建（非 main 分支默认即为测试包）
# 分支测试包：在非 main 分支运行时不改版本号，产物名带 -test-<分支>-<短哈希>，输出到 dists/test/；
# main 分支运行才递增版本号并把正式包写入 dists/。GitHub Actions 仍只在 main/标签构建并发布。
# 产物输出到 dists/ 或 dists/test/（只有在冒烟通过后才会写入）
set -e
cd "$(dirname "$0")/../.."
export PATH="$HOME/.cargo/bin:$PATH"

# Windows 优先：测试、Web 安装包、资源包、Android APK+冒烟、Windows 安装包都在 Windows 构建机上做；
# 本机 macOS 只保留 macOS 安装包与原生冒烟（见 scripts/platform/win-release.mjs）。
# Windows 不可达或设置 EKD5_LOCAL=1 时，按下面的原流程在本机执行全部步骤。
if [ "${EKD5_LOCAL:-0}" != "1" ]; then
  case "$(uname -s 2>/dev/null || echo unknown)" in
    MINGW*|MSYS*|CYGWIN*)
      exec node scripts/platform/win-ci.mjs release ;;
    *)
      if node scripts/platform/win-remote.mjs --probe >/dev/null 2>&1; then
        exec node scripts/platform/win-release.mjs
      fi ;;
  esac
fi

ROOT="$PWD"
DISTS="$ROOT/dists"
TMP=${TMPDIR:-/tmp}
STAMP=$$
mkdir -p "$DISTS"

ANDROID_OK=0
if [ "${EKD5_SKIP_ANDROID:-0}" != "1" ] && [ -x "$HOME/jdk-17/Contents/Home/bin/java" ] && [ -d "$HOME/android-sdk/cmdline-tools/latest" ] && [ -d "$HOME/android-sdk/ndk/27.2.12479018" ]; then ANDROID_OK=1; fi

# 后台预热 Android 模拟器，让启动时间与前面的测试/编译重叠
EMU_PID=""
if [ "$ANDROID_OK" = "1" ] && [ -x "$HOME/android-sdk/platform-tools/adb" ] && [ -x "$HOME/android-sdk/emulator/emulator" ]; then
  ONLINE="$("$HOME/android-sdk/platform-tools/adb" devices 2>/dev/null | awk 'NR>1 && $2=="device" {print $1; exit}')"
  if [ -z "$ONLINE" ] && "$HOME/android-sdk/emulator/emulator" -list-avds 2>/dev/null | grep -qx ekd5test; then
    "$HOME/android-sdk/emulator/emulator" -avd ekd5test -no-window -no-audio -no-boot-anim -gpu swiftshader_indirect -no-snapshot-save > "$TMP/ekd5-local-emulator.log" 2>&1 &
    EMU_PID=$!
  fi
fi

echo "== [1/5] 引擎测试与 CLI 构建"
cargo test --workspace --locked
cargo build --release --locked -p ekd5-cli

echo "== [2/5] 全流程 AI 通关 + 前两关自动通关"
rm -rf /tmp/ekd5-ai-playthrough
./target/release/ekd5 play-all data /tmp/ekd5-ai-playthrough 40000000 &
PLAY_PID=$!
node scripts/platform/play-first-two.mjs --out /tmp/ekd5-first-two
wait "$PLAY_PID"

# ---- 测试资料 ----
DATA_ZIP="${EKD5_DATA_ZIP:-}"
DATA_DIR=""
CLEAN_DATA_DIR=""
CLEAN_DATA_ZIP=""
if [ -z "$DATA_ZIP" ]; then
  if [ -f data/DATA.E5 ] && [ -f data/FONT.E5 ] && [ -f data/FACE.E5 ] && [ -f data/IMSG.E5 ]; then
    DATA_ZIP="$TMP/ekd5-smoke-data-$STAMP.zip"
    # 自动打包测试资料时排除本地派生/导出目录（不影响游戏运行资料），避免超出导入条目上限
    (cd data && zip -qr "$DATA_ZIP" . -x '.*' 'hd_ai_src/*' 'hd_ai_out/*' 'hd_src/*' 'hd_preview/*' 'hd_codex/*' 'hd_handoff/*' 'codex_hd_test/*')
    DATA_DIR="$ROOT/data"
    CLEAN_DATA_ZIP="$DATA_ZIP"
  else
    echo "缺少测试资料：请在仓库根目录准备 data/，或设置 EKD5_DATA_ZIP 指向资料包" >&2
    exit 1
  fi
fi
if [ -z "$DATA_DIR" ]; then
  CLEAN_DATA_DIR="$TMP/ekd5-smoke-data-dir-$STAMP"
  rm -rf "$CLEAN_DATA_DIR"; mkdir -p "$CLEAN_DATA_DIR"
  unzip -q "$DATA_ZIP" -d "$CLEAN_DATA_DIR"
  FOUND="$(find "$CLEAN_DATA_DIR" -name DATA.E5 -type f | head -1 || true)"
  if [ -z "$FOUND" ]; then echo "EKD5_DATA_ZIP 里没有 DATA.E5" >&2; exit 1; fi
  DATA_DIR="$(dirname "$FOUND")"
fi
if [ ! -f shell/tests/fixtures/camp-save.json ]; then echo "缺少测试存档夹具 shell/tests/fixtures/camp-save.json" >&2; exit 1; fi

BRANCH="$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo unknown)"
SHA="$(git rev-parse --short HEAD 2>/dev/null || echo dev)"
if [ "$BRANCH" != "main" ] || [ "${EKD5_TEST_BUILD:-0}" = "1" ]; then TEST_BUILD=1; else TEST_BUILD=0; fi
if [ "$TEST_BUILD" = "1" ]; then
  VERSION="$(node scripts/platform/version.mjs show)"
  SAFE_BRANCH="$(printf '%s' "$BRANCH" | tr -c 'A-Za-z0-9._-' '-')"
  NAME="曹操传原版-高清重置-v$VERSION-test-$SAFE_BRANCH-$SHA"
  OUT_DIR="$DISTS/test/$NAME"
  mkdir -p "$OUT_DIR/电脑安装包" "$OUT_DIR/手机安装包" "$OUT_DIR/网页安装包" "$OUT_DIR/游戏源码"
  echo "== 测试包构建（分支 $BRANCH @ $SHA，不改版本号，产物写入 dists/test/）"
else
  VERSION="$(node scripts/platform/version.mjs bump)"
  NAME="曹操传原版-高清重置-v$VERSION"
  OUT_DIR="$DISTS/$NAME"
  mkdir -p "$OUT_DIR/电脑安装包" "$OUT_DIR/手机安装包" "$OUT_DIR/网页安装包" "$OUT_DIR/游戏源码"
fi
export EKD5_VERSION="$VERSION"
STAGE="$DISTS/.staging-$$"
rm -rf "$STAGE"; mkdir -p "$STAGE/web" "$STAGE/mac" "$STAGE/android" "$STAGE/res"
RES_NAME="资源包（安装完游戏需要导入）.zip"
RES_ZIP="$STAGE/res/$RES_NAME"
echo "== 版本号：$VERSION（$NAME）"

echo "== [3/5] 前端 WASM 构建与组装"
sh scripts/build-web.sh
node scripts/platform/stage.mjs

echo "== [4/5] 并行：Web 冒烟 / macOS 构建冒烟 / Android 构建冒烟 / 含高清资源包"

# 含高清素材的非加密资源包：保留 data/ 目录结构，排除本地派生/临时目录，校验通过后才写入 dists
(
  set -e
  (cd "$ROOT" && zip -qr "$RES_ZIP" data -x 'data/hd_codex/*' 'data/hd_handoff/*' 'data/hd_ai_src/*' 'data/hd_ai_out/*' 'data/hd_preview/*' 'data/hd_src/*' 'data/codex_hd_test/*' 'data/.*' '*/.*' '*.DS_Store')
  unzip -tq "$RES_ZIP" >/dev/null
  LIST="$(unzip -Z1 "$RES_ZIP")"
  for MUST in data/DATA.E5 data/FONT.E5 data/FACE.E5 data/IMSG.E5 data/hd/manifest.json; do
    printf '%s\n' "$LIST" | grep -qx "$MUST" || { echo "资源包缺少 $MUST" >&2; exit 1; }
  done
  HD_COUNT="$(printf '%s\n' "$LIST" | grep -c '^data/hd/ai/face/.*\.webp$' || true)"
  [ "$HD_COUNT" -ge 228 ] || { echo "资源包高清头像不足：$HD_COUNT" >&2; exit 1; }
  if printf '%s\n' "$LIST" | grep -qE '^data/(hd_codex|hd_handoff|hd_ai_src|hd_ai_out|hd_preview|hd_src|codex_hd_test)/'; then
    echo '资源包包含应排除的临时/派生目录' >&2; exit 1
  fi
  ENTRIES="$(printf '%s\n' "$LIST" | wc -l | tr -d ' ')"
  echo "resource pack PASS: $RES_NAME（$ENTRIES 个条目，高清头像 $HD_COUNT）"
) > "$STAGE/res.log" 2>&1 &
RES_PID=$!

# Web 包：打包 → 解压 → T1-T3c → 通过后写入 dists
(
  set -e
  (cd shell && [ -d node_modules ] || npm ci)
  (cd shell && npm run smoke:web)
  WEB_ZIP="$STAGE/web/$NAME-网页版.zip"
  (cd shell/dist && zip -qr "$WEB_ZIP" .)
  WEB_UNZIP="$STAGE/web-unzip"
  mkdir -p "$WEB_UNZIP"
  unzip -q "$WEB_ZIP" -d "$WEB_UNZIP"
  (cd shell && node tests/package-e2e.mjs --mode web --root "$WEB_UNZIP" --data "$DATA_DIR" --label web)
  cp "$WEB_ZIP" "$OUT_DIR/网页安装包/"
) > "$STAGE/web.log" 2>&1 &
WEB_PID=$!

MAC_PID=""
if [ "$(uname -s)" = "Darwin" ]; then
  (
    set -e
    for TARGET in aarch64-apple-darwin x86_64-apple-darwin; do
      if [ "$TARGET" = "aarch64-apple-darwin" ]; then ARCH=arm64; MAC_LABEL="苹果电脑（Apple芯片）安装包"; else ARCH=x64; MAC_LABEL="苹果电脑（Intel芯片）安装包"; fi
      (cd shell && npx tauri build --target "$TARGET" --bundles app)
      APP_DIR="shell/src-tauri/target/$TARGET/release/bundle/macos"
      APP="$APP_DIR/曹操传原版-高清重置.app"
      if [ ! -d "$APP" ]; then APP="$(find "$APP_DIR" -maxdepth 1 -name '*.app' | head -1)"; fi
      [ -n "$APP" ] && [ -d "$APP" ]
      APP_BIN="$APP/Contents/MacOS/$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$APP/Contents/Info.plist" 2>/dev/null || echo ekd5-app)"
      ARCHS="$(lipo -archs "$APP_BIN")"
      echo "$TARGET: $ARCHS"
      if [ "$ARCH" = "arm64" ]; then echo "$ARCHS" | grep -q arm64; else echo "$ARCHS" | grep -q x86_64; fi
      if find "$APP" -type f | grep -iE '\.(e5|eex|wav|m4a|mp4)$'; then echo 'bundle contains original data' >&2; exit 1; fi
      MAC_DMG="$STAGE/mac/$NAME-$MAC_LABEL.dmg"
      sh scripts/platform/make-dmg.sh "$APP" "$MAC_DMG" "曹操传原版-高清重置"
      sh scripts/platform/smoke-app.sh "$APP_BIN" "$DATA_ZIP" "macos-$ARCH"
      cp "$MAC_DMG" "$OUT_DIR/电脑安装包/"
    done
  ) > "$STAGE/mac.log" 2>&1 &
  MAC_PID=$!
else
  echo "跳过 macOS 包（非 macOS 主机）"
fi

IOS_PID=""
if [ "$(uname -s)" = "Darwin" ] && [ "${EKD5_SKIP_IOS:-0}" != "1" ]; then
  (
    set -e
    EKD5_IOS_OUT_DIR="$OUT_DIR/手机安装包" EKD5_IOS_PREFIX="$NAME" EKD5_IOS_SKIP_WEB=1 sh scripts/platform/ios-device.sh build
    EKD5_IOS_SKIP_WEB=1 sh scripts/platform/ios-device.sh smoke "$DATA_ZIP"
  ) > "$STAGE/ios.log" 2>&1 &
  IOS_PID=$!
else
  echo "跳过 iOS（非 macOS 或 EKD5_SKIP_IOS=1）"
fi

ANDROID_PID=""
if [ "$ANDROID_OK" = "1" ]; then
  (
    set -e
    export JAVA_HOME="$HOME/jdk-17/Contents/Home" ANDROID_HOME="$HOME/android-sdk" ANDROID_SDK_ROOT="$HOME/android-sdk" NDK_HOME="$HOME/android-sdk/ndk/27.2.12479018" ANDROID_NDK_HOME="$HOME/android-sdk/ndk/27.2.12479018"
    export PATH="$HOME/.cargo/bin:$JAVA_HOME/bin:$ANDROID_HOME/platform-tools:$PATH"
    # 等后台预热的模拟器就绪（最多 120 秒），避免 android-smoke 重复启动
    if [ -n "$EMU_PID" ]; then
      adb wait-for-device >/dev/null 2>&1 || true
      n=0; while [ "$n" -lt 120 ]; do [ "$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = "1" ] && break; n=$((n+1)); sleep 1; done
    fi
    if [ ! -d shell/src-tauri/gen/android ]; then (cd shell && npx tauri android init --ci --skip-targets-install); fi
    node scripts/platform/sync-android-icons.mjs
    node scripts/platform/patch-android-signing.mjs
    # 发布给手机的 APK 只带 arm64-v8a：去掉 x86_64 的 150MB 调试库，APK 体积减半，降低厂商安装器解析/下载失败风险
    (cd shell && npx tauri android build --debug --apk --target aarch64)
    APK="$(find shell/src-tauri/gen/android -name '*.apk' | head -1)"
    [ -n "$APK" ]
    unzip -l "$APK" | grep -q 'lib/arm64-v8a/libekd5_app_lib.so'
    if unzip -l "$APK" | grep -q 'lib/x86_64/libekd5_app_lib.so'; then echo 'APK 仍包含 x86_64 库，体积异常' >&2; exit 1; fi
    node scripts/platform/verify-android-apk.mjs "$APK" "$ANDROID_HOME/build-tools/35.0.0/apksigner"
    "$ANDROID_HOME/build-tools/35.0.0/aapt" dump badging "$APK" | head -3
    node scripts/platform/android-smoke.mjs --apk "$APK" --zip "$DATA_ZIP" --label android
    cp "$APK" "$OUT_DIR/手机安装包/$NAME-Android.apk"
  ) > "$STAGE/android.log" 2>&1 &
  ANDROID_PID=$!
else
  echo "跳过 Android（未安装 JDK/Android SDK/NDK 或已设置 EKD5_SKIP_ANDROID=1）"
fi

FAIL=0
if ! wait "$WEB_PID"; then FAIL=1; fi
if ! wait "$RES_PID"; then FAIL=1; fi
if [ -n "$MAC_PID" ] && ! wait "$MAC_PID"; then FAIL=1; fi
if [ -n "$IOS_PID" ] && ! wait "$IOS_PID"; then FAIL=1; fi
if [ -n "$ANDROID_PID" ] && ! wait "$ANDROID_PID"; then FAIL=1; fi

echo "== [5/5] 汇总日志"
grep -E 'ALL PASS|PASS T[123]|smoke PASS|FAIL|Error|错误' "$STAGE/web.log" | tail -8 || true
if [ -n "$MAC_PID" ]; then grep -E 'smoke PASS|FAIL' "$STAGE/mac.log" | tail -4 || true; fi
if [ -n "$IOS_PID" ]; then grep -E 'smoke PASS|冒烟|FAIL|错误' "$STAGE/ios.log" | tail -6 || true; fi
if [ -n "$ANDROID_PID" ]; then grep -E 'ALL PASS|PASS T[123]|smoke PASS|FAIL' "$STAGE/android.log" | tail -8 || true; fi
grep -E 'resource pack PASS|资源包|FAIL' "$STAGE/res.log" | tail -4 || true

if [ "$FAIL" = "1" ]; then
  echo "---- 失败阶段日志 ----"
  if [ -f "$STAGE/web.log" ]; then echo "[web]"; tail -40 "$STAGE/web.log"; fi
  if [ -n "$MAC_PID" ] && [ -f "$STAGE/mac.log" ]; then echo "[mac]"; tail -40 "$STAGE/mac.log"; fi
  if [ -n "$IOS_PID" ] && [ -f "$STAGE/ios.log" ]; then echo "[ios]"; tail -60 "$STAGE/ios.log"; fi
  if [ -n "$ANDROID_PID" ] && [ -f "$STAGE/android.log" ]; then echo "[android]"; tail -60 "$STAGE/android.log"; fi
  if [ -f "$STAGE/res.log" ]; then echo "[resources]"; tail -20 "$STAGE/res.log"; fi
  if [ -n "$EMU_PID" ]; then kill "$EMU_PID" 2>/dev/null || true; fi
  rm -rf "$STAGE"
  if [ -n "$CLEAN_DATA_DIR" ]; then rm -rf "$CLEAN_DATA_DIR"; fi
  if [ -n "$CLEAN_DATA_ZIP" ]; then rm -f "$CLEAN_DATA_ZIP"; fi
  exit 1
fi

if [ -n "$EMU_PID" ]; then kill "$EMU_PID" 2>/dev/null || true; fi
cp "$RES_ZIP" "$OUT_DIR/"
rm -rf "$STAGE"
if [ -n "$CLEAN_DATA_DIR" ]; then rm -rf "$CLEAN_DATA_DIR"; fi
if [ -n "$CLEAN_DATA_ZIP" ]; then rm -f "$CLEAN_DATA_ZIP"; fi
echo "== 完成，产物："
ls -lh "$OUT_DIR"
