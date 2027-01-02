#!/usr/bin/env node
// iOS 模拟器完整冒烟测试（与桌面端 smoke-app.sh 同标准）：全新安装 → 导入资料包 → 进入游戏 →
// 渲染非黑 → 读取基准存档 → 存档落盘回读 → 再读档渲染。需要已构建的 arm64 模拟器 .app 和 iOS 模拟器运行时。
// 用法：node scripts/platform/ios-smoke.mjs --zip <data.zip> [--app <simulator.app>] [--label ios] [--keep]
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const args = {};
for (let i = 2; i < process.argv.length; i++) {
  const a = process.argv[i];
  if (a.startsWith('--')) { const k = a.slice(2); const v = process.argv[i + 1] && !process.argv[i + 1].startsWith('--') ? process.argv[++i] : '1'; args[k] = v; }
}
const PKG = 'com.ekd5.remake';
const label = args.label || 'ios';
const zip = path.resolve(args.zip || '');
const fixture = path.resolve(args.fixture || path.join(root, 'shell', 'tests', 'fixtures', 'camp-save.json'));
const timeoutSec = Number(args.timeout || 240);
const keep = args.keep === '1';
const log = (...a) => console.log(`[${label}-smoke]`, ...a);
const die = (m) => { console.error(`[${label}-smoke] FAIL: ${m}`); process.exit(1); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function xcrun(a, opts = {}) { return spawnSync('xcrun', a, { encoding: 'utf8', maxBuffer: 32 * 1024 * 1024, ...opts }); }
function simctl(...a) {
  const opts = a.length && typeof a[a.length - 1] === 'object' ? a.pop() : {};
  return xcrun(['simctl', ...a], opts);
}
function okSim(r) { return r.status === 0 && !r.error; }

function findSimApp() {
  const base = path.join(root, 'shell', 'src-tauri', 'gen', 'apple', 'build');
  const found = [];
  const walk = (dir) => {
    if (!fs.existsSync(dir)) return;
    for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
      const p = path.join(dir, ent.name);
      if (!ent.isDirectory()) continue;
      if (ent.name.endsWith('.app')) {
        const pl = spawnSync('/usr/libexec/PlistBuddy', ['-c', 'Print :DTPlatformName', path.join(p, 'Info.plist')], { encoding: 'utf8' });
        const platform = String(pl.stdout || '').trim();
        if (platform === 'iphonesimulator' || p.includes('iphonesimulator')) found.push(p);
        continue;
      }
      if (ent.name === 'Externals') continue;
      walk(p);
    }
  };
  walk(base);
  if (!found.length) return null;
  found.sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs);
  return found[0];
}

function pickRuntime() {
  const r = simctl('list', 'runtimes', '-j');
  if (!okSim(r)) die('无法读取模拟器运行时：' + (r.stderr || ''));
  let list = [];
  try { list = JSON.parse(r.stdout).runtimes || []; } catch (_) {}
  const usable = list.filter((x) => (/^iOS/.test(x.name || x.platform || '') || /SimRuntime\.iOS/.test(x.identifier || '')) && x.isAvailable !== false);
  if (!usable.length) die('没有可用的 iOS 模拟器运行时：请在 Xcode → Settings → Components 下载 iOS Simulator，或执行 xcodebuild -downloadPlatform iOS');
  usable.sort((a, b) => String(b.version || '').localeCompare(String(a.version || ''), undefined, { numeric: true }));
  return usable[0];
}

function pickDevice(runtime) {
  const r = simctl('list', 'devices', 'available', '-j');
  if (okSim(r)) {
    try {
      const devs = JSON.parse(r.stdout).devices || {};
      for (const [rid, list] of Object.entries(devs)) {
        if (rid !== runtime.identifier) continue;
        const iphone = (list || []).find((d) => /iPhone/.test(d.name || '') && d.isAvailable !== false && d.udid);
        if (iphone) { log('使用模拟器 ' + iphone.name + ' (' + iphone.udid + ')'); return iphone.udid; }
      }
    } catch (_) {}
  }
  const types = simctl('list', 'devicetypes', '-j');
  let typeId = '';
  if (okSim(types)) {
    try {
      const ts = (JSON.parse(types.stdout).devicetypes || []).filter((t) => /iPhone/.test(t.name || ''));
      ts.sort((a, b) => String(b.name).localeCompare(String(a.name), undefined, { numeric: true }));
      if (ts.length) typeId = ts[0].identifier;
    } catch (_) {}
  }
  if (!typeId) die('找不到可用的 iPhone 模拟器设备类型');
  const c = simctl('create', 'ekd5-smoke', typeId, runtime.identifier);
  if (!okSim(c)) die('创建模拟器失败：' + (c.stderr || ''));
  const udid = String(c.stdout || '').trim();
  log('已创建模拟器 ekd5-smoke (' + udid + ')');
  return udid;
}

function tailFile(file, n = 40) {
  try { const lines = fs.readFileSync(file, 'utf8').split(/\r?\n/); return lines.slice(-n).join('\n'); } catch (_) { return ''; }
}
function failWithLog(msg, logFile) {
  const t = tailFile(logFile, 60);
  if (t) console.error('--- app console tail ---\n' + t);
  try { if (fs.existsSync(logFile)) console.error('--- full log: ' + logFile); } catch (_) {}
  die(msg);
}

async function main() {
  if (!fs.existsSync(zip)) die('缺少资料包 --zip: ' + zip);
  if (!fs.existsSync(fixture)) die('缺少存档夹具：' + fixture);
  const app = args.app ? path.resolve(args.app) : findSimApp();
  if (!app || !fs.existsSync(app)) die('找不到已构建的模拟器 .app：请先执行 sh scripts/platform/ios-device.sh smoke（内部会构建模拟器应用）');
  const runtime = pickRuntime();
  log('运行时 ' + (runtime.name || runtime.identifier));
  const udid = args.udid || pickDevice(runtime);
  const boot = simctl('boot', udid);
  if (!okSim(boot) && !/already booted/i.test((boot.stderr || '') + (boot.stdout || ''))) die('启动模拟器失败：' + (boot.stderr || boot.stdout || ''));
  const status = simctl('bootstatus', udid, '-b', { timeout: 240000 });
  if (!okSim(status)) die('等待模拟器启动超时/失败：' + (status.stderr || ''));
  log('模拟器已就绪，安装 ' + app);
  simctl('terminate', udid, PKG);
  simctl('uninstall', udid, PKG);
  const inst = simctl('install', udid, app);
  if (!okSim(inst)) die('安装失败：' + (inst.stderr || inst.stdout || ''));
  const contR = simctl('get_app_container', udid, PKG, 'data');
  if (!okSim(contR)) die('无法获取应用数据容器：' + (contR.stderr || ''));
  const cont = String(contR.stdout || '').trim();
  const tmpDir = path.join(cont, 'tmp');
  fs.mkdirSync(tmpDir, { recursive: true });
  const zipIn = path.join(tmpDir, 'ekd5-smoke-data.zip');
  const fixIn = path.join(tmpDir, 'camp-save.json');
  const outIn = path.join(tmpDir, 'smoke-result.json');
  fs.copyFileSync(zip, zipIn);
  fs.copyFileSync(fixture, fixIn);
  fs.rmSync(outIn, { force: true });
  const logFile = path.join(os.tmpdir(), `ekd5-${label}-sim-${process.pid}.log`);
  const fd = fs.openSync(logFile, 'w');
  const child = spawn('xcrun', ['simctl', 'launch', '--console', udid, PKG], {
    stdio: ['ignore', fd, fd],
    env: { ...process.env,
      SIMCTL_CHILD_EKD5_SMOKE: '1',
      SIMCTL_CHILD_EKD5_IMPORT_ZIP: zipIn,
      SIMCTL_CHILD_EKD5_SMOKE_SAVE: fixIn,
      SIMCTL_CHILD_EKD5_SMOKE_OUT: outIn,
    },
  });
  let exited = false;
  child.on('close', () => { exited = true; });
  const deadline = Date.now() + timeoutSec * 1000;
  let result = null;
  while (Date.now() < deadline) {
    if (fs.existsSync(outIn)) {
      try { result = JSON.parse(fs.readFileSync(outIn, 'utf8')); } catch (_) {}
      if (result && typeof result.ok === 'boolean') break;
    }
    if (exited && !fs.existsSync(outIn)) break;
    await sleep(500);
  }
  let cleaned = false;
  const cleanup = (hard = false) => {
    if (cleaned) return;
    cleaned = true;
    try { if (!child.killed) child.kill('SIGTERM'); } catch (_) {}
    if (hard) { try { simctl('terminate', udid, PKG); } catch (_) {} }
    if (!keep) {
      try { simctl('terminate', udid, PKG); } catch (_) {}
      try { simctl('uninstall', udid, PKG); } catch (_) {}
      try { simctl('shutdown', udid); } catch (_) {}
      try { fs.rmSync(zipIn, { force: true }); fs.rmSync(fixIn, { force: true }); fs.rmSync(outIn, { force: true }); } catch (_) {}
    }
  };
  if (!result) {
    cleanup(true);
    failWithLog(`超时（${timeoutSec}s）未收到冒烟结果`, logFile);
  }
  let detail = {};
  try { detail = JSON.parse(result.detail || '{}'); } catch (_) {}
  const full = detail.full || {};
  const ok = result.ok === true && detail.wasm === true && detail.storeOk === true && detail.dataReady === true && Number(detail.nonblank) > 0 && full.ok === true && full.importOk === true && full.loadFixture === true && full.render === true && full.save === true && full.reload === true;
  if (!ok) {
    cleanup(true);
    console.error('--- smoke result ---\n' + JSON.stringify(result));
    failWithLog('冒烟判定未通过（要求导入资料 + 读档 + 渲染 + 存档 + 重读全部通过）', logFile);
  }
  log('PASS ' + JSON.stringify({ wasm: detail.wasm, dataReady: detail.dataReady, nonblank: detail.nonblank, storeOk: detail.storeOk, frames: detail.frames, full }));
  await sleep(300);
  cleanup(false);
  try { fs.rmSync(logFile, { force: true }); } catch (_) {}
}

main().catch((e) => die(e && e.stack || String(e)));
