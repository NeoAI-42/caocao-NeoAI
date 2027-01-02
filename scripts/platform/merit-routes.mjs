#!/usr/bin/env node
// 功勋模式三路线集成测试：实际跑完 history-high / history-low / fantasy，
// 校验结局、每场胜利的发奖公式、累计余额、每 stage 只发一次，以及撤退不发。
// 用法：node scripts/platform/merit-routes.mjs [--bin target/release/ekd5] [--data data] [--out /tmp/ekd5-merit-routes]
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const args = {};
for (let i = 2; i < process.argv.length; i++) {
  const a = process.argv[i];
  if (a.startsWith('--')) { const k = a.slice(2); args[k] = process.argv[i + 1] && !process.argv[i + 1].startsWith('--') ? process.argv[++i] : '1'; }
}
const bin = path.resolve(args.bin || path.join(root, 'target/release/ekd5' + (process.platform === 'win32' ? '.exe' : '')));
const data = path.resolve(args.data || path.join(root, 'data'));
const out = path.resolve(args.out || '/tmp/ekd5-merit-routes');
const maxTicks = args.max || '40000000';
if (!fs.existsSync(bin)) { console.error('[merit-routes] 缺少 CLI：' + bin + '（先 cargo build --release -p ekd5-cli）'); process.exit(2); }
if (!fs.existsSync(path.join(data, 'DATA.E5'))) { console.error('[merit-routes] 缺少 data/DATA.E5'); process.exit(2); }
fs.mkdirSync(out, { recursive: true });

const routes = [
  { name: 'history-high', ending: 0 },
  { name: 'history-low', ending: 1 },
  { name: 'fantasy', ending: 2 },
];
let failed = 0;
for (const route of routes) {
  const dir = path.join(out, route.name);
  fs.rmSync(dir, { recursive: true, force: true });
  fs.mkdirSync(dir, { recursive: true });
  const logPath = path.join(dir, 'run.log');
  const fd = fs.openSync(logPath, 'w');
  const res = spawnSync(bin, ['play', data, dir, route.name, maxTicks], {
    env: { ...process.env, EKD5_MERIT: '1' }, stdio: ['ignore', fd, fd],
  });
  fs.closeSync(fd);
  const errors = [];
  if (res.status !== 0) errors.push('CLI exit=' + res.status);
  let summary = null;
  try { summary = JSON.parse(fs.readFileSync(path.join(dir, route.name + '.summary.json'), 'utf8')); } catch (e) { errors.push('缺少 summary: ' + e.message); }
  if (summary) {
    if (!summary.success) errors.push('summary.success=false');
    if (summary.ending !== route.ending) errors.push(`ending=${summary.ending} 期望 ${route.ending}`);
    if (summary.final_stage !== 116) errors.push('final_stage=' + summary.final_stage);
  }
  const lines = fs.readFileSync(logPath, 'utf8').split(/\r?\n/);
  let currentStage = null;
  const awards = [];
  const withdrawals = new Set();
  for (const line of lines) {
    let m = line.match(/阶段 (\d+): /);
    if (m) currentStage = Number(m[1]);
    m = line.match(/选项 阶段(\d+) .*\[battle\].*『([^』]*)』/);
    if (m && m[2].includes('撤退')) withdrawals.add(Number(m[1]));
    m = line.match(/\] 功勋 \+(\d+)（存活 (\d+) \/ 敌编成 (\d+) \/ 敌将 (\d+)，余 (\d+)）$/);
    if (m) awards.push({ stage: currentStage, total: +m[1], survivors: +m[2], enemyUnits: +m[3], enemyNamed: +m[4], pool: +m[5] });
  }
  let running = 0;
  const awardStages = new Set();
  for (const a of awards) {
    if (a.stage == null) { errors.push('发放时未识别阶段'); continue; }
    if (!Number.isInteger(a.stage) || a.stage % 2 === 0) errors.push('发放阶段不是战斗阶段: ' + a.stage);
    if (awardStages.has(a.stage)) errors.push('重复发放阶段 ' + a.stage);
    if (withdrawals.has(a.stage)) errors.push('撤退阶段仍发放 ' + a.stage);
    const formula = 100 + a.survivors * 50 + a.enemyUnits * 5 + a.enemyNamed * 10;
    if (a.total !== formula) errors.push(`阶段 ${a.stage} 公式不符: ${a.total} != ${formula}`);
    running += a.total;
    if (a.pool !== running) errors.push(`阶段 ${a.stage} 余额不符: ${a.pool} != ${running}`);
    awardStages.add(a.stage);
  }
  const battleStages = summary && Array.isArray(summary.battles) ? summary.battles.map((b) => b.stage) : [];
  const expectedStages = new Set(battleStages.filter((s) => !withdrawals.has(s)));
  for (const s of expectedStages) if (!awardStages.has(s)) errors.push('漏发战斗阶段 ' + s);
  for (const s of awardStages) if (!expectedStages.has(s)) errors.push('多出非战斗阶段 ' + s);
  if (errors.length) {
    failed++;
    console.error(`[merit-routes] FAIL ${route.name}: ${errors.join('; ')}`);
    try { console.error(fs.readFileSync(logPath, 'utf8').split(/\r?\n/).slice(-5).join('\n')); } catch (_) {}
  } else {
    console.log(`[merit-routes] PASS ${route.name} ending=${route.ending} battles=${battleStages.length} withdrawals=[${[...withdrawals].sort((a,b)=>a-b).join(',')}] awards=${awards.length} pool=${running}`);
  }
}
if (failed) process.exit(1);
console.log('[merit-routes] ALL PASS routes=3');
