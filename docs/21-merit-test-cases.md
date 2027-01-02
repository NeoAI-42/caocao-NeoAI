# 功勋系统测试用例与实测记录

- 分支：`feature/merit-system`（实现尚未提交，基线 `f42ec6c`）
- 测试日期：2026-01-02
- 环境：本机 CLI + 浏览器 Web E2E，`data/` 含原版 `DATA.E5`
- 目标：覆盖功勋模式的正常流程、失败/撤退/超时等边界、存档兼容、分配与完全重算、原版模式回归。

## 一、执行结果

| 测试 | 命令 | 结果 |
| --- | --- | --- |
| 工作区 Rust 测试 | `cargo test --workspace --locked` | 56 个引擎库测试通过，0 失败 |
| 核心功能门禁 | `EKD5_LOCAL=1 sh scripts/platform/premerge-ci.sh` | 5/5 阶段全部通过（Rust、构建、Web E2E、本阵基准、前两关三路线） |
| 三路线功勋模式集成 | `node scripts/platform/merit-routes.mjs` | 3/3 路线通过，逐笔校验公式、唯一发放、拒绝撤退、累计余额 |
| 本阵分配窗口实测 | 见下方 TC-UI-05 | 通过（实际点击加点并提交，池 1000 → 820） |

三路线实测明细（脚本自动设置 `EKD5_MERIT=1`）：

| 路线 | 结局 | 战斗场数 | 选择撤退的阶段 | 功勋发放次数 | 最终共享池 |
| --- | --- | --- | --- | --- | --- |
| history-high | 0 | 40 | 7、13、69 | 37 | 33725 |
| history-low | 1 | 40 | 7、13、69 | 37 | 33725 |
| fantasy | 2 | 40 | 7、13 | 38 | 34725 |

### 原版完整回归（不设置 `EKD5_MERIT`）

- `./target/release/ekd5 play-all data /tmp/ekd5-playall-original`：退出码 0。
- 三条主线全部成功：history-high 结局 0、history-low 结局 1、fantasy 结局 2，均到阶段 116。
- 三条互斥变体全部成功：branch-high 结局 0、fantasy-alt 结局 2、deaths-high 结局 0，均到阶段 116。
- 覆盖断言：`宝物 50/50 已全部覆盖`；`宝物 50/50、关键人员加入/未加入/离队阵亡分支断言全部通过`。
- `./target/release/ekd5 item-test data /tmp/ekd5-items-original.json`：104/104 项道具规则通过，0 失败。
- 本次只执行该回归，未修改 `play-all` / `item-test` 的代码与断言。

## 二、测试用例矩阵

下表“自动化”列给出对应测试函数；这些测试均属于 `cargo test --workspace --locked`。

### A. 模式、偏好与入口

| 编号 | 场景/步骤 | 预期 | 结果 | 自动化/证据 |
| --- | --- | --- | --- | --- |
| TC-MODE-01 | 默认设置启动新引擎并生成存档 | 功勋模式关闭；任务奖励不发；本阵不出现“功勋分配” | 通过 | `award_counts_...`；`original_quick_save_omits_merit_fields...`；`camp_menu_adds_merit_entry_only_in_merit_mode` |
| TC-MODE-02 | 偏好开，标题确认真正新游戏 | 启用模式，清空池/已领取状态 | 通过 | `title_new_game_uses_preference_and_clears_merit_state` |
| TC-MODE-03 | 偏好关，标题确认真正新游戏 | 关闭模式，清空池/已领取状态 | 通过 | `title_new_game_uses_preference_and_clears_merit_state` |
| TC-MODE-04 | 读取功勋模式 v4 快照 / QuickSave | 按存档恢复模式、池、已领取阶段，不被全局偏好覆盖 | 通过 | `merit_snapshot_v4_roundtrips_and_original_mode_keeps_v3`；`merit_quicksave_roundtrips_and_legacy_stays_off` |
| TC-MODE-05 | 读取 v1/v2/v3 阶段快照及旧 QuickSave | 可读取，模式保持关闭，池和已领取为空 | 通过 | `legacy_v1_to_v3_snapshots_restore_as_original_mode`；`legacy_quicksave_without_test_999_deserializes` |
| TC-MODE-06 | 恢复阶段档后经 start_loaded 启动，之后回到标题再开新局 | 新局确实重置功勋状态，不被恢复标记跳过 | 通过 | `restored_stage_launch_does_not_skip_later_new_game_reset` |
| TC-MODE-07 | 本局模式与整备档来自不同模式 | 新开局或读档时丢弃不匹配的整备档，不跨模式重整 | 通过 | `new_game_drops_regroup_save_from_other_mode`；`original_quick_save_omits_merit_fields_and_rejects_cross_mode_regroup` |
| TC-MODE-08 | 周目继承 | 保留武将 base/stats；清零全部投入账本、未用池和已领取阶段；模式按新游戏偏好决定 | 通过 | `merit_restore_and_carry_clear_all_ledgers` |
| TC-MODE-09 | 原模式存档形状 | QuickSave 不写功勋/原始 HP·MP 字段；快照仍为 v3、武将仍为 13 字段 | 通过 | `original_quick_save_omits_merit_fields_and_rejects_cross_mode_regroup`；`merit_snapshot_v4_roundtrips_and_original_mode_keeps_v3` |
| TC-MODE-10 | Web 设置切换“功勋模式（新游戏）” | 开关可见、可切换、写入并重读 `ekd5-merit-mode` | 通过 | package-e2e T2b（核心门禁） |

### B. 战后发放

| 编号 | 场景/步骤 | 预期 | 结果 | 自动化/证据 |
| --- | --- | --- | --- | --- |
| TC-AWD-01 | 战斗胜利 | 发放 `100 + 存活×50 + 敌编成×5 + 敌将×10`，进入共享池，当前 stage 记录一次 | 通过 | `award_counts_surviving_players_and_enemy_formation_once_per_stage` |
| TC-AWD-02 | 存活统计边界：阵亡、友军、隐藏、gone、不在 roster 的单位 | 只统计可见且存活且在 roster 的我军出阵单位 | 通过 | `award_counts_surviving_players_and_enemy_formation_once_per_stage` |
| TC-AWD-03 | 敌将阈值：人物号 0xAD 与 0xAE | 0xAD 计为敌将，0xAE 不计 | 通过 | `award_counts_surviving_players_and_enemy_formation_once_per_stage` |
| TC-AWD-04 | 同一 stage 重复调用 / 阶段为偶数 / 失败标志 / 超时 / 战斗失败（全灭） | 均不发，池不变 | 通过 | `award_counts_surviving_players_and_enemy_formation_once_per_stage` |
| TC-AWD-05 | 选择“立即撤退/全军撤退” | 标记撤退；不发放；标记随 BattleSave 保存/恢复 | 通过 | `withdrawal_choice_survives_battle_save_and_blocks_award` |
| TC-AWD-06 | 同一场出现“继续进攻/撤退”选项但选择继续进攻 | 不误标撤退 | 通过 | `withdrawal_detection_only_marks_retreat_choice` |
| TC-AWD-07 | 撤退后重新挑战 | 本次不发；重试时仍保有未领取资格 | 通过 | `withdrawal_choice_survives_battle_save_and_blocks_award`；`award_counts_...` |
| TC-AWD-08 | 三条路线实战：含撤退、胜利、结局 | 实际发放次数=战斗场数−撤退场数；无重复/漏发；池累计正确 | 通过 | `scripts/platform/merit-routes.mjs`（37/37/38 次，最终池 33725/33725/34725） |

### C. 分配、费用与界面

| 编号 | 场景/步骤 | 预期 | 结果 | 自动化/证据 |
| --- | --- | --- | --- | --- |
| TC-UI-01 | 费用曲线边界 0/39/40/45/49→50 及累计 | 符合 `x<40:100；x>=40:100+40×(x+1−40)`；40→50 共 3200 | 通过 | `classic_merit_cost_curve` |
| TC-UI-02 | 下一档边界 | 24→25、25→35、44→45；45 后无下一档 | 通过 | `next_tier_skips_to_next_threshold` |
| TC-UI-03 | +1 / +5 余额充足与不足 | 余额足够加满；不够整笔时不加部分 | 通过 | `merit_add_modes_follow_cost_cap_and_pool` |
| TC-UI-04 | “下一档”恰好 300 与 299 | 300 可加；299 不加且不跨档 | 通过 | `merit_add_modes_follow_cost_cap_and_pool` |
| TC-UI-05 | 真实无头实测：本阵对话→本阵菜单→功勋分配→武力 +1→确定 | 窗口可打开；池 1000→820；日志 `功勋分配 -180（余 820）`；存档 base 41→42、alloc=1、spent=180 | 通过 | `ekd5 shots` + 夹具 `/tmp/merit-camp.json` 实测（`EKD5_MERIT=1`） |
| TC-UI-06 | “最大可用”与余额不足 | 40→42 用 500 池只能加 2；49→50 池 400 不加 | 通过 | `merit_add_modes_follow_cost_cap_and_pool` |
| TC-UI-07 | 基础值 50 上限 | 再加 1 点不进入待分配 | 通过 | `merit_add_modes_follow_cost_cap_and_pool` |
| TC-UI-08 | 多名武将共享池批量提交 | 先生效后一次扣池；各武将 base/alloc/spent 正确；池不足整批拒绝 | 通过 | `merit_commit_multiple_officers_uses_shared_pool_and_rejects_short_pool` |
| TC-UI-09 | 手工构造非法待分配（超过 50） | 整批提交失败，保留待分配、余额和原值 | 通过 | `merit_commit_is_atomic_on_invalid_pending` |
| TC-UI-10 | 提交后重置本武将 | base 减回、按实际 spent 返还、账本清零并完全重算 | 通过 | `allocation_commit_and_reset_recalc_and_refund` |
| TC-UI-11 | 离队返还 | 离队按实际 spent 返池；不再保留已投入账本 | 通过 | `merit_restore_and_carry_clear_all_ledgers` |
| TC-UI-12 | 关闭模式下打开分配窗 / 有鼠标悬停时按键盘确认 / 取消 | 关闭模式不打开；悬停时键盘仍可 +1；取消丢弃未提交加点 | 通过 | `merit_ui_requires_mode_then_cancel_discards_pending`；`merit_ui_click_adds_and_commits` |
| TC-UI-13 | 点击加点、点击确定 | 提交后扣池、改基础、待分配清空 | 通过 | `merit_ui_click_adds_and_commits`；TC-UI-05 实测 |
| TC-UI-14 | 26 名武将列表边界 | 第二列第 13 行可选到第 26 名（`sel=25`） | 通过 | `merit_ui_can_select_26th_officer` |
| TC-UI-15 | 本阵菜单入口 | 只在功勋模式追加第 11 行“功勋分配”，原 0–9 索引不变 | 通过 | `camp_menu_adds_merit_entry_only_in_merit_mode`；TC-UI-05 实测 |

### D. 完全重算与成长路径

| 编号 | 场景/步骤 | 预期 | 结果 | 自动化/证据 |
| --- | --- | --- | --- | --- |
| TC-RECALC-01 | 基础值/等级/当前兵种代入 | 五项按 `base + level×((job档+base档)>>1)`，取代旧 stats（可降）；HP/MP 用 raw 计算 | 通过 | `recalc_full_uses_current_job_level_and_raw_hp_mp` |
| TC-RECALC-02 | raw 上限溢出、500/250 截断、test_999 | 饱和加法不 panic；普通上限 500/250；test_999 保持 999 | 通过 | `recalc_full_uses_current_job_level_and_raw_hp_mp`；`test_999_round_trips` |
| TC-RECALC-03 | 基础档位阈值 24/25/34/35/44/45 | 返回 1/2/2/3/3/4 | 通过 | `base_grade_thresholds_and_from_data_raw_caps` |
| TC-RECALC-04 | DATA 原始 HP/MP 超过显示上限 | raw 保存 600/255，max 截断为 500/250 | 通过 | `base_grade_thresholds_and_from_data_raw_caps` |
| TC-RECALC-05 | 仅获得未满 100 经验 / 升级 / 满级 | 未升级不改 stats；升级后重算；满级不重算 | 通过 | `gain_exp_with_merit_only_recalculates_when_level_changes`；`merit_exp_recalculates_only_on_level_change_and_clamps_current_values` |
| TC-RECALC-06 | 升级导致上限下降时当前 HP/MP | HP 至少保留 1；MP 夹到新上限；满 HP 时补满 | 通过 | `merit_exp_recalculates_only_on_level_change_and_clamps_current_values` |
| TC-RECALC-07 | 职业晋升（战斗内晋升道具） | 新兵种重算，不叠加原版晋升额外 HP/MP 成长 | 通过 | `merit_promotion_recalculates_new_job_without_promote_gain_bonus` |
| TC-RECALC-08 | 能力果实 / 经验果实 | 功勋模式能力果拒绝且不消耗；经验果正常升级并重算 | 通过 | `merit_mode_rejects_ability_fruit_and_recalcs_exp_fruit` |
| TC-RECALC-09 | 脚本 op39 提升等级：敌军、我军已加入武将 | 敌军保留 deploy 成长；我军武将与场上单位按当前兵种重算 | 通过 | `merit_script_level_up_preserves_enemy_deployment_growth`；`merit_script_level_up_recalculates_roster_player_unit` |
| TC-RECALC-10 | 敌军在战斗中获得经验（flush_exp） | 敌军不套用功勋重算 | 通过 | `merit_flush_exp_does_not_recalculate_enemies` |
| TC-RECALC-11 | 新武将加入（含跨职业等级） | 加入时按当前兵种完全重算，和原 enlist 路径不同 | 通过 | `join_officer_recalculates_in_merit_mode` |
| TC-RECALC-12 | 关闭功勋模式后上述原版路径 | 行为不变（原版果实、升级、晋升、op39 等测试均保持） | 通过 | 全工作区测试；核心门禁；`fruits_and_exp_fruit_match_original_mechanics` |

### E. 存档与兼容

| 编号 | 场景/步骤 | 预期 | 结果 | 自动化/证据 |
| --- | --- | --- | --- | --- |
| TC-SAVE-01 | 旧 Officer JSON 缺新字段 | 反序列化成功，新字段默认 0/false | 通过 | `legacy_officer_without_test_999_deserializes` |
| TC-SAVE-02 | 旧 QuickSave 缺 merit 字段 | 读取成功，功勋模式关闭 | 通过 | `merit_quicksave_roundtrips_and_legacy_stays_off` |
| TC-SAVE-03 | 功勋模式 QuickSave 往返 | 模式/池/已领取/账本/原始 HP/MP 均恢复 | 通过 | `merit_quicksave_roundtrips_and_legacy_stays_off` |
| TC-SAVE-04 | v4 快照往返 | 模式、池、claimed、merit_alloc/spent/raw 返回；完整重算数据保留 | 通过 | `merit_snapshot_v4_roundtrips_and_original_mode_keeps_v3` |
| TC-SAVE-05 | v1/v2/v3 快照 | 均可读；v3 原模式形状不变 | 通过 | `legacy_v1_to_v3_snapshots_restore_as_original_mode`；`merit_snapshot_...` |
| TC-SAVE-06 | 撤退标记随 BattleSave | 读取后仍拒发 | 通过 | `withdrawal_choice_survives_battle_save_and_blocks_award` |
| TC-SAVE-07 | v4 快照武将全员无装备 | 恢复后不补默认装备；账本/raw 保留 | 通过 | `merit_restore_and_carry_clear_all_ledgers`（断言 weapon=None） |
| TC-SAVE-08 | Web 阶段存档元数据 v1–v4 | 均能解析出正确阶段 | 通过 | package-e2e T2b（核心门禁） |
| TC-SAVE-09 | 退出/重启时页面设置与存档模式互不覆盖 | 全局设置只影响之后新游戏，存档内模式优先 | 通过 | TC-MODE-04、TC-MODE-10；E2E T3a/T3b |

## 三、已知限制与未覆盖边界

- 分配窗口按原版最多 26 名可加入武将设计（两列 × 13 行），第 27 名及以上没有分页入口；原版 roster 上限内不受影响。
- 主动撤退按战斗选项中是否包含“撤退”字样识别；如果后续修改选项文案，需要同步识别规则。
- 浏览器 E2E 覆盖设置开关、存档/读档、v4 元数据；功勋窗口的逐按钮点击由 Rust 引擎输入测试与 CLI 无头实测覆盖，未另加浏览器点按自动化。
- 没有人为制造“战斗中时间耗尽失败”的完整实战流程；该分支由发奖函数的 turn/limit_said 单元测试覆盖。
