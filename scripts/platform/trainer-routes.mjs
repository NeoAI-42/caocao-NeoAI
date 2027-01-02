#!/usr/bin/env node
// 金手指全分支集成测试：在自动通关中通过 EKD5_TRAINER_SCRIPT 钩子按脚本做金手指修改，
// 校验三条主线及三个互斥变体仍能到达对应结局 0/1/2，并确认新增人物实际出击/战斗、
// 宝物已装备生效、兵种成长与地形适性修改在战斗内生效。
// 用法：node scripts/platform/trainer-routes.mjs [--bin target/release/ekd5] [--data data] [--out /tmp/ekd5-trainer-routes] [--mode original|merit|both]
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
const out = path.resolve(args.out || '/tmp/ekd5-trainer-routes');
const maxTicks = args.max || '40000000';
const modeArg = args.mode || 'original';
const modes = modeArg === 'both' ? ['original', 'merit'] : [modeArg];
if (!['original', 'merit'].includes(modes[0])) { console.error('[trainer-routes] --mode 只能是 original / merit / both'); process.exit(2); }
if (!fs.existsSync(bin)) { console.error('[trainer-routes] 缺少 CLI：' + bin + '（先 cargo build --release -p ekd5-cli）'); process.exit(2); }
if (!fs.existsSync(path.join(data, 'DATA.E5'))) { console.error('[trainer-routes] 缺少 data/DATA.E5'); process.exit(2); }
fs.mkdirSync(out, { recursive: true });

const routes = [
  { name: 'history-high', route: 'history-high', ending: 0 },
  { name: 'history-low', route: 'history-low', ending: 1 },
  { name: 'fantasy', route: 'fantasy', ending: 2 },
  { name: 'branch-high', route: 'history-high', ending: 0, choices: '49:2,53:2' },
  { name: 'fantasy-alt', route: 'fantasy', ending: 2, choices: '105:2' },
  { name: 'deaths-high', route: 'history-high', ending: 0, sacrifice: '21:16,71:6' },
];
let failed = 0;
for (const mode of modes) {
  for (const route of routes) {
    const dir = path.join(out, mode === 'original' ? route.name : path.join(mode, route.name));
    fs.rmSync(dir, { recursive: true, force: true });
    fs.mkdirSync(dir, { recursive: true });
    const logPath = path.join(dir, 'run.log');
    const fd = fs.openSync(logPath, 'w');
    const env = { ...process.env, EKD5_TRAINER_SCRIPT: '1' };
    delete env.EKD5_TRAINER;
    delete env.EKD5_PLAY_CHOICES;
    delete env.EKD5_PLAY_SACRIFICE;
    if (route.choices) env.EKD5_PLAY_CHOICES = route.choices;
    if (route.sacrifice) env.EKD5_PLAY_SACRIFICE = route.sacrifice;
    if (mode === 'merit') env.EKD5_MERIT = '1'; else delete env.EKD5_MERIT;
    const res = spawnSync(bin, ['play', data, dir, route.route, maxTicks], { env, stdio: ['ignore', fd, fd] });
    fs.closeSync(fd);
    const errors = [];
    if (res.status !== 0) errors.push('CLI exit=' + res.status);
    let summary = null;
    try { summary = JSON.parse(fs.readFileSync(path.join(dir, route.route + '.summary.json'), 'utf8')); } catch (e) { errors.push('缺少 summary: ' + e.message); }
    if (summary) {
      if (summary.merit_mode !== (mode === 'merit') || summary.trainer_on !== true) errors.push('实际模式不符');
      if (summary.route !== route.route) errors.push('实际路线不符');
      if (!summary.success) errors.push('summary.success=false');
      if (summary.ending !== route.ending) errors.push(`ending=${summary.ending} 期望 ${route.ending}`);
      if (summary.final_stage !== 116) errors.push('final_stage=' + summary.final_stage);
      const p119 = Array.isArray(summary.final_officers) ? summary.final_officers.find((o) => o.person === 119) : null;
      if (!p119) errors.push('最终名册缺少新增人物 119');
      else if (!(p119.level > 1)) errors.push('新增人物 119 未获得经验升级: level=' + p119.level);
      if (!Array.isArray(summary.treasures_missing) || summary.all_treasures_count !== 50 ||
          summary.treasures_owned + summary.treasures_missing.length !== 50) errors.push('宝物统计不完整');
      const missing = Array.isArray(summary.treasures_missing) ? summary.treasures_missing : [];
      for (const id of [22, 45, 73]) {
        if (missing.some((s) => s.startsWith(id + '='))) errors.push('新增宝物 ' + id + ' 未生效/缺失');
      }
    }
    const text = fs.readFileSync(logPath, 'utf8');
    const lines = text.split(/\r?\n/);
    const trainerLines = lines.filter((l) => l.includes('金手指验证：'));
    const need = (pat, why) => { if (!trainerLines.some((l) => l.includes(pat))) errors.push('缺少验证日志: ' + why); };
    need('脚本应用完成', '脚本应用汇总');
    if (route.name === 'branch-high') {
      const choices = fs.readFileSync(path.join(dir, route.route + '.choices.tsv'), 'utf8').split(/\r?\n/);
      for (const stage of ['49', '53']) {
        if (!choices.some(line => {
          const fields = line.split('\t');
          return fields[1] === stage && fields[3] === '2';
        })) errors.push('未走阶段' + stage + '选项2');
      }
    }
    if (route.name === 'fantasy-alt' && !text.includes('阶段105 先头部队进入鱼腹浦迷宫出口')) errors.push('未触发鱼腹浦出口');
    if (route.name === 'deaths-high') {
      for (const marker of ['阶段21 安排人物16阵亡', '阶段71 安排人物6阵亡']) {
        if (!text.includes(marker)) errors.push('未执行' + marker);
      }
    }
    if (!trainerLines.some((l) => l.includes('脚本应用完成') && l.includes('trainer_on=true'))) errors.push('金手指未自动开启（trainer_on 不是 true）');
    need('新增人物 119', '新增人物实际出击/战斗');
    need('战斗内兵种成长/移动与地形适性已生效', '兵种成长/地形适性在战斗内生效');
    need('宝物22青釭剑已在战斗装备生效', '新增宝物武器装备生效');
    need('宝物45黄金铠已在战斗装备生效', '新增宝物防具装备生效');
    if (errors.length) {
      failed++;
      console.error(`[trainer-routes] FAIL ${mode}/${route.name}: ${errors.join('; ')}`);
      try { console.error(lines.slice(-8).join('\n')); } catch (_) {}
    } else {
      const p119 = summary.final_officers.find((o) => o.person === 119);
      console.log(`[trainer-routes] PASS ${mode}/${route.name} ending=${route.ending} final_stage=${summary.final_stage} person119_lv=${p119.level} trainer_lines=${trainerLines.length}`);
    }
  }
}
if (failed) process.exit(1);
console.log(`[trainer-routes] ALL PASS modes=${modes.join(',')} branches=6`);
