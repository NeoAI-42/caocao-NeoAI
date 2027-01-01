# 5. 测试体系

重构实现很容易一处改动弄坏另一处。这个项目在 5 天里改动了几十次却始终能跑通，靠的就是**不依赖画面、自动推进到结局的回归测试**。

## 5.1 把引擎与画面分离

引擎（`crates/ekd5`）只通过下面这些方式进行输入和输出交互。
- 输入：`set_input(按下的键, 鼠标位置, 是否按下)` + 每 tick 调用 `tick()`
- 输出：调色板画面缓冲区、声音/事件列表、需要获取的文件列表

因此同一个引擎既能在浏览器（`ekd5-web`）里运行，也能在命令行（`ekd5-cli`）里运行。在命令行下直接读取文件，并把画面保存成 PNG。

## 5.2 自动推进到结局

```sh
EKD5_AUTOPLAY=1 EKD5_CHEAT=1 EKD5_AUTO=6 EKD5_PRESS="20:20" \
  ./target/release/ekd5 shots data shots 700000 10000000
# … 最后出现 "[426352] 结局 0" 即为成功
```

| 选项 | 含义 |
|---|---|
| `EKD5_AUTOPLAY` | 轮到己方时也由 AI 代下，本阵自动出兵，详细输出日志 |
| `EKD5_CHEAT` | 己方变强、敌方只受 1 点伤害 → 不会失败，可以跑到底 |
| `EKD5_AUTO=n` | 每 n tick 按下决定键（推进对话） |
| `EKD5_PRESS=tick:按键` | 在该 tick 按下对应按键 |

走完 58 场战斗和全部剧情到达结局需要约 42 万 tick，耗时几分钟。每次**提交/打包前都会**跑这一项。

不加作弊运行的话，会按真实难度推进，出现己方武将倒下、撤退等场面。我们用它来确认撤退台词和会心呐喊。

## 5.3 场景复现选项

Bug 通常只在特定场景出现。我们为此逐个增加了直达那些场景的选项。

| 选项 | 用途 |
|---|---|
| `EKD5_STAGE=n` | 从第 n 阶段开始 |
| `EKD5_SNAP` / `EKD5_RESTORE=字符串` | 在每个阶段输出进度状态字符串 / 从该状态开始 |
| `EKD5_QSAVE=tick:文件` / `EKD5_QLOAD=文件` | 写入 / 读取中途存档（战斗中、本阵） |
| `EKD5_TURN_AUTOSAVE` | 开启引擎每回合自动存档信号（我方回合进入可操作状态时输出 `回合自动存档 N字节`） |
| `EKD5_AUTOPLAY_END=tick`, `EKD5_AUTO_END=tick` | 从该 tick 起切换为人工操作状态 |
| `EKD5_CARRY=文件` | 周目继承资料（先用 EKD5_RESTORE 打开分叉点的存档后） |
| `EKD5_REGROUP=文件` | 用重整存档代替网页启动时传入的自动存档（出兵前的本阵） |
| `EKD5_UNLOCK=tick` | 该 tick 之后本阵开放时显示菜单“宝物解锁”（许子将劝诱 → 选项）。若指定 `EKD5_UNLOCK_GO`，领取后自动推进继续 |
| `EKD5_MISSED=tick` | 该 tick 之后本阵开放时显示“错过的宝物”列表 |
| `EKD5_UNITS=tick` | 在该 tick 输出战斗部队列表（阵营、人物、位置、是否可见） |
| `EKD5_NOTITLE` | 跳过战斗名称画面（45 tick） |
| `EKD5_HIRES=1` | 高清文字模式：清除位图文字，并在每张截图旁写出文字列表 tNNNNN.txt（每项 16 字节） |
| `EKD5_REWARD=1` / `=阶段` | 每场战斗第一回合印出“战斗奖励”窗口的各行 / 在该阶段战斗中轮到曹操军时打开窗口并停住（确认画面时用 EKD5_AUTO_END 关闭自动决定键） |
| `EKD5_PROMOTE=tick:等级` | 将画面内的一支曹操军部队提升到该等级并使用印绶（确认晋升演出） |
| `EKD5_TAPS=tick:x:y,…` | 在该 tick 点击画面坐标 |
| `EKD5_ALT=tick:x:y` | 查看信息（右键、长按） |
| `EKD5_FORCE=tick:块` | 强制触发事件块（例如单挑场景） |
| `EKD5_TOOL=tick` | 立即开始使用道具的演出 |
| `EKD5_FX=tick:编号` | 播放一个策略演出 |

示例：打开本阵装备画面，选择道具后查看信息的画面截图

```sh
EKD5_RESTORE="$(cat r14.txt)" EKD5_AUTO=6 EKD5_AUTO_END=1100 \
EKD5_TAPS="1240:300:300,1270:510:410,1290:100:72" EKD5_ALT="1330:100:72" \
  ./target/release/ekd5 shots data out 1350 10
```

`shots <资料> <文件夹> <tick 数> <间隔>` 会按间隔保存 PNG。把多张截图拼成一张查看，就能一眼确认演出的流程。

## 5.4 把日志用于测试

自动推进过程中引擎输出的日志就是测试结果。

```
[  1159] 己方回合 第1回合
[  1324] 攻击 3→483
[ 19229] 撤退台词 夏侯渊：…
[426352] 结局 0
```

新增功能时顺便加一行日志，就能不用看画面、只用搜索确认“那个场景是否真的会出现”。

## 5.5 单独验证计算

公式是否与原版一致，不运行游戏来验证会更快。我们另外写了一个调用引擎库的小型 Rust 程序来确认。
- 各等级武将能力与伤害表
- 遍历全部脚本，列出特定武将出场的战斗和设定值

## 5.6 浏览器自动测试（Playwright）

只在网页端才会出现的问题（触控、屏幕旋转、声音、安装提示）用 Playwright 进行了测试。
- 模拟手机设备：`devices["iPhone 15 Pro"]`、横屏模式、修改用户代理（iPhone Chrome、KakaoTalk）
- 触摸与长按：用 CDP `Input.dispatchTouchEvent` 执行 touchStart、等待、touchEnd
- 游戏坐标 → 屏幕坐标转换：连旋转后的画面也考虑在内
- 声音确认：用 `addInitScript` 包装 `AudioBufferSourceNode.prototype.start`，统计实际播放次数
- 安装弹窗：发送伪造的 `beforeinstallprompt` 事件，确认 [安装] 按钮的动作

### 局限
测试浏览器并不是真正的 iPhone。iPhone Safari 的声音策略（切换应用后停止等）无法复现。这类问题我们请用户在真机上确认；没能确认的事项也如实写明未能确认。

## 5.7 全流程通关与道具规则测试

`ekd5 play-all` 串行运行三条主线和三个互斥变体，覆盖 3 个结局、宝物 50/50 与关键人员分支断言：

```sh
./target/release/ekd5 play-all data /tmp/ekd5-ai-playthrough 40000000
./target/release/ekd5 item-test data /tmp/ekd5-ai-playthrough/items-test.json
node scripts/platform/play-first-two.mjs
```

- `play-all`：六轮均到达对应结局，并校验宝物与人员分支断言。测试 AI 使用增强条件，部分关卡有位置引导或胜利兜底，具体见 [自动通关与分支验证](09-ai-playthrough.md)。
- `item-test`：104 项道具规则，覆盖静态数据、装备加成、替换、能力上限和背包计数。
- `play-first-two.mjs`：三条主线并行打完前两关，用于快速冒烟。

## 5.8 打包端到端测试与本地自动化

打包后的前端和应用通过黑盒端到端测试 T1–T5（启动渲染、交互、读档、存读档还原、前两关、全流程），详见 [打包后端到端测试](11-post-build-test.md)。常用命令：

```sh
node scripts/platform/stage.mjs
cd shell && npm run smoke:web && npm run test:package -- --mode web --root dist
sh scripts/platform/local-ci.sh
```

`local-ci.sh` 串联引擎测试、全流程 AI 通关、WASM 构建、前端组装、浏览器冒烟、打包端到端测试、前两关验证和 macOS 通用包构建/冒烟，产物输出到 `dists/`。
