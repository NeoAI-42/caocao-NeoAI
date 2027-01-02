#!/usr/bin/env node
// 合入 main 前的组合基准：
//   1) 原版什么都不开：六路线全通关（含三个互斥变体）、宝物 50/50 与人物分支覆盖、道具规则 104/104
//   2) 只开功勋：六路线全通关 + 宝物/人物分支覆盖
//   3) 金手指×原版：六路线全通关 + 新增人物/宝物/兵种成长/地形适性在战斗中生效
//   4) 金手指×功勋：同上，使用功勋模式
// 用法：node scripts/platform/premerge-combos.mjs [--bin target/release/ekd5] [--data data] [--out /tmp/ekd5-premerge-combos]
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
const out = path.resolve(args.out || '/tmp/ekd5-premerge-combos');
const routesScript = path.join(root, 'scripts/platform/trainer-routes.mjs');
if (!fs.existsSync(bin)) { console.error('[premerge-combos] 缺少 CLI：' + bin + '（先构建 CLI）'); process.exit(2); }
if (!fs.existsSync(path.join(data, 'DATA.E5'))) { console.error('[premerge-combos] 缺少 data/DATA.E5'); process.exit(2); }
if (!fs.existsSync(routesScript)) { console.error('[premerge-combos] 缺少 ' + routesScript); process.exit(2); }
fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });

const cleanEnv = { ...process.env };
for (const k of ['EKD5_MERIT', 'EKD5_TRAINER', 'EKD5_TRAINER_SCRIPT', 'EKD5_PLAY_CHOICES', 'EKD5_PLAY_SACRIFICE']) delete cleanEnv[k];
let failed = 0;
function fail(msg) { failed++; console.error('[premerge-combos] FAIL ' + msg); }
function runPlayAll(tag, extraEnv) {
  const dir = path.join(out, tag);
  fs.mkdirSync(dir, { recursive: true });
  const log = path.join(dir, 'run.log');
  const fd = fs.openSync(log, 'w');
  const res = spawnSync(bin, ['play-all', data, dir], { env: { ...cleanEnv, ...extraEnv }, stdio: ['ignore', fd, fd] });
  fs.closeSync(fd);
  const text = fs.readFileSync(log, 'utf8');
  if (res.status !== 0) fail(tag + ': play-all exit=' + res.status + '，日志 ' + log);
  const okRoutes = text.split(/\r?\n/).filter((l) => /\[AI\] 路线 .*：成功，结局 [012]，阶段 116/.test(l));
  for (const [folder, route, ending] of [
    ['', 'history-high', 0], ['', 'history-low', 1], ['', 'fantasy', 2],
    ['variants/branch-high', 'history-high', 0], ['variants/fantasy-alt', 'fantasy', 2],
    ['variants/deaths-high', 'history-high', 0],
  ]) {
    const file = path.join(dir, folder, route + '.summary.json');
    try {
      const summary = JSON.parse(fs.readFileSync(file, 'utf8'));
      if (!summary.success || summary.route !== route || summary.ending !== ending ||
          summary.final_stage !== 116 || summary.merit_mode !== (tag === 'merit') || summary.trainer_on !== false) {
        fail(tag + ': ' + (folder || route) + ' 模式或结局不符');
      }
    } catch (err) { fail(tag + ': 读取路线摘要失败 ' + err.message); }
  }
  if (okRoutes.length !== 6) fail(tag + ': 成功路线数=' + okRoutes.length + '（期望 6）');
  if (!text.includes('[覆盖] 宝物 50/50 已全部覆盖')) fail(tag + ': 宝物 50/50 覆盖断言未通过');
  if (!text.includes('[覆盖] 宝物 50/50、关键人员加入/未加入/离队阵亡分支断言全部通过')) fail(tag + ': 人物分支覆盖断言未通过');
  if (!failed) console.log('[premerge-combos] PASS ' + tag + ' routes=6 treasures=50/50 people=join/leave/fall');
  return text;
}

// 1. 原版什么都不开
runPlayAll('vanilla', {});
// 道具规则（静态数据 + 装备叠加/替换/消耗品规则；实际使用效果由 Rust 单测与路线覆盖）
{
  const report = path.join(out, 'items.json');
  const log = path.join(out, 'items.log');
  const fd = fs.openSync(log, 'w');
  const res = spawnSync(bin, ['item-test', data, report], { env: cleanEnv, stdio: ['ignore', fd, fd] });
  fs.closeSync(fd);
  let d = null;
  try { d = JSON.parse(fs.readFileSync(report, 'utf8')); } catch (_) {}
  if (res.status !== 0 || !d || d.passed !== 104 || d.failed !== 0) fail('item-test: exit=' + res.status + ' passed=' + (d && d.passed) + ' failed=' + (d && d.failed));
  else console.log('[premerge-combos] PASS item-test 104/104');
}
// 2. 只开功勋
runPlayAll('merit', { EKD5_MERIT: '1' });
// 3/4. 金手指 × 原版 / 功勋：每条组合跑主线三线 + 三个互斥变体
{
  const dir = path.join(out, 'trainer');
  fs.mkdirSync(dir, { recursive: true });
  const log = path.join(dir, 'run.log');
  const fd = fs.openSync(log, 'w');
  const res = spawnSync(process.execPath, [routesScript, '--mode', 'both', '--bin', bin, '--data', data, '--out', dir], { env: cleanEnv, stdio: ['ignore', fd, fd] });
  fs.closeSync(fd);
  const text = fs.readFileSync(log, 'utf8');
  const passLines = text.split(/\r?\n/).filter((l) => l.includes('[trainer-routes] PASS '));
  if (res.status !== 0 || !text.includes('[trainer-routes] ALL PASS modes=original,merit branches=6') || passLines.length !== 12) {
    fail('trainer combos: exit=' + res.status + ' passLines=' + passLines.length + '，日志 ' + log);
    console.error(text.split(/\r?\n/).slice(-20).join('\n'));
  } else {
    console.log('[premerge-combos] PASS trainer×original + trainer×merit branches=6 each (12 runs)');
  }
}
if (failed) { console.error('[premerge-combos] FAILED ' + failed + ' 项'); process.exit(1); }
console.log('[premerge-combos] ALL PASS vanilla + merit + trainer×original + trainer×merit');
