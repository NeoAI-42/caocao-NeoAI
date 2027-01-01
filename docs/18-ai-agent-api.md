# 18. AI 玩游戏的文字接口（ekd5 serve）

> 给任何 AI（本地模型、云端模型、自动化脚本）用的「像人一样玩」接口。
> **只看人能看到的数据（文字形式，不返回图片），只做人能做的操作。**
> 不暴露隐藏信息：未登场/隐藏部队、脚本旗标、关卡编号、随机种子、AI 计划等一律不出现在接口里。

## 1. 它是什么

`ekd5 serve` 在原生存根游戏引擎（和 Web/CLI 同一套 Rust 核心）上起一个本地 HTTP 服务，游戏按真实时间 30Hz×倍速推进：

- `GET /api/observe`：当前「人能看到的东西」的文字版——画面上所有可见文字（对话、菜单、数值、提示）+ 结构化观察（战斗地图、部队、选中范围、菜单、预测数值；本阵/装备/出击窗口；剧情选项）。
- `GET /api/guide`：当前攻略文档（纯文字 Markdown），含流程攻略、宝物/道具说明、人物资料、兵种介绍；随服务一起提供，AI 不需要另外读文件。
- `POST /api/action`：和玩家一样的操作——点击/长按/右键/拖动/滚轮/键盘按键/菜单/地图/倍速/存读档。
- `POST /api/settings`：设置倍速（任意正数，如 8、32、64；实际能跑多快取决于 CPU 和引擎每 tick 耗时）与自动推进对话。
- `POST /api/save` / `POST /api/load`：存档槽（和游戏里存档等价；`auto` 是自动存档）。

不提供截图/图片接口：人能从画面读到的信息已经全部以文字给出（地图格、位置、属性、伤害预测都直接是数字/文字）。

## 2. 构建与启动

```sh
# 构建 CLI（内含 serve 子命令）
cargo build --release --locked -p ekd5-cli
# 启动：<data> 是原版数据目录（仓库里的 data/）
./target/release/ekd5 serve data --port 8090 --saves agent-saves --guide design/guide/walkthrough.md
# 可选参数：--host 127.0.0.1（默认）--seed N --load <存档文件> --guide <攻略文件>
# --guide 省略时默认找 design/guide/walkthrough.md，其次 walkthrough.md
```

Windows 上也是同一份 Rust 代码：`cargo build --release -p ekd5-cli` 后在仓库目录执行 `target\release\ekd5.exe serve data --port 8090 --saves agent-saves`。

启动后 `http://127.0.0.1:8090/health` 返回 `{ok,tick,speed}`。初始画面是标题画面（`mode=title`），点一下或按确认键开始。

## 3. 观察接口 `GET /api/observe`

返回一个 JSON 对象。通用字段：

| 字段 | 说明 |
|---|---|
| `mode` | `boot` 启动 / `title` 标题 / `story` 剧情 / `battle` 战斗 / `camp` 本阵 / `game_over` 游戏结束 / `ending` 结局 |
| `tick` | 引擎逻辑 tick 计数（30 tick = 1 秒游戏时间，倍速不影响单位换算） |
| `width`,`height` | 逻辑画面尺寸（640×480） |
| `lines` | **画面上的全部可见文字**：`[{x,y,text}]`，按行分组，`x,y` 为该行左上角像素坐标（见 §4 坐标换算） |
| `big_texts` | 画面上的大号文字（回合横幅、战斗名等）：`[{x,y,text}]` |
| `choice` | 有选项时出现：`{options:[...], selected: 0}`（剧情选择、战斗对话选择）。**选中后消失** |
| `battle` | 战斗场景时的结构化观察（见 §3.1） |
| `camp` | 本阵打开时的队伍/仓库/菜单（见 §3.2） |
| `window` | 叠加窗口：`equip`/`shop_buy`/`equip_sell`/`sortie`/`info`（见 §3.3） |

> 文字数据不是截屏 OCR，而是引擎渲染层自己记录的「画面上未被遮挡的字形」——和玩家真正看到的字一一对应。
> 中文版没有位图字体，网页端也是由宿主用系统字体把文字画上去的；这里等价地把文字单独列出来。

### 3.1 `battle`（战斗）

```json
{
  "turn": 3, "turn_limit": 20, "side": "player",   // side: player 我军 / ally 友军 / enemy 敌军（当前行动方）
  "objective": "击毙张宝和张梁！", "weather": "晴",
  "phase": "player_idle", "phase_text": "轮到我军行动：点击我方部队（未变灰的）开始行动；右上 [菜单] 可结束回合",
  "cursor": {"x": 8, "y": 5},
  "camera": {"x": 184, "y": -24},                  // 镜头像素偏移（换算屏幕坐标用）
  "view": {"x": 3, "y": 1, "x2": 17, "y2": 11, "cols": 20, "rows": 20},  // 当前画面里能看到的地图格范围
  "map": { "x0": 3, "y0": 1, "rows": [["平原","草原",...], ...] },  // 可见范围每格地形名（rows[dy][dx]）
  "objects": [{"x": 5, "y": 6, "kind": "火"}],   // 画面上的地图物体（火/草堆/城门等），可省略
  "units": [ ... ],                                   // 画面上可见的部队（隐藏的不列）
  "selection": {...},   // phase=selected/peek 时
  "menu": {...},        // phase=menu 时
  "targeting": {...},   // phase=targeting 时（含伤害/命中预测）
  "strategy_menu": {...}, "strategy_target": {...},  // 选择策略/目标时
  "item_menu": {...}, "item_target": {...},          // 选择道具/目标时
  "deploy": {...},      // phase=deploy 时：出击摆放槽位
  "list": {...},        // phase=system_menu 时：系统列表（武将一览/地形信息/结束回合确认等）
  "message": "现在不能...", "popup": "..."   // 画面上的提示文字（可选）
}
```

**phase 取值**：`script` 剧情演出中、`deploy` 出击部署、`player_idle` 轮到我军下令、`selected` 选中部队显示可移动格、`peek` 查看移动范围、`moving` 移动中、`menu` 行动指令、`targeting` 选攻击目标、`attack` 攻击演出、`strategy_list`/`strategy_target`/`cast` 策略流程、`item_list`/`item_target`/`item_use` 道具流程、`promote` 晋升、`ai_turn` 电脑行动、`system_menu` 系统列表、`turn_banner` 回合横幅、`victory`/`defeat` 战斗结束。
只有 `player_idle`/`selected`/`menu`/`targeting`/`strategy_list`/`strategy_target`/`item_list`/`item_target`/`peek`/`deploy`/`system_menu` 这些阶段等你操作；其余阶段等自动演出或自动推进。

**units 数组每项**：

| 字段 | 含义 |
|---|---|
| `id` | 部队编号（本场战斗内固定，供操作/引用用） |
| `name`,`side`,`class` | 名字、阵营（player/ally/enemy）、兵种 |
| `level`,`exp`,`hp`,`max_hp`,`mp`,`max_mp` | 等级、经验、HP/MP |
| `x`,`y` | 地图格坐标；`in_view` 是否在画面范围内 |
| `acted` | 已行动完毕（画面变灰） |
| `status` | 状态异常列表（中毒/混乱/束缚/封策） |
| `buffs` | 攻击/防御/精神/爆发/士气/移动 的能力状态：`up`↑ / `down`↓ / `normal` |
| `person_stats` | 武将能力×2 显示值：武力、统率、智力、敏捷、运气 |
| `stats_shown` | 信息窗显示的 攻击力/防御力/精神力/爆发力/士气（含装备，不含状态↑↓） |
| `stats_effective` | 计入状态↑↓（×0.7 / ×1.2）后的实际能力值，攻击预测用它 |
| `move` | 当前实际移动力（含麻痹=0、移动状态±） |
| `equipment` | 武器/防具/辅助（名称+Lv 或空串） |
| `strategies` | 已会策略 `[{id,name,mp}]`（封策时为空） |
| `terrain`,`terrain_bonus_pct` | 所在格地形名与地形效果%（100=普通，110=+10%…） |

**selection**（选中/查看时）：`{kind:"move"|"peek", unit, move_range:[[x,y]...], attack_range:[[x,y]...]}` —— 可移动格与当前站位可打到格（红框）。

**menu**（行动指令）：`{unit, selected, items:[{name,enabled}]}`；name 为 攻击/策略/道具/待机/取消。灰色项 `enabled=false`。

**targeting**（选攻击目标）：`{unit, cells:[[x,y]...], targets:[{unit,name,x,y,hp,hit_pct,damage_min,damage_max}]}`。
预测按原版公式去掉随机数：`damage_min=基础值−2`（最小1），`damage_max=基础值+4`；实际还受会心×1.5、连击、反击影响（画面上的伤害数字会如实显示）。`hit_pct` 为命中率%（已计混乱/镜铠/装备）。`cells` 是可点击的格子（红框），`targets` 是其中的敌人。

**strategy_menu**：`{unit, selected, items:[{index,id,name,mp,usable,blocked_reason}]}`（不可用的原因如天气/宝玉/MP）。
**strategy_target**：`{unit, id, name, mp, effect, cells, targets:[{unit,name,side,x,y,hp,success_pct,damage_min?,damage_max?,mp_damage_min?,mp_damage_max?,heal_min?,heal_max?}]}`。`success_pct` 为成功率%（恢复/强化类恒 100）。
**item_menu**：`{selected, items:[{index,name,count}]}`；**item_target**：`{unit, item, cells, targets:[{unit,name,side,x,y,hp}]}`。
**deploy**：`{selected, slots:[{index,x,y,unit:名字|null,fixed,hidden}]}`（`fixed` 固定武将、`hidden` 为空位）。
**list**（系统菜单）：`{kind,title,selected,rows:[{left,right,enabled,checked}],unit_ids}`。kind 0 主菜单 / 1 武将一览 / 10·11 结束回合确认 / 9 出击部署菜单等；`rows` 就是画面上列出的行。

### 3.2 `camp`（本阵）

`{view, gold, roster:[{name,class,level,exp,hp_max,mp_max,weapon,armor,accessory}], inventory:[{item,level,count}], list?:{...}}`
`view`：`field`（四个按钮 出兵/装备/买进/卖出）、`menu`（本阵列表：对话/装备/购买/卖出/查看道具/宝物图鉴/武将情报/宝物解锁/漏掉的宝物/出击）、`talk`/`order`/`items`/`running`/`unlock_ask`/`saying`/`missed`。`list` 为当前列表窗口（标题、选中行、各行）。

### 3.3 `window`（叠加窗口）

- `{type:"equip", officer, candidates, inventory}`：装备画面；`shop_buy`/`equip_sell` 为购买/卖出画面（`confirm` 存在时为确认窗口 `{item,quantity}`）。
- `{type:"sortie", candidates, chosen, max, forced, excluded}`：出击选择。
- `{type:"info", who, tab}`：武将情报（tab：能力/装备/策略/列传/部队特性；内容见 `lines`）。

### 3.4 剧情

`mode=story` 时，`lines` 就是对话框/旁白/菜单文字；有选项时出现 `choice`。剧情里点击或确认翻页；选项出现时不会自动选，要你点/选。

## 4. 坐标换算（画面坐标 ↔ 地图格）

操作都用 **640×480 画面像素坐标**（点击 x,y）。战斗地图每格 48 像素：

```
screen_x = cell_x * 48 - camera.x + 24   // 格子中心
screen_y = cell_y * 48 - camera.y + 24
```
`camera.x/camera.y` 在 `battle.camera` 里。`view` 给出当前镜头能看到的格范围；`units[].x/y` 是地图格，`in_view` 表示是否在画面内。
如果一个目标格当前不在画面内，先拖动地图平移镜头（`drag`），或直接点击该格（引擎会按点击位置换算格子）。
剧情/本阵/装备画面固定 640×480，文字坐标 `lines[].x/y` 就是屏幕像素左上角（文字行高约 16px）。

## 5. 操作接口 `POST /api/action`

请求体是 JSON，必须有 `type` 字段。也可用同名的专用路径（如 `POST /api/tap`）省略 `type`（路径名即 type）。

| type | 参数 | 等价的人的操作 |
|---|---|---|
| `tap` | `x,y, hold_ms?`（默认 90ms） | 触摸/鼠标左键点一下 |
| `long_press` | `x,y` | 长按 0.45 秒 → 查看信息 |
| `right_click` | `x,y` | 鼠标右键（取消/查看信息/结束回合） |
| `move` | `x,y` | 鼠标悬停移动 |
| `drag` | `from:[x,y], to:[x,y], duration_ms?` | 按住拖动地图/滑块 |
| `key` | `action, state?("press"/"down"/"up"), hold_ms?` | 键盘按键（见下表） |
| `wheel` | `dx,dy` | 滚轮平移地图/翻列表 |
| `settings` | `speed?, auto_dialog?` | 设置里的倍速 / 自动推进对话 |
| `save` | `slot`（如 "1"） | 存档到槽位（战斗中我方回合/本阵才能存） |
| `load` | `slot`（"1"… / "auto"） | 读档（自动存档可用 auto） |

**key 的 action**：`up` `down` `left` `right`（方向，按住会重复）、`confirm`（Enter/空格）、`cancel`（Esc/X）、`info`（E/查看信息）、`region`（Tab 切换页签）、`pageUp` `pageDown`、`menu`（Q 打开菜单）、`map`（M 地图）、`speed`（F 加速档位循环 1→1.5→2→4→8→16→32→64）、`skip`（R 按住快进对话，用 `state:"down"`/`"up"` 按住/松开）。
`state` 省略等价于按下并在 `hold_ms`（默认 90ms）后抬起；`down`/`up` 用于长按（如 `{"type":"key","action":"skip","state":"down"}` 直到 `up`）。

**settings** 示例：`{"speed": 64, "auto_dialog": "game"}`；`auto_dialog` 取 `off`/`1`/`1.5`/`2`/`4`/`8`/`game`（`game`=跟随倍速，默认；在等待对话文字时每 1500ms/speed 自动按确认；不会自动替你选选项，也不会自动替你动部队）。
speed 是逻辑 tick 速度倍率（30×speed tick/秒）；可以是任意正数（上限 1000，超过 CPU 能力时实际速度受限于单 tick 耗时）。

**返回**：`{"ok":true}` 或 `{"ok":false,"error":"..."}`（400 参数错 / 404 存档不存在 / 409 当前不能存）。

### 5.1 攻略接口（按需分段）

攻略文档由 `scripts/ai-player/guide-to-markdown.py` 生成，并同时生成 `walkthrough.sections.json` 分段索引；接口不再一次性返回整本攻略：

| 接口 | 返回 |
|---|---|
| `GET /api/guide` | JSON 索引：`{ok,title,count,counts,sections:[{key,kind,title}]}`，section 的 text 不在这里 |
| `GET /api/guide/search?q=关键词` | JSON 匹配列表（最多 20 条）：`{ok,query,count,results:[{key,kind,title}]}` |
| `GET /api/guide/section/<key>` | 该片段原文（`text/markdown`），例如 `stage-3`、`item-4`、`person-1`、`job-1` |
| `GET /api/guide/full` | 完整攻略 Markdown（约 100KB，只给需要整本阅读的调用方，默认不要用） |

分段共约 263 段：117 个阶段、67 个道具（含宝物说明）、26 位人物、53 个兵种。文件不存在、索引缺失或 key 不存在时返回 404 JSON `{"ok":false,"error":"..."}`。

### 5.2 动作反馈

`POST /api/action` 同步返回 `{"ok":true}` 或 `{"ok":false,"error":"..."}`；游戏本身的“无效点击/选中后无法释放/不可用”等提示会出现在下一次 `GET /api/observe` 的 `battle.message`、`battle.popup` 或 `lines` 中。

`scripts/ai-player/run.mjs` 会为**每个动作**立即再取一次观察并生成【上一轮动作反馈】传给模型：动作成功/失败、游戏提示/弹出、画面新增/消失的文字、当前状态，以及“状态没有可见变化（可能点空/目标不可用）”的明确提示。模型每轮都能像人操作后看到反馈一样修正下一步。

## 6. 典型操作流程

1. `GET /api/observe` 看 `mode`。标题画面：`{"type":"key","action":"confirm"}` 或 tap 画面中央开始。
2. `mode=story`：`lines` 是对话；`auto_dialog=game` + 倍速会自动翻页。出现 `choice` → 用 `tap` 点对应选项文字（`lines` 里有坐标）或 `key confirm` 选 `choice.selected`，`up`/`down` 改选择。
3. `mode=battle`：等 `battle.phase == "player_idle"`。
   - 选部队：`tap` 该部队屏幕坐标（`x*48-camera.x+24`）。`phase=selected`，`battle.selection.move_range` 是可走格、`attack_range` 是当前可打格。
   - 移动：`tap` 想去的格子的屏幕坐标（必须在 `move_range` 内）；移动动画后 `phase=menu`。
   - 指令：`menu.items` 显示可用项；用 `tap` 点菜单行，或 `key up/down` 移 `selected` 再 `key confirm` 执行。
   - 攻击：选 攻击 → `phase=targeting`，`targeting.targets` 给出每个目标的 `hit_pct`、`damage_min/max`；`tap` 目标格执行。
   - 策略/道具：选对应菜单 → `strategy_menu`/`item_menu` 列表 → 选中后 `strategy_target`/`item_target`，`targets` 有 `success_pct` 与伤害/恢复预测 → `tap` 目标格。
   - 结束：菜单里 待机(单个部队) / 右上 `[菜单]`→结束回合（`list` 中确认） / 长按或右键空白处。
4. `mode=camp`：`camp.roster/inventory/list` 给出本阵信息；点四个按钮或 `key menu` 打开本阵列表操作。
5. 结局：`mode=ending` 或 `game_over`；`lines`/`big_texts` 是结局文字。

## 7. 信息边界（什么不会给）

- 不返回图片、不返回未登场/隐藏部队（`visible=false` 或已退场）、不返回旗标/脚本/关卡编号/随机种子/敌方 AI 目标。
- 结构化观察里的派生数值都是原版公式对**可见数据**的计算：伤害/命中/成功率预测即玩家在界面上查看这些部队与范围后能推算出的结果。
- `lines` 只含当前画面上未被遮挡的可见文字（引擎渲染层记录）。

## 8. 用脚本/模型自动玩

`scripts/ai-player/run.mjs` 是一个参考 runner（Node 18+，零依赖）：定期 `GET /api/observe` 把观察压缩成文字交给任意 OpenAI 兼容的本地模型（`/v1/chat/completions`），模型返回 `{"thought":"...","actions":[...],"note":"..."}`，runner 依次 `POST /api/action` 执行，并把每一步（观察摘要、策略想法、动作、结果、动作反馈）增量写入 `progress/playthrough.md` 与 `progress/steps.jsonl`。用法见该脚本头部注释。

攻略不再整本塞进系统提示词。模型需要查攻略时在 actions 里返回 `{"type":"guide","q":"关键词"}`（搜索）或 `{"type":"guide","section":"stage-3"}`（精确片段）；runner 本地查询 `/api/guide/search` / `/api/guide/section/...`，把结果附到下一轮【上一轮动作反馈】，不会发送给游戏。`scripts/ai-player/guide-to-markdown.py` 负责生成完整 Markdown 和 `walkthrough.sections.json` 分段索引。

## 9. HTTP 接口和 MCP 哪个更合适？

结论：**当前的 HTTP 接口继续用完全够用；MCP 不是必须，也不比 HTTP 更快。**

| | 当前 HTTP 接口 | MCP 包装一层 |
|---|---|---|
| 适用对象 | 自带 runner 的本地模型、脚本、任意能发 HTTP 的程序 | 会主动发现/调用 MCP 工具的宿主（如支持 MCP 的桌面 AI 客户端） |
| 接入成本 | 低：`GET /api/observe`、`GET /api/guide`、`POST /api/action` 就能玩 | 高：要另起 MCP stdio/HTTP server，定义工具 schema、会话/生命周期，并依赖宿主支持 |
| 调试 | 直接用 curl / 浏览器 / 日志看请求 | 多一层协议，需要 MCP inspector/宿主日志 |
| 能力 | 已覆盖观察、操作、设置、存读档、攻略 | 本质上还是调用这些接口，额外获得工具发现和参数校验提示 |

当前 Windows 上跑的是 `scripts/ai-player/run.mjs`：它自己读取 `/api/observe`、按需查询 `/api/guide`，再调用 OpenAI 兼容的本地模型；这条链路不需要 MCP。MCP 的真正收益是让 **别的 MCP 宿主** 不需要写 runner 就能发现并调用游戏工具；如果以后要接入 Claude Desktop、Cursor 等 MCP 客户端，建议保留现有 HTTP 作为核心，再加一个很薄的 MCP adapter 包一层（提供 `observe`、`action`、`get_guide` 等工具）即可，不要为了 MCP 重写引擎接口。
