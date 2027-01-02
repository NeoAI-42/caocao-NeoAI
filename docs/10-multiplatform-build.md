# 10. 多终端构建、测试与验证

除 Web/PWA 外，本项目通过 **Tauri 2 外壳** 复用同一份 WASM 引擎与 web/ 前端，产出 Windows、macOS（Intel + Apple Silicon 通用包）、Android、iOS 应用。

## 10.1 分层与目录

```
crates/ekd5          纯 Rust 引擎（不依赖平台）
crates/ekd5-web      WASM 导出（tick/frame/provide/missing/quick_save...）
web/                 游戏前端；不依赖 Tauri
  host.js            宿主适配层：浏览器走 fetch/localStorage，原生走 Tauri 命令
  ekd5.js            只通过 host 接口访问资料与存档
  portraits.js       读取清单和解码头像，随前端打包
  fonts/             本地字体 NanumGothicCoding-Bold.ttf + OFL 许可（离线）
shell/               Tauri 2 外壳（打包层）
  src-tauri/          Rust 壳：资料读取/导入、原子存档、冒烟测试、窗口配置
  dist/               打包时由 stage 脚本白名单生成（不提交、不含资料）
  tests/web-smoke.mjs 浏览器层冒烟测试（Playwright；本机用 Chrome，CI 用自带 Chromium）
scripts/platform/
  stage.mjs           白名单组装 shell/dist，注入 BUILD_VER，扫描禁止的文件/软链
  wait-smoke.mjs      等待并校验冒烟结果 JSON
  local-ci.sh         本机自动化：cargo 测试、WASM、浏览器冒烟、macOS 通用包、Android APK
.github/workflows/build.yml  GitHub Actions 自动构建与发布
.gitlab-ci.yml       可选 GitLab CI 配置（本地开发不依赖）
```

依赖方向单向：shell → host.js 契约 → web/ → crates/ekd5-web → crates/ekd5。业务代码不出现 Tauri API；外壳不依赖引擎内部类型。换壳只改 shell/ 与 web/host.js 的原生实现。

## 10.2 宿主命令（shell/src-tauri/src/lib.rs）

| 命令 | 说明 |
|---|---|
| host_init | 返回资料是否就绪、存档 JSON 快照、平台、是否可选文件夹、是否冒烟模式 |
| read_asset(name) | 按扁平文件名读取应用资料目录，返回原始二进制；拒绝路径分隔符、..、隐藏文件 |
| store_save(json) | 整份存档 JSON 原子写入 saves.json（临时文件 + sync + rename） |
| import_data_zip | 系统文件选择器选择 .zip / .7z → 解压到临时目录 → 递归查找游戏资料目录（支持平铺、任意层嵌套、整个游戏文件夹打包；忽略 __MACOSX/.DS_Store 等隐藏元数据）→ 校验必需文件（DATA.E5/FONT.E5/FACE.E5/IMSG.E5 且 ≥20 个文件；缺失时列出缺少的文件）→ 原子切换资料目录；限制条目数、单文件/总大小，拒绝符号链接/上跳路径/大小写重名。支持未加密与密码加密的 zip（ZipCrypto / AES-256）和 7z（AES-256，支持加密文件头/文件名）：加密包先自动尝试默认密码 neo-ai，失败后前端提示输入密码，已选文件路径暂存、可反复重试；密码不落盘、不写日志 |
| import_data_dir | 桌面端选择资料文件夹导入（同样校验与原子切换） |
| cancel_pending_import | 放弃等待输入密码的加密资料包，清除暂存的已选文件路径 |
| smoke_report(ok, detail) | 写冒烟结果并退出 |
| quit_app | 封面“马放南山”确认退出：`app.exit(0)` 直接结束进程（不依赖 `core:window:allow-close` 权限） |
| client_log(msg) | 前端错误/日志回传（client.log） |

头像包可随本地资料一起导入。原生读取白名单包含 hd/manifest.json 和 hd/ai/face/ 或 hd/face/ 下编号 0 至 227 的图片。

资料存放位置：应用私有数据目录 <appDataDir>/data（macOS 为 ~/Library/Application Support/com.ekd5.remake/data），存档为 <appDataDir>/saves.json。网页端仍用 localStorage（键不变）。

### 前端适配点（web/ekd5.js）

- 资源：fetchFile / 音效 / BGM / 视频统一走 host.readAsset；原生视频用 Blob URL 并回收；缺失视频时正确调用 movie_done()（修复了原生端黑屏卡住的问题）。
- 存档/设置/周目/同步设置：所有 localStorage 调用改为 host.store（浏览器 = localStorage，原生 = 内存表 + 串行原子落盘）。
- 原生端关闭：Service Worker、version.txt 版本检查与自动刷新、安装到主屏幕引导、设置里的服务器同步入口与自动同步。
- WASM 加载：instantiateStreaming 失败或 MIME 不是 application/wasm 时回退 arrayBuffer + instantiate。
- 字体：index.html 不再请求 Google Fonts，改为本地 fonts/nanum-gothic-coding.css + TTF（OFL）。

## 10.3 资料包（不含原版资料）

仓库与构建产物都**不包含**原版 data/。首次启动显示“导入游戏资料”界面：

1. 准备资料包：把原版 data/ 目录内容打包为 zip（根目录直接是 DATA.E5 等，或套一层/多层目录、把整个游戏文件夹打包均可，导入时会自动递归查找）：
   (cd data && zip -q -r ../ekd5-data.zip . -x '.*')
   当前资料约 160MB（303 个文件：E5/EEX/WAV 等），没有 m4a/mp4；如要音乐/过场视频，把 BGMxx.m4a、LOGO.mp4 等一并放入 zip 即可（可选）。
   分享建议用 7z：AES-256 加密内容并加密文件头（文件名、大小都不可见，没密码看不到任何条目名）：
   cargo run --release --manifest-path shell/src-tauri/Cargo.toml --example pack_data_7z -- data Data.7z <密码>
   也可以用 AES-256 加密的 zip（zip 格式不加密文件名，条目名仍可见）：
   cargo run --release --manifest-path shell/src-tauri/Cargo.toml --example pack_data_zip -- data ekd5-data-encrypted.zip <密码>
2. 桌面端：点“选择资料包（.zip）”或“选择资料文件夹”；移动端：点“选择资料包（.zip）”使用系统文件选择器。
3. 导入成功后自动重载进入游戏；失败会提示原因并保留旧资料。
4. 加密资料包导入：默认先自动尝试密码 neo-ai，不对时界面弹出密码输入框；密码只用于本次导入，不保存。要隐藏文件名请用加密头部的 .7z（zip 格式本身不加密文件名）。
5. 自动化/测试可用环境变量 EKD5_IMPORT_ZIP=/path/to/data.zip 在启动时静默导入（走同一套校验）；加密包可用 EKD5_IMPORT_ZIP_PASSWORD 指定密码（未设置时同样会尝试默认密码 neo-ai）。
6. 安卓的系统文件选择器（SAF）返回 content:// URI，原生端先通过 tauri-plugin-fs 读取并复制到应用私有目录（<appDataDir>/.picked）再解压，导入结束/取消后删除；移动端不按扩展名过滤（部分机型系统 MimeTypeMap 不识别 .7z，会把文件置灰），由文件内容魔数校验格式。

### 10.3.1 发布门禁与版本号

- 版本号规则：统一 SemVer `X.Y.Z`，由 `scripts/platform/version.mjs` 同步 tauri.conf.json / package.json / package-lock.json / 各 Cargo.toml / Cargo.lock。在 `main` 分支运行 `sh scripts/platform/local-ci.sh` 正式构建前自动执行 `bump`（修订号 +1）；在非 `main` 分支（或设置 `EKD5_TEST_BUILD=1`）运行时按当前版本打测试包，不改版本号，产物名带 `-test-<分支>-<短哈希>`。GitHub tag 构建（`vX.Y.Z`）用 tag 版本执行 `set`；普通 CI 构建执行 `bump` 并以该版本构建。产物文件名带 `-vX.Y.Z-`。
- 功能分支测试：在功能分支直接运行 `sh scripts/platform/local-ci.sh` 生成测试包，产物输出到 `dists/test/<版本目录>/`，验证通过后再合并到 `main`；`main` 分支运行的正式包输出到 `dists/<版本目录>/`。GitHub Actions 仍只在 `main` 与 `v*` 标签构建（PR 只跑核心测试），分支打包测试在本地进行。
- `sh scripts/platform/local-ci.sh` 只有冒烟通过才把最终包写入版本目录（main 为 `dists/曹操传原版-高清重置-vX.Y.Z/`，分支测试包为 `dists/test/.../`）（先构建到暂存/临时目录，通过后再复制）：
  - Web 包：解压最终 zip 后用 `package-e2e --mode web` 验证封面/开始/交互/存读档/存档导入导出（T1–T3c）。
  - 桌面原生包（macOS/Windows）：先解压或静默安装最终包，再执行 `scripts/platform/smoke-app.sh`（Windows 用 `smoke-app.ps1`）：全新数据目录 + 导入资料包 → 进入游戏渲染 → 读取夹具存档 → 保存 → 再读取。
  - Android：`scripts/platform/android-smoke.mjs` 在模拟器/设备上卸载重装 APK → 首次启动通过系统文件选择器导入资料包 → 重载后跑 `package-e2e --mode raw`（开始/交互/存读档/存档导入导出 T1–T3c）。
  - iOS：在 macOS 上构建未签名 arm64 真机 IPA（放入版本目录 `手机安装包/`），随后 `scripts/platform/ios-smoke.mjs` 在 arm64 iOS 模拟器上全新安装 → 自动导入资料包 → 读基准存档并渲染 → 存档落盘回读 → 重读渲染；判定使用 `EKD5_REQUIRE_DATA=1` + `EKD5_REQUIRE_FULL=1`，与桌面原生包 `smoke-app.sh` 同标准。缺少 iOS 模拟器运行时会导致发版测试失败（用 `xcodebuild -downloadPlatform iOS` 安装）。可用 `EKD5_SKIP_IOS=1` 显式跳过（正常发版不要跳过）。
- 测试资料：本地使用仓库 `data/`，或 `EKD5_DATA_ZIP=...zip`。
- 资源包：`main` 上执行 `local-ci.sh` 正式构建时，自动生成非加密的 `资源包（安装完游戏需要导入）.zip`（无产品/版本前缀）：保留 `data/` 目录结构，包含 `data/hd/` 高清素材（manifest 与 228 张头像 WebP），排除 `hd_codex`、`hd_handoff`、`hd_ai_src`、`hd_ai_out`、`hd_preview`、`hd_src`、`codex_hd_test` 等临时/派生目录；压缩后校验 zip 可读、关键资料文件与高清 manifest 齐全，通过后写入版本目录根目录。
- GitHub Actions 只负责构建并上传各平台构建包（不跑依赖原版资料的安装/导入/存读档冒烟，也不需要测试资料 Secret）；需要真实资料冒烟的完整门禁在本地 `local-ci.sh` 执行。
- 测试隔离：原生端支持 `EKD5_APP_DATA_DIR` 覆盖应用数据目录（只建议测试/冒烟使用），`EKD5_SMOKE_SAVE` 提供夹具存档路径。

## 10.4 本地构建

前置：Rust（stable，含 wasm32-unknown-unknown 目标）、Node 22+。桌面端需对应系统工具链：macOS 需 Xcode/Command Line Tools；Windows 需 MSVC Build Tools + WebView2；Android 需 JDK 17 + Android SDK/NDK；iOS 需 macOS + 完整 Xcode + CocoaPods + XcodeGen + libimobiledevice（真机构建见 10.9）。

```sh
export PATH="$HOME/.cargo/bin:$PATH"
sh scripts/build-web.sh                 # 构建 WASM 到 web/ekd5_web.wasm
node scripts/platform/stage.mjs         # 白名单组装 shell/dist（版本号可传 EKD5_VERSION）
cd shell && npm ci
#[macOS 本机架构] npx tauri build --bundles app
#[macOS arm64] npx tauri build --target aarch64-apple-darwin --bundles app
#[macOS x64] rustup target add x86_64-apple-darwin && npx tauri build --target x86_64-apple-darwin --bundles app
#[Windows] npx tauri build --bundles nsis
#[Android] npx tauri android init --ci --skip-targets-install && node scripts/platform/patch-android-signing.mjs && npx tauri android build --debug --apk --target aarch64
#[iOS 真机] sh scripts/platform/ios-device.sh build   # 未签名；签名/安装见 10.9
#[iOS 模拟器] npx tauri ios init --ci --skip-targets-install && npx tauri ios build --debug --target aarch64-sim --no-sign --ci
```

build-web.sh 会创建 web/data 软链，而 stage.mjs 只按白名单复制文件并拒绝软链，确保资料不会被带进外壳产物。

## 10.5 冒烟测试

```sh
EKD5_SMOKE=1 EKD5_SMOKE_OUT=/tmp/smoke.json <app-binary> --smoke-test
node scripts/platform/wait-smoke.mjs /tmp/smoke.json 90
```

- 渲染 20 帧后上报：wasm、dataReady、nonblank（引擎帧缓冲非黑采样数）、storeOk、frames。无资料时 ok = storeOk 且允许 dataReady=false；有资料时要求 nonblank > 0。EKD5_REQUIRE_DATA=1 强制 dataReady=true && nonblank>0。
- 后台/无窗口会话里 WebKit 定时器会被系统挂起，冒烟模式由 Rust 线程每 250ms 调用 webview.eval(__ekd5SmokePump()) 驱动帧；正常运行时仍用 requestAnimationFrame。
- 编译期环境变量 EKD5_SMOKE_BUILD=1 仅用于移动端冒烟测试，启动后会写入结果并自动退出，不要用于分发 APK；Android 结果在应用数据目录 smoke-result.json（`adb shell run-as com.ekd5.remake cat smoke-result.json`）。分发包在 `shell/` 直接执行 `npx tauri android build --debug --apk --target aarch64` 构建；init 后、build 前须执行 `node scripts/platform/patch-android-signing.mjs`，为 debug 签名同时开启 v1(JAR)、v2 与 v3，否则只带 v2 签名的 APK 在 Android 7 以下或部分厂商安装器上会报“安装包未包含任何证书”。该脚本同时调用 `scripts/platform/patch-android-main.mjs`，把系统栏安全区（`window.Ekd5Android.getInsets`）与硬件返回键（先调页面 `__ekd5HandleBack` 依次关闭攻略/兵种浮层、游戏内弹窗（设置·读取·确认框等）与播放中的影片，都没有打开时才交还系统）写入生成的 MainActivity；`shell/src-tauri/gen/` 不进仓库，重新 init 后必须再次执行上述补丁脚本。
- Android 更新签名固定：所有正式构建机都必须使用同一把 `~/.android/ekd5-debug.keystore`（Windows 与 Mac 各放一份同一文件，证书 SHA-256 为 `F3:F1:8C:9C:D5:06:10:34:B8:30:3B:3C:44:77:42:65:D1:E0:DD:C4:A7:FE:FF:D0:E0:B6:BA:9C:A5:73:1C:BD`，即 v1.0.11 起对外发布 APK 的证书）。补丁脚本会校验指纹，把它复制为生成工程内的 `ekd5-signing.jks` 并写入 debug signingConfig；构建后 `win-ci`/`local-ci` 再用 `apksigner` 校验 v1/v2/v3 和同一证书指纹。**不要重新生成 debug.keystore**，否则小米等手机更新会报“签名不一致”。GitHub Actions/GitLab CI 的临时调试包用 `EKD5_ANDROID_EPHEMERAL_KEY=1` 跳过固定证书（仅用于 CI 测试，不用于对外发布）。
- 浏览器层：cd shell && npm run smoke:web（Playwright + 系统 Chrome，验证 host.js/WASM/存档适配与帧循环）。

本机（Apple Silicon）实测：资料包导入 303 个文件后冒烟通过（dataReady=true, nonblank=1924, storeOk=true），saves.json 原子落盘；Chrome 网页端带资料冒烟通过（nonblank=8515）。

## 10.6 CI 与本地自动化

本地自动化是主要验证方式：`sh scripts/platform/local-ci.sh` 依次运行 cargo 测试、全流程 AI 通关、WASM 构建、前端白名单组装、浏览器冒烟、打包端到端测试、前两关自动通关、macOS 通用包构建与冒烟；配置好 Android SDK/NDK/JDK 17 时还会构建 APK，产物输出到 `dists/`。

仓库提供 `.github/workflows/build.yml` GitHub Actions 工作流：只对 `main` 分支推送、`v*` 标签推送或手动触发运行核心测试、构建 WASM/Web 与各平台安装包（PR 只跑核心测试），产物上传为 Actions artifact；推送 `v*` 标签时自动创建 GitHub Release 并附带 `SHA256SUMS.txt`。iOS 模拟器包为尽力构建，失败不会阻塞发布；iOS 真机 IPA 在本机用 `scripts/platform/ios-device.sh` 构建（见 10.9）。功能分支的测试包在本地用 `sh scripts/platform/local-ci.sh` 构建（见 10.3.1），输出到 `dists/test/`。

仓库另附 `.gitlab-ci.yml` 作为可选的 GitLab CI 配置（需要可用的 GitLab runner 才能运行），不启用 CI 也能完成全部本地构建与测试。CI 不需要原版资料；真实资料回归可用 `EKD5_IMPORT_ZIP` 与 `EKD5_REQUIRE_DATA=1` 运行。

发布物中 macOS 未签名/未公证（首次需右键打开），Windows 未签名（SmartScreen 提示），iOS 的 CI 产物仅模拟器包，真机未签名 IPA 由 `scripts/platform/ios-device.sh build` 生成到 `dists/iOS/`（上真机前需 Apple 签名，见 10.9）；Android 为固定证书的 debug 签名（可侧载，从 v1.0.11 起保持同一证书，保证后续版本可直接覆盖更新）。

> 历史签名：v1.0.5–v1.0.10 的 APK 使用 Mac 自动生成的 `~/.android/debug.keystore`（SHA-256 `AC:68:...`）；v1.0.11 起改由 winA 构建，使用 winA 的 debug.keystore（`F3:F1:...`）。因此从 ≤v1.0.10 升到 ≥v1.0.11 的用户需要卸载一次；从 v1.0.11 起必须连续保持 `F3:F1:...`。

### 10.6.1 Windows 优先的远端构建与验证

开发机内存紧张，凡能在 Windows 构建机上执行的构建、测试、打包与冒烟都优先在 Windows 上跑，Windows 连不上才回退本机（macOS/iOS 打包只能在本机）。入口是 `scripts/platform/win-remote.mjs`，它通过 ssh 把源码同步到远端工作目录，再执行 `scripts/platform/win-ci.mjs` 的同一套任务：

```sh
# 本机仓库根目录 .env.local（不进 Git，示例值用占位符）
# EKD5_WIN_HOST=<windows 构建机的 ssh 主机别名>[,<备用别名>]
# EKD5_WIN_DIR=<远端工作目录，Git Bash 风格路径，如 /c/work/ekd5>

node scripts/platform/win-remote.mjs doctor    # 探测远端工具链/资料是否就绪（同步源码 + 打印环境，不跑构建）
node scripts/platform/win-remote.mjs gate      # 核心门禁：cargo test + CLI/WASM 构建 + E2E + 本阵基准 + 前两关（= premerge-ci.sh）
node scripts/platform/win-remote.mjs smoke     # 浏览器层冒烟（npm --prefix shell run smoke:web）
node scripts/platform/win-remote.mjs package   # Windows NSIS 安装包 + smoke-app.ps1 原生冒烟，产物 dists/… 取回本机
node scripts/platform/win-remote.mjs webpkg    # Web 安装包：shell/dist 打包 → 解压 → package-e2e（T1–T4）
node scripts/platform/win-remote.mjs respack   # 含高清素材的资源包（打包并校验条目/头像数量）
node scripts/platform/win-remote.mjs android   # Android 冒烟包（模拟器）→ 模拟器冒烟 → arm64-only 发布 APK + 签名/库校验
node scripts/platform/win-remote.mjs release   # 测试 + play-all/前两关 + Web/资源包 + Android + Windows 安装包（发布产物写入 dists/）
node scripts/platform/win-remote.mjs ci        # gate + 全流程通关（play-all）+ package
```

- `EKD5_WIN_HOST` 未配置或全部候选都不可达时，自动在本机执行同一任务并打印原因；`EKD5_LOCAL=1` 强制本机；`--probe` 只探测可达性（可达退出码 0）。`sh scripts/platform/premerge-ci.sh` 已接入：配置了 Windows 且可达时整套门禁转到 Windows，否则本机执行。
- 同步：`tar | ssh` 传输源码（排除 `data/`、`target/`、`shell/node_modules`、`shell/src-tauri/target`、`shell/dist`、`dists/` 等本地生成物；`.env.local`/`LOCAL.md` 不传）；远端缺 `data/DATA.E5` 等资料时自动从本机 `data/` 同步一份（排除 `hd_codex` 等派生目录，约 160MB），否则复用远端已有资料。`package`/`ci` 结束后把远端 `dists/` 取回本机同名目录。
- Windows 侧兼容点：`scripts/build-web.sh` 在 Windows 不创建 `web/data` 符号链接（测试/打包显式传 `--data data`）；`scripts/guide-data.py` 无 `sips` 时只跳过头像缩放；`shell/tests/browser.mjs` 统一浏览器启动（Windows 用系统 Chrome/Edge，无头加 `--disable-gpu` 避免无头 GPU 画布 context lost 导致封面空白）；`play-first-two.mjs` 在 Windows 解析 `ekd5.exe`。
- 并发与残留：同一远端工作目录用目录锁 `.ekd5-win-lock` 串行化（等待前一个任务，30 分钟未释放视为残留自动清理），避免两个 `cargo`/`tauri` 互相等文件锁；同步时清理 macOS 留下的 `._*`（AppleDouble）与 `.DS_Store`，否则 Windows 上 Rust/Tauri 构建会读到非 UTF-8 文件而失败。`package` 的 Windows 原生冒烟经计划任务投到当前登录用户的交互桌面执行（ssh 会话 0 里 WebView2 不渲染），改走 `smoke-app.ps1` 并把退出码写回临时文件。
- 发布流程（`sh scripts/platform/local-ci.sh`）：配置了 Windows 构建机且可达时，本机 macOS 自动转 `scripts/platform/win-release.mjs`——清空 Windows 上同名版本目录（防旧产物冒充）→ Windows 后台跑 `win-ci.mjs release`（测试、CLI、play-all/前两关、WASM/Web 构建、Web 冒烟、Web 安装包+E2E、资源包、Android 冒烟包+模拟器冒烟+arm64-only 发布 APK+签名/库校验、Windows NSIS 安装包+原生冒烟）→ Windows 一产出网页安装包，本机立刻解压为 `shell/dist` 并并行构建 macOS arm64/x64 安装包与原生冒烟 → 本机构建 iOS 未签名真机 IPA 并做 iOS 模拟器完整冒烟 → 等 Windows 完成并只取回 `dists/<版本目录>`。Windows 没产出 APK（缺 Android 工具链）时自动回退本机 `win-ci.mjs android`；`EKD5_LOCAL=1` 或 Windows 全部不可达时走 `local-ci.sh` 原有的本机全流程（同样包含 iOS 构建与模拟器完整冒烟）。`local-ci.sh` 在 Windows（Git Bash）直接运行时执行 `win-ci.mjs release`。
- Windows 侧并行与计时：`win-ci.mjs release` 内多个任务用子进程并行（根 target 的 test→cli、独立 `target-wasm` 的 WASM 构建、资源包、Web 冒烟/安装包、play-all/前两关），Android 与 Windows 安装包共用 `shell/src-tauri/target` 保持串行；`release` 开始时后台预热 Android 模拟器（x86_64 AVD）并与编译重叠。实测热缓存一次完整发布（含两端打包）约 2.5 分钟（Windows 内部约 107 秒、macOS 约 56 秒重叠执行），冷缓存（首次编译/首次 Gradle/首次 Rust 安卓目标）会明显更慢；各步骤会打印 `@<秒>s` 计时，失败时输出汇总。`dists` 取回只传本次版本目录且不做二次 gzip。
- 发布套件与夸克上传：`dists/<版本目录>/` 齐套（电脑/手机/网页安装包、资源包、游戏源码、先读我.txt、SHA256SUMS.txt）后，上传到夸克分享目录也由 Windows 构建机执行（函数/脚本不在仓库内：本机技能 `ekd5-release-quark` 的 `sync-release-windows.mjs --dir dists --version X.Y.Z [--dry-run]`；它把版本目录推给 Windows，由 Windows 生成 `游戏源码/<name>-源码.zip`（git archive HEAD）、`先读我.txt`（版本占位模板）、`SHA256SUMS.txt`，并调用 Windows 上已登录的夸克客户端 `quark-drive.mjs` 完成删除旧版本/上传/远端核对，保留 `截图`）。Windows 侧工具放在 `~/bin` 类目录（`sync-release.mjs`、`kit-release.mjs`、`quark-drive.mjs`、`release-readme.template.txt`），不进仓库也不进 Git。
- Windows 构建机的 Android 工具链：JDK 17（`JAVA_HOME`）、Android SDK（`platforms;android-35/36/37.0`、`build-tools;35.0.0/36.0.0/37.0.0`、`platform-tools`、`emulator`）、NDK `27.2.12479018`、Rust 目标 `aarch64-linux-android` + `x86_64-linux-android`、AVD `ekd5test`（x86_64 镜像，WHPX 可用）。Windows 模拟器是 x86_64：冒烟包临时带 x86_64 原生库跑模拟器冒烟，发布 APK 仍只含 arm64-v8a（与 Mac 端产物要求一致，校验 v1/v2/v3 签名、库清单与 aapt badging）。Gradle Wrapper 原地址 `services.gradle.org` 在 Windows 构建机不可达时自动切到 `EKD5_GRADLE_MIRROR`（默认腾讯云镜像，只改 `gen/android` 临时文件，不进仓库）。

## 10.7 已知限制 / 待办

- 桌面端未配置代码签名与公证；商店上架前需补证书与合规材料。iOS 真机需使用自己的 Apple 开发团队签名（免费 Apple ID 的个人团队也可，7 天有效）。
- iOS 模拟器已通过完整冒烟（导入资料包、读取基准存档、渲染、存档、重读全部通过，见 10.8）；iOS 真机未签名 IPA 已构建成功，但真机签名安装与触摸、音频解锁、切后台恢复仍需在 iPhone 上人工验收。
- 资料导入尚无进度条与增量更新；原生端未实现云同步与存档导出/导入（网页端服务器同步仅浏览器可用）。
- 可选媒体（BGM m4a、过场 mp4）需自行放入资料包；缺失时跳过继续，不会卡死。
- iOS 真机构建需要装有完整 Xcode 的 Mac；模拟器构建可在 .gitlab-ci.yml 的 macOS runner 或本机进行。

## 10.8 2026-12-30 验证结果

| 端 | 验证方式 | 结果 |
|---|---|---|
| macOS arm64（Apple Silicon 真机） | 通用包里 arm64 切片，导入 303 个资料文件，冒烟 | 通过：dataReady=true, nonblank=1924, storeOk=true |
| macOS x86_64（Intel 真机） | 通用包 x86_64 切片，导入 303 个资料文件，冒烟 | 通过：dataReady=true, nonblank=2150, storeOk=true |
| Windows x64 真机 | 最新代码在 Windows 上用 MSVC 编译，NSIS 安装包安装、导入资料包、冒烟 | 通过：dataReady=true, nonblank=1966, storeOk=true |
| Android | 本机 JDK17+SDK/NDK 构建 debug APK（arm64-v8a + x86_64）；本机 Android 14 arm64 模拟器安装启动，冒烟（无资料） | 通过：wasm=true, storeOk=true, frames=60, platform=android |
| iOS | 2027-01-02：Xcode 27.3（iOS 27.3 SDK）构建 arm64 未签名真机 IPA；arm64 iOS 27.3 模拟器（iPhone 18 Pro）执行 `ios-device.sh smoke` 完整冒烟 | 通过：IPA v1.0.13 约 5.5MB，Bundle ID `com.ekd5.remake`、最低 iOS 15.0、arm64；模拟器冒烟 `wasm=true dataReady=true nonblank=2051 storeOk=true frames=20 full={importOk,loadFixture,render,save,reload 全 true}`。真机签名/安装仍需 Apple 开发团队与 iPhone |

本地产物（`dists/曹操传原版-高清重置-vX.Y.Z/`，不含原版资料）：

- `电脑安装包/曹操传原版-高清重置-vX.Y.Z-苹果电脑（Apple芯片）安装包.dmg`
- `电脑安装包/曹操传原版-高清重置-vX.Y.Z-苹果电脑（Intel芯片）安装包.dmg`
- `电脑安装包/曹操传原版-高清重置-vX.Y.Z-Windows电脑安装包.exe`（Windows `npx tauri build --bundles nsis` 生成）
- `手机安装包/曹操传原版-高清重置-vX.Y.Z-Android.apk`（debug 签名；release 签名需配置 keystore）
- `网页安装包/曹操传原版-高清重置-vX.Y.Z-网页版.zip`
- `游戏源码/曹操传原版-高清重置-vX.Y.Z-源码.zip`
- 根目录：`资源包（安装完游戏需要导入）.zip`、`先读我.txt`、`SHA256SUMS.txt`

`local-ci.sh` 生成版本目录骨架和平台/资源包；源码包、`先读我.txt`、`SHA256SUMS.txt` 由 Windows 构建机的发布套件步骤（`sync-release-windows.mjs` 触发的 `kit-release.mjs`）写入同一版本目录（源码放 `游戏源码/`，后两者放根目录），或按旧的本机打包步骤补充。

本地自动化命令：`sh scripts/platform/local-ci.sh`（macOS 上构建/测试/打包；需要本机已安装 Android SDK/NDK 与 JDK17 时一并构建 APK）。Windows 上可直接执行 `cd shell && npx tauri build --bundles nsis` 并用 `--smoke-test` 冒烟。

## 10.9 iOS 真机构建与安装

前置：macOS + 完整 Xcode（先执行 `sudo xcodebuild -license accept && sudo xcodebuild -runFirstLaunch`）、CocoaPods、XcodeGen、libimobiledevice（`brew install cocoapods xcodegen libimobiledevice`）、Rust `aarch64-apple-ios` / `aarch64-apple-ios-sim` 目标（脚本自动补装）、Node 22+。`shell/src-tauri/gen/apple` 不进仓库，首次运行脚本会自动执行 `tauri ios init`。模拟器冒烟还需要 iOS Simulator 运行时：在 Xcode → Settings → Components 安装，或执行 `xcodebuild -downloadPlatform iOS -architectureVariant arm64`。

```sh
sh scripts/platform/ios-device.sh build            # 未签名 arm64 真机 IPA → dists/iOS/…-iOS-未签名.ipa
sh scripts/platform/ios-device.sh signed           # 用 Apple 开发团队自动签名 → …-iOS-开发签名.ipa
sh scripts/platform/ios-device.sh install [UDID]   # 签名构建并安装到已连接的 iPhone
sh scripts/platform/ios-device.sh device           # 列出已连接的 iOS 设备
sh scripts/platform/ios-device.sh smoke [data.zip] # 模拟器完整冒烟（发版必跑；不传 zip 时用 EKD5_DATA_ZIP 或 data/）
```

- `build` 产出未签名 IPA，用于自签工具（如爱思助手 IPA 签名）或后续手动签名；**不能直接安装到未越狱的 iPhone**。
- 签名团队优先级：`EKD5_IOS_TEAM` / `APPLE_DEVELOPMENT_TEAM` 环境变量；未设置时从本机 `Apple Development` 签名证书推断。在 Xcode → Settings → Accounts 登录 Apple ID 后即可获得免费个人团队（7 天有效）；付费开发者账号有效期 1 年，并可使用 TestFlight / App Store。
- iPhone 准备：数据线连接 Mac 并解锁点“信任此电脑”；iOS 16+ 在 设置 → 隐私与安全性 → 开发者模式 开启并重启；首次安装后若提示未受信任的开发者，在 设置 → 通用 → VPN 与设备管理 信任对应开发者证书。
- 安装依赖 `xcrun devicectl`（Xcode 15+ 自带，macOS 13+），`install` 会从签名构建的 `.xcarchive` 取 `.app` 安装并尝试启动 `com.ekd5.remake`。免费团队签名到期后重新运行 `install` 即可续期。
- 脚本会解压 IPA 校验 `CFBundleIdentifier=com.ekd5.remake`、版本、最低系统（当前 15.0）和 arm64 可执行文件；签名模式额外校验 `codesign` 的 Authority 存在。
- `smoke` 会先构建 arm64 模拟器应用，再启动/复用 iPhone 模拟器，卸载旧包后安装；把资料包与 `shell/tests/fixtures/camp-save.json` 放进应用数据容器，用 `SIMCTL_CHILD_EKD5_SMOKE=1`、`EKD5_IMPORT_ZIP`、`EKD5_SMOKE_SAVE` 启动应用，等待应用写出 `smoke-result.json`，并校验 `wasm`、`dataReady`、`nonblank`、`storeOk` 与 `full`（`importOk/loadFixture/render/save/reload`）全部通过，标准与桌面原生包 `smoke-app.sh` 一致。测试结束后默认卸载并关闭模拟器；加 `--keep` 可保留现场，日志路径失败时会打印。
- iOS 26+ 启动崩溃修复：`tauri-runtime-wry 2.14.0` 初始化时调用 `wry::webview_version()`，在 iOS 26+ 上通过 `NSBundle` 查询 `com.apple.WebKit` 会在 `CFRelease` 处触发 `EXC_BREAKPOINT`，应用未进入任何业务代码即闪退。仓库已内置修复版 `shell/src-tauri/vendor/tauri-runtime-wry`（非 Windows 平台跳过该检查，与 Tauri PR #16082 一致），并在 `shell/src-tauri/Cargo.toml` 通过 `[patch.crates-io]` 固定；升级 Tauri/wry 后若上游已合并修复，可删除 vendor 目录与 patch。
