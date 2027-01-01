# 15. 高清素材接入指南（原素材提取 → AI 重绘 → 清单登记 → 测试）

本文介绍原版素材目录、重绘和清单登记流程。

> 版权：`data/`（原版数据）与 `data/hd/`（本地正式/试验高清包）被 `.gitignore` 忽略，**绝对不能提交**。
> 原版画面内容的导出、截图预览只留在本地 `data/hd_src/`、`data/hd_ai_src/`、`data/hd_preview/`，不要入库。
> 运行导出/导入脚本需要 Python 的 Pillow + numpy（`pip install pillow numpy`，或使用装了它们的虚拟环境；下文 `python3` 指带这两个库的 Python）。

## 1. 快速流程

1. 运行 `python3 scripts/hd/export_for_ai.py --data data --out data/hd_ai_src --scale 4`：把全部原版图片解成标准 PNG（套好调色板、透明/帧带已处理），并生成 `catalog.json` / `README.md`（第 6 节）。
2. 把导出的 PNG（`images/<key>.png`；帧带还可给 `frames/<key>/NN.png`）交给其他 AI/超分重绘（第 5 节约束）。重绘分两种：
   - **高清型**（`mode=hd`）：输出像素 = 逻辑尺寸 × 整数倍（如 4x/8x），走高清渲染，画质更高但有渲染负担；
   - **原样型**（`mode=same`）：输出像素 = 逻辑尺寸 × 1（与素材同尺寸，不放大），走原版渲染，不增加渲染负担。
   两种产物都只进 `data/hd/` 高清库，原版 `data/` 不动；运行时按素材键“有就用、没有就回退原版”。
3. 收回 AI 生成的图片（镜像目录：`images/<key>.png` 或 `frames/<key>/NN.png`）：先运行 `python3 scripts/hd/compare_ai_hd.py --catalog data/hd_ai_src/catalog.json --in <输出目录> --out data/hd_review`，生成「左原版 / 右重绘」并排对比图供人工审核（`data/hd_review/<类别>-NN.png` 与 `index.json`，index 里记下每个素材识别出的 `mode/scale`）。
4. 审核通过后运行 `python3 scripts/hd/import_ai_hd.py --catalog data/hd_ai_src/catalog.json --in <输出目录> --hd data/hd`：
   自动校验尺寸/倍率、逐帧拼回整条帧带、登记 `data/hd/manifest.json`（`files[].mode` 记录 `same`/`hd`）。也可用 `--keys a,b` 只导入通过的素材。也可以手动放图写 manifest。
5. 对照原图核对导出结果。
6. `cargo test --workspace --locked`。

## 2. 清单与键名

清单 JSON 使用以下字符串键。

| 字符串键 | 原版来源 | 数量 |
| --- | --- | --- |
| `icon/<组>/<序号>` |
| `face/<n>` | FACE.E5 | 228 |
| `unit_mov/<n>` | UNIT_MOV.E5 | 151 |
| `unit_atk/<n>` | UNIT_ATK.E5 | 151 |
| `unit_spc/<n>` | UNIT_SPC.E5 | 151 |
| `pmapobj/<n>` | PMAPOBJ.E5 | 412 |
| `battle/<n>` | HMnn.E5 + HEXZMAP.E5 | 58 |
| `story/<n>` | MMAP.E5（+ PMAP.E5 布局） | 115 |
| `minimap/<n>` | SMLMAP.E5 | 58 |
| `gate/<n>` | GATE.E5 | 186 |
| `mark/<十六进制偏移>` | MARK.E5 内偏移（键的 idx 是十进制偏移值） | 见 3.7 |
| `u_select/<n>` | U_SELECT.E5 | 5 |
| `weather/<n>` | WEATHER.E5 | 5 |
| `logo/<n>` | LOGO.E5 | 13 |
| `meff/<n>` | MEFF.E5 | 58 |
| `mcall/<n>` | MCALLnn.E5（n = 0..8） | 9 |
| `window/tile` | MARK.E5 0x1AC00 的 32×48 瓦片 | 1 |

注意 `mark/<...>` 的字符串是**十进制偏移**（如 MARK 偏移 `0x1A2C0` → `mark/107200`），不是十六进制字符串。

### manifest.json

```json
{
  "version": 1,
  "assets": {
    "face/0": {
      "w": 64, "h": 80,
      "files": [
        {"scale": 8, "w": 512, "h": 640, "file": "ai/face/0.webp"}
      ]
    },
    "unit_mov/9": {
      "w": 48, "h": 528,
      "files": [{"scale": 4, "w": 192, "h": 2112, "file": "units/mov_9.png"}]
    }
  }
}
```

- `w/h` 是**素材原始逻辑尺寸**（整条帧带/整张图），`files[].w/h` 是高清文件实际像素（必须 = w×scale、h×scale，写入清单前核对）。
- 文件可以是 PNG / WebP / JPG，路径相对 data/hd/。运行时目前只加载 face/0 到 face/227 的首个文件（其它类别的运行时高清加载待接入）。
- `files[].mode` 标记素材类型：`same` = 原样型（scale=1，与素材同尺寸的 AI 重绘，不放大、不增加渲染负担）；`hd` = 高清型（scale>1，放大重绘）。

## 3. 原版素材目录（取原素材看这里）

LS12 压缩包用 `scripts/hd/export_source.py` 里的 `ls12_entries` / `ls12_unpack` / `pack_entry` 读取；16 位索引色转 RGB 用 `screen_palette()`（每字节 B,R,G，取高 4 位；索引 0..9 与 246..255 是固定系统色）。

### 3.1 图标 `icon/<组>/<i>`
- 文件 `data/ICONS.BIN`：`ICON` 魔数后是 5 个组，每组 u16 数量，然后每项：u16 w、u16 h、768 字节 RGB 调色板（直接 8 位 RGB）、w×h 索引像素。
- 组 0 物品 210 个（16×16 与 32×32 两种）、组 1 策略 62 个（16×16/32×32）、组 2 指令 4 个（16×16）、组 3 地形 28 个（48×48）、组 4 本阵按钮 4 个（48×48）。
- 索引 0 透明；组 4 有两色背景按透明处理，且清晰模式会擦掉图中文字（`export_source.py` 的 `icon_image` 已处理，导出时用它最省事）。
- 引擎：`icons.rs` 产出大小图标；所有界面图标都从这里取。

### 3.2 头像 `face/<n>`
- `data/FACE.E5`，LS12 条目 228 个，每张固定 64×80 索引像素，无透明（整张不透明矩形）。
- 调色板：**当前画面调色板**（战斗是 `SPALET.E5[map]`，剧情是 `PMPALET.E5[story]`，标题/GameOver 是 `LOGO_P.E5`）。同一张脸在不同场景可能被不同调色板染色；高清图是固定 RGBA，选定目标配色即可。
- 引擎：出击选择、武将情报、装备/道具界面、剧情对话框等；`info.rs` / `equip.rs` / `story.rs` / `sortie.rs` / `mod.rs`。

### 3.3 部队图 `unit_mov` / `unit_atk` / `unit_spc`
| 键 | 文件（LS12，151 项） | 逻辑尺寸 | 帧布局 |
| --- | --- | --- |
| `unit_mov/<n>` | `UNIT_MOV.E5` | 48×528 | 11 帧，每帧 48×48 |
| `unit_atk/<n>` | `UNIT_ATK.E5` | 64×768 | 12 帧，每帧 64×64 |
| `unit_spc/<n>` | `UNIT_SPC.E5` | 48×240 | 5 帧，每帧 48×48 |

- 索引色随战斗调色板（`SPALET.E5[map]`），索引 0 透明。**帧带必须保持完整帧序和每帧边界**，不能裁掉透明边或重排帧。
- 引擎：战斗部队（`battle.rs` 的 `blit_unit`）、出击选择（取第 6 帧 48×48）、武将情报的攻击立绘（`info.rs` 用 UNIT_ATK）、单挑（`duel.rs` 把源帧放大 2 倍并翻转。

### 3.4 剧情人物 `pmapobj/<n>`
- `data/PMAPOBJ.E5`，LS12 412 项，每项 48×1280 = 20 帧 ×（48×64）；偶数项/奇数项配对为正面/背面，再由引擎按方向翻转出四个方向。
- 索引 0 透明；调色板为剧情当前 `PMPALET`。末尾未使用帧在原图中被单色 31 填满，引擎视为空帧（高清图对应区域应保持透明）。
- 引擎：`story.rs` 的 `frame_strip/place`，按 pose 取 `(0, pose*64, 48, 64)`，`flip()` 会翻转。

### 3.5 战斗地图 `battle/<n>` 与缩略图 `minimap/<n>`
- 地图：`data/HMnn.E5`（n=0..57，未压缩 48×48 瓦片直拼）；`HEXZMAP.E5[n]` 前两字节给尺寸：`cols = b0*16/48`，`rows = b1*16/48`，逻辑尺寸 `cols*48 × rows*48`；调色板 `SPALET.E5[n]`；整图不透明。
- 高清地图**不要画进城门**（城门是运行时按 op58 单独叠加的 `gate/<n>`）。
- 缩略图：`SMLMAP.E5[n]`，每格 6 像素，逻辑尺寸 `cols*6 × rows*6`，索引色（通常按战斗调色板），整图不透明；上面的部队点/视野框是代码画的，不属于缩略图文件。
- 引擎：`mod.rs::load_battle_map`、`battle.rs::set_map/render`。

### 3.6 剧情背景 `story/<n>`
- `data/MMAP.E5`，LS12 115 项，解压后 640×400（多数为直接索引图；mode 2 的若干项是 `PMAP.E5` 瓦片布局拼出的 `untile` 结果，最终都是 640×400）。
- 调色板 `PMPALET.E5[n]`；整图不透明。
- 索引映射（`story.rs::load_map`）：mode 0 → `n = v`；mode 1 → `v + 0x72`；mode 2 → `v + 0x28`。
- 引擎：`story.rs::load_map` → `self.bg`（素材键 `story/<idx>`）。

### 3.7 城门 `gate/<n>`
- `data/GATE.E5`，LS12 186 项，每张 144×144（3×3 格，每格 48），整图不透明（按当前战斗调色板）。
- 脚本 op58 放置 kind≥4 的物体：`index = kind*2 - 8`（kind 4→0、5→2、6→4…），位置为 3×3 格左上角 `(x-1, y-1)`。
- 引擎通过 battle.rs 的 patch_gate 写入地图。

### 3.8 MARK 小图 `mark/<偏移>` 与窗口底纹 `window/tile`
`data/MARK.E5` 是未压缩的索引图集合，键的 idx 是**文件内字节偏移**，每个偏移按已知宽高切出（二维索引图，0 透明或按用途）：

| 偏移 | 宽×高 | 用途 |
| --- | --- | --- |
| `0x40` `0x80` `0xC0` `0x140` | 8×8 | 计量条花纹（MP/HP/能力/Exp）。战斗条只用每行首字节横向拉伸；出击选择是 8×8 平铺 → 高清图每行均匀/按 8×8 设计 |
| `0x180` `0x3C0` `0x600` | 24×24 | 战斗/信息窗 HUD 小图标（HP/MP/Exp 等） |
| `0x1A9C0` `0x1AAC0` | 16×16 | 战斗小图标（武器/防具） |
| `0x1A2C0` `0x1A3C0` `0x1A4C0` | 16×16 | 状态图标（混乱/封策/束缚，头顶显示） |
| `0xCC0` | 48×48 | 攻击范围红色边框 |
| `0x197C0` `0x196C0` | 16×16 | 剧情/对话箭头小图（翻页、气泡箭头） |
| `0x195C0` `0x196C0` | 16×16 | 单挑对话箭头 |
| `0x840` `0xA80` | 24×24 | 剧情人物说话气泡标记（左/右） |
| `0x8BC0` `0x94C0` `0x9DC0` `0xA6C0` | 48×48 | 地图火（4 帧） |
| `0xAFC0` `0xB8C0` | 48×48 | 草堆（2 帧） |
| `0x1B5E0` `0x1BEE0` | 48×48 | 燃烧草堆（2 帧） |
| `0xC1C0` `0xCAC0` `0xD3C0` `0xDCC0` `0xE5C0` `0xEEC0` | 48×48 | 大河木船（3 方向 × 2 水波帧） |
| `0x1AC00` | 32×48 | 窗口/菜单底纹瓦片 → 键叫 `window/tile`（不叫 mark） |

另有一批 MARK 偏移（如 `0xF7C0…`、`0x12DC0…`、`0x27C0…`、`0x4BC0…` 等）是**遮挡蒙版**（树林/船遮住部队下半身），只参与逐像素裁剪，不显示成图片，**不需要也不应**登记高清键。

### 3.9 出击选择面板 `u_select/<n>`
- `data/U_SELECT.E5`，LS12 5 项：`0/1/2` 为 50×50 小标记（索引 0 透明，`blit` 时键 0 透明）；`3` 为 400×296 主面板、`4` 为 400×128 底部面板（不透明，当前调色板）。
- 引擎：`sortie.rs` 加载并打标，自动记录配套小元素/文字。

### 3.10 天气窗 `weather/<n>`
- `data/WEATHER.E5`，LS12 5 项，每项 216×200 = 4 帧纵向堆叠的 216×50（索引色，按当前调色板，不透明）。
- 引擎 `battle.rs` 把第 k 帧按窗口缩放绘制，源矩形为 `(0, k*50, 216, 50)`。高清图保持 4 帧纵向排布、总高 200。

### 3.11 LOGO / 标题背景 `logo/<n>`
- `data/LOGO.E5`，LS12 13 项：
  - `0`：标题画面 640×400（调色板 `LOGO_P.E5[0]`）
  - `1..3`：64×64 小图
  - `4`：640×400
  - `5`：单挑背景 624×384
  - `6`：640×400
  - `7`：GameOver 640×400（调色板 `LOGO_P.E5[2]`）
  - `8..11`：48×48 小图
  - `12`：640×480
- 不透明；除标题/GameOver 外一般按当前调色板。引擎在 `mod.rs`（Boot/Title/GameOver/单挑 setup）打标。

### 3.12 策略演出 `meff/<n>` / `mcall/<n>`
- MEFF：`data/MEFF.E5`，LS12 58 项；MCALL：`data/MCALL00.E5`..`MCALL08.E5`，9 个独立文件（`mcall/<n>` 的 n=0..8）。
- 头部 20 字节：`+0 阶段数, +1 图像数(imgs), +2 叠加图数(masks), +3 调色板数, +4 延迟, +8 u32 宽, +12 u32 高, +16 音效`；之后 `steps*20` 字节阶段表，再之后是 `(imgs + masks)` 帧图像（每帧 w×h 索引像素），再之后是调色板（768 字节/组）。
- **高清素材约定**：键的 `w = 宽`，`h = 高 × imgs`；高清图是**只含绘制图像帧（前 imgs 帧）的纵向拼接**（`h` 一张帧高），不要把 masks 帧拼进去；透明/发光用 RGBA alpha 表达。
- 引擎根据策略编号选择 MEFF 或 MCALL。fx.rs 从当前帧取图并执行原版混合。

### 3.13 不是图片素材的内容（不用找高清图）
- 文字和数字由 Rust 按绘制顺序写入画面。浏览器提供系统字形覆盖率。原版模式使用可用的位图字体。
- 程序画的界面：窗口边框/阴影、按钮底色、选中高亮、列表条、光标框、范围棋盘格、目标区闪烁边框、信息条底槽、小地图部队点/视野框等，由代码用调色板颜色 `fill` 生成。
- 单挑败方按原版灰度绘制。整屏亮度在 Rust 的最终帧统一应用。
- 布局/调色板/形状表：`HEXZMAP` `SPALET` `PMPALET` `LOGO_P` `PMAP` `EFFAREA` `HITAREA` 等。

## 5. 用 AI 重绘/超分素材的约束

1. **先导出正确颜色的源图**：索引色素材必须套对应调色板（`SPALET.E5[map]` / `PMPALET.E5[story]` / `LOGO_P.E5[...]` / 图标自带 768 字节 RGB 调色板），透明索引 0 置 alpha 0。`scripts/hd/export_source.py` 可导出图标与战斗地图，其它类可用同文件里的 `ls12_unpack` + `screen_palette` 快速导出。
2. **保持几何布局 1:1**：宽高、帧数、每帧格子必须与第 3 节完全一致；不裁边、不加边、不重排帧、不把多帧合成一张。输出像素尺寸必须等于 manifest 里 `w*scale × h*scale`。
   支持两种输出：**高清型**（scale 为整数 >1，放大重绘）与**原样型**（scale=1，与素材同逻辑尺寸完全一致、不放大，只重绘画面，不增加渲染负担）。
3. **不要在图里画文字/UI**：游戏文字由引擎/Web 另行绘制；不要把状态图标/光标/血条画进地图或人物。
4. **保留透明与基线**：单位/PMAPOBJ/MARK 图标保留透明背景与人物脚底基线；地图/头像/面板/背景不透明；队伍条每个帧格内不要越界。
5. **战斗地图不画城门**：城门是独立 `gate/<n>` 叠加；地图画城门会重复。
6. **演出帧只画 imgs 帧**，按 `宽 × (高×图像数)` 纵向排列，不拼 masks 帧。
7. 高清图建议 PNG/WebP（无损/高质量），避免硬描边和过度锐化；风格参考原画，但不需要逐像素一致，关键是位置、尺寸、透明、明暗和可读性。
8. 在 data/hd/ 下提供清单与文件。在设置的画面页切换头像，核对位置和颜色。

## 6. 给其他 AI 出图/收回：`export_for_ai.py` 与 `import_ai_hd.py`

目的：让只会读标准图片（PNG/WebP/JPG）的 AI 能拿到**颜色和游戏内渲染一致**的原素材参考图，生成高清图后再自动收回来。

### 6.1 导出参考图（原版 → 现代图片格式）

```sh
# 全部 1941 个键（约 1-2 分钟；体积随 --scale 增大，scale 4 的参考图会到数百 MB，输出在 data/ 下不入库）
python3 scripts/hd/export_for_ai.py --data data --out data/hd_ai_src --scale 4
# 只导出某几类（调试/分批）
python3 scripts/hd/export_for_ai.py --only icon,face,unit_mov --out data/hd_ai_src
```

输出结构：

```
data/hd_ai_src/
  catalog.json        # 每个键：w/h 逻辑尺寸、frames/frame_w/frame_h、file、调色板、用途
  README.md           # 给其他 AI 看的说明
  images/<key>.png    # 整张图（RGBA，调色板已套好；--scale 只是最近邻放大参考）
  frames/<key>/NN.png # 多帧帧带拆出的单帧（units / pmapobj / weather / meff / mcall）
```

- 键名和 `data/hd/manifest.json` 完全一致；目录里的 PNG 都已按引擎规则处理：透明索引 0→alpha 0、本阵按钮去底纹/去字、剧情背景 40..113 按原版瓦片拼回 640×400、战斗地图按 HM+HEXZMAP 拼好、PMAPOBJ 单色空帧清空。
- 调色板：默认画面调色板 `SPALET.E5[0]`（可用 `--screen-palette SPALET:n / PMPALET:n / LOGO_P:n` 换）；`pmapobj` 默认 `PMPALET.E5[0]`（`--story-palette`）；`battle`/`minimap` 固定各自 `SPALET.E5[地图号]`；`story` 固定各自 `PMPALET.E5[序号]`；`logo/0` 用 `LOGO_P.E5[0]`、`logo/7` 用 `LOGO_P.E5[2]`。同一素材在不同场景用不同调色板时（头像/部队/MARK/城门/面板等），默认调色板只是一张参考，按需换 `--screen-palette`。
- `meff`/`mcall`：按每帧首次被引用阶段的内部调色板/画面调色板映射成源色参考（真实播放会与地图底色叠加/混合，实际颜色会略有不同）；不含 masks 帧。
- `--scale 4` 只把参考图最近邻放大 4 倍，方便图像 AI 看清；`catalog.json` 里 `w/h` 仍是逻辑尺寸，`export_scale` 记录放大倍率。
- 输出目录请放在 `data/` 下（被忽略）；**不要提交原版导出图**。

### 6.2 收回 AI 生成的高清图

把 AI 生成的图片按镜像目录放好（PNG/WebP/JPG 均可；透明素材必须 PNG/WebP）：

- 整张：`<in>/images/<key>.png`（或直接 `<in>/<key>.png`）
- 帧带逐帧：`<in>/frames/<key>/00.png ... NN.png`
  宽高必须是逻辑尺寸的统一倍率（1 = 原样型；整数 N>1 = 高清型，如 48×48 → 192×192 即 4x）；比例不符/帧数不符会被报出来并跳过该键。

两种类型都由输出尺寸自动识别：逻辑尺寸的 1 倍 = 原样型（`same`，不放大），整数倍 N>1 = 高清型（`hd`）。

先跑对比图审核（左原版 / 右重绘，按类别分页输出到 `data/hd_review/`）：

```sh
python3 scripts/hd/compare_ai_hd.py --catalog data/hd_ai_src/catalog.json --in data/hd_ai_out --out data/hd_review
```

人工确认对比图后，再导入（可加 `--keys face/0,unit_mov/0` 只导入通过审核的键）：

```sh
python3 scripts/hd/import_ai_hd.py --catalog data/hd_ai_src/catalog.json --in data/hd_ai_out --hd data/hd
# 先检查不改文件：
python3 scripts/hd/import_ai_hd.py --catalog data/hd_ai_src/catalog.json --in data/hd_ai_out --hd data/hd --dry-run
```

工具校验尺寸与帧数，拼接帧带并把素材登记到 data/hd/manifest.json。头像文件使用 ai/face/<n>.<ext>，同倍率覆盖。

> 验证导出是否与游戏一致：可用 `export_for_ai.py --only face,icon,story,meff --out /tmp/x` 后直接看图，或与浏览器原版截图对照颜色/构图。

## 7. 素材校验

使用 import_ai_hd.py 的检查模式核对尺寸、帧数与倍率。
