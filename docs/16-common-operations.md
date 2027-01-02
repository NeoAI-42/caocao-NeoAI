# 常用界面与操作触发指南（AI 截图 / 回归用）

> 目的：记录本项目里“怎么稳定进入某个画面 / 触发某个操作”的已验证做法与踩过的坑，避免后续 AI 再次在测试流程上耗时。
> 原则：优先查源码/测试与实际跑一遍，不要只凭猜测操作坐标。坐标以**游戏逻辑坐标**为准，再按 canvas 实际矩形换算。

## 0. 启动与坐标换算

本地 Web 调试：

```sh
./scripts/dev.sh            # http://localhost:8080 ，测试工具 http://localhost:8080/test.html
```

Playwright 自建静态服务器时同样服务 `web/` 并把 `/data/` 映射到仓库 `data/`（`web/data` 已是指向 `../data` 的符号链接）。启动后等 `#status` 不再含“加载中”。

**点击换算**：`web/ekd5.js` 的 `toGame` 用 `frameW/frameH`（由 WASM `frame_w()/frame_h()` 决定，战场会随窗口扩展）映射：

```js
const rect = await page.locator('#screen').boundingBox();
// frameW/frameH 可临时通过调试调用 WASM 的 frame_w()/frame_h() 得到（或按常见窗口先估算，再按比例点击）
const frameW = 1067, frameH = 800; // 1280x800 窗口战场实测值，其他窗口以 frame_w()/frame_h() 为准
// 逻辑 (lx, ly) -> CSS 页面坐标：
const x = rect.x + lx * rect.width / frameW;
const y = rect.y + ly * rect.height / frameH;
```

常用分辨率下：非战斗画面逻辑 640×480；1280×800 窗口进入战场时逻辑约 1067×800（canvas CSS 尺寸约 1066.66×800，起点 x≈89.67）。**不要直接用屏幕绝对坐标测试**，窗口/设备像素比变化会错位。

## 1. 地形适性百分比角标（已踩坑重点）

**显示条件**：

1. 处于战斗画面，并进入了移动范围显示阶段：`Phase::Selected`（自己的未行动部队）或 `Phase::Peek`（点击敌军/友军/已行动部队查看范围）——只点空地不会出现。
2. 设置项“地形适性%”开启（默认开；localStorage `ekd5-terrain-pct` 不为 `0`；WASM `w.set_terrain_pct(1)`）。
3. 只有**可移动范围格**、且该格在屏幕可见区域内才画（出发格、UI 遮挡/视野外不画）。格式为 `100%`、`110%` 等，颜色：>100 暖金、100 灰、<100 冷蓝，位于格子右下角。
4. 清晰文字模式：使用紧凑小号模式 4（英数字 6px 格宽，`text_width_compact` / `draw_text_fx` 模式 4）；原版位图模式保持 8px 避免字形重叠。

**测试战斗的真实入口流程（之前卡最久的地方）**：

测试工具 `web/test.html` 的链接形如 `/?battle=<stage>&map=<map>&skip=1`（`stage` 为 1..115 的奇数战斗阶段，映射见 `web/test.html` 的 `STAGE_FOR_MAP`；`map` 决定初始等级与返回链接）。但 `?battle=...` **不会直接进入可操作的玩家回合**：

1. 加载后先点一下画布（离开标题/确认进入测试快照）。
2. 测试快照 `3;<stage>;;...` 的出击选择字段是 `-`，引擎会依次走：标题点击 → 战斗脚本的第 0 节（可能有很长的 `Wait::Ticks` 动画和多页对话）→ 弹出**武将选择**（出击选人）→ 确认后进入**出击部署** → 点底部“开始战斗” → 真正的 `PlayerIdle`。
3. 提速截图可在页面先点 `#fast` 4 次切到 ×8（`[1,1.5,2,4,8]`），长等待会缩短；但 `Wait::Ticks` 仍要等，且脚本对话/选人不会自动跳过，最简单是循环等待并点击/按确认，直到进入目标阶段。
4. 临时调试可以在测试分支把测试快照的第 11 字段 `-` 改成预选出击名单（如 `0.1.2...14`），即可跳过“武将选择”直接到部署；不要在正式提交里改。
5. 部署界面“开始战斗”按钮逻辑坐标：`ox = view.0 - 232`, `oy = view.1 - 96`，按钮 `(ox+120, oy+52, 104, 36)`。例如逻辑 1067×800 时约 `lx=955..1059, ly=756..792`（点击中心约 1007,774），再按上节换算成 CSS 坐标。
6. 进入 `PlayerIdle` 后，点击画面上的部队（按格子命中，落点要在该格内）即可进入 Selected/Peek；例如 1280×800 下命中 (490,630) CSS 等。选中后立即截图即可看到绿色移动范围与 `100%`/`110%` 角标。若不是目标部队，可点空地/右键取消再换点。

**如何确认阶段**：可在临时 worktree 的 WASM 加调试导出（`Engine::debug_battle_phase` 打印 `b.phase / b.started / deploy_slots.len()` 与 `self.wait`），也可从画面判断：顶部“N回合/20 我军”不等于可操作，必须没有对话/选人/部署界面且出现网格/部队信息框。`EKD5_PEEK=tick` 是 CLI 查看范围测试开关，`EKD5_AUTOPLAY=1 EKD5_CHEAT=1` 可让 CLI 自动推进战斗。

## 2. 战斗中的常用操作

操作状态机（`crates/ekd5/src/engine/battle.rs`）：`PlayerIdle` → 点部队 → `Selected`（显示范围与地形%）→ 点移动目标格 → `Menu`（攻击/策略/道具/待机）→ 选择目标/施放 → 结算/结束。相关测试名：`terrain_pct_labels_show_on_selected_move_cells`、`right_click_empty_map_opens_end_turn_confirm_only_when_idle`、`action_menu_keyboard_navigation_skips_disabled_and_keeps_map_cursor`。

- **选择我军部队**：`PlayerIdle` 且该部队未行动时左键点击；点击敌军/友军/已行动部队进入 `Peek` 查看移动范围。
- **移动**：`Selected` 后点击绿色范围内目标格；到达后进入指令菜单。
- **攻击**：移动到目标格后在指令菜单选“攻击”（仅当有可攻击目标时可用）；点击目标格确认，右键/Esc 取消。攻击范围/反击/连击等规则见 `battle.rs` 测试与注释。
- **策略/法术**：菜单选“策略” → 进入 `StratList`（列出该部队已学策略及 MP；受封策/宝玉等限制）→ 选策略 → `StratTarget` 选择范围/目标 → 点击施放；右键/Esc 返回。CLI 可用 `EKD5_CAST=tick:策略`、`EKD5_FX=tick:演出`。
- **道具**：菜单选“道具” → `ToolList`（持有品；战斗中玩家可用）→ 选道具 → `ToolTarget` 选目标 → 使用；`EKD5_TOOL=tick` 测试。
- **待机/结束行动**：菜单选“待机”；一回合所有我军行动完会自动进入敌方回合。
- **查看信息**：右键或长按部队打开武将情报（`Battle::open_info`）；`EKD5_INFO="tick:标签"`；战斗中点击“武将一览/持有道具/地形信息/胜利条件/战斗奖励/查找未行动部队/结束回合”由菜单`#menu`或界面按钮打开（菜单项见 `battle.rs:6947`）。
- **结束回合确认**：`PlayerIdle` 时右键/长按空白地图弹出确认（`Sys kind 11`，不是菜单 kind 0）；右键取消回战场。`EKD5_AUTO`/`EKD5_AUTOPLAY` 可自动推进。
- **快进/速度**：`#fast` 点击循环速度倍率；`#skip` 按住快进仅在等待对话/字幕时 `.ready`，不会替玩家点菜单；键盘默认 R/F（设置可改）。
- **地图/全屏/适配**：`#map` 切换全景小地图（`toggle_minimap`），设置→画面可切全屏/铺满/清晰文字/高清头像/地形适性%；`EKD5_MINIMAP`、`EKD5_VIEWPORT` 等用于 CLI 测试。

## 3. 本阵 / 剧情常用菜单（购买、卖出、装备、出击等）

本阵画面右下 4 个 50×50 按钮（原版逻辑坐标）：`(440,390) 出击/出兵`、`(490,390) 装备`、`(540,390) 购买`、`(590,390) 卖出`（`camp.rs` 注释与 `CAMP_LABELS`）。Web 菜单按钮/取消键在本阵打开辅助列表：**对话对象、查看道具、宝物图鉴、武将情报（已加入武将）、宝物解锁、漏掉的宝物、出击**等（顺序随实现见 `CampView`/`camp.rs`）。

- **购买**：本阵点购买（或菜单进入对应项）→ 商店列表（与装备画面同布局，武器/防具/道具标签；仅能装备的武将可选武器/防具，道具按数量）→ 点商品 → 确认“%s%s 金 %d。确定购买吗？”→ 扣钱并加入仓库/立即装备。改钱/测试可从存档 fixture；`EKD5_CAMPINFO`、`EKD5_GIVE` 调试；价格 = 文件+19 ×100。
- **卖出**：本阵点卖出 → 武器/防具/辅助/道具列表 → 选择并确认；价格 = 价格×300/4，武器·防具再按等级 ×(Lv+1)/2，255 不可卖；卖出 Lv3 普通武器/防具可能得果实。
- **装备/仓库**：本阵点装备或菜单“查看道具”/“宝物图鉴”的条目 → 装备画面（`equip.rs`）：仓库列表、武将切换、头像/能力（悬停预览）、武器/防具/辅助栏；点列表装备、点栏位卸下或选择替换、右键/长按弹出道具信息（167）。`EKD5_EQUIP=tick`。
- **出击/武将选择**：本阵点出击或在战斗第 0 节进入 `出击部署`；点武将头像切换选中、确认/取消按钮；“开始战斗”进入战斗。规则（最大/必须/不可出击）由剧本 op06/op4a。`EKD5_CAMPINFO`、`EKD5_UNLOCK`、`EKD5_MISSED`、`EKD5_REWARD` 等对应本阵/战斗便利窗口。
- **引擎级本阵回归**：`./target/release/ekd5 camp-baseline data shell/tests/fixtures/camp-save.json` 验证购买/卖出/选人上场（见 `scripts/platform/premerge-ci.sh` 第 [4/5] 步）。
- **本阵进入回归**：`shell/tests/package-e2e.mjs` 的 T3a 用 `shell/tests/fixtures/camp-save.json` 读档进入本阵；测试前可通过 Web localStorage `ekd5-slot-1` 写入 fixture JSON，再点 `#load` 选 1 号槽读取。

## 4. 存读档、设置与弹窗触发

- **存/读档窗口**：右侧栏 `#save`（仅当 `can_save()` 为真：本阵/战斗我方回合可保存）与 `#load` 打开 `#slots`。标题分别为“保存到哪一格？”/“读取存档”。槽位 1..999，**每页条数不再固定 10**：`renderSlotPage` 按 `#slotList` 实际可用高度动态计算并随窗口尺寸/横竖屏重排（`fix/responsive-modals`）；自动化测试不要写死“第 10 条/翻页”假设。存档列表底部有“关闭”“导入/导出”按钮；特殊存档（阶段自动/分歧/续战/云端）在读取第 1 页顶部。
- **快速构造槽位**：`localStorage.setItem('ekd5-slot-1', JSON.stringify({v:7, stage:1, ...}))` 与 `ekd5-slot-1-time`；或导入 `ekd5-saves-*.zip` / 单存档 JSON（`EKD5SaveIO`、`web/saveio.js`）；测试 fixture 可用 `camp-save.json`。
- **导入/导出**：在读档窗口点“导入/导出”打开 `#ioOverlay`；导出所选/导出全部、选择文件后预览并“开始导入”（空闲槽/原槽位模式）；导出格式为 `.json` 或 `.zip`（无依赖 `web/saveio.js`）。
- **金手指**：仅在本阵使用。选择「设置 → 操作 → 金手指（仅修改存档）」并点「打开」。每次都会显示警告，默认选中取消。确认后设置关闭，直接进入金手指。其他场景会提示回到本阵并保留设置。未修改就关闭时存档保持原状，首次实际修改前自动备份，修改后锁定。窗口有「人物 / 道具 / 兵种 / 地形」四页。人物默认筛选未在队，按面板五维合计降序排列。列表内搜索姓名或编号，逐人确认加入。编辑页的还原以本次打开或新加入时为基线，保留队伍和修改锁定状态。道具按核心宝物、印绶、经验果、能力果、其余宝物、普通装备、其他消耗品排列，点击装备的添加按钮才输入等级。库存删除需要确认。首次修改前的存档可从「金手指开启前备份」或「金手指历史备份」读取。
- **设置面板**：`#snd` 打开 `#sndOverlay`；五个标签页：声音/操作/画面/素材/更多（`sndTab-sound/play/display/materials/more`）。设置项通过 `[data-setting="..."]` 定位，分段按钮带 `data-value` 与 `aria-pressed`。金手指操作项为 `[data-setting="trainer"]`。常用开关：`terrainPct`（地形适性%）、`orient`（自动/横屏/竖屏）、`fit`（保持比例/铺满）、`fontBtn`（清晰/原版）、`hdBtn`（高清/原版头像）、`autoDialog`、`turnAutoSave`、`keysBtn`（快捷键）、`syncBtn`（服务器同步）、`installBtn`（安装到主屏幕）。开启「功勋模式（新游戏）」会弹出新手说明并可直接跳到攻略成长页，E2E 在 T2/T3f 覆盖。E2E 用法见 `shell/tests/package-e2e.mjs` 的 `toggle('display','terrainPct','0','ekd5-terrain-pct')`。
- **设置键名**：速度 `ekd5-speed`（1/1.5/2/4/8）、速度旧开关 `ekd5-fast`、画面适配 `ekd5-fill`、方向 `ekd5-orient`、字体 `ekd5-font`、地形% `ekd5-terrain-pct`、自动推进 `ekd5-autodialog`、每回合自动存档 `ekd5-turn-autosave`、快捷键 `ekd5-keys`、音量/音效/混音等见 `settingsSchema`。
- **快捷键设置**：设置→操作→“快捷键”的“修改”按钮打开 `#keysOverlay`（`#keysBody` 行、`keysRow`，点击行后按键捕获，Esc/取消）；`keysReset`/恢复默认会先弹确认。
- **确认/退出/安装**：`askConfirm` 生成 `#confirmOverlay`（按钮 `#confirmOk`/`#confirmCancel`）；封面按钮“马放南山”→ `#exitOverlay`（确认退出 #exitConfirm）；安装指引 `#installPanel`（`web/install.js`）。弹窗都不应超出视口：小屏紧凑样式见 `web/index.html` 的 `@media (max-width:480px), (max-height:560px)` 与 `max-height:400px` 块，以及 `--modal-gap`。
- **存档/设置其他入口**：封面“烽烟再起”=读档、“沙场点兵”=设置；主屏“设置”里的“服务器同步”打开 `#syncOverlay`；每回合自动存档写入 700~999（300 个环形槽，标记 `ekd5auto`），阶段自动存档 localStorage `ekd5-save`，分歧存档 `ekd5-branch`，续玩资料 `ekd5-carry`。
- **主屏/标题交互**：普通加载显示 `#cover`（四个按钮：刀兵初现/烽烟再起/沙场点兵/马放南山）；测试模式 `?battle=...` 覆盖为测试后端并显示右侧 `#testBackBtn` 返回 `test.html`。首次点击画布还会触发音频解锁/自动全屏（触摸设备需用户手势）。

## 5. 命令行快速回归开关（CLI）

`crates/ekd5-cli`（`ekd5 shots data <out> <tick> [间隔]`）支持大量 `EKD5_*` 环境变量；完整列表可 `grep -oh "EKD5_[A-Z0-9_]*" crates/ekd5-cli/src/*.rs | sort -u` 获取。常用：

- 进入阶段/自动推进：`EKD5_STAGE=1`、`EKD5_AUTOPLAY=1`、`EKD5_CHEAT=1`、`EKD5_AUTO=6`、`EKD5_PRESS="20:20"`、`EKD5_AUTOPLAY_FROM`、`EKD5_AUTO_RESUME`。
- 逐帧点击/按键：`EKD5_TAPS="tick:x:y,..."`、`EKD5_PRESS`、`EKD5_CAMTOP`、`EKD5_RESTORE`/`EKD5_SNAP`。
- 专项演出/窗口：`EKD5_INFO`（武将情报标签）、`EKD5_EQUIP`（装备）、`EKD5_CAMPINFO`（道具信息/图鉴）、`EKD5_PEEK`（查看范围）、`EKD5_CAST`（策略）、`EKD5_FX`（演出）、`EKD5_TOOL`（道具）、`EKD5_GIVE`（获得道具）、`EKD5_REWARD`（战斗奖励）、`EKD5_PROMOTE`（晋升）、`EKD5_LIMIT`（回合限制）、`EKD5_UNLOCK`（宝物解锁）、`EKD5_MISSED`（漏掉的宝物）、`EKD5_FAME`、`EKD5_REACH`、`EKD5_CARRY`。

## 6. 已踩坑清单（避免重复）

1. **测试战斗不是一加载就能操作**：先标题点击、长 `Wait::Ticks`、脚本对话、武将选择、出击部署/开始战斗，才到 `PlayerIdle`；不要因为“画面上已经有部队”就断言可以选中。可临时把测试快照第 11 字段填预选出击、并用 `#fast` 提速。
2. **坐标是逻辑坐标再按 canvas 换算**：不要写死绝对屏幕坐标；窗口变大会扩展战场逻辑视口（`frame_w/frame_h`），不是固定 640×480。
3. **地形% 只在 Selected/Peek 且显示可见范围内才画**：不在 UI 选择态（如 Script、部署、菜单罩住地图）截不到；确保 `ekd5-terrain-pct` 为 `1`。
4. **存读档每页条数按高度动态变化**：不要依赖固定 10 条分页，也不要假设小窗下会滚动出全部槽位；需要稳定槽位使用第 1 页前几条（1 号槽等）或直接调整视口。
5. **弹窗尺寸依赖 `--vh`/`--vw` 与 `--modal-gap`**：小屏/横竖屏/旋转布局（`body.rotcw/rotccw`）会影响实际可用高度；弹窗全部用 `var(--vh)` 最大高度 + 内部滚动，截图/断言前先等布局稳定。
6. **设置/快捷键/存档的 localStorage key 有固定命名**：改了 key 测试会读不到；键盘操作在真实按钮聚焦时 Enter/Space 走原生按钮激活，测试用鼠标点击或 `click()` 更稳。
7. **自动推进/快进不点菜单**：`#skip` 只在 `waiting_text`（对话/字幕）时可用，不能用来跳过武将选择/部署/系统菜单；自动化要显式点击确认/开始战斗。
8. **构建/运行**：Rust 可能在 `~/.cargo/bin`；Web WASM 用 `sh scripts/build-web.sh` 生成 `web/ekd5_web.wasm`（该文件在 .gitignore，不提交）。合入 main 前跑 `sh scripts/platform/premerge-ci.sh`（推 main 有 pre-push 钩子自动执行）。
