@AGENTS.md

# AI 工作指引（Claude Code / Antigravity 通用）

在两个工作环境（电脑・会话）之间交替开发本项目时，所有环境的 AI 代理都必须遵守的通用原则。

## 0. 多环境工作开始前必须同步 Git（最优先规则）
- 本项目在**两个工作环境中并行开发**。
- **在开始任何工作（包括代码分析・修改・构建・测试・部署・回答问题时查看代码）之前，必须先按以下步骤拉取远程最新状态，然后再开始工作**：
  1. 用 `git status -sb` 确认当前分支以及本地是否有未提交的修改。
  2. 如果本地没有修改，立即执行 `git pull --ff-only` 应用 `origin/main` 的最新提交，然后开始工作。
  3. 如果本地还有未提交的修改导致 `--ff-only` 无法执行或可能冲突，不要擅自覆盖，先告知用户并取得确认。
- **同时处理姊妹项目（`../ekd1-remake` 英杰传、`../ekd2-remake` 孔明传）时**，在那些仓库开始工作前也同样先执行 `git pull --ff-only`。
- 工作完成后不要只在本地留下提交，要一直执行到 `git push origin main`，让另一个环境也能立即接着工作。

## 0.1 合入 main 前必须通过核心基准门禁
- 合并/推送到 `main` 前必须运行 `sh scripts/platform/premerge-ci.sh` 并通过（需要本地 `data/`）：Rust 单元测试 + Web 构建 + 核心功能 E2E。
- 核心功能 E2E 覆盖：封面主菜单与默认左右操作区、开始游戏、设置分类及关键设置持久化、旧版存档基准 fixture 读取、保存到空槽与读档还原。
- 仓库提供 `.githooks/pre-push`，`sh scripts/setup.sh` 或 `sh scripts/platform/install-hooks.sh` 安装后，推送 `main` 会自动运行门禁，失败会拒绝推送。不要绕过该门禁。

## 1. 基本原则
- **始终用中文回答**。
- **判断标准始终是“照原版”（`EKD5.EXE`）**。不要随意推测数值，要以 `AGENTS.md`、代码中的 `FUN_xxxxxxxx` 注释、`re/tools/` 脚本以及（必要时用 `./scripts/setup-re.sh` 生成的）`re/out/decompiled.c` 为依据。

## 2. 版权与安全规则（绝对遵守）
- `data/`（原版游戏数据・音源・视频・图标）、`re/out/`（Ghidra 反编译转储）、`deploy/`（构建产物）、`LOCAL.md`・`.env.local`（连接信息）已由 `.gitignore` 处理，**绝对不要提交到 Git 或公开。**
- 部署相关的站点地址和密码只保存在本地配置中，**绝对不要出现在提交信息・代码・文档・对话回复的任何地方。**
- **代码、文档、提交信息、截图和示例中绝不得暴露个人信息与网络地址**：不写本机用户名、家目录/绝对路径、邮箱、手机号、社交账号，不写内网/公网 IP、真实站点地址/域名、端口映射、密码、Token、密钥。示例一律用 `localhost`、`127.0.0.1`、占位符或相对路径；提交/发布前先自查 `git diff`、`git grep` 与历史，发现即脱敏。
- 未经用户明确要求，绝对不要更改站点密码或更改仓库・部署的公开状态。

## 3. 新环境检查与主要命令
- **克隆后一次性准备环境与资料**（构建 CLI・WASM，并按提示从本地原版安装目录提取 `data/`；`--skip-data` 可跳过资料）：
  ```sh
  sh scripts/setup.sh
  sh scripts/setup.sh --from-disk "<原版安装目录>"
  ```
- **启动本地 Web 服务器**（`http://localhost:8080`，战场全景查看器・测试 `http://localhost:8080/test.html`）：
  ```sh
  ./scripts/dev.sh
  ```
- **全战役自动推进回归测试**（部署前必做 — 最后确认 `结局 0`，确认重叠・错误 0 件）：
  ```sh
  EKD5_AUTOPLAY=1 EKD5_CHEAT=1 EKD5_OVERLAP=1 EKD5_AUTO=6 EKD5_PRESS="20:20" \
    ./target/release/ekd5 shots data /tmp/ekd5_reg 480000 500000
  ```
