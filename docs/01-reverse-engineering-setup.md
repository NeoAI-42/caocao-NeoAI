# 1. 逆向工程准备

目标是把“原版可执行文件做了什么”全部提取成**可读的形式**。一旦提取出来，之后大部分工作就是文本搜索。

## 1.1 分析什么

曹操传安装版中大致有这些内容。

| 种类 | 示例 | 用途 |
|---|---|---|
| 可执行文件 | `EKD5.EXE` | 游戏规则・演出・画面布局全在这里 |
| DLL | `ITEMICON.DLL`, `MGCICON.DLL`, `CMDICON.DLL`, `MAPATR.DLL` | 图标位图资源 |
| 压缩包 | `*.E5` | 图片、表、地图、文本（第 2 章） |
| 脚本 | `R_nn.EEX`, `S_nn.EEX` | 故事・战斗事件字节码（第 3 章） |
| 声音 | `SEnn.WAV`、CD 音乐音轨 | 音效、背景音乐 |

规则和公式在可执行文件中，内容在数据文件中。重制就是**移植可执行文件并读取数据文件**。

## 1.2 无界面运行 Ghidra 完成全量转储

在 Ghidra 界面中逐个查看函数很慢。一开始就把**所有函数反编译到一个文本文件**里，之后用 `grep` 和编辑器就足够了。

`re/scripts/DumpAll.java` 负责这件事。
- `decompiled.c`：所有函数的反编译结果（以 `// ===== FUN_xxxxxxxx @ 地址` 作为分隔头）
- `strings.txt`：定义的字符串及其引用函数列表
- `imports.txt`：导入的 Windows API

运行示例（路径按环境调整）：

```sh
# 创建项目、导入 EXE 并自动分析后转储
$GHIDRA/support/analyzeHeadless /tmp/ghproj ekd5 \
  -import "/path/to/EKD5.EXE" \
  -scriptPath re/scripts -postScript DumpAll.java re/out
```

结果生成在 `re/out/`，属于原版衍生物，已被 `.gitignore` 屏蔽。曹操传的 `decompiled.c` 约 9 万行。

### 从转储中取出一个函数

```sh
awk '$0 ~ "^// ===== FUN_0043dd5b "{p=1} p{print} p&&/^}/{exit}' re/out/decompiled.c
```

### 查找调用这一行的函数

```sh
N=$(grep -n "FUN_00452964(" re/out/decompiled.c | head -1 | cut -d: -f1)
awk -v N=$N 'NR<=N && /^\/\/ ===== FUN_/{l=$3} NR==N{print l}' re/out/decompiled.c
```

反复进行这两件事（取出函数、查找调用它的函数）几百次，就是分析的大部分工作。

## 1.3 查找脚本命令处理表

如果游戏有事件脚本，可执行文件某处就会有**命令编号 → 处理函数**的表。找到这张表，就能把整个脚本引擎按命令逐条移植。

查找方法：
1. 找到打开脚本文件的函数（在 `strings.txt` 中引用 `.EEX` 的函数）。
2. 在它附近找到“读取命令编号并调用 `(*表[编号])()`”的循环。
3. 找到表地址后，像 `re/scripts/VmHandlers.java` 那样沿表的每一格追踪函数，并按命令编号反编译。若某一格是跳转（`E9`），再继续追一次。

曹操传是 256 格的表，确定了参数签名的命令有 105 个。同一个函数也可能被多个编号共用。

## 1.4 从可执行文件直接读取资源与字符串

反编译代码只显示**数字地址**。地址处有什么，需要自己读取。

### 字符串・指针表：`re/tools/pe_strings.py`

如果在 Ghidra 中看到 `(&PTR_DAT_00495f78)[n]` 这样使用表的代码：

```sh
python3 -I re/tools/pe_strings.py EKD5.EXE p 0x495f78 11   # 11 个指针 → 各字符串
python3 -I re/tools/pe_strings.py EKD5.EXE s 0x48fb40      # 单个字符串
python3 -I re/tools/pe_strings.py EKD5.EXE b 0x495248 84   # 字节（数值表）
```

它会完成虚拟地址 → 文件位置转换（PE 节表）以及 EUC-KR 解码。韩文版的字符串是 EUC-KR。

### 对话框资源：`re/tools/pe_dialogs.py`

如果原版使用 Windows 对话框（装备窗口、出击窗口等），**画面布局就原样保存在资源里**。控件 ID、位置、大小、文字都能得到。

```sh
python3 -I re/tools/pe_dialogs.py EKD5.EXE          # 对话框列表
python3 -I re/tools/pe_dialogs.py EKD5.EXE 328      # "装备"窗口的所有控件
```

控件 ID（例如 `0x42e` = 说明文字）与反编译代码中的 `SetDlgItemTextA(hwnd, 0x42e, ...)` 直接对应。**用 ID 搜索就能找到填充该格子的函数。** 用这种方法把装备窗口和道具信息窗口按原版原样移植了过来（第 8 章案例 5）。

### 位图・图标

DLL 和 EXE 的位图资源由 `ekd5 extract` 提取并合并成一个 `ICONS.BIN`（`crates/ekd5-cli`）。在 Web 上只请求一个文件更快。

## 1.5 工作文件夹原则

- `data/`：从原版提取的资料。**禁止提交。**
- `re/out/`：反编译结果。**禁止提交。**
- 仓库中只有**工具和代码**。让拥有原版文件的人运行工具自行生成。

如果从一开始就用 `.gitignore` 挡住这个原则，以后公开时就不必翻查历史记录了。
