#!/usr/bin/env node
// AI 试玩 runner：用任意 OpenAI 兼容的本地模型，通过 ekd5 serve 的文字接口玩《曹操传》。
// 每步：GET /api/observe → 把可见信息格式化成文字 → 调模型 → 执行模型给的 actions → 增量写进度文件。
//
// 用法：
//   node scripts/ai-player/run.mjs \
//     --api http://127.0.0.1:8090 \
//     --model-url http://127.0.0.1:8088/v1/chat/completions \
//     --model qwen4-abl \
//     --out progress \
//     --speed 64 --max-steps 20000
// 进度文件（增量写入，随时可看）：<out>/playthrough.md、steps.jsonl、notes.md、status.json、finished.txt
import { readFileSync, writeFileSync, appendFileSync, mkdirSync, existsSync } from 'node:fs';
import { join } from 'node:path';

const args = {};
for (let i = 2; i < process.argv.length; i++) {
  const a = process.argv[i];
  if (a.startsWith('--')) { const k = a.slice(2); const v = process.argv[i + 1] && !process.argv[i + 1].startsWith('--') ? process.argv[++i] : '1'; args[k] = v; }
}
const API = (args.api || 'http://127.0.0.1:8090').replace(/\/$/, '');
const MODEL_URL = args['model-url'] || 'http://127.0.0.1:8088/v1/chat/completions';
const MODEL = args.model || 'qwen4-abl';
const API_KEY = args.key || 'local';
const OUT = args.out || 'progress';
const EXPERIENCE = args.experience || '';
const SPEED = Number(args.speed || 64);
const MAX_STEPS = Number(args['max-steps'] || 20000);
const KEEP_STEPS = Number(args['keep-steps'] || 10);
const IDLE_MS = Number(args['idle-ms'] || 250);
const ACTION_GAP_MS = Number(args['action-gap-ms'] || 120);
const TEMPERATURE = args.temperature !== undefined ? Number(args.temperature) : undefined;
const REASONING_EFFORT = args['reasoning-effort'] || '';
mkdirSync(OUT, { recursive: true });

const now = () => new Date().toLocaleString('zh-CN', { hour12: false });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const append = (name, s) => appendFileSync(join(OUT, name), s);

// ---------- 进度文件 ----------
const notePath = join(OUT, 'notes.md');
function readNotes() { try { return readFileSync(notePath, 'utf8'); } catch { return ''; } }
function writePlaythroughHeader() {
  if (existsSync(join(OUT, 'playthrough.md'))) return;
  writeFileSync(join(OUT, 'playthrough.md'), [
    '# 《曹操传》本地模型试玩记录',
    '',
    `- 开始时间：${now()}`,
    `- 接口：${API}`,
    `- 模型：${MODEL}（${MODEL_URL}）`,
    `- 倍速：${SPEED}x`,
    '- 说明：每一步的想法（thought）、动作（actions）、结果与模型的自写笔记都增量追加在下面。',
    '',
  ].join('\n'));
}

// ---------- 观察格式化（人能看到的数据 → 文字） ----------
function fmtObs(o) {
  const L = [];
  L.push(`mode=${o.mode} tick=${o.tick}`);
  if (o.choice) L.push('选项：' + o.choice.options.map((t, i) => `${i + 1}.${t}`).join(' / ') + `（当前选中第${o.choice.selected + 1}项）`);
  if (o.window) L.push('窗口：' + JSON.stringify(o.window));
  if (o.camp) {
    const c = o.camp;
    L.push(`本阵：view=${c.view} 金钱=${c.gold}`);
    if (c.list) {
      L.push(`列表「${c.list.title}」 选中=${c.list.sel + 1}/${c.list.rows.length}`);
      c.list.rows.forEach((r, i) => L.push(`  [${i === c.list.sel ? '*' : ' '}] ${r.left}${r.right ? ' ' + r.right : ''}${r.enabled ? '' : '（不可用）'}`));
    }
    if (c.roster && c.roster.length) {
      L.push('队伍：');
      for (const r of c.roster) L.push(`  ${r.name} ${r.class} Lv${r.level} HP${r.hp_max} MP${r.mp_max} 武器=${r.weapon || '无'} 防具=${r.armor || '无'} 辅助=${r.accessory || '无'}`);
    }
    if (c.inventory && c.inventory.length) L.push('仓库：' + c.inventory.map((x) => `${x.item}${x.level > 1 ? 'Lv' + x.level : ''}×${x.count}`).join('、'));
  }
  if (o.battle) {
    const b = o.battle;
    L.push(`战斗：第${b.turn}/${b.turn_limit}回合 行动方=${b.side} 阶段=${b.phase}（${b.phase_text}）`);
    L.push(`目标=${b.objective} 天气=${b.weather} 镜头=(${b.camera.x},${b.camera.y}) 可见格 x=${b.view.x}..${b.view.x2} y=${b.view.y}..${b.view.y2}`);
    L.push(`可视野地图（y 从上到下，每格地形名）：`);
    b.map.rows.forEach((row, dy) => L.push(`  y=${b.map.y0 + dy}: ` + row.join(' ')));
    if (b.objects && b.objects.length) L.push('地图物体：' + b.objects.map((x) => `${x.kind}@(${x.x},${x.y})`).join(' '));
    L.push(`部队（${b.units.length}）：`);
    for (const u of b.units) {
      const st = u.stats_shown;
      const buff = Object.entries(u.buffs).filter(([, v]) => v !== 'normal').map(([k, v]) => k + (v === 'up' ? '↑' : '↓')).join(',');
      const eq = [u.equipment.weapon, u.equipment.armor, u.equipment.accessory].filter(Boolean).join('/');
      const strs = u.strategies.map((s) => `${s.name}(${s.mp}MP)`).join('、');
      L.push(`  #${u.id} ${u.name} ${u.side} ${u.class} Lv${u.level} HP${u.hp}/${u.max_hp} MP${u.mp}/${u.max_mp} EXP${u.exp} ${u.acted ? '已行动' : '未行动'}${u.status.length ? ' 异常:' + u.status.join(',') : ''}${buff ? ' 变化:' + buff : ''} ${u.move}步 @(${u.x},${u.y})${u.in_view ? '' : '(画面外)'} 地形=${u.terrain}${u.terrain_bonus_pct}% 攻${st['攻击力']} 防${st['防御力']} 精${st['精神力']} 爆${st['爆发力']} 士${st['士气']} 武${u.person_stats['武力']} 统${u.person_stats['统率']} 智${u.person_stats['智力']} 敏${u.person_stats['敏捷']} 运${u.person_stats['运气']} 装备=${eq || '无'} 策略=${strs || '无'}`);
    }
    if (b.phase === 'player_idle') {
      const actable = b.units.filter((u) => u.side === 'player' && !u.acted);
      L.push('可行动的我军（点它的屏幕坐标选择）：' + (actable.map((u) => `#${u.id} ${u.name} @格(${u.x},${u.y}) 屏幕(${u.x * 48 - b.camera.x + 24},${u.y * 48 - b.camera.y + 24})`).join('；') || '（没有，可能已全部行动）'));
    }
    for (const k of ['selection', 'menu', 'targeting', 'strategy_menu', 'strategy_target', 'item_menu', 'item_target', 'deploy', 'list']) {
      if (b[k] !== undefined) L.push(`${k}: ${JSON.stringify(b[k])}`);
    }
    if (b.message) L.push(`提示：${b.message}`);
    if (b.popup) L.push(`弹出文字：${b.popup}`);
  }
  if (o.lines && o.lines.length) {
    L.push('画面文字（x,y 为左上角像素）：');
    for (const l of o.lines) L.push(`  (${l.x},${l.y}) ${l.text}`);
  } else if (!o.battle && !o.camp) L.push('画面文字：（无）');
  if (o.big_texts && o.big_texts.length) L.push('大文字：' + o.big_texts.map((t) => `(${t.x},${t.y}) ${t.text}`).join(' / '));
  return L.join('\n');
}

function brief(o) {
  const parts = [`mode=${o.mode}`, `tick=${o.tick}`];
  if (o.battle) parts.push(`第${o.battle.turn}回合 ${o.battle.side} ${o.battle.phase}`, `我${o.battle.units.filter((u) => u.side === 'player').length} 敌${o.battle.units.filter((u) => u.side === 'enemy').length}`);
  if (o.camp) parts.push(`本阵/${o.camp.view}`);
  if (o.window) parts.push(`窗口=${o.window.type}`);
  const text = (o.lines || []).map((l) => l.text).join(' / ').slice(0, 160);
  if (text) parts.push('文字: ' + text);
  return parts.join(' ');
}

// ---------- 接口 ----------
async function httpJson(url, body) {
  const ctl = new AbortController();
  const timer = setTimeout(() => ctl.abort(), body ? 600000 : 15000);
  try {
    const r = await fetch(url, body ? { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body), signal: ctl.signal } : { signal: ctl.signal });
    const t = await r.text();
    let j; try { j = JSON.parse(t); } catch { throw new Error('non-JSON response: ' + t.slice(0, 200)); }
    if (!r.ok && !('ok' in j)) throw new Error(`HTTP ${r.status}: ${t.slice(0, 200)}`);
    return j;
  } finally { clearTimeout(timer); }
}
const getObs = () => httpJson(API + '/api/observe');
const postAction = (a) => httpJson(API + '/api/action', a);

function stateKey(o) {
  if (!o) return 'none';
  const b = o.battle;
  if (b) {
    return JSON.stringify([
      o.mode, b.turn, b.side, b.phase,
      b.units ? b.units.filter((u) => u.side === 'player').length + '/' + b.units.filter((u) => u.side === 'enemy').length : '',
      b.selection && b.selection.kind, b.selection && b.selection.unit,
      b.menu && b.menu.selected,
      b.targeting && b.targeting.unit,
      b.strategy_menu && b.strategy_menu.selected,
      b.strategy_target && [b.strategy_target.id, b.strategy_target.selected],
      b.item_menu && b.item_menu.selected,
      b.item_target && b.item_target.selected,
      b.deploy && b.deploy.selected,
      b.list && b.list.sel,
    ]);
  }
  if (o.window) return JSON.stringify([o.mode, o.window.type, o.window.officer, o.window.who, o.window.selected]);
  if (o.camp) return JSON.stringify([o.mode, o.camp.view, o.camp.list && o.camp.list.title, o.camp.list && o.camp.list.sel]);
  return JSON.stringify([o.mode, (o.lines || []).map((l) => l.text)]);
}

function feedbackFor(action, result, before, after) {
  const ok = !!result && result.ok !== false;
  const parts = [];
  parts.push(ok ? '已执行' : '失败：' + ((result && result.error) || '接口返回 ok=false'));
  if (after) {
    const b = after.battle;
    if (b && b.message) parts.push('游戏提示：' + b.message);
    if (b && b.popup) parts.push('弹出提示：' + b.popup);
    if (after.message) parts.push('提示：' + after.message);
    if (after.popup) parts.push('弹出：' + after.popup);
    const bLines = new Set((before && before.lines || []).map((l) => l.text));
    const aLines = new Set((after.lines || []).map((l) => l.text));
    const added = [...aLines].filter((t) => !bLines.has(t)).slice(0, 10);
    const removed = [...bLines].filter((t) => !aLines.has(t)).slice(0, 8);
    if (added.length) parts.push('画面新增：' + added.join(' / '));
    if (removed.length) parts.push('画面消失：' + removed.join(' / '));
    const changed = stateKey(before) !== stateKey(after);
    if (changed) parts.push('当前状态：' + brief(after));
    else if (!added.length && !removed.length) {
      parts.push('状态没有可见变化：可能点空、目标不可用或该动作未生效；请查看当前观察里的有效目标/菜单，必要时取消或换一个动作，不要重复同样操作');
    }
  }
  return parts.join('；');
}

async function guideLookup(a) {
  const base = API + '/api/guide';
  const readSection = async (key) => {
    const r = await fetch(base + '/section/' + encodeURIComponent(key));
    const t = await r.text();
    if (!r.ok) return { ok: false, text: '攻略片段读取失败：' + t.slice(0, 300) };
    return { ok: true, text: '【攻略 ' + key + '】\n' + t };
  };
  try {
    if (a.section) return await readSection(String(a.section));
    const q = String(a.q ?? a.query ?? '').trim();
    if (q) {
      const r = await fetch(base + '/search?q=' + encodeURIComponent(q));
      const t = await r.text();
      let j; try { j = JSON.parse(t); } catch { return { ok: false, text: '攻略搜索返回异常：' + t.slice(0, 200) }; }
      if (!r.ok || !j.ok) return { ok: false, text: '攻略搜索失败：' + (j.error || t.slice(0, 200)) };
      const results = j.results || [];
      if (!results.length) return { ok: false, text: '攻略没有找到关键词：' + q };
      const exact = results.filter((x) => String(x.title).toLowerCase() === q.toLowerCase());
      if (results.length === 1) return await readSection(results[0].key);
      if (exact.length === 1) return await readSection(exact[0].key);
      return { ok: true, text: '攻略搜索「' + q + '」匹配 ' + results.length + ' 个片段：' + results.map((x) => '\n- ' + x.key + ' [' + x.kind + '] ' + x.title).join('') + '\n需要哪个片段，再用 {"type":"guide","section":"<key>"} 精确查询。' };
    }
    const r = await fetch(base);
    const t = await r.text();
    let j; try { j = JSON.parse(t); } catch { return { ok: false, text: '攻略索引异常：' + t.slice(0, 200) }; }
    if (!r.ok || !j.ok) return { ok: false, text: '攻略不可用：' + (j.error || t.slice(0, 200)) };
    const counts = Object.entries(j.counts || {}).map(([k, v]) => k + ' ' + v).join('，');
    return { ok: true, text: '攻略共 ' + j.count + ' 个片段（' + counts + '）；请用 guide q 搜索关键词，或 guide section 精确取片段。' };
  } catch (e) {
    return { ok: false, text: '攻略查询异常：' + e.message };
  }
}

function buildSystem() {
  const experience = EXPERIENCE && existsSync(EXPERIENCE) ? readFileSync(EXPERIENCE, 'utf8').trim() : '';
  return [
    '你是正在亲手玩《曹操传》（三国志曹操传 1998 复刻版）的玩家。你看不到图片，只能通过文字观察游戏，用文字动作操作——这和人看画面、点触摸屏是等价的。',
    '',
    '【目标】从标题画面开始，一路推进，尽可能通关（看完结局）。可以按需查询下面的攻略：优先走史实线（选择+史实值的选项），拿宝物、收武将；打不过就调整策略（选将、走位、恢复、集中火力）。每次只做一个决定，不要编造没看到的信息。',
    '',
    '【操作接口】你返回的 actions 会被依次 POST 到 /api/action（也可写等待动作 wait）：',
    '- {"type":"tap","x":画面像素x,"y":画面像素y}：点击（最常用，对话翻页、选菜单、选部队、选格子）',
    '- {"type":"long_press","x":..,"y":..}：长按=查看该部队/武将情报（会弹出情报窗口，可用 cancel 关闭）',
    '- {"type":"right_click","x":..,"y":..}：右键（取消/查看信息/空白处打开结束回合）',
    '- {"type":"key","action":"confirm|up|down|left|right|cancel|info|menu|map|speed|skip|region|pageUp|pageDown"}：键盘按键（confirm=Enter，cancel=Esc）；长按快进对话用 {"type":"key","action":"skip","state":"down"}，松开 state:"up"',
    '- {"type":"drag","from":[x,y],"to":[x,y]}：拖动地图平移镜头；{"type":"wheel","dx":..,"dy":..} 滚轮',
    '- {"type":"settings","speed":64}：调倍速（任意正数）；{"type":"save","slot":"1"} / {"type":"load","slot":"1"或"auto"}：存档/读档',
    '- {"type":"wait","ms":300}：只等待（runner 处理，不发给游戏）',
    '- {"type":"guide","q":"关键词"}：按需查攻略（runner 本地处理，不发给游戏；例如 {"type":"guide","q":"汜水关"}、{"type":"guide","q":"太平清领道"}、{"type":"guide","q":"曹操"}）；也可用 {"type":"guide","section":"stage-3"} 精确取某个片段。',
    '【攻略】攻略不会被整本塞进提示词。需要关卡要点、宝物、人物或兵种资料时才用 guide 动作查询；查询结果会作为【上一轮动作反馈】附在下一轮。不要一次把整本攻略都取回来。',
    '【坐标】画面 640×480 像素。战斗地图每格 48 像素：格(x,y)中心的屏幕坐标 = (x*48 - camera.x + 24, y*48 - camera.y + 24)，camera 在观察的「镜头」里。剧情/本阵/菜单：画面文字给了每行文字的 (x,y) 左上角，直接点文字所在位置即可。',
    '【观察】每轮你会收到文本格式的当前观察：mode（title 标题/story 剧情/battle 战斗/camp 本阵/game_over/ending）、画面文字（对话框、菜单项、数值、提示）、选项、战斗结构化数据（回合、阶段、可视野地图每格地形、每支部队的HP/MP/能力/装备/位置/地形加成、选中后的可移动格、菜单、攻击目标的命中率与伤害范围预测等）、本阵队伍与仓库。',
    '【节奏】游戏自动推进：等待对话文字时会自动按确认翻页（选项不会自动选）；电脑回合会自动进行。战斗里只有观察显示阶段为 player_idle（选部队）/ selected（选移动格）/ menu（选指令）/ targeting（选目标）/ strategy_list / strategy_target / item_list / item_target / deploy / system_menu 时才需要你操作；其他阶段（ai_turn/moving/attack/cast/script/turn_banner 等）请只返回空 actions 或少等待。',
    '【要点】',
    '1. 标题画面：点一下或 key confirm 开始。',
    '2. 剧情对话自动翻页；出现「选项」时用 tap 点选（或 up/down 改选中项后 key confirm）。',
    '3. 战斗：先用 tap 选一支未行动的我军（只有 side=player 的部队归你操作；ally 是友军、enemy 是敌军，点非我军只显示移动范围 peek，再点一下关闭；坐标=格中心），观察 selection.move_range 选一个能靠近敌人/站好地形的格子 tap；进入 menu 后选 攻击/策略/道具/待机（tap 菜单或 up/down+confirm）。攻击目标看 targeting.targets 的 hit_pct、damage_min/max 选最划算的。敌方回合不要动。',
    '4. 弹药/道具/策略有限：MP 不足或灰色不可用就别选；回合上限到了会判负；曹操死亡判负。',
    '5. 本阵（camp）：可装备、买进/卖出、对话（剧情）、宝物图鉴、出击（选出击武将后开始战斗）。菜单可点对应文字或用 key menu 打开本阵列表。',
    '6. 如果 game_over（失败），可以 tap 选项“再次挑战/重新整备”或读取存档继续。',
    '',
    '【输出格式】只输出一个 JSON 对象（不要 markdown 代码块、不要多余文字）：',
    '{"thought":"你的策略想法（中文，1~3句：看到了什么、打算做什么）","actions":[动作...],"note":"可选：更新你的长期计划/备忘录（覆盖写入 notes.md）","milestone":"可选：本步是重要节点/阶段小结，写入进度文件"}',
    'actions 可以为空数组（只思考/等待下一轮观察）。一般每轮 1~4 个动作；界面不明时只发 1 个动作或等待，别盲点。',
    '【动作反馈】每个动作执行后，下一轮会给出【上一轮动作反馈】：包括动作成功/失败、游戏提示/错误提示、画面新增文字和状态是否变化。画面状态没有变化时说明动作可能无效（点空/选错目标/不可用），请据此修正，不要重复同一个无效动作。',
    experience ? ['', '【前几轮试玩总结的经验（务必参考，避免重复犯错）】', experience.slice(0, 12000)].join('\n') : '',
  ].filter(Boolean).join('\n');
}

function extractJson(text) {
  if (!text) return null;
  const clean = text.replace(/```json/gi, '').replace(/```/g, '');
  const tries = [];
  // 直接解析
  try { tries.push(JSON.parse(clean)); } catch {}
  // 扫描平衡的 {...}，取最后一个能解析且带 thought/actions 的对象
  let depth = 0, start = -1, inStr = false, esc = false;
  for (let i = 0; i < clean.length; i++) {
    const c = clean[i];
    if (inStr) { if (esc) esc = false; else if (c === '\\') esc = true; else if (c === '"') inStr = false; continue; }
    if (c === '"') { inStr = true; continue; }
    if (c === '{') { if (depth === 0) start = i; depth++; }
    else if (c === '}') { depth--; if (depth === 0 && start >= 0) { try { const o = JSON.parse(clean.slice(start, i + 1)); if (o && (o.thought !== undefined || o.actions !== undefined)) tries.push(o); } catch {} start = -1; } }
  }
  return tries.length ? tries[tries.length - 1] : null;
}

async function chat(messages) {
  const body = { model: MODEL, messages, stream: false, max_tokens: 4000 };
  if (TEMPERATURE !== undefined) body.temperature = TEMPERATURE;
  if (REASONING_EFFORT) body.reasoning_effort = REASONING_EFFORT;
  const j = await httpJson(MODEL_URL, body);
  const msg = j.choices && j.choices[0] && j.choices[0].message;
  if (!msg) throw new Error('model response without message: ' + JSON.stringify(j).slice(0, 300));
  return String(msg.content ?? '').replace(/<think>[\s\S]*?<\/think>/g, '').trim();
}

async function main() {
  writePlaythroughHeader();
  let sys = buildSystem();
  const messages = [{ role: 'system', content: sys }];
  let step = 0, lastMode = '', lastFeedback = '';
  let endingSeen = 0;
  // 设置倍速
  try { const r = await postAction({ type: 'settings', speed: SPEED }); append('playthrough.md', `\n- 已设置倍速 ${SPEED}x：${JSON.stringify(r)}\n`); } catch (e) { append('playthrough.md', `\n- 设置倍速失败：${e.message}\n`); }
  while (step < MAX_STEPS) {
    step++;
    const tStep = Date.now();
    let obs;
    try { obs = await getObs(); } catch (e) { console.error('observe failed', e.message); await sleep(1000); continue; }
    if (obs.mode === 'ending') {
      endingSeen++;
      const lines = (obs.lines || []).map((l) => l.text).join(' / ');
      const big = (obs.big_texts || []).map((l) => l.text).join(' / ');
      append('playthrough.md', `\n## 结局（第 ${step} 轮检测到 mode=ending）\n- 时间：${now()}\n- 结局文字：${lines || big || '（画面无文字）'}\n`);
      writeFileSync(join(OUT, 'finished.txt'), `结局\n时间：${now()}\n画面文字：${lines}\n大文字：${big}\n步数：${step}\n`);
      if (endingSeen >= 2) break;
    } else { endingSeen = 0; }
    if (obs.mode !== lastMode) { append('playthrough.md', `\n---\n**状态切换**：${lastMode || '（开始）'} → ${obs.mode}（tick=${obs.tick}，${now()}）\n`); lastMode = obs.mode; }

    const notes = readNotes();
    const obsText = fmtObs(obs);
    const userMsg = [lastFeedback ? `【上一轮动作反馈】\n${lastFeedback}` : '', obsText, '', notes ? `【你的长期笔记 notes.md】\n${notes.slice(0, 6000)}` : '', '', '请只输出 JSON：{"thought":...,"actions":[...],"note":...,"milestone":...}'].filter(Boolean).join('\n');
    messages.push({ role: 'user', content: userMsg });
    // 限制历史长度（系统提示+最近 KEEP_STEPS 轮）
    while (messages.length > 2 + KEEP_STEPS * 2) { messages.splice(1, 2); }
    let raw = '', parsed = null, err = null;
    for (let attempt = 0; attempt < 2 && !parsed; attempt++) {
      try {
        raw = await chat(messages);
        parsed = extractJson(raw);
        if (!parsed) err = '模型输出无法解析为 JSON';
      } catch (e) { err = e.message; }
      if (!parsed) { messages.push({ role: 'assistant', content: raw || '' }); messages.push({ role: 'user', content: '上一次输出不是合法 JSON。请只输出一个 JSON 对象：{"thought":"...","actions":[...]}。' }); }
    }
    if (!parsed) {
      append('playthrough.md', `\n### 第 ${step} 步 · ${now()}\n- 观察：${brief(obs)}\n- 模型输出无法解析（${err}）：${String(raw).slice(0, 300)}\n`);
      writeFileSync(join(OUT, 'status.json'), JSON.stringify({ step, time: now(), mode: obs.mode, error: err, raw: String(raw).slice(0, 500) }, null, 2));
      await sleep(1000);
      continue;
    }
    messages.push({ role: 'assistant', content: raw });
    const thought = String(parsed.thought ?? '');
    const actions = Array.isArray(parsed.actions) ? parsed.actions : [];
    const note = typeof parsed.note === 'string' ? parsed.note : '';
    const milestone = typeof parsed.milestone === 'string' ? parsed.milestone : '';
    // 先写想法（增量）
    const head = `\n### 第 ${step} 步 · ${now()}\n- 观察：${brief(obs)}\n- 想法：${thought.replace(/\n/g, ' ')}\n`;
    append('playthrough.md', head + `- 动作：${actions.map((a) => JSON.stringify(a)).join(' ') || '（无，等待）'}\n`);
    if (note) { writeFileSync(notePath, note.startsWith('#') ? note : `# 长期笔记（第 ${step} 步更新）\n\n${note}\n`); append('playthrough.md', `- 笔记已更新：${note.replace(/\n/g, ' ').slice(0, 300)}\n`); }
    if (milestone) append('playthrough.md', `- 里程碑：${milestone.replace(/\n/g, ' ')}\n`);
    // 执行动作：每个动作都立即取一次观察，生成人类可读的反馈给模型下一轮使用。
    const results = [];
    let cur = obs;
    for (const a of actions) {
      if (!a || typeof a !== 'object' || !a.type) { results.push({ action: a, ok: false, feedback: '动作格式错误：缺少 type' }); continue; }
      if (a.type === 'guide') {
        const g = await guideLookup(a);
        results.push({ action: a, ok: g.ok, guide: true, feedback: g.text });
        continue;
      }
      if (a.type === 'wait') {
        await sleep(Math.max(0, Math.min(10000, Number(a.ms || 300))));
        let o = cur;
        try { o = await getObs(); } catch {}
        results.push({ action: a, ok: true, feedback: '等待完成；' + feedbackFor(a, { ok: true }, cur, o) });
        cur = o;
        continue;
      }
      try {
        const beforeA = cur;
        const r = await postAction(a);
        await sleep(ACTION_GAP_MS);
        let o = cur;
        try { o = await getObs(); } catch {}
        results.push({ action: a, ok: r && r.ok !== false, result: r, feedback: feedbackFor(a, r, beforeA, o) });
        cur = o;
      } catch (e) {
        results.push({ action: a, ok: false, error: e.message, feedback: '失败：' + e.message });
      }
    }
    if (actions.length === 0) { await sleep(IDLE_MS); lastFeedback = '本轮没有动作，只等待观察。'; }
    else {
      lastFeedback = results.map((r) => `- ${JSON.stringify(r.action)}：${r.feedback || (r.error ? '失败：' + r.error : '已完成')}`).join('\n');
    }
    // 结果
    let after = cur;
    try { after = await getObs(); } catch {}
    const actionErr = results.filter((r) => !r.ok);
    append('playthrough.md', `- 结果：${brief(after)}${actionErr.length ? '；动作错误：' + JSON.stringify(actionErr.map((r) => r.feedback || r.error || '')).slice(0, 400) : ''}\n`);
    append('steps.jsonl', JSON.stringify({ step, time: now(), ms: Date.now() - tStep, before: brief(obs), thought, actions, results, after: brief(after), note, milestone }) + '\n');
    writeFileSync(join(OUT, 'status.json'), JSON.stringify({ step, time: now(), ms: Date.now() - tStep, mode: after.mode, battle: after.battle ? { turn: after.battle.turn, side: after.battle.side, phase: after.battle.phase } : undefined, thought, actions, after: brief(after) }, null, 2));
    console.log(`[step ${step}] ${Date.now() - tStep}ms ${brief(after)}`);
    if (after.mode === 'ending') {
      append('playthrough.md', `\n## 结局\n- ${now()}：出现结局画面（mode=ending）。\n- 结局文字：${(after.lines || []).map((l) => l.text).join(' / ')}\n`);
      writeFileSync(join(OUT, 'finished.txt'), `结局\n时间：${now()}\n步数：${step}\n`);
      break;
    }
  }
  // 退出前最后写一次状态
  writeFileSync(join(OUT, 'status.json'), JSON.stringify({ step, time: now(), done: true, mode: lastMode }, null, 2));
}

main().catch((e) => { console.error(e); append('playthrough.md', `\n**runner 异常**：${e.stack || e}\n`); process.exit(1); });
