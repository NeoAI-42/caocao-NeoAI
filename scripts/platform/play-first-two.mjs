#!/usr/bin/env node
// 第一关（S_00 颍川之战）+ 第二关（S_01 汜水关之战）自动通关冒烟。
// 复用 ekd5 play 的 AI 真实流程测试，到达阶段 4（R_02，前两关结束）即成功停止。
import fs from 'node:fs';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const args = {};
for (let i = 2; i < process.argv.length; i++) {
  const a = process.argv[i];
  if (a.startsWith('--')) { const k = a.slice(2); args[k] = process.argv[i + 1] && !process.argv[i + 1].startsWith('--') ? process.argv[++i] : '1'; }
}
const bin = path.resolve(args.bin || path.join(root, 'target/release/ekd5' + (process.platform === 'win32' ? '.exe' : '')));
const data = path.resolve(args.data || path.join(root, 'data'));
const out = path.resolve(args.out || '/tmp/ekd5-first-two');
const routes = (args.routes || 'history-high,history-low,fantasy').split(',').map((s) => s.trim()).filter(Boolean);
const stopStage = 4; // 阶段 1 = S_00 颍川之战，阶段 3 = S_01 汜水关之战；进入阶段 4 表示两关都打完
if (!fs.existsSync(bin)) { console.error('缺少 CLI: ' + bin + '（先 cargo build --release -p ekd5-cli）'); process.exit(2); }
fs.mkdirSync(out, { recursive: true });
const t0 = Date.now();
function runRoute(route) {
  return new Promise((resolve) => {
    const dir = path.join(out, route);
    fs.rmSync(dir, { recursive: true, force: true });
    fs.mkdirSync(dir, { recursive: true });
    const logPath = path.join(dir, 'run.log');
    const fd = fs.openSync(logPath, 'w');
    const env = { ...process.env, EKD5_PLAY_STOP_STAGE: String(stopStage) };
    const child = spawn(bin, ['play', data, dir, route, '40000000'], { env, stdio: ['ignore', fd, fd] });
    child.on('close', (code) => {
      fs.closeSync(fd);
      let summary = null, error = null;
      try { summary = JSON.parse(fs.readFileSync(path.join(dir, route + '.summary.json'), 'utf8')); } catch (e) { error = String(e.message || e); }
      if (code !== 0) error = 'exit ' + code;
      else if (!summary) error = error || '没有 summary.json';
      else {
        if (!summary.success) error = 'success=false: ' + (summary.error || 'unknown');
        else if (!summary.stopped_at_stage || summary.final_stage !== stopStage) error = '未在阶段 4 停止（final_stage=' + summary.final_stage + '）';
        else if (!(summary.stages_visited || []).includes(1) || !(summary.stages_visited || []).includes(3)) error = '未经过阶段 1/3（stages_visited=' + JSON.stringify(summary.stages_visited) + '）';
        const battles = new Set((summary.battles || []).map((b) => b.stage));
        if (!error && (!battles.has(1) || !battles.has(3))) error = '没有两关的战斗记录（battles=' + [...battles].join(',') + '）';
      }
      resolve({ route, ok: !error, error, ms: 0, summary, log: logPath });
    });
    child.on('error', (e) => { try { fs.closeSync(fd); } catch (_) {} resolve({ route, ok: false, error: String(e), ms: 0, summary: null, log: logPath }); });
  });
}
const results = await Promise.all(routes.map(async (r) => { const s = Date.now(); const x = await runRoute(r); x.ms = Date.now() - s; return x; }));
let bad = 0;
for (const r of results) {
  if (r.ok) {
    const b = (r.summary.battles || []).map((x) => x.name).join('、');
    console.log(`[first-two] PASS ${r.route} ${(r.ms / 1000).toFixed(2)}s ticks=${r.summary.ticks} battles=${b}`);
  } else {
    bad++;
    console.error(`[first-two] FAIL ${r.route} ${(r.ms / 1000).toFixed(2)}s: ${r.error}`);
    try { console.error(fs.readFileSync(r.log, 'utf8').split('\n').slice(-5).join('\n')); } catch (_) {}
  }
}
const wall = ((Date.now() - t0) / 1000).toFixed(2);
console.log(`[first-two] ${bad ? 'FAILED' : 'ALL PASS'} routes=${results.length} wall=${wall}s`);
process.exit(bad ? 1 : 0);
