# 12. 打包后端到端测试（package-e2e）

每次打完包后，用同一套黑盒用例验证：能看到画面、能交互、能存档/读档。用例不写死页面坐标和按钮位置，界面微调（画面变大变小、左右位置变化、按钮换位置）不需要改测试。

## 测试用例

| 编号 | 用例 | 操作 | 通过标准 |
|---|---|---|---|
| T1 | 启动与渲染 | 启动应用，等待宿主就绪；检查 `#screen`、`#bar` 与 8 个操作按钮有非零尺寸；采样画布亮度 | `dataReady=true`，画布非空白（平均亮度 > 20），按钮全部可见 |
| T2 | 正常交互 | 用真实鼠标点击画布中心；按方向键/Enter；点击 `#snd` 打开设置再点 `#sndClose` 关闭 | 点击后画面相对首屏变化 > 6；按键后画面继续变化；设置能开能关 |
| T3a | 读取存档 | 把测试存档写入 1 号槽（通过宿主 store），刷新应用；在读档列表点 1 号槽 | 重启后出现读档列表；读取后进入本阵（画面非空白且明显不同于标题） |
| T3b | 保存与还原 | 在本阵点 `#save`，点 2 号空槽；确认 store 有存档；再对画布点击/按键使状态改变；点 `#load` 选 2 号槽 | 2 号槽写入有效数据（>100 字节）；改变状态后画面确实变化；读取 2 号槽后画面与存档时一致（32×24 采样平均差 ≤ 3，实测 0） |
| T3 头像（Web） | 出击与显示 | 用合成 WebP 替换头像，切换原版与高清，模拟后台和安全区，分别测试横竖屏与锁定旋转 | 出击面板头像边界、子像素、按钮点击与状态恢复正确，首次只读取一次清单和一张头像 |
| T3c | 存档导入导出 | 打开存档窗口的「导入/导出」，点导出全部（测试注入 host.saveFile 捕获文件，不弹系统窗口），确认导出 zip 可被 `EKD5SaveIO.parseZipBytes` 解析；再把该文件通过注入的 host.pickFiles 选回并导入 | 导出文件包含 ≥2 个存档条目且可解析；重新导入后空闲槽 3/4 写入有效存档数据（即使游戏引擎异常也可导出存档） |
| T4 | 第一关、第二关打完 | 复用 `ekd5 play` 的 AI 自动流程（真实事件/选择/战斗，不开启直接胜利），`EKD5_PLAY_STOP_STAGE=4`；三条路线并行 | `history-high/history-low/fantasy` 均 `success=true`、`stopped_at_stage=true`、`final_stage=4`，经过阶段 1/3，战斗记录含「颍川之战」「汜水关之战」 |
| T5 | 全流程 AI 通关（全宝物/全武将） | 打包前执行 `ekd5 play-all`：三主线 + 三个变异（branch-high / fantasy-alt / deaths-high），真实事件/选择/战斗 | 六轮均到达对应结局；`宝物 50/50 已全部覆盖`；关键人员加入/未加入/离队阵亡断言全部通过；退出码 0 |

> 当前主界面有封面（刀兵初现/烽烟再起/沙场点兵/马放南山）：T1 校验封面画面与按钮，T2 点封面「刀兵初现」进入游戏后再做点击/按键/设置交互；T3a 重启后在封面点「烽烟再起」打开读档列表。Android 用 `scripts/platform/android-smoke.mjs` 先完成卸载重装+系统选择器导入资料包，再以 raw CDP 运行 T1–T3c；桌面原生的“导入→进入→存读档”由 `scripts/platform/smoke-app.sh`（`smoke-app.ps1`）配套 `EKD5_IMPORT_ZIP` + `EKD5_SMOKE_SAVE` 夹具完成，构建只有冒烟通过才写入 dists/。

### 为什么不怕界面微调

- 外壳按钮只用 DOM id（`#snd`、`#save`、`#load` 等）和可见性/尺寸断言，不依赖页面坐标；
- 画布输入用 `#screen` 的 `getBoundingClientRect()` 动态计算中心/相对位置，再发真实鼠标事件；
- 画布内容通过 32×24 亮度采样做“非空白/变化/还原”判定，不做固定截图基线；
- 设置面板、存档窗口只用标题文字和 `b` 槽号找控件；
- 因此调整主界面大小、左右间距、按钮位置、横排/竖排都无需改测试（前提是保留控件 id 和基本 DOM 结构）。

## 测试存档夹具

`shell/tests/fixtures/camp-save.json` 是一个合法的本阵存档（2 阶段·曹操举兵），由 CLI 自动推进生成：

```sh
EKD5_AUTOPLAY=1 EKD5_CHEAT=1 EKD5_AUTO=6 EKD5_QSAVE=2500:/tmp/qs-fixture.json \
  ./target/release/ekd5 shots data /tmp/qs-out 12000 100000
```

测试会覆盖应用/浏览器里的 **1 号和 2 号存档槽**；请在测试专用资料目录或测试账号下运行，避免覆盖真实存档。

## 运行方式

### Web / 已打包的 shell/dist

```sh
cd shell
npm run test:package -- --mode web --root dist
```

`--root dist` 使用打包后的前端资源；资料默认读取仓库根目录 `data/`（可用 `--data` 指定）。`local-ci.sh` 已在打包后自动执行这一项。

### Windows 真实桌面应用（WebView2 CDP）

1. 启动前设置环境变量：`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 --remote-allow-origins=*`，在交互桌面会话启动 `ekd5-app.exe`（测试机可用计划任务 `/it` 启动批处理）；
2. 从本机建 SSH 隧道（注意本机 9222 可能被 Chrome 占用，换本地端口）：`ssh -N -L 9322:127.0.0.1:9222 <windows-host>`；
3. 运行：`cd shell && node tests/package-e2e.mjs --mode cdp --cdp http://127.0.0.1:9322 --label windows`。

### Android 应用（WebView CDP，调试包）

```sh
adb shell "cat /proc/net/unix | grep webview_devtools_remote"   # 取 socket 名
adb forward tcp:9333 localabstract:webview_devtools_remote_<pid>
cd shell
WS=$(curl -s http://127.0.0.1:9333/json/list | python3 -c "import sys,json;print(json.load(sys.stdin)[0]['webSocketDebuggerUrl'])")
node tests/package-e2e.mjs --mode raw --cdp "$WS" --label android
```

WebView 版本较老、Playwright `connectOverCDP` 不兼容时使用 `--mode raw`（`tests/raw-cdp.mjs` 的最小 CDP 驱动）；Windows 的 WebView2 可直接用 `--mode cdp`。

### macOS

原生包继续用现有冒烟（启动、资料、首屏非空白、宿主存储读写）：

```sh
EKD5_SMOKE=1 EKD5_SMOKE_OUT=/tmp/mac-smoke.json \
  "shell/src-tauri/target/aarch64-apple-darwin/release/bundle/macos/曹操传原版-高清重置.app/Contents/MacOS/ekd5-app" --smoke-test
node scripts/platform/wait-smoke.mjs /tmp/mac-smoke.json 90
```

macOS 原生 WKWebView 没有可用的外部 CDP 通道，且本机未授予辅助功能/录屏权限，无法用脚本在原生窗口里点击；交互和存读档由 `--mode web --root dist` 用同一套打包前端资源验证。

### 第一关、第二关自动通关（CLI，AI 真实流程）

```sh
cargo build --release --locked -p ekd5-cli
node scripts/platform/play-first-two.mjs
```

脚本并行跑 `history-high / history-low / fantasy` 三条线：各自执行 `ekd5 play`，设置 `EKD5_PLAY_STOP_STAGE=4`（阶段 1 = S_00 颍川之战，阶段 3 = S_01 汜水关之战；到达阶段 4 表示两关均已打完）。每条线约 0.1s，实测 3 条并行总耗时约 **0.13s**（含进程启动 0.15s）。`local-ci.sh` 已接入。

### 全流程 AI 通关（全宝物、全武将）

在构建 WASM 与打包之前执行：

```sh
./target/release/ekd5 play-all data /tmp/ekd5-ai-playthrough 40000000
```

依次运行三主线与三个变异，终点覆盖结局 0/1/2，并校验宝物 50/50 全覆盖及关键人员分支断言。实测总耗时约 **29 秒**（单轮约 4.7–5.0s，六轮串行）。`local-ci.sh` 已接入，放在 WASM 构建/打包之前。

## 本次实测结果

| 目标 | 方式 | 耗时 | 结果 |
|---|---|---|---|
| Web / dist | 本机 Chrome（Playwright） | 6.7s | T1–T3b 全过 |
| Windows 真机 | 真实 exe + WebView2 CDP | 5.8s | T1–T3b 全过，读档还原差 0 |
| Android 14 模拟器 | 真实 debug APK + raw CDP | 6.3s | T1–T3b 全过，读档还原差 0 |
| macOS 原生包 | 原生冒烟 | 约 2s | nonblank=1966，storeOk=true |
| 第一/二关自动通关 | CLI 三路线并行 | 0.13s | 三线均通过，颍川/汜水关两战完成 |
| 全流程 AI 通关 | CLI `play-all`（六轮串行） | 29.2s | 六轮成功，宝物 50/50，关键人员断言通过 |

四项并行执行实测总耗时 **7 秒**（工具链、应用和模拟器已启动的前提下）。

局限：Android 目前是模拟器不是实体手机；macOS 原生交互不能脚本点击（见上）；iOS 仍缺 Xcode 无法构建/测试。
