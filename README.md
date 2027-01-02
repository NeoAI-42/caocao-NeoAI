# 曹操传原版-高清重置

**翻开熟悉的三国故事，亲手走出属于你的结局。**

《曹操传》的经典战棋玩法回来了。手机上点开浏览器就能玩，回到电脑前也能用鼠标排兵布阵。

## 重温经典，探索不同的结局

完整剧情、分支与多结局都在。你在故事里的选择会影响后续发展，战场上的行动也可能改变队伍的命运。

战前挑选出战武将，在商店补给、调整装备。开战后看准地形和敌军动向，安排每支队伍的行动。

一路培养武将，收集散落在不同路线上的宝物。通关后还能从分歧点继续，看看当初换个选择会发生什么。

**剧情、宝物和分支均已通过全流程自动化测试。**

## 玩得顺手，随时接着玩

- **触屏操作**　轻点选择和移动，长按查看武将情报。
- **自由调整节奏**　战斗可以倍速播放，对话可以自动推进。
- **多存档位**　为不同选择留好存档，自动存档帮你保留进度。
- **败后重试**　可以重打当前战斗，也可以回本阵重新整备。
- **灵活显示**　支持竖屏、横屏和全屏，支持安装的浏览器可将游戏添加到主屏幕。

## 在哪儿玩

全平台支持覆盖 Web/PWA、macOS、Windows、Android 和 iOS。

手机和电脑都能用浏览器玩。macOS、Windows、Android 和 iOS 也有独立应用（iOS 真机包需用自己的 Apple 开发团队签名后安装，步骤见 [iOS 真机构建与安装](docs/10-multiplatform-build.md#109-ios-真机构建与安装)）。

> **游玩前请自备有权使用的《曹操传》游戏资料。** 仓库和安装包不提供原版游戏程序与资源。

## 快速运行（把下面这段复制给 AI）

```text
请在本仓库根目录完成构建、运行和基础验证。先检查 Rust stable 工具链及 wasm32-unknown-unknown 目标、Python 3 和 Node.js 22 或更高版本，补齐缺失依赖并使用 stable 工具链。执行 cargo build --release --locked -p ekd5-cli 构建命令行工具。如果我没提供有权使用的《曹操传》游戏目录，请先询问路径。确认目录中有 EKD5.EXE，将占位符替换为实际目录并保留引号，执行 ./target/release/ekd5 extract "<原版游戏目录>" data 提取数据。执行 sh scripts/build-web.sh 构建网页端，在后台启动 python3 scripts/sync_server.py 8080 并保持服务运行，打开 http://localhost:8080 检查游戏画面和基本交互。运行 cargo test --workspace --locked 与 node scripts/platform/play-first-two.mjs 验证，汇报结果和遇到的问题。请勿提交或上传 data/ 及其中的任何文件。
```

## 技术细节

### 共用游戏逻辑

游戏逻辑用 Rust 编写。浏览器通过 WebAssembly 运行核心逻辑，CLI 直接调用同一个 Rust 核心。

Tauri 2 在桌面和移动端复用同一套 WASM 与前端，负责接入本地文件、存档和窗口等平台功能。

实现时逐项对照原版行为。脚本条件、战斗计算和装备效果等规则都有对应的原版函数与验证记录。

### 全流程与规则测试

| 测试 | 覆盖范围与结果 |
| --- | --- |
| `ekd5 play-all` | 3 条主线和 3 个变体全部通关，覆盖 3 个结局 |
| 宝物收集 | 全流程合计覆盖 50/50 件宝物 |
| 人员分支 | 关键人员加入、未加入、离队和阵亡的断言全部通过 |
| `ekd5 item-test` | 104 项道具规则全部通过，覆盖装备加成、替换、属性上限和消耗品等 |
| 前两关快速验证 | 三条路线并行运行，均完成前两场战斗 |

自动通关采用增强条件。部分关卡使用位置引导，个别关卡设有胜利判定兜底。具体条件和覆盖范围见[自动通关记录](docs/09-ai-playthrough.md)。

### 打包后端到端验证

T1–T5 覆盖从应用启动到完整通关的验证流程。各项结果按实际运行环境记录。

| 用例 | 验证内容 |
| --- | --- |
| T1 | 启动应用，检查数据加载、画面渲染和操作按钮 |
| T2 | 检查点击、键盘输入和设置窗口 |
| T3a | 重启应用后读取指定存档 |
| T3b | 保存进度，改变游戏状态后读档，对比还原画面 |
| T4 | 通过 CLI 快速验证前两关 |
| T5 | 通过 CLI 验证完整剧情、宝物和人员分支 |

T1–T3b 在打包后的应用上进行黑盒测试。T4 和 T5 使用共用游戏核心，T5 在打包前运行。

### 平台支持与验证状态

| 平台 | 构建形式 | 验证状态 |
| --- | --- | --- |
| Web/PWA | 浏览器版，可安装为 PWA | Chrome 下打包版 T1–T3b 通过 |
| macOS | Intel 与 Apple Silicon 通用包 | 两种架构真机均通过原生冒烟测试 |
| Windows x64 | 桌面安装包 | 真机安装成功，T1–T3b 通过 |
| Android | debug APK | Android 14 模拟器通过 T1–T3b，仅验证了模拟器 |
| iOS | arm64 真机 IPA（未签名 / 开发签名） | Xcode 27.3 构建成功；iOS 27.3 模拟器（iPhone 18 Pro）完整冒烟通过（导入资料/读档/渲染/存档/重读）；真机签名安装需 Apple 开发团队与 iPhone，尚未实测 |

macOS 和 Windows 构建未签名，macOS 包尚未公证。Android 调试包使用 debug 签名，发布签名尚未配置。iOS 真机 IPA 默认未签名，需用 Xcode 或自签工具签名（免费 Apple ID 的个人团队也可，7 天有效）。

### 自动构建与发布

GitHub Actions 会在推送到 `main`、推送 `v*` 标签或手动触发时自动运行测试并构建 Web、macOS arm64/x64 两个架构包、Windows 安装包和 Android APK（iOS 模拟器包为尽力构建），产物可从对应 Actions 运行页面下载；iOS 真机 IPA 用本机 `sh scripts/platform/ios-device.sh build` 构建。推送 `v*` 标签（例如 `git tag v1.0.0 && git push origin v1.0.0`）还会自动创建 GitHub Release，附带全部构建产物和 `SHA256SUMS.txt`。

### 仓库结构

| 路径 | 内容 |
| --- | --- |
| `crates/ekd5/` | 游戏核心、数据解析、剧情与战斗逻辑 |
| `crates/ekd5-cli/` | 数据提取、自动通关与规则测试 |
| `crates/ekd5-web/` | Rust 与浏览器之间的 WASM 接口 |
| `web/` | 浏览器前端、触屏操作和 PWA |
| `shell/` | Tauri 应用、平台配置与打包测试 |
| `scripts/` | 构建脚本、本地服务与平台验证工具 |
| `re/` | 原版行为分析工具 |
| `docs/` | 实现笔记、构建说明和验证记录 |
| `data/` | 本地提取的游戏数据，已排除在版本控制之外 |

## 文档索引

- [文档总览](docs/README.md)
- [分析环境与准备工作](docs/01-reverse-engineering-setup.md)
- [游戏数据格式](docs/02-data-formats.md)
- [剧情与事件脚本](docs/03-script-engine.md)
- [原版函数对照与移植](docs/04-porting-functions.md)
- [测试方法](docs/05-testing.md)
- [Web 与 PWA](docs/06-web-pwa.md)
- [与 AI 协作开发](docs/07-working-with-ai.md)
- [实现案例](docs/08-case-studies.md)
- [自动通关与分支验证](docs/09-ai-playthrough.md)
- [多平台构建与原生验证](docs/10-multiplatform-build.md)
- [打包后端到端测试](docs/11-post-build-test.md)

## 版权与许可

本项目是独立开发的非官方项目，与原游戏权利人无隶属、授权或背书关系。项目自有代码采用 [MIT 许可证](LICENSE)。仓库及发布包不提供原版游戏程序、剧情资源、地图、立绘、音乐或安装数据；运行需要你自行提供有权使用的游戏资料。相关名称与权利归各自权利人所有。

## English summary

**曹操传原版-高清重置** is a remake of the classic tactical RPG *Cao Cao Zhuan* with touch controls, faster battles, multiple save slots and branching endings.

Play in a browser or PWA, or use the macOS, Windows, Android or iOS app. An unsigned iOS device IPA can be built with `sh scripts/platform/ios-device.sh build`; installing it on an iPhone requires signing with your own Apple development team (`sh scripts/platform/ios-device.sh install`). Automated playthroughs cover the story, branches and treasure collection.

You need your own legitimate copy of the original game data. The repository and installers contain no original game assets.
