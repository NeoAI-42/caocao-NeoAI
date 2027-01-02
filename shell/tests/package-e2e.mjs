#!/usr/bin/env node
// 打包后体积/布局无关的端到端测试（Web 资源或已运行的原生 WebView）。
// 用法（在 shell/ 下）：node tests/package-e2e.mjs --mode web [--root ../web]
//                          node tests/package-e2e.mjs --mode cdp --cdp http://127.0.0.1:9322
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { connectRawCDP } from './raw-cdp.mjs';
import { browserLaunchOptions } from './browser.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const args = {};
for (let i = 2; i < process.argv.length; i++) {
  const a = process.argv[i];
  if (a.startsWith('--')) { const k = a.slice(2); const v = process.argv[i + 1] && !process.argv[i + 1].startsWith('--') ? process.argv[++i] : '1'; args[k] = v; }
}
const mode = args.mode || 'web';
const label = args.label || mode;
const shotsDir = args.shots || '';
if (shotsDir) fs.mkdirSync(shotsDir, { recursive: true });
const fixture = fs.readFileSync(args.fixture || path.join(here, 'fixtures', 'camp-save.json'), 'utf8');
const timeoutMs = Number(args.timeout || 30000);
const t0 = Date.now();
const results = [];
let failed = null;
const log = (...a) => console.log(`[${label} ${((Date.now() - t0) / 1000).toFixed(1)}s]`, ...a);

const MIME = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.wasm': 'application/wasm', '.css': 'text/css; charset=utf-8', '.ttf': 'font/ttf', '.json': 'application/json', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg', '.png': 'image/png', '.webmanifest': 'application/manifest+json' };
async function serve(root, dataRoot) {
  const srv = http.createServer((req, res) => {
    const u = new URL(req.url, 'http://127.0.0.1');
    let rel = decodeURIComponent(u.pathname); if (rel === '/') rel = '/index.html';
    let file = path.join(root, rel);
    if (!fs.existsSync(file) && rel.startsWith('/data/') && dataRoot) file = path.join(dataRoot, rel.slice('/data/'.length));
    if (!file.startsWith(root) && !(dataRoot && file.startsWith(dataRoot))) { res.writeHead(404); res.end('not found'); return; }
    if (!fs.existsSync(file) || !fs.statSync(file).isFile()) { res.writeHead(404); res.end('not found'); return; }
    res.writeHead(200, { 'Content-Type': MIME[path.extname(file)] || 'application/octet-stream', 'Cache-Control': 'no-store' });
    fs.createReadStream(file).pipe(res);
  });
  await new Promise((ok) => srv.listen(0, '127.0.0.1', ok));
  return srv;
}
async function launchBrowser() {
  return chromium.launch(browserLaunchOptions());
}

let crcTable = null;
function crc32(buf) {
  if (!crcTable) {
    crcTable = new Uint32Array(256);
    for (let n = 0; n < 256; n++) {
      let c = n;
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
      crcTable[n] = c >>> 0;
    }
  }
  let crc = 0xffffffff;
  for (let i = 0; i < buf.length; i++) crc = crcTable[(crc ^ buf[i]) & 0xff] ^ (crc >>> 8);
  return (crc ^ 0xffffffff) >>> 0;
}
// 生成测试用未压缩 zip（store 方式），用于素材设置 E2E。
function makeTestZip(entries) {
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const e of entries) {
    const name = Buffer.from(e.name, 'utf8');
    const data = Buffer.from(e.data);
    const crc = crc32(data);
    const lh = Buffer.alloc(30);
    lh.writeUInt32LE(0x04034b50, 0);
    lh.writeUInt16LE(20, 4);
    lh.writeUInt16LE(0x800, 6);
    lh.writeUInt16LE(0, 8);
    lh.writeUInt16LE(0, 10);
    lh.writeUInt16LE(0, 12);
    lh.writeUInt32LE(crc, 14);
    lh.writeUInt32LE(data.length, 18);
    lh.writeUInt32LE(data.length, 22);
    lh.writeUInt16LE(name.length, 26);
    lh.writeUInt16LE(0, 28);
    const ch = Buffer.alloc(46);
    ch.writeUInt32LE(0x02014b50, 0);
    ch.writeUInt16LE(20, 4);
    ch.writeUInt16LE(20, 6);
    ch.writeUInt16LE(0x800, 8);
    ch.writeUInt16LE(0, 10);
    ch.writeUInt16LE(0, 12);
    ch.writeUInt16LE(0, 14);
    ch.writeUInt32LE(crc, 16);
    ch.writeUInt32LE(data.length, 20);
    ch.writeUInt32LE(data.length, 24);
    ch.writeUInt16LE(name.length, 28);
    ch.writeUInt16LE(0, 30);
    ch.writeUInt16LE(0, 32);
    ch.writeUInt16LE(0, 34);
    ch.writeUInt16LE(0, 36);
    ch.writeUInt32LE(0, 38);
    ch.writeUInt32LE(offset, 42);
    locals.push(lh, name, data);
    centrals.push(ch, name);
    offset += lh.length + name.length + data.length;
  }
  const cd = Buffer.concat(centrals);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(cd.length, 12);
  eocd.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, cd, eocd]);
}

async function main() {
  let browser = null, server = null, page = null, navStart;
  const startupRequests = [];
  if (mode === 'web') {
    const root = path.resolve(args.root || path.join(here, '..', 'dist'));
    server = await serve(root, args.data ? path.resolve(args.data) : path.resolve(here, '..', '..', 'data'));
    browser = await launchBrowser();
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    page = await ctx.newPage();
    page.on('pageerror', (e) => { if (!failed) log('pageerror:', String(e)); });
    page.on('request', request => {
      const url = new URL(request.url());
      if (url.pathname.startsWith('/data/')) startupRequests.push(url.pathname);
    });
    // 只计量提交单帧的同步耗时，排除浏览器调度与刷新频率。
    await page.addInitScript(() => {
      window.frameTimes = [];
      const raf = window.requestAnimationFrame;
      const put = CanvasRenderingContext2D.prototype.putImageData;
      let begin, painted;
      window.requestAnimationFrame = fn => raf(time => {
        begin = performance.now();
        painted = false;
        fn(time);
        if (painted) window.frameTimes.push(performance.now() - begin);
      });
      CanvasRenderingContext2D.prototype.putImageData = function (...args) {
        if (this.canvas.id === 'screen') painted = true;
        return put.apply(this, args);
      };
    });
    navStart = Date.now();
    await page.goto('http://127.0.0.1:' + server.address().port + '/index.html', { waitUntil: 'load', timeout: timeoutMs });
  } else if (mode === 'raw') {
    const raw = await connectRawCDP(args.cdp);
    browser = raw.browser;
    page = raw.page;
  } else {
    browser = await chromium.connectOverCDP(args.cdp || 'http://127.0.0.1:9222');
    const pages = browser.contexts().flatMap((c) => c.pages());
    for (const p of pages) {
      try { if (await p.evaluate(() => !!document.getElementById('screen'))) { page = p; break; } } catch (_) {}
    }
    if (!page) throw new Error('CDP 页面里没有找到 #screen（应用是否已启动？）');
  }
  const errors = [];
  let nativeDialogs = 0;
  page.on('dialog', async (d) => { nativeDialogs++; try { await d.dismiss(); } catch (_) {} });
  page.on('pageerror', (e) => errors.push(String(e)));
  const shot = async (name) => { if (shotsDir) { try { await page.screenshot({ path: path.join(shotsDir, name + '.png') }); } catch (_) {} } };
  const ev = (fn, arg) => page.evaluate(fn, arg);
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  async function sig() {
    return page.evaluate(() => {
      const c = document.getElementById('screen'); if (!c) return null;
      const g = c.getContext('2d'); const W = 32, H = 24; const out = [];
      const im = g.getImageData(0, 0, c.width, c.height).data, cw = c.width, ch = c.height;
      for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) {
        const i = ((Math.min(ch - 1, Math.floor((y + .5) * ch / H))) * cw + Math.min(cw - 1, Math.floor((x + .5) * cw / W))) * 4;
        out.push(im[i] + im[i + 1] + im[i + 2]);
      }
      return out;
    });
  }
  const mean = (a) => a && a.length ? a.reduce((s, v) => s + v, 0) / a.length / 3 : 0;
  const diff = (a, b) => a.reduce((s, v, i) => s + Math.abs(v - b[i]), 0) / a.length;
  async function waitFor(pred, timeout = 8000, ms = 120) {
    const end = Date.now() + timeout; let last;
    while (Date.now() < end) { try { last = await pred(); if (last) return last; } catch (_) {} await sleep(ms); }
    return null;
  }
  async function slotVisible() { return page.evaluate(() => { const el = document.getElementById('slots'); return !!el && getComputedStyle(el).display !== 'none'; }); }
  async function slotsDisplay() { return page.evaluate(() => { const el = document.getElementById('slots'); return !!el && getComputedStyle(el).display !== 'none'; }); }
  async function reloadApp() {
    try { await page.reload({ waitUntil: 'load', timeout: 15000 }); }
    catch (_) { await ev(() => location.reload()).catch(() => {}); await sleep(800); }
  }
  async function clickSlot(n) {
    return page.evaluate((n) => {
      const b = [...document.querySelectorAll('#slotList .slot')].find((el) => { const x = el.querySelector('b'); return x && x.textContent.trim() === String(n); });
      if (!b) return false; b.click(); return true;
    }, n);
  }
  async function clickCanvas(fx = 0.5, fy = 0.5) {
    const point = await ev(([x,y]) => {
      const c = document.getElementById('screen');
      const r = c.getBoundingClientRect();
      if (document.body.matches('.rotcw')) return [r.right - y * r.width, r.top + x * r.height];
      if (document.body.matches('.rotccw')) return [r.left + y * r.width, r.bottom - x * r.height];
      return [r.left + x * r.width, r.top + y * r.height];
    }, [fx,fy]);
    await page.mouse.click(...point);
  }
  async function step(name, fn) {
    const s = Date.now();
    try { const detail = await fn(); const ms = Date.now() - s; results.push({ name, ok: true, ms, detail }); log('PASS', name, ms + 'ms', detail ? JSON.stringify(detail).slice(0, 220) : ''); return true; }
    catch (e) { const ms = Date.now() - s; const msg = e && e.message ? e.message : String(e); results.push({ name, ok: false, ms, error: msg }); log('FAIL', name, ms + 'ms', msg); failed = msg; return false; }
  }
  const need = (cond, msg) => { if (!cond) throw new Error(msg); };
  const domClick = async (sel, pg = page) => { if (mode === "web") return pg.locator(sel).click(); const ok = await pg.evaluate((s) => { const e = document.querySelector(s); if (!e) return false; e.click(); return true; }, sel); if (!ok) throw new Error('找不到可点击元素: ' + sel); };
  const waitLoaded = async () => { const ok = await waitFor(async () => await ev(() => (document.getElementById('status')?.textContent || '').trim() === ''), 12000); need(ok, '资源预载未完成'); };
  async function checkSndMark(tag) {
    const m = await ev(() => {
      const el = document.getElementById('sndMark');
      const panel = document.getElementById('sndPanel');
      if (!el || !panel) return { missing: true, bgMark: !!document.getElementById('bgMark') };
      const cs = getComputedStyle(el), ps = getComputedStyle(panel), r = el.getBoundingClientRect(), pr = panel.getBoundingClientRect();
      const hitEl = (x, y) => document.elementFromPoint(x, y);
      const blockers = [...panel.querySelectorAll('button, input, select, a, .slot, .tog, .ioItem')].filter(b => {
        if (!b.offsetWidth || !b.offsetHeight) return false;
        const bs = getComputedStyle(b);
        if (bs.visibility === 'hidden' || bs.display === 'none') return false;
        const br = b.getBoundingClientRect();
        return !(br.right <= r.left || br.left >= r.right || br.bottom <= r.top || br.top >= r.bottom);
      }).map(b => b.id || (b.textContent || '').trim().slice(0, 20));
      const hc = hitEl(r.left + r.width / 2, r.top + r.height / 2);
      return {
        text: (el.textContent || '').trim(), display: cs.display, visibility: cs.visibility, opacity: parseFloat(cs.opacity),
        color: cs.color, fontFamily: cs.fontFamily, panelColor: ps.color, panelFontFamily: ps.fontFamily, fontSize: parseFloat(cs.fontSize), pointerEvents: cs.pointerEvents, position: cs.position,
        rect: { left: r.left, top: r.top, right: r.right, bottom: r.bottom, width: r.width, height: r.height },
        panelRect: { left: pr.left, top: pr.top, right: pr.right, bottom: pr.bottom, width: pr.width, height: pr.height },
        overlayDisplay: getComputedStyle(document.getElementById('sndOverlay')).display,
        blockers, hitCenter: hc ? (hc.id || hc.tagName) : null, bgMark: !!document.getElementById('bgMark'),
      };
    });
    need(!m.missing, tag + ' 缺少设置面板角标 #sndMark');
    need(!m.bgMark, tag + ' 仍存在全局背景水印 #bgMark');
    need(/^Neo-v[0-9A-Za-z][0-9A-Za-z.-]*$/.test(m.text), tag + ' 角标文字为空或格式异常: ' + JSON.stringify(m.text));
    need(m.overlayDisplay !== 'none' && m.display !== 'none' && m.visibility === 'visible' && m.opacity > 0.2, tag + ' 设置角标不可见 ' + JSON.stringify({ overlay: m.overlayDisplay, display: m.display, visibility: m.visibility, opacity: m.opacity }));
    need(m.color === m.panelColor, tag + ' 角标颜色与设置面板文字不一致: ' + JSON.stringify({ mark: m.color, panel: m.panelColor }));
    need(m.fontFamily === m.panelFontFamily, tag + ' 角标字体与设置面板不一致: ' + JSON.stringify({ mark: m.fontFamily, panel: m.panelFontFamily }));
    need(m.fontSize >= 9 && m.fontSize <= 14, tag + ' 角标字号异常: ' + m.fontSize);
    need(m.pointerEvents === 'none', tag + ' 角标应 pointer-events:none');
    need(m.position === 'absolute', tag + ' 角标应绝对定位在设置面板内');
    need(m.rect.width > 20 && m.rect.height >= 8, tag + ' 角标尺寸异常 ' + JSON.stringify(m.rect));
    need(m.rect.left >= m.panelRect.left - 1 && m.rect.top >= m.panelRect.top - 1 && m.rect.right <= m.panelRect.right + 1 && m.rect.bottom <= m.panelRect.bottom + 1, tag + ' 角标超出设置面板 ' + JSON.stringify({ rect: m.rect, panel: m.panelRect }));
    need(m.panelRect.right - m.rect.right <= 24 && m.panelRect.bottom - m.rect.bottom <= 16, tag + ' 角标不在设置面板右下角 ' + JSON.stringify({ rightGap: m.panelRect.right - m.rect.right, bottomGap: m.panelRect.bottom - m.rect.bottom }));
    need(m.rect.left >= m.panelRect.left + m.panelRect.width / 2 && m.rect.top >= m.panelRect.top + m.panelRect.height / 2, tag + ' 角标不在设置面板右下区域');
    need(m.hitCenter !== 'sndMark', tag + ' 角标拦截了点击');
    need(m.blockers.length === 0, tag + ' 角标遮挡了设置项/按钮: ' + m.blockers.join(','));
    return { text: m.text, rightGap: +(m.panelRect.right - m.rect.right).toFixed(1), bottomGap: +(m.panelRect.bottom - m.rect.bottom).toFixed(1), fontSize: m.fontSize, color: m.color, fontFamily: m.fontFamily };
  }
  async function sndMarkClosed() {
    return ev(() => {
      const el = document.getElementById('sndMark');
      const r = el ? el.getBoundingClientRect() : null;
      const ov = document.getElementById('sndOverlay');
      return { overlayDisplay: ov ? getComputedStyle(ov).display : 'missing', width: r ? r.width : 0, height: r ? r.height : 0, bgMark: !!document.getElementById('bgMark') };
    });
  }
  async function setSafeViewport(width, height, padding) {
    await page.setViewportSize({ width, height });
    await ev((p) => { document.getElementById('safeProbe').style.padding = p; window.dispatchEvent(new Event('resize')); }, padding);
    await sleep(300);
  }

  if (mode === 'web') await step('T0 封面可交互耗时与启动 HD 资源量', async () => {
    const cover = await waitFor(async () => await ev(() => {
      const button = document.getElementById('coverStart');
      const art = document.getElementById('coverArt');
      return button && !button.disabled && !button.closest('[hidden]') && art.getContext('2d').getImageData(0, 0, 1, 1).data[3] === 255;
    }), 30000);
    need(cover, '封面在 30s 内未出现');
    const coverMs = Date.now() - navStart;
    const net = await page.evaluate(() => {
      const es = performance.getEntriesByType('resource');
      const hd = es.filter((e) => /\/hd\//.test(e.name));
      const data = es.filter((e) => /\/data\//.test(e.name));
      const size = (a) => a.reduce((s, e) => s + (e.transferSize || e.encodedBodySize || 0), 0);
      return { hdCount: hd.length, hdBytes: size(hd), dataCount: data.length, dataBytes: size(data), totalCount: es.length };
    });
    need(coverMs < 30000, `封面加载过慢：${coverMs}ms`);
    need(net.hdCount === 0 && !startupRequests.some(path => path.includes('/hd/')), '封面提前请求了高清资源');
    const preload = await waitFor(() => ev(() => {
      const files = performance.getEntriesByType('resource').filter(e => e.name.includes('/data/'));
      if (!files.some(e => e.name.includes('/MMAP.E5')) || files.length < 13) return null;
      return { preloadMs: Math.round(Math.max(...files.map(e => e.responseEnd))), count: files.length,
        bytes: files.reduce((sum, e) => sum + e.encodedBodySize, 0) };
    }), 30000);
    need(preload && preload.preloadMs < 30000, '首场景预载超时');
    need(startupRequests.length <= 15 && preload.bytes < 30 * 1024 * 1024, '预载量异常 ' + JSON.stringify(preload));
    need(!startupRequests.some(path => /\/(?:MCALL|[RS]_(?!00))/.test(path)), '预载了后续剧本或策略演出');
    return { coverMs, ...net, ...preload };
  });
  if (failed) throw new Error(failed);

  if (mode === 'web') await step('T0b 画面贴边基线：横屏上下贴边、竖屏左右贴边', async () => {
    const out = {};
    const checkCover = async () => {
      need(await ev(() => {
        const stage = document.getElementById('stage').getBoundingClientRect();
        const p = getComputedStyle(document.getElementById('safeProbe'));
        return [...document.querySelectorAll('#cover button')].every(button => {
          const r = button.getBoundingClientRect();
          return r.left >= stage.left && r.right <= stage.right && r.top >= stage.top && r.bottom <= stage.bottom &&
            r.left >= parseFloat(p.paddingLeft) && r.right <= innerWidth - parseFloat(p.paddingRight) &&
            r.top >= parseFloat(p.paddingTop) && r.bottom <= innerHeight - parseFloat(p.paddingBottom) &&
            button.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
        });
      }), '封面按钮超出安全区域');
    };
    await ev(() => document.getElementById('safeProbe').style.padding = '0px 44px 21px 32px');
    await page.setViewportSize({ width: 844, height: 390 }); await sleep(250);
    out.landscape = await ev(() => {
      const r = document.getElementById('stage').getBoundingClientRect();
      return { top: +r.top.toFixed(1), bottom: +r.bottom.toFixed(1), h: innerHeight, left: +r.left.toFixed(1), right: +r.right.toFixed(1), w: innerWidth };
    });
    need(out.landscape.top <= 1 && out.landscape.bottom >= out.landscape.h - 1, '横屏画面没有上下贴边: ' + JSON.stringify(out.landscape));
    await canvasFillsStage('横屏舞台边缘');
    await checkCover();
    await ev(() => document.getElementById('safeProbe').style.padding = '47px 0px 34px 0px');
    await page.setViewportSize({ width: 390, height: 844 }); await sleep(250);
    out.logicalPortrait = await ev(() => {
      const r = document.getElementById('stage').getBoundingClientRect();
      return { top: +r.top.toFixed(1), bottom: +r.bottom.toFixed(1), h: innerHeight, left: +r.left.toFixed(1), right: +r.right.toFixed(1), w: innerWidth };
    });
    // 竖屏（物理竖屏）：应用就是竖屏布局，左右必须贴边。
    need(out.logicalPortrait.left <= 1 && out.logicalPortrait.right >= out.logicalPortrait.w - 1, '竖屏画面没有左右贴边: ' + JSON.stringify(out.logicalPortrait));
    await canvasFillsStage('竖屏舞台边缘');
    await checkCover();
    await ev(() => document.getElementById('safeProbe').style.padding = '');
    await page.setViewportSize({ width: 1280, height: 800 }); await sleep(150);
    return out;
  });
  if (failed) throw new Error(failed);

  // 分区采样避免仅有文字或按钮时误判为背景正常。坐标使用原版逻辑像素。
  async function canvasFillsStage(tag = '舞台边缘') {
    const ok = await ev(() => {
      const c = document.getElementById('screen'), s = document.getElementById('stage');
      if (!c || !s || document.getElementById('backdrop')) return false;
      const cr = c.getBoundingClientRect(), sr = s.getBoundingClientRect();
      return cr.left <= sr.left + 1 && cr.right >= sr.right - 1 &&
        cr.top <= sr.top + 1 && cr.bottom >= sr.bottom - 1 &&
        sr.width > 0 && sr.height > 0;
    });
    need(ok, tag + '存在非游戏画面填充（screen 没有覆盖 stage 或仍有 backdrop）');
    return ok;
  }
  async function background(name, regions, id = 'screen', minColors = 8) {
    const samples = await ev(({ regions, id }) => {
      const c = document.getElementById(id);
      const scale = c.width / 640;
      const ctx = c.getContext('2d');
      return regions.map(([x, y, w, h]) => {
        const data = ctx.getImageData(x * scale, y * scale, w * scale, h * scale).data;
        const colors = new Set();
        let lit = 0, total = 0;
        for (let i = 0; i < data.length; i += 4 * 7) {
          const r = data[i], g = data[i + 1], b = data[i + 2];
          if (data[i + 3] === 255 && r + g + b > 24) lit++;
          colors.add((r << 16) | (g << 8) | b);
          total++;
        }
        return { lit: Math.round(lit * 100 / total), colors: colors.size };
      });
    }, { regions, id });
    need(samples.every(s => s.lit > 75 && s.colors >= minColors), name + ' 背景缺失 ' + JSON.stringify(samples));
    return samples;
  }

  let titleSig = null;
  await step('T1 启动与渲染：封面主菜单、默认左右操作区可见', async () => {
    const ready = await waitFor(async () => await ev(() => { const h = window.EKD5_HOST; const c = document.getElementById('screen'); return !!(h && h.dataReady && c && c.width > 0 && document.getElementById('bar')); }), 20000);
    need(ready, '应用未进入可用状态（dataReady/画布/外壳缺失）');
    const brand = await ev(() => ({ title: document.title, apple: (document.querySelector('meta[name="apple-mobile-web-app-title"]') || {}).content || '', metaVer: (document.querySelector('meta[name="app-version"]') || {}).content || '', bgMark: !!document.getElementById('bgMark') }));
    need(brand.title === '曹操传原版-高清重置' && brand.apple === '曹操传原版-高清重置', '页面标题未更新: ' + JSON.stringify(brand));
    need(brand.metaVer && !brand.bgMark, '版本号缺失或仍有全局背景水印: ' + JSON.stringify(brand));
    if (await slotsDisplay()) {
      const closedByBtn = await page.evaluate(() => { const b = [...document.querySelectorAll('#slotExtra .slot, #slotExtra button')].find((el) => (el.textContent || '').includes('从头开始')); if (!b) return false; b.click(); return true; });
      if (!closedByBtn) await page.keyboard.press('Escape');
      await waitFor(async () => (await slotsDisplay()) === false, 2000);
    }
    for (const id of ['fast', 'menu', 'save', 'load', 'map', 'snd', 'cancel', 'guide']) {
      const ok = await ev((id) => { const b = document.getElementById(id); if (!b) return false; const r = b.getBoundingClientRect(); return r.width > 0 && r.height > 0; }, id);
      need(ok, '按钮不可见或尺寸为 0: #' + id);
    }
    const coverOk = await waitFor(async () => await ev(() => {
      const c = document.getElementById('cover'); if (!c || c.hidden || getComputedStyle(c).display === 'none') return null;
      const art = document.getElementById('coverArt'); if (!art || art.width <= 0) return null;
      const g = art.getContext('2d'); const d = g.getImageData(0, 0, art.width, art.height).data;
      let sum = 0, cnt = 0; for (let i = 0; i < d.length; i += 4 * 37) { sum += d[i] + d[i+1] + d[i+2]; cnt++; }
      const vis = (id) => { const e = document.getElementById(id); if (!e) return false; const cs = getComputedStyle(e); const r = e.getBoundingClientRect(); return cs.visibility !== 'hidden' && cs.display !== 'none' && r.width > 0 && r.height > 0; };
      return (sum / cnt > 5 && vis('fame') && vis('bar') && vis('cover')) ? { artMean: +(sum / cnt / 3).toFixed(1), inStage: c.parentElement && c.parentElement.id === 'stage' } : null;
    }), 15000);
    need(coverOk, '封面主菜单未显示，或默认左右操作区/标题画面缺失');
    if (mode === 'web') await background('封面', [[0,0,100,100], [0,300,160,95], [480,300,150,95]], 'coverArt');
    await shot('01-cover');
    return coverOk;
  });
  if (failed) throw new Error(failed);

  await step('T1b 首页按钮：烽烟再起/沙场点兵/马放南山可响应', async () => {
    await waitLoaded();
    await domClick('#coverLoad');
    let open = await waitFor(async () => await ev(() => { const e = document.getElementById('slots'); return e && getComputedStyle(e).display !== 'none'; }), 2000);
    need(open, '烽烟再起没有打开读档窗口');
    await ev(() => { const b = [...document.querySelectorAll('#slotExtra button')].find((x) => (x.textContent || '').includes('关闭')); if (b) b.click(); });
    need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('slots')).display === 'none'), 2000), '读档窗口未关闭');
    await domClick('#coverSettings');
    open = await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('sndOverlay')).display !== 'none'), 2000);
    need(open, '沙场点兵没有打开设置面板');
    await domClick('#sndClose');
    need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('sndOverlay')).display === 'none'), 2000), '设置面板未关闭');
    await domClick('#coverExit');
    open = await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('exitOverlay')).display !== 'none'), 2000);
    need(open, '马放南山没有打开退出确认弹窗');
    await domClick('#exitCancel');
    need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('exitOverlay')).display === 'none'), 2000), '退出确认取消后未关闭');
    await domClick('#coverExit');
    await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('exitOverlay')).display !== 'none'), 2000);
    await page.keyboard.press('Escape');
    need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('exitOverlay')).display === 'none'), 2000), '退出确认 Esc 未关闭');
    need(nativeDialogs === 0, '首页按钮仍触发浏览器原生确认框');
    return { load: true, settings: true, exit: true };
  });
  if (failed) throw new Error(failed);

  if (mode === 'web') await step('T1e 攻略浮层：关闭后旋转屏幕不再自动重新打开', async () => {
    await domClick('#guide');
    const opened = await waitFor(async () => await ev(() => { const r = document.getElementById('ekd5GuideRoot'); return !!r && getComputedStyle(r).display !== 'none'; }), 5000);
    need(opened, '点击攻略按钮未打开攻略浮层');
    const growthTab = await ev(() => { const r = document.getElementById('ekd5GuideRoot'); const sh = r && r.shadowRoot; const b = sh && sh.querySelector('#tabs button[data-tab="growth"]'); if (!b) return false; b.click(); return true; });
    need(growthTab, '攻略浮层找不到成长页签');
    const growthSubtabs = await waitFor(async () => await ev(() => { const r = document.getElementById('ekd5GuideRoot'); const sh = r && r.shadowRoot; const bs = [...sh.querySelectorAll('#view button[data-growth-tab]')]; return bs.length ? bs.map((b) => b.textContent.trim()) : null; }), 5000);
    need(growthSubtabs.includes('炼果模式') && growthSubtabs.includes('功勋模式'), '攻略成长页缺少炼果/功勋子页签: ' + JSON.stringify(growthSubtabs));
    const fruitGuide = await waitFor(async () => await ev(() => { const r = document.getElementById('ekd5GuideRoot'); const sh = r && r.shadowRoot; const v = sh && sh.getElementById('view'); return !!(v && v.textContent.includes('五维与能力档') && v.textContent.includes('炼果与能力成长')); }), 5000);
    need(fruitGuide, '攻略炼果子页缺少原版成长说明');
    const meritSubTab = await ev(() => { const r = document.getElementById('ekd5GuideRoot'); const sh = r && r.shadowRoot; const b = sh && sh.querySelector('#view button[data-growth-tab="merit"]'); if (!b) return false; b.click(); return true; });
    need(meritSubTab, '攻略成长页找不到功勋模式子页签');
    const meritGuide = await waitFor(async () => await ev(() => { const r = document.getElementById('ekd5GuideRoot'); const sh = r && r.shadowRoot; const v = sh && sh.getElementById('view'); return !!(v && v.textContent.includes('不是原版能力') && v.textContent.includes('怎么开') && v.textContent.includes('怎么加') && v.textContent.includes('在哪用') && v.textContent.includes('详细规则')); }), 5000);
    need(meritGuide, '攻略功勋子页缺少新手速览或非原版说明');
    const trainerTab = await ev(() => { const r = document.getElementById('ekd5GuideRoot'); const sh = r && r.shadowRoot; const b = sh && sh.querySelector('#tabs button[data-tab="trainer"]'); if (!b) return false; b.click(); return true; });
    need(trainerTab, '攻略浮层找不到金手指页签');
    const trainerGuide = await waitFor(async () => await ev(() => { const r = document.getElementById('ekd5GuideRoot'); const sh = r && r.shadowRoot; const v = sh && sh.getElementById('view'); return !!(v && v.textContent.includes('设置') && v.textContent.includes('确认打开') && v.textContent.includes('能改什么') && v.textContent.includes('怎么打开')); }), 5000);
    need(trainerGuide, '攻略金手指页缺少入口或用法说明');
    const closed = await ev(() => { const r = document.getElementById('ekd5GuideRoot'); const sh = r && r.shadowRoot; const b = sh && sh.getElementById('gClose'); if (!b) return false; b.click(); return true; });
    need(closed, '找不到攻略浮层关闭按钮');
    need(await waitFor(async () => await ev(() => { const r = document.getElementById('ekd5GuideRoot'); return !r || getComputedStyle(r).display === 'none'; }), 3000), '攻略浮层未关闭');
    // 模拟安卓旋转屏幕：视口宽高互换后再触发 resize/orientationchange/ekd5-safearea
    const vp = page.viewportSize();
    await page.setViewportSize({ width: vp.height, height: vp.width });
    await ev(() => { window.dispatchEvent(new Event('resize')); window.dispatchEvent(new Event('orientationchange')); window.dispatchEvent(new Event('ekd5-safearea')); });
    await sleep(450);
    const reopened = await ev(() => { const r = document.getElementById('ekd5GuideRoot'); return !!r && getComputedStyle(r).display !== 'none'; });
    await page.setViewportSize({ width: vp.width, height: vp.height });
    await sleep(300);
    need(!reopened, '关闭攻略后旋转屏幕，攻略浮层又自动打开了');
    return { opened: true, closed: true, stayedClosed: true };
  });
  if (mode === 'web') await step('T1d 设置面板版本角标：仅设置打开时可见且不挡控件', async () => {
    const closedBefore = await sndMarkClosed();
    need(closedBefore.overlayDisplay === 'none' && closedBefore.width === 0 && closedBefore.height === 0, '未打开设置时角标不应可见: ' + JSON.stringify(closedBefore));
    need(!closedBefore.bgMark, '仍存在全局背景水印 #bgMark');
    const cases = [
      { tag: '手机横屏设置 844×390', width: 844, height: 390, padding: '0px 44px 21px 32px' },
      { tag: '手机竖屏设置 390×844', width: 390, height: 844, padding: '47px 0px 34px 0px' },
      { tag: '桌面设置 1280×800', width: 1280, height: 800, padding: '' },
    ];
    const out = {};
    for (const c of cases) {
      await setSafeViewport(c.width, c.height, c.padding);
      await domClick('#coverSettings');
      need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('sndOverlay')).display !== 'none'), 2000), c.tag + ' 设置面板未打开');
      out[c.tag] = await checkSndMark(c.tag);
      await domClick('#sndClose');
      need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('sndOverlay')).display === 'none'), 2000), c.tag + ' 设置面板未关闭');
      const closedAfter = await sndMarkClosed();
      need(closedAfter.overlayDisplay === 'none' && closedAfter.width === 0 && closedAfter.height === 0, c.tag + ' 关闭设置后角标仍可见: ' + JSON.stringify(closedAfter));
      need(!closedAfter.bgMark, c.tag + ' 仍有全局背景水印 #bgMark');
    }
    await ev(() => { document.getElementById('safeProbe').style.padding = ''; });
    await page.setViewportSize({ width: 1280, height: 800 }); await sleep(150);
    await ev(() => window.dispatchEvent(new Event('resize')));
    return out;
  });
  if (failed) throw new Error(failed);

+  await step('T1c 默认声音设置：新会话音量 25%、与其他应用混音关', async () => {
    // 先清掉音量和混音的存储并重载，保证默认值测试不依赖既有 localStorage 状态
    const cleared = await ev(async () => {
      const h = window.EKD5_HOST;
      if (!h || !h.store) return false;
      h.store.del('ekd5-vol'); h.store.del('ekd5-mix');
      await Promise.resolve(h.store.flush && h.store.flush());
      return h.store.get('ekd5-vol') === null && h.store.get('ekd5-mix') === null;
    });
    need(cleared, '清理音量/混音本地存储失败');
    await reloadApp();
    need(await waitFor(async () => await ev(() => { const h = window.EKD5_HOST; return !!(h && h.dataReady && document.getElementById('cover') && !document.getElementById('cover').hidden); }), 20000), '清理存储后重载未回到封面');
    await waitLoaded();
    const openSettings = async () => {
      await domClick('#coverSettings');
      need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('sndOverlay')).display !== 'none'), 2000), '设置面板没有打开');
      await ev(() => document.getElementById('sndTab-sound').click());
    };
    const closeSettings = async () => {
      await domClick('#sndClose');
      need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('sndOverlay')).display === 'none'), 2000), '设置面板未关闭');
    };
    const readSound = async () => ev(() => {
      const row = (id) => document.querySelector('[data-setting="' + id + '"]');
      const btn = (id, val) => row(id)?.querySelector('button[data-value="' + val + '"]');
      const pressedValues = (id) => [...(row(id)?.querySelectorAll('button[data-value]') || [])].filter((b) => b.getAttribute('aria-pressed') === 'true').map((b) => b.getAttribute('data-value'));
      return {
        vol25: { value: btn('sndVol', '0.25')?.getAttribute('data-value') ?? null, pressed: btn('sndVol', '0.25')?.getAttribute('aria-pressed') ?? null, text: btn('sndVol', '0.25')?.textContent ?? null },
        vol50: { value: btn('sndVol', '0.5')?.getAttribute('data-value') ?? null, pressed: btn('sndVol', '0.5')?.getAttribute('aria-pressed') ?? null },
        mix0: { value: btn('sndMix', '0')?.getAttribute('data-value') ?? null, pressed: btn('sndMix', '0')?.getAttribute('aria-pressed') ?? null, text: btn('sndMix', '0')?.textContent ?? null },
        mix1: { value: btn('sndMix', '1')?.getAttribute('data-value') ?? null, pressed: btn('sndMix', '1')?.getAttribute('aria-pressed') ?? null },
        volPressed: pressedValues('sndVol'),
        mixPressed: pressedValues('sndMix'),
        volLabel: row('sndVol')?.querySelector('.sndLabel')?.textContent ?? null,
      };
    });
    await openSettings();
    const def = await readSound();
    need(def.vol25.value === '0.25' && def.vol25.pressed === 'true' && def.vol25.text === '25%' &&
      def.volPressed.length === 1 && def.volPressed[0] === '0.25' && def.volLabel === '音量',
      '默认音量不是 25%：' + JSON.stringify(def));
    need(def.mix0.value === '0' && def.mix0.pressed === 'true' && def.mix0.text === '关' &&
      def.mixPressed.length === 1 && def.mixPressed[0] === '0',
      '默认混音不是关：' + JSON.stringify(def));
    // 切换到 50% / 混音开，确认写入存储并持久化
    await ev(() => document.querySelector('[data-setting="sndVol"] button[data-value="0.5"]')?.click());
    await ev(() => document.querySelector('[data-setting="sndMix"] button[data-value="1"]')?.click());
    const storedOn = await ev(() => ({ vol: window.EKD5_HOST.store.get('ekd5-vol'), mix: window.EKD5_HOST.store.get('ekd5-mix') }));
    need(storedOn.vol === '0.5' && storedOn.mix === '1', '音量/混音切换未写入存储：' + JSON.stringify(storedOn));
    const changed = await readSound();
    need(changed.vol50.pressed === 'true' && changed.mix1.pressed === 'true', '音量/混音切换后界面未更新：' + JSON.stringify(changed));
    // 重载确认显式存储值继续被尊重
    await reloadApp();
    need(await waitFor(async () => await ev(() => { const h = window.EKD5_HOST; return !!(h && h.dataReady && document.getElementById('cover') && !document.getElementById('cover').hidden); }), 20000), '设置持久化重载后未回到封面');
    await waitLoaded();
    await openSettings();
    const persisted = await readSound();
    need(persisted.vol50.pressed === 'true' && persisted.mix1.pressed === 'true', '重载后音量/混音设置未持久化：' + JSON.stringify(persisted));
    // 切回默认 25% / 混音关
    await ev(() => document.querySelector('[data-setting="sndVol"] button[data-value="0.25"]')?.click());
    await ev(() => document.querySelector('[data-setting="sndMix"] button[data-value="0"]')?.click());
    const storedOff = await ev(() => ({ vol: window.EKD5_HOST.store.get('ekd5-vol'), mix: window.EKD5_HOST.store.get('ekd5-mix') }));
    need(storedOff.vol === '0.25' && storedOff.mix === '0', '音量/混音切回默认未写入存储：' + JSON.stringify(storedOff));
    const restored = await readSound();
    need(restored.vol25.pressed === 'true' && restored.mix0.pressed === 'true', '音量/混音切回默认后界面未更新：' + JSON.stringify(restored));
    await closeSettings();
    return { defaultVol: def.vol25.text, defaultMix: def.mix0.text, persisted: storedOn, restored: storedOff };
  });
  if (failed) throw new Error(failed);


  await step('T2 交互：点击开始游戏进入画面、输入响应、设置可开关', async () => {
    if (mode === 'web') {
      await page.locator('#coverSettings').click();
      await page.locator('#sndTab-play').click();
      await page.locator('[data-setting="autoDialog"] button[data-value="off"]').click();
      await page.locator('#sndClose').click();
    }
    await domClick('#coverStart');
    const entered = await waitFor(async () => await ev(() => document.getElementById('cover').hidden), 4000);
    need(entered, '点击刀兵初现没有隐藏封面');
    titleSig = await waitFor(async () => { const s = await sig(); return s && mean(s) > 20 ? s : null; }, 12000);
    need(titleSig, '开始游戏后首屏为空白');
    let moved = false;
    const acts = [
      async () => { await clickCanvas(0.5, 0.5); },
      async () => { await page.keyboard.press('Enter'); },
      async () => { await page.keyboard.press('ArrowRight'); },
      async () => { await page.keyboard.press('ArrowDown'); },
    ];
    for (let round = 0; round < 5 && !moved; round++) {
      for (const act of acts) {
        const before = await sig();
        await act(); await sleep(260);
        const after = await sig();
        if (after && (diff(before, after) > 1.5 || diff(titleSig, after) > 4)) { moved = true; break; }
      }
    }
    need(moved, '开始游戏后点击/按键没有响应');
    await domClick('#snd');
    const opened = await waitFor(async () => await ev(() => { const el = document.getElementById('sndOverlay'); return el && getComputedStyle(el).display !== 'none'; }), 2000);
    need(opened, '设置按钮点击后设置面板没有打开');
    await checkSndMark('游戏内设置');
    await domClick('#sndClose');
    const closed = await waitFor(async () => await ev(() => { const el = document.getElementById('sndOverlay'); return el && getComputedStyle(el).display === 'none'; }), 2000);
    need(closed, '设置面板没有关闭');
    await shot('02-interact');
    return { clickChanged: true, inputChanged: moved, settingsToggle: true };
  });
  if (failed) throw new Error(failed);

  if (mode === 'web') await step('T2c 剧情有效区、舞台背景和单帧耗时', async () => {
    const story = await waitFor(() => ev(() => {
      const c = document.getElementById('screen'), stage = document.getElementById('stage');
      if (!c.classList.contains('story') || !document.getElementById('fast')) return null;
      const r = c.getBoundingClientRect(), s = stage.getBoundingClientRect();
      const edge = y => {
        const d = c.getContext('2d').getImageData(0, Math.floor(y * c.height / 480), c.width, 1).data;
        return d.reduce((sum, v, i) => sum + (i % 4 === 3 ? 0 : v), 0) / (c.width * 3);
      };
      const top = edge(42), bottom = edge(437);
      if (top < 4 || bottom < 4) return null;
      const bg = document.getElementById('backdrop');
      const covers = r.left <= s.left + 1 && r.right >= s.right - 1 &&
        r.top <= s.top + 1 && r.bottom >= s.bottom - 1;
      return { top, bottom, aspect: r.width / r.height, covers, noBackdrop: !bg,
        stageAspect: s.width / s.height };
    }), 12000);
    need(story && story.covers && story.noBackdrop &&
      Math.abs(story.aspect - 4 / 3) < .01 && Math.abs(story.stageAspect - 1.6) < .02,
      '剧情裁切或舞台边缘错误 ' + JSON.stringify(story));
    await background('剧情', [[0,44,140,100], [220,160,180,130], [490,315,140,110]]);
    await canvasFillsStage('剧情舞台边缘');
    await shot('02-story');
    const frameMs = await waitFor(() => ev(() => {
      const times = window.frameTimes;
      if (times.length < 20) return null;
      const samples = times.slice(-20).sort((a,b) => a - b);
      return +samples[10].toFixed(2);
    }));
    need(frameMs !== null && frameMs < 100, '单帧提交过慢 ' + frameMs);
    return { top: story.top, bottom: story.bottom, frameMs };
  });
  if (failed) throw new Error(failed);

  await step('T2b 设置：分类与关键设置可切换并持久化', async () => {
    await domClick('#bar #snd');
    need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('sndOverlay')).display !== 'none'), 2000), '设置面板没有打开');
    const groups = {
      sound: ['sndBgm', 'sndSfx', 'sndVol', 'sndMix'],
      play: ['autoDialog', 'turnAutoSave', 'meritMode', 'trainer', 'speedReset'],
      display: ['orient', 'fontBtn', 'hdBtn', 'terrainPct'],
      more: ['syncBtn', 'installBtn'],
    };
    const nativeHost = await ev(() => !!(window.EKD5_HOST && window.EKD5_HOST.isNative));
    const counts = {};
    for (const [gid, rows] of Object.entries(groups)) {
      if (gid === 'more' && nativeHost) { counts[gid] = 0; continue; }
      const res = await ev(({ gid, rows }) => {
        const tab = document.getElementById('sndTab-' + gid);
        if (!tab) return 'missing-tab:' + gid;
        tab.click();
        for (const id of rows) if (!document.querySelector('[data-setting="' + id + '"]')) return 'missing:' + id;
        return 'ok';
      }, { gid, rows });
      need(res === 'ok', '设置项检查失败: ' + res);
      counts[gid] = rows.length;
    }
    const toggle = async (gid, id, val, key) => {
      const res = await ev(({ gid, id, val }) => {
        const tab = document.getElementById('sndTab-' + gid);
        if (!tab) return 'no-tab';
        tab.click();
        const b = document.querySelector('[data-setting="' + id + '"] button[data-value="' + val + '"]');
        if (!b) return 'no-btn';
        b.click();
        return 'ok';
      }, { gid, id, val });
      need(res === 'ok', '设置切换失败: ' + id + '=' + val + ' (' + res + ')');
      const v = await ev((k) => window.EKD5_HOST.store.get(k), key);
      need(v === val, '设置未写入: ' + key + '=' + v);
    };
    await toggle('sound', 'sndBgm', '0', 'ekd5-bgm'); await toggle('sound', 'sndBgm', '1', 'ekd5-bgm');
    await toggle('sound', 'sndSfx', '0', 'ekd5-sfx'); await toggle('sound', 'sndSfx', '1', 'ekd5-sfx');
    await toggle('play', 'autoDialog', 'off', 'ekd5-autodialog'); await toggle('play', 'autoDialog', '1', 'ekd5-autodialog');
    await toggle('play', 'turnAutoSave', '0', 'ekd5-turn-autosave'); await toggle('play', 'turnAutoSave', '1', 'ekd5-turn-autosave');
    await toggle('play', 'meritMode', '1', 'ekd5-merit-mode');
    need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('confirmOverlay')).display !== 'none'), 2000), '开启功勋模式未弹出说明');
    const meritPopup = await ev(() => document.getElementById('confirmText').textContent);
    need(meritPopup.includes('功勋分配') && meritPopup.includes('入口在哪') && (await ev(() => document.getElementById('confirmOk').textContent)) === '查看攻略', '功勋模式说明弹窗缺少入口或攻略入口');
    await domClick('#confirmCancel');
    need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('confirmOverlay')).display === 'none'), 2000), '功勋模式说明弹窗未关闭');
    await toggle('play', 'meritMode', '0', 'ekd5-merit-mode');
    await domClick('#sndTab-play');
    await domClick('[data-setting="trainer"] button');
    need(await waitFor(() => ev(() => document.getElementById('confirmText').textContent.includes('只能在本阵')
      && document.getElementById('confirmOk') === document.activeElement)), '非本阵缺少金手指提示');
    need(await ev(() => window.__ekd5HandleBack()), '返回键未处理提示');
    need(await ev(() => getComputedStyle(document.getElementById('sndOverlay')).display !== 'none'
      && getComputedStyle(document.getElementById('confirmOverlay')).display === 'none'
      && document.getElementById('trainerQuery').hidden), '非本阵提示关闭后应保留设置');
    const stages = await ev(() => [1, 2, 3, 4, 5].map((v) => window.EKD5SaveIO.parseMeta(v + ';64;;;').stage));
    need(stages.every((s) => s === 64), '阶段存档 v1–v5 元数据识别失败: ' + JSON.stringify(stages));
    const trainerMeta = await ev(() => {
      const q = window.EKD5SaveIO.parseMeta(JSON.stringify({ stage: 64, trainer: { modified: true } }));
      const legacy = window.EKD5SaveIO.parseMeta(JSON.stringify({ stage: 64 }));
      const fields = Array(22).fill(''); fields[0] = '5'; fields[1] = '64'; fields[19] = '1';
      const snap = window.EKD5SaveIO.parseMeta(fields.join(';'));
      return { q: q.trainer === true, legacy: legacy.trainer === false, snap: snap.trainer === true && snap.stage === 64 };
    });
    need(trainerMeta.q && trainerMeta.legacy && trainerMeta.snap, '金手指存档元数据识别失败: ' + JSON.stringify(trainerMeta));
    await toggle('display', 'hdBtn', '0', 'ekd5-hd');
    await toggle('display', 'hdBtn', '1', 'ekd5-hd');
    await toggle('display', 'terrainPct', '0', 'ekd5-terrain-pct'); await toggle('display', 'terrainPct', '1', 'ekd5-terrain-pct');
    await domClick('#sndClose');
    need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('sndOverlay')).display === 'none'), 2000), '设置面板未关闭');
    await domClick('#bar #snd');
    await ev(() => document.getElementById('sndTab-display').click());
    const pressed = await ev(() => document.querySelector('[data-setting="terrainPct"] button[data-value="1"]')?.getAttribute('aria-pressed'));
    need(pressed === 'true', '设置关闭再打开后未保持');
    await domClick('#sndClose');
    need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('sndOverlay')).display === 'none'), 2000), '设置面板未关闭');
    return counts;
  });
  if (failed) throw new Error(failed);

  // 仅在读取固定本阵存档时注入合成 WebP。每个逻辑像素的左右两半颜色不同。
  const requests = [];
  let interrupted = false;
  if (mode === 'web') {
    const bytes = await ev(() => {
      const c = document.createElement('canvas');
      c.width = 512;
      c.height = 640;
      const ctx = c.getContext('2d');
      for (let x = 0; x < c.width; x += 4) {
        ctx.fillStyle = x % 8 ? '#00ff00' : '#ff00ff';
        ctx.fillRect(x, 0, 4, c.height);
      }
      return c.toDataURL('image/webp', 1).split(',')[1];
    });
    const file = Buffer.from(bytes, 'base64');
    const assets = {};
    for (let i = 0; i < 228; i++) {
      assets['face/' + i] = { w: 64, h: 80, files: [{ file: 'ai/face/' + i + '.webp', w: 512, h: 640, scale: 8 }] };
    }
    await page.route('**/data/hd/**', async route => {
      const path = new URL(route.request().url()).pathname;
      requests.push(path);
      if (path.endsWith('/manifest.json')) return route.fulfill({ json: { version: 1, assets } });
      return route.fulfill({ contentType: 'image/webp', body: file });
    });
    // 请求中切后台，模拟首次图片被系统取消，恢复后只重取该头像。
    await page.route('**/data/hd/ai/face/*.webp*', async route => {
      interrupted = true;
      await ev(() => {
        Object.defineProperty(document, 'hidden', { value: true, configurable: true });
        document.dispatchEvent(new Event('visibilitychange'));
        delete document.hidden;
        document.dispatchEvent(new Event('visibilitychange'));
      });
      await route.abort().catch(() => {});
    }, { times: 1 });
  }
  let campSig = null;
  await step('T3a 读档：旧版基准存档 fixture 可读取进入游戏', async () => {
    // camp-save.json 是冻结的存档兼容基准，不随版本更新内容。
    await ev(async (fx) => {
      const s = window.EKD5_HOST.store;
      s.set('ekd5-install-shown', '1'); s.set('ekd5-slot-1', fx); s.set('ekd5-slot-1-time', '2026/12/30 15:00:00');
      if (s.del) { s.del('ekd5-slot-2'); s.del('ekd5-slot-2-time'); }
      await Promise.resolve(s.flush && s.flush());
    }, fixture);
    await reloadApp();
    const coverReady = await waitFor(async () => await ev(() => { const c = document.getElementById('cover'); return !c.hidden && !!document.getElementById('coverLoad'); }), 12000);
    need(coverReady, '重启后没有回到封面');
    await waitLoaded();
    await domClick('#coverLoad');
    const chooser = await waitFor(async () => await page.evaluate(() => { const el = document.getElementById('slots'); if (!el || getComputedStyle(el).display === 'none') return false; return [...document.querySelectorAll('#slotList .slot')].some((b) => { const x = b.querySelector('b'); return x && x.textContent.trim() === '1'; }); }), 4000);
    need(chooser, '封面读档列表里没有 1 号基准存档');
    const clicked = await clickSlot(1); need(clicked, '找不到 1 号存档按钮');
    const loaded = await waitFor(async () => { const s = await sig(); return s && mean(s) > 5 && (await slotsDisplay()) === false ? s : null; }, 12000);
    need(loaded, '读取基准存档后没有进入游戏');
    await sleep(350); campSig = await sig();
    need(campSig && diff(titleSig, campSig) > 6, '读档后画面仍像标题首屏（可能读取失败）');
    if (mode === 'web') {
      await background('本阵', [[0,45,180,110], [100,238,175,145], [430,190,185,145]]);
      need(await ev(() => document.getElementById('screen').classList.contains('story')), '本阵黑带未裁掉');
    }
    await shot('03-camp');
    return { nonblank: +mean(campSig).toFixed(1) };
  });
  if (failed) throw new Error(failed);

  await step('T3b 存档与读档：存档到槽 2、改动状态、读取还原', async () => {
    await domClick('#save');
    const saveOpen = await waitFor(async () => { return await page.evaluate(() => { const el = document.getElementById('slots'); if (!el || getComputedStyle(el).display === 'none') return false; return (document.getElementById('slotTitle')?.textContent || '').includes('保存'); }); }, 2500);
    need(saveOpen, '点击保存没有打开保存格窗口');
    const savedClick = await clickSlot(2); need(savedClick, '找不到 2 号空槽');
    const saved = await waitFor(async () => await page.evaluate(async () => { const s = window.EKD5_HOST.store; const v = s.get('ekd5-slot-2'); await Promise.resolve(s.flush && s.flush()); return !!(v && v.length > 100); }), 4000);
    need(saved, '2 号槽写入后没有有效存档数据');
    await waitFor(async () => (await slotsDisplay()) === false, 2000);
    await clickCanvas(465 / 640, 415 / 480);
    const changed = await waitFor(async () => {
      const s = await sig(); return s && diff(campSig, s) > 2.0 ? s : null;
    }, 4000);
    need(changed && diff(campSig, changed) > 2.0, '保存后继续操作，画面没有变化');
    await shot('04-before-load');
    await ev(() => { window.__loadMarker = 'same-page'; });
    await domClick('#load');
    const loadOpen = await waitFor(async () => await page.evaluate(() => { const el = document.getElementById('slots'); if (!el || getComputedStyle(el).display === 'none') return false; return (document.getElementById('slotTitle')?.textContent || '').includes('读取'); }), 2500);
    need(loadOpen, '点击读取没有打开读档窗口');
    const loadClick = await clickSlot(2); need(loadClick, '读档窗口里找不到 2 号存档');
    const restored = await waitFor(async () => { const s = await sig(); return s && mean(s) > 5 && diff(campSig, s) <= 3.0 ? s : null; }, 12000, 200);
    need(restored, '读取 2 号存档后画面没有还原到保存时的状态');
    need(await ev(() => window.__loadMarker === 'same-page'), '读取存档触发了整页刷新（应原地读档）');
    await shot('05-restored');
    return { slot2Bytes: await ev(() => (window.EKD5_HOST.store.get('ekd5-slot-2') || '').length), restoredDiff: +diff(campSig, restored).toFixed(2) };
  });
  if (failed) throw new Error(failed);

  await step('T3c 存档导入导出：导出全部存档并可重新导入到空闲槽', async () => {
    await ev(() => {
      window.__ioInbox = null; window.__lastExport = null;
      const h = window.EKD5_HOST;
      window.__origSaveFile = h.saveFile; window.__origPickFiles = h.pickFiles;
      h.saveFile = async (name, bytes) => { window.__lastExport = { name, bytes: Array.from(bytes) }; return true; };
      h.pickFiles = async () => window.__ioInbox || [];
    });
    await domClick('#save');
    const opened = await waitFor(async () => await ev(() => {
      const btn = [...document.querySelectorAll('#slotExtra button')].find((b) => (b.textContent || '').includes('导入/导出'));
      if (btn) btn.click();
      const el = document.getElementById('ioOverlay');
      return !!el && getComputedStyle(el).display !== 'none';
    }), 3000, 200);
    need(opened, '无法打开导入/导出窗口');
    await domClick('#ioExportAll');
    const exported = await waitFor(async () => await ev(async () => {
      const e = window.__lastExport; if (!e || !e.bytes || !e.bytes.length) return null;
      window.__ioInbox = [{ name: e.name, bytes: new Uint8Array(e.bytes) }];
      let parsed = null;
      try { parsed = await EKD5SaveIO.parseZipBytes(new Uint8Array(e.bytes), e.name); } catch (_) {}
      return { name: e.name, bytes: e.bytes.length, entries: parsed ? parsed.entries.length : 0, errors: parsed ? parsed.errors.length : -1 };
    }), 4000, 150);
    need(exported, '点击导出全部后没有产生导出文件');
    need(exported.bytes > 100 && exported.entries >= 2, '导出文件无效或缺少存档条目: ' + JSON.stringify(exported));
    await domClick('#ioPick');
    const ready = await waitFor(async () => await ev(() => { const b = document.getElementById('ioImportBtn'); return !!b && b.style.display !== 'none' && !b.disabled; }), 4000);
    need(ready, '选择导出文件后没有出现可导入的存档预览');
    await domClick('#ioImportBtn');
    const imported = await waitFor(async () => await ev(async () => {
      const h = window.EKD5_HOST; await Promise.resolve(h.store.flush && h.store.flush());
      const msg = (document.getElementById('ioMsg') || {}).textContent || '';
      const s3 = h.store.get('ekd5-slot-3') || '';
      const s4 = h.store.get('ekd5-slot-4') || '';
      return msg.includes('已导入') && s3.length > 100 && s4.length > 100 ? { msg, s3: s3.length, s4: s4.length } : null;
    }), 5000, 200);
    need(imported, '重新导入导出的存档后没有写入空闲槽位');
    await ev(() => { document.getElementById('ioClose').click(); const h = window.EKD5_HOST; h.saveFile = window.__origSaveFile; h.pickFiles = window.__origPickFiles; });
    await shot('06-io');
    return { exported, imported };
  });
  if (failed) throw new Error(failed);
  if (mode === 'web') {
    await page.locator('#slotExtra button').filter({ hasText: '关闭' }).click();
    await step('T0c 头像像素、出击按钮、旋转与后台恢复', async () => {
      const face = () => ev(() => {
        const canvas = document.getElementById('screen');
        if (canvas.width !== 1280 || canvas.height !== 960) return false;
        // 出击面板头像在 (428,44)，左右边界和内部均应保留亚像素条纹。
        const data = canvas.getContext('2d').getImageData(855, 88, 130, 160).data;
        const match = (i, green) => green
          ? data[i] < 50 && data[i + 1] > 200 && data[i + 2] < 50
          : data[i] > 200 && data[i + 1] < 50 && data[i + 2] > 200;
        for (const y of [1, 80, 158]) {
          for (const x of [1, 2, 63, 64, 127, 128]) {
            if (!match((y * 130 + x) * 4, x % 2 === 0)) return false;
          }
          if (match(y * 520, true) || match(y * 520 + 516, false)) return false;
        }
        return true;
      });
      const open = async () => {
        await clickCanvas(465 / 640, 415 / 480);
        need(await waitFor(face, 6000), '出击头像没有在指定位置呈现高清像素');
      };
      const setting = async (id, val) => {
        await domClick('#bar #snd');
        await domClick('#sndTab-display');
        await domClick('[data-setting="' + id + '"] button[data-value="' + val + '"]');
        await domClick('#sndClose');
      };
      await open();
      need(interrupted, '未覆盖后台中断头像下载');
      const panelPixels = () => ev(() => {
        const canvas = document.getElementById('screen');
        const scale = canvas.width / 640;
        const pixels = canvas.getContext('2d').getImageData(24 * scale, 120 * scale, 350 * scale, 120 * scale).data;
        const samples = [];
        for (let y = 0; y < 120; y += 4) {
          for (let x = 0; x < 350; x += 4) {
            const i = (y * 350 * scale + x) * scale * 4;
            samples.push(pixels[i] + pixels[i + 1] + pixels[i + 2]);
          }
        }
        return samples;
      });
      const hdBackground = await panelPixels();
      await setting('hdBtn', '0');
      need(await waitFor(() => ev(() => document.getElementById('screen').width === 640), 3000), '原版未恢复 1 倍帧');
      const original = await panelPixels();
      need(diff(hdBackground, original) === 0, '关闭高清后出击底图像素变化');
      await setting('hdBtn', '1');
      need(await waitFor(face, 3000), '重新开启后头像丢失');
      const before = requests.length;
      await ev(() => {
        const c = document.getElementById('screen');
        Object.defineProperty(document, 'hidden', { value: true, configurable: true });
        document.dispatchEvent(new Event('visibilitychange'));
        c.width = c.width;
        delete document.hidden;
        document.dispatchEvent(new Event('visibilitychange'));
      });
      need(await waitFor(face, 3000), '后台恢复时没有重绘高清帧');
      for (const [width, height, orient] of [[844, 390, 'auto'], [390, 844, 'auto'], [390, 844, 'land'], [844, 390, 'port']]) {
        await page.setViewportSize({ width, height });
        // 用与设备方向一致的非对称安全区验证刘海与底部指示条。
        await ev(() => {
          document.getElementById('safeProbe').style.padding = innerWidth > innerHeight
            ? '0px 44px 21px 32px' : '47px 0px 34px 0px';
        });
        await setting('orient', orient);
        const visible = await waitFor(() => ev(() => {
          const canvas = document.getElementById('screen');
          const r = canvas.getBoundingClientRect();
          const rotated = document.body.matches('.rotcw,.rotccw');
          const ratio = rotated ? r.height / r.width : r.width / r.height;
          const safe = getComputedStyle(document.getElementById('safeProbe'));
          const [top, right, bottom, left] = ['paddingTop', 'paddingRight', 'paddingBottom', 'paddingLeft'].map(k => parseFloat(safe[k]));
          const inside = e => {
            const b = e.getBoundingClientRect();
            return b.left >= left - 1 && b.top >= top - 1 &&
              b.right <= innerWidth - right + 1 && b.bottom <= innerHeight - bottom + 1;
          };
          const stage = document.getElementById('stage').getBoundingClientRect();
          const vertical = document.body.matches('.port') !== rotated;
          const edge = vertical ? stage.left <= 1 && stage.right >= innerWidth - 1 :
            stage.top <= 1 && stage.bottom >= innerHeight - 1;
          const covers = r.left <= stage.left + 1 && r.right >= stage.right - 1 &&
            r.top <= stage.top + 1 && r.bottom >= stage.bottom - 1;
          const noBackdrop = !document.getElementById('backdrop');
          const hit = (x, y) => {
            const a = x / 640, b = y / 480;
            const point = document.body.matches('.rotcw') ? [r.right - b * r.width, r.top + a * r.height] :
              document.body.matches('.rotccw') ? [r.left + b * r.width, r.bottom - a * r.height] :
              [r.left + a * r.width, r.top + b * r.height];
            return document.elementFromPoint(...point) === canvas;
          };
          return edge && covers && noBackdrop && Math.abs(ratio - 4 / 3) < .005 &&
            [[437,447], [523,469], [533,447], [619,469]].every(([x,y]) => hit(x,y)) &&
            [...document.querySelectorAll('#bar button')].filter(b => b.offsetWidth).every(inside);
        }), 3000);
        need(visible, '旋转后比例或操作区错误 ' + [width, height, orient]);
        await clickCanvas(576 / 640, 458 / 480);
        need(await waitFor(async () => diff(campSig, await sig()) <= 3, 3000), '出击取消按钮点击失败 ' + orient);
        await open();
        await clickCanvas(576 / 640, 458 / 480);
        need(await waitFor(async () => diff(campSig, await sig()) <= 3, 3000), '旋转后出击往返失败 ' + orient);
        if (orient !== 'port') await open();
      }
      await ev(() => { document.getElementById('safeProbe').style.padding = ''; });
      await setting('orient', 'auto');
      await page.setViewportSize({ width: 1280, height: 800 });
      need(before === requests.length && requests.length === new Set(requests).size, '头像或清单重复下载');
      need(requests.length === 2, '未按需加载头像');
      await open();
      await background('出击', [[24,115,170,130], [222,120,130,115], [32,394,235,58]], 'screen', 4);
      await shot('05-sortie');
      // 冻结存档只有两名必选武将，补足最低出击人数后再确认。
      for (const x of [156, 212]) {
        const previous = await sig();
        await clickCanvas(x / 640, 55 / 480);
        need(await waitFor(async () => diff(previous, await sig()) > 1, 3000), '选人未生效');
      }
      await clickCanvas(480 / 640, 458 / 480);
      need(await waitFor(async () => !(await face()) && diff(campSig, await sig()) > 3, 3000), '出击确认按钮未进入战斗');
      return { requests: requests.length, frame: '1280×960' };
    });
    if (failed) throw new Error(failed);
  }

  if (mode === 'web') await step('T3d 战场地图、信息栏、装备与武将情报背景', async () => {
    const map = await waitFor(async () => {
      const s = await sig();
      return mean(s) > 35 && !await ev(() => document.getElementById('screen').classList.contains('story')) &&
        await ev(() => {
          const c = document.getElementById('screen');
          const bar = c.getContext('2d').getImageData(0, 4, c.width, 1).data;
          return bar.filter((v, i) => i % 4 === 0 && v > 100).length > c.width / 2;
        });
    }, 12000);
    await shot('07-battle');
    need(map, '出击后战场未显示');
    await background('战场', [[24,80,180,100], [245,185,160,135], [30,335,140,100]]);
    // 宽屏战场动态视口下右上角可能是单色天气/菜单底，按“非空且不是纯黑”判定即可。
    await background('信息栏', [[5,1,190,15], [410,1,190,15]], 'screen', 3);
    await domClick('#load');
    need(await waitFor(slotVisible), '读档窗口未打开');
    need(await clickSlot(1), '无法返回本阵');
    const inCamp = async () => diff(campSig, await sig()) <= 3;
    need(await waitFor(inCamp, 8000), '本阵背景未恢复');
    await clickCanvas(515 / 640, 415 / 480);
    const panel = () => ev(() => !document.getElementById('screen').classList.contains('story'));
    for (let i = 0; i < 3 && !await waitFor(panel, 500); i++) await page.keyboard.press('Enter');
    need(await waitFor(panel), '装备面板未显示');
    await page.keyboard.press('Escape');
    await sleep(150);
    await shot('08-equip');
    await background('装备', [[18,110,125,110], [190,280,135,110], [380,260,205,110]], 'screen', 3);
    await clickCanvas(595 / 640, 457 / 480);
    need(await waitFor(inCamp, 3000), '装备关闭失败');
    const touch = await page.context().newCDPSession(page);
    const touchAt = async (x, y, hold = false) => {
      const box = await page.locator('#screen').boundingBox();
      const point = { x: box.x + box.width * x / 640, y: box.y + box.height * y / 480 };
      await touch.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [point] });
      if (hold) await sleep(100);
      await touch.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    };
    for (const x of [565, 615]) {
      await touchAt(x, 415);
      for (let i = 0; i < 3 && !await waitFor(panel, 500); i++) await page.keyboard.press('Enter');
      need(await waitFor(panel), '商店未打开');
      await touchAt(595, 457, true);
      need(await waitFor(inCamp, 3000), '商店返回失败');
      await sleep(150);
      need(await inCamp(), '商店返回后再次打开');
    }
    await domClick('#menu');
    need(await waitFor(panel), '本阵菜单未显示');
    await clickCanvas(300 / 640, 334 / 480);
    await sleep(350);
    // 首次打开有说明浮层：第一次点“装备”标签应同时关闭说明并切到装备页；
    // 再点同一标签不应再变化（否则说明被吞了一次点击，用户会感觉要点很多次）。
    const infoStart = await sig();
    await clickCanvas(438 / 640, 87 / 480);
    await sleep(250);
    const equipTab1 = await sig();
    await clickCanvas(438 / 640, 87 / 480);
    await sleep(250);
    const equipTab2 = await sig();
    need(diff(infoStart, equipTab1) > 1, '武将信息首次点击装备标签未切换');
    need(diff(equipTab1, equipTab2) < 1, '武将信息装备标签第二次点击仍在变化（第一次点击可能只关闭了说明）');
    for (const [x, y] of [[545, 87], [350, 55], [500, 55], [334, 87], [438, 87]]) {
      const before = await sig();
      await touchAt(x, y);
      need(await waitFor(async () => diff(before, await sig()) > 0.5), '情报页签单击未切换');
    }
    await touch.detach();
    await clickCanvas(334 / 640, 87 / 480);
    await sleep(200);
    await shot('09-info');
    await canvasFillsStage('情报舞台边缘');
    await background('情报', [[60,125,185,60], [60,225,140,114], [300,105,245,175]], 'screen', 3);
    await background('情报边缘', [[0,0,38,40], [602,440,38,40]]);
    await clickCanvas(545 / 640, 445 / 480);
    need(await waitFor(inCamp, 3000), '情报关闭失败');
    return { checked: ['battle', 'bar', 'equip', 'info'] };
  });
  if (failed) throw new Error(failed);
  if (mode === 'web') await step('T3f 金手指：确认警告、取消/打开、切页、首次修改备份与恢复', async () => {
    const menuShown = () => ev(() => !document.getElementById('screen').classList.contains('story'));
    const overlayOpen = () => ev(() => getComputedStyle(document.getElementById('sndOverlay')).display !== 'none');
    const overlayClosed = () => ev(() => getComputedStyle(document.getElementById('sndOverlay')).display === 'none');
    await ev(() => { try { window.EKD5_HOST.store.del('ekd5-trainer-backup'); window.EKD5_HOST.store.del('ekd5-trainer-backup-time'); } catch (_) {} });
    const back = async () => need(await ev(() => window.__ekd5HandleBack()), '返回键未处理当前界面');
    const warningShown = () => ev(() => getComputedStyle(document.getElementById('confirmOverlay')).display !== 'none'
      && document.getElementById('confirmText').textContent.includes('严重影响')
      && document.getElementById('confirmCancel') === document.activeElement);
    const openTrainer = async (confirm = true) => {
      if (!await overlayOpen()) await domClick('#bar #snd');
      await domClick('#sndTab-play');
      await domClick('[data-setting="trainer"] button');
      need(await waitFor(warningShown), '缺少金手指警告或默认取消焦点');
      if (!confirm) return;
      await domClick('#confirmOk');
      need(await waitFor(async () => await overlayClosed() && await ev(() =>
        getComputedStyle(document.getElementById('confirmOverlay')).display === 'none'
        && !document.getElementById('trainerQuery').hidden
        && ['save','load','menu'].every(id => document.getElementById(id).disabled))), '确认后应直接进入金手指人物页');
      await sleep(250);
    };
    await domClick('#menu');
    need(await waitFor(menuShown), '本阵菜单未显示');
    await clickCanvas(320 / 640, 446 / 480);
    await sleep(150);
    need(await waitFor(async () => diff(campSig, await sig()) <= 3), '旧金手指位置应在菜单外');
    await openTrainer(false);
    await shot('10-trainer-confirm');
    await domClick('#confirmCancel');
    need(await overlayOpen() && !await warningShown() && await ev(() => document.getElementById('trainerQuery').hidden), '取消后应保留设置');
    await openTrainer(false);
    await back();
    need(await overlayOpen() && !await warningShown(), '返回键未取消警告');
    await back();
    need(await overlayClosed(), '返回键未关闭设置');
    await openTrainer();
    need(!(await ev(() => window.EKD5_HOST.store.get('ekd5-trainer-backup'))), '尚未修改时不应生成备份');
    await shot('10-trainer-officer');
    const query = page.locator('#trainerQuery');
    const level = page.locator('#trainerLevel');
    const tap = async (x, y) => {
      await clickCanvas(x / 640, y / 480);
      await sleep(120);
    };
    const search = async () => {
      await page.keyboard.press('/');
      need(await waitFor(() => query.evaluate(el => el === document.activeElement)), '搜索框未获得焦点');
    };
    need(await query.isVisible() && !await page.locator('#trainerSearch').count(), '搜索框未嵌入画布');
    const label = page.locator('#trainerQueryLabel');
    need(await label.isVisible() && await label.innerText() === '搜索', '搜索入口文字不可见');
    await label.click();
    need(await query.evaluate(el => el === document.activeElement), '点击搜索未聚焦');
    await query.fill('12');
    await domClick('#trainerClear');
    need(await query.inputValue() === '', '清空搜索失败');
    await page.keyboard.press('Escape');
    const clearHover = async () => { await page.mouse.move(2, 2); await sleep(100); };
    await clearHover();
    const firstPage = await sig();
    await tap(192, 370);
    await clearHover();
    const secondPage = await sig();
    need(await query.isVisible() && diff(firstPage, secondPage) > 0.5, '下一页未翻页或误触行操作');
    await tap(82, 370);
    await clearHover();
    need(diff(firstPage, await sig()) < 1, '上一页未恢复');
    await search();
    await query.fill('曹操');
    await sleep(150);
    const absent = await sig();
    await tap(168, 86);
    need(diff(absent, await sig()) > 0.5, '全部筛选没有显示在队的曹操');
    await tap(82, 86);
    await query.fill('曹');
    await query.evaluate(el => el.dispatchEvent(new CompositionEvent('compositionstart')));
    await page.keyboard.press('Enter');
    await sleep(150);
    need(await query.evaluate(el => el === document.activeElement), '拼音选字回车触发操作');
    await query.evaluate(el => el.dispatchEvent(new CompositionEvent('compositionend')));
    await page.keyboard.press('Escape');
    need(await query.isVisible() && await query.inputValue() === '曹', '退出输入丢失筛选');
    await shot('10-trainer-search');
    await tap(550, 116);
    need(!await query.isVisible(), '加入未打开确认');
    await page.keyboard.press('Enter');
    need(await waitFor(() => query.isVisible()), '默认取消未生效');
    await tap(550, 116);
    need(!await query.isVisible(), '加入确认未再次打开');
    await back();
    need(await waitFor(() => query.isVisible()), '返回键未取消加入确认');
    need(!await ev(() => window.EKD5_HOST.store.get('ekd5-trainer-backup')), '取消加入触发修改');
    await back();
    need(await waitFor(async () => !await query.isVisible() && diff(campSig, await sig()) <= 3), '未修改时返回本阵失败');
    await openTrainer();
    for (let i = 1; i <= 4; i++) {
      const before = await sig();
      await page.keyboard.press('Tab');
      await sleep(180);
      need(diff(before, await sig()) > 0.4, '金手指 Tab 切页未刷新');
      need(await query.isVisible(), '页签搜索框状态异常');
      if (i === 2 || i === 3) {
        await query.fill('12');
        await sleep(120);
        await page.keyboard.press('Escape');
      }
      await shot('10-trainer-' + i);
    }
    // 模拟别的周目已存在的备份。首次修改后应继续能从读取界面恢复它。
    const olderBackup = await ev(() => {
      const store = window.EKD5_HOST.store;
      const previous = JSON.parse(store.get('ekd5-slot-1'));
      previous.gold += 100;
      const raw = JSON.stringify(previous);
      store.set('ekd5-trainer-backup', raw);
      return raw;
    });
    await query.fill('曹');
    await tap(550, 116);
    await tap(250, 304);
    need(await waitFor(async () => await ev(() => window.EKD5_HOST.store.get('ekd5-trainer-backup')) !== olderBackup, 3000), '首次修改未生成打开前备份');
    const backupInfo = await ev(() => {
      const b = window.EKD5_HOST.store.get('ekd5-trainer-backup');
      try { const j = JSON.parse(b); return { ok: true, trainer: !!j.trainer, stage: j.stage }; } catch (_) { return { ok: false }; }
    });
    need(backupInfo.ok && !backupInfo.trainer, '备份不是修改前的原版存档: ' + JSON.stringify(backupInfo));
    await shot('10-trainer-modified');
    const originalBackup = await ev(() => window.EKD5_HOST.store.get('ekd5-trainer-backup'));
    need(await query.inputValue() === '曹', '加入后搜索被重置');
    await page.keyboard.press('Enter');
    await sleep(150);
    need(!await query.isVisible(), '连续加入丢失焦点');
    await tap(250, 304);
    need(await query.inputValue() === '曹', '连续加入后搜索被重置');
    await tap(248, 86);
    await query.fill('0');
    await tap(550, 116);
    need(!await query.isVisible(), '在队人物未进入编辑');
    await tap(438, 421);
    await tap(270, 453);
    await tap(370, 453);
    need(await query.inputValue() === '0', '还原后选中项丢失');
    await tap(200, 56);
    const firstItem = () => ev(() => {
      const canvas = document.getElementById('screen');
      const scale = canvas.width / 640;
      const row = canvas.getContext('2d').getImageData(54 * scale, 104 * scale, 450 * scale, 26 * scale);
      return Array.from(row.data);
    });
    const recommended = await firstItem();
    await query.fill('82');
    await sleep(150);
    need(diff(recommended, await firstItem()) === 0, '首件推荐宝物不是玉玺');
    await query.fill('青釭剑');
    await sleep(160);
    const box = await page.locator('#screen').boundingBox();
    const touch = await page.context().newCDPSession(page);
    const point = y => ({ x: box.x + box.width * 550 / 640, y: box.y + box.height * y / 480 });
    await touch.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [point(116)] });
    await touch.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [point(180)] });
    await touch.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    await sleep(150);
    need(!await level.isVisible(), '滑动触发添加');
    await touch.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [point(116)] });
    await touch.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    await touch.detach();
    need(await waitFor(() => level.isVisible()) && await level.inputValue() === '1', '装备等级默认值错误');
    await level.fill('10');
    await tap(250, 304);
    need(await level.inputValue() === '10' && await level.isVisible(), '越界输入未保留');
    await back();
    need(await waitFor(() => query.isVisible()) && await query.inputValue() === '青釭剑', '取消等级表单丢失搜索');
    await tap(550, 116);
    need(await level.inputValue() === '1', '再次添加未重置等级');
    await level.fill('5');
    await tap(250, 304);
    await tap(550, 116);
    need(!await level.isVisible(), '重复添加宝物');
    await tap(415, 86);
    const filtered = await sig();
    await tap(550, 116);
    need(!await level.isVisible() && diff(filtered, await sig()) < 1, '消耗品分类仍显示武器');
    await query.fill('88');
    await tap(550, 116);
    need(!await level.isVisible(), '消耗品出现等级表单');
    need(await ev(() => window.EKD5_HOST.store.get('ekd5-trainer-backup')) === originalBackup, '重复修改覆盖了首次备份');
    await page.keyboard.press('Escape');
    await sleep(350);
    need(await waitFor(async () => diff(campSig, await sig()) <= 3, 3000), '修改后关闭金手指未回到本阵');

    await domClick('#save');
    need(await waitFor(slotVisible), '修改后无法保存');
    need(await clickSlot(5), '找不到空槽5');
    const modified = await waitFor(() => ev(() => window.EKD5_HOST.store.get('ekd5-slot-5')));
    need(modified && JSON.parse(modified).v === 'trainer-2' && JSON.parse(modified).trainer?.modified && !modified.includes('searching'), '修改存档状态异常');
    const countItem = raw => JSON.parse(raw).inventory.filter(([id]) => id === 22).length;
    need(countItem(modified) === countItem(originalBackup) + 1, '搜索选中的道具未添加');
    const saved = JSON.parse(modified), original = JSON.parse(originalBackup);
    need(saved.roster.length === original.roster.length + 2, '连续加入人数错误');
    need(JSON.stringify(saved.officers.find(o => o.person === 0)) === JSON.stringify(original.officers.find(o => o.person === 0)), '人物属性未还原');
    need(saved.inventory.some(([id, lv]) => id === 22 && lv === 5) && saved.inventory.some(([id, lv]) => id === 88 && lv === 1), '道具等级或消耗品添加错误');
    await reloadApp();
    await waitLoaded();
    need(await ev(() => window.EKD5_HOST.store.get('ekd5-trainer-backup')) === originalBackup, '重载后备份丢失');
    await domClick('#coverLoad');
    need(await waitFor(slotVisible) && await clickSlot(5), '重载后无法读取修改存档');
    need(await waitFor(async () => !await slotVisible() && await ev(() => !document.getElementById('menu').disabled) && diff(campSig, await sig()) <= 3), '修改档未恢复本阵');
    await openTrainer();
    await search();
    await back();
    need(await query.isVisible() && !await query.evaluate(el => el === document.activeElement), '返回键未退出搜索焦点');
    await back();
    need(await waitFor(async () => diff(campSig, await sig()) <= 3), '锁定状态关闭窗口失败');
    // 通过读取存档界面的“金手指开启前备份”恢复
    await domClick('#load');
    need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('slots')).display !== 'none'), 3000), '读档窗口未打开');
    const beforeBackupLoadFrames = await ev(() => window.frameTimes.length);
    const picked = await ev(() => {
      const b = [...document.querySelectorAll('#slotList button')].find((x) => (x.textContent || '').includes('金手指开启前备份'));
      if (!b) return false;
      b.click(); return true;
    });
    need(picked, '读档窗口缺少金手指开启前备份入口');
    need(await ev(() => JSON.parse(window.EKD5_HOST.store.get('ekd5-trainer-backup-history'))[0].raw) === olderBackup, '历史备份未保留');
    need(await waitFor(async () => !await slotVisible()
      && await ev(n => window.frameTimes.length >= n + 10 && !document.getElementById('menu').disabled, beforeBackupLoadFrames)
      && diff(campSig, await sig()) <= 3, 10000), '读取金手指备份后未恢复本阵');
    await openTrainer(false);
    await shot('10-trainer-restored-confirm');
    await domClick('#confirmOk');
    need(await waitFor(() => query.isVisible()), '恢复备份后未直接打开人物页');
    await sleep(250);
    await ev(() => {
      const store = window.EKD5_HOST.store;
      const set = store.set;
      store.set = (key, value) => key === 'ekd5-trainer-backup' ? false : set(key, value);
      window.restoreStoreSet = () => { store.set = set; };
    });
    await tap(550, 116);
    await tap(250, 304);
    need(await waitFor(async () => diff(campSig, await sig()) <= 3), '备份失败后未回滚到本阵');
    await ev(() => window.restoreStoreSet());
    need(await ev(() => window.EKD5_HOST.store.get('ekd5-trainer-backup')) === originalBackup, '备份失败覆盖了旧档');
    need(await ev(() => JSON.parse(window.EKD5_HOST.store.get('ekd5-trainer-backup-history'))[0].raw) === olderBackup, '备份失败时历史列表发生变化');
    await openTrainer(false);
    await back();
    await back();
    need(await waitFor(async () => diff(campSig, await sig()) <= 3), '回滚后无法关闭确认与设置');
    await domClick('#load');
    need(await waitFor(slotVisible), '读档窗口未打开');
    const beforeHistoryLoad = await ev(() => window.frameTimes.length);
    await page.locator('#slotList button').filter({ hasText: '金手指历史备份 1' }).click();
    need(await waitFor(() => ev(n => window.frameTimes.length >= n + 10 && !document.getElementById('save').disabled, beforeHistoryLoad)), '历史备份加载未完成');
    need(await waitFor(async () => !await slotVisible() && diff(campSig, await sig()) <= 3), '历史备份未恢复本阵');
    await domClick('#save');
    need(await waitFor(slotVisible) && await clickSlot(6), '历史备份恢复后无法保存');
    const recovered = await waitFor(() => ev(() => window.EKD5_HOST.store.get('ekd5-slot-6')));
    need(recovered && JSON.parse(recovered).gold === JSON.parse(olderBackup).gold, '历史备份金币不正确 ' + JSON.parse(recovered)?.gold + '/' + JSON.parse(olderBackup).gold);
    // 临时填满库存，验证行内提示和拒绝添加，并恢复测试前的槽位。
    await ev(raw => {
      const full = JSON.parse(raw);
      while (full.inventory.length < 200) full.inventory.push([88, 1]);
      window.EKD5_HOST.store.set('ekd5-slot-6', JSON.stringify(full));
    }, recovered);
    const loadSix = async () => {
      await domClick('#load');
      need(await waitFor(slotVisible) && await clickSlot(6), '库存测试读档失败');
      need(await waitFor(async () => !await slotVisible() && await ev(() => !document.getElementById('menu').disabled)), '库存测试未回到本阵');
      await sleep(350);
    };
    await loadSix();
    await openTrainer();
    await tap(200, 56);
    await query.fill('88');
    await sleep(150);
    const fullSig = await sig();
    await tap(550, 116);
    need(diff(fullSig, await sig()) > 0.5 && await query.isVisible(), '仓库已满缺少反馈');
    need(await ev(() => window.EKD5_HOST.store.get('ekd5-trainer-backup')) === originalBackup, '仓库已满仍触发修改');
    await page.keyboard.press('Escape');
    await sleep(350);
    await ev(raw => window.EKD5_HOST.store.set('ekd5-slot-6', raw), recovered);
    await loadSix();
    return { tabs: 4, search: true, ime: true, touch: true, confirm: true, backup: true, restored: true, rollback: true, fullInventory: true };
  });
  if (failed) throw new Error(failed);
  if (mode === 'web') await step('T3e 素材设置：全量加载/覆盖/卸载与基础数据保护', async () => {
    const baseManifestPath = path.resolve(here, '..', '..', 'data', 'hd', 'manifest.json');
    const baseDataPath = path.resolve(here, '..', '..', 'data', 'DATA.E5');
    const baseManifestBefore = fs.existsSync(baseManifestPath) ? fs.readFileSync(baseManifestPath) : null;
    const baseDataBefore = fs.existsSync(baseDataPath) ? fs.statSync(baseDataPath) : null;
    const marker = Buffer.from('EKD5-MATERIAL-TEST-MARKER');
    const baseMarker = Buffer.from('EKD5-MATERIAL-BASE-MARKER');
    const manifest = JSON.stringify({ version: 1, assets: { 'face/0': { w: 64, h: 80, files: [{ scale: 8, w: 512, h: 640, file: 'ai/face/0.webp' }] } } });
    const packEntries = [];
    for (const f of ['DATA.E5', 'FONT.E5', 'FACE.E5', 'IMSG.E5']) packEntries.push({ name: 'data/' + f, data: baseMarker });
    for (let i = 0; i < 16; i++) packEntries.push({ name: 'data/EXTRA' + String(i).padStart(2, '0') + '.E5', data: baseMarker });
    packEntries.push({ name: 'data/hd/manifest.json', data: Buffer.from(manifest) });
    packEntries.push({ name: 'data/hd/ai/face/0.webp', data: marker });
    const zipBuf = makeTestZip(packEntries);
    await ev(() => {
      const h = window.EKD5_HOST;
      window.__matProgress = [];
      const wrap = (name) => {
        const orig = h[name].bind(h);
        h[name] = (cb) => orig((p) => {
          window.__matProgress.push(p && p.stage);
          if (cb) cb(p);
        });
      };
      wrap('loadMaterials'); wrap('unloadMaterials');
    });
    await domClick('#bar #snd');
    need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('sndOverlay')).display !== 'none'), 2000), '素材测试：设置面板没有打开');
    await ev(() => document.getElementById('sndTab-materials').click());
    need(await waitFor(async () => await ev(() => {
      const st = document.getElementById('materialStatus');
      return !!(st && st.dataset.loaded === '1');
    }), 3000), '素材页未显示当前素材状态');
    for (const c of [
      { tag: '手机横屏素材 844×390', width: 844, height: 390, padding: '0px 44px 21px 32px' },
      { tag: '手机竖屏素材 390×844', width: 390, height: 844, padding: '47px 0px 34px 0px' },
    ]) {
      await setSafeViewport(c.width, c.height, c.padding);
      const layout = await ev(() => {
        const panel = document.getElementById('sndPanel'), body = document.getElementById('sndBody');
        const tabs = document.getElementById('sndTabs'), tab = document.getElementById('sndTab-materials');
        const load = document.getElementById('materialLoad'), unload = document.getElementById('materialUnload');
        if (!panel || !body || !tabs || !tab || !load || !unload) return { missing: true };
        const pr = panel.getBoundingClientRect();
        const within = (r) => r.width > 0 && r.height > 0 && r.left >= -1 && r.top >= -1 && r.right <= innerWidth + 1 && r.bottom <= innerHeight + 1;
        const lr = load.getBoundingClientRect(), ur = unload.getBoundingClientRect(), tr = tab.getBoundingClientRect(), tsr = tabs.getBoundingClientRect();
        return {
          panelWithin: within(pr),
          bodyNoHOverflow: body.scrollWidth <= body.clientWidth + 1,
          tabWithin: tr.right <= tsr.right + 1 && tr.left >= tsr.left - 1,
          tabOverflow: tabs.scrollWidth <= tabs.clientWidth + 1,
          loadVisible: within(lr), unloadVisible: within(ur),
          actionOverlap: !(lr.right <= ur.left || lr.left >= ur.right || lr.bottom <= ur.top || lr.top >= ur.bottom),
        };
      });
      need(!layout.missing && layout.panelWithin && layout.bodyNoHOverflow && layout.tabWithin && layout.tabOverflow && layout.loadVisible && layout.unloadVisible && !layout.actionOverlap, c.tag + ' 素材页布局溢出：' + JSON.stringify(layout));
    }
    await ev(() => { document.getElementById('safeProbe').style.padding = ''; });
    await page.setViewportSize({ width: 1280, height: 800 }); await sleep(150);
    await ev(() => window.dispatchEvent(new Event('resize')));
    const fcPromise = page.waitForEvent('filechooser');
    await ev(() => document.getElementById('materialLoad').click());
    const fc = await fcPromise;
    await fc.setFiles({ name: 'test-material.zip', mimeType: 'application/zip', buffer: zipBuf });
    const success = await waitFor(() => ev(() => {
      const msg = document.getElementById('materialMsg');
      const progress = document.getElementById('materialProgress');
      const fill = document.getElementById('materialBarFill');
      return msg && msg.textContent.includes('素材加载完成') ? {
        msg: msg.textContent,
        progressVisible: !!(progress && getComputedStyle(progress).display !== 'none'),
        stage: progress ? progress.dataset.stage : '',
        percent: progress ? progress.dataset.percent : '',
        fill: fill ? fill.style.width : '',
        detail: (document.getElementById('materialDetail') || {}).textContent || '',
        log: (window.__matProgress || []).slice(),
      } : null;
    }), 5000, 50);
    need(success, '加载素材后没有显示完成状态/进度');
    need(success.progressVisible && success.stage === 'done' && success.percent === '100', '加载完成后进度条未显示 100%：' + JSON.stringify(success));
    need(success.detail && success.detail.includes('已用时'), '进度详情缺少阶段/用时：' + success.detail);
    for (const st of ['copying', 'extracting', 'validating', 'installing', 'done']) need(success.log.includes(st), '加载进度缺少阶段 ' + st + '：' + success.log.join(','));
    await ev(() => { window.__matReloadMark = 1; });
    const reloaded = await waitFor(() => ev(() => {
      const cover = document.getElementById('cover');
      return !window.__matReloadMark && !!window.EKD5_HOST && !!cover && !cover.hidden;
    }), 8000, 100);
    need(reloaded, '素材加载完成后没有重新加载页面');
    await waitLoaded();
    const overlay = await ev(async () => {
      const h = window.EKD5_HOST;
      const read = async (name) => {
        try { return { bytes: Array.from(new Uint8Array(await h.readAsset(name))) }; }
        catch (e) { return { err: String(e && e.message ? e.message : e) }; }
      };
      const data = await read('DATA.E5');
      const m = await read('hd/manifest.json');
      const json = m.bytes ? JSON.parse(new TextDecoder().decode(new Uint8Array(m.bytes))) : null;
      const face = await read('hd/ai/face/0.webp');
      const serverOnly = await read('MARK.E5');
      const st = await h.materialsStatus();
      return {
        data, m,
        version: json ? json.version : null,
        faceFile: json && json.assets && json.assets['face/0'] && json.assets['face/0'].files[0].file,
        face, serverOnly, st,
      };
    });
    need(overlay.data.bytes && overlay.data.bytes.join(',') === Array.from(baseMarker).join(','), '素材加载后基础资料未被素材包覆盖：' + JSON.stringify(overlay.data));
    need(overlay.version === 1 && overlay.faceFile === 'ai/face/0.webp', '素材加载后清单未切换：' + JSON.stringify(overlay));
    need(overlay.face.bytes && overlay.face.bytes.join(',') === Array.from(marker).join(','), '素材加载后读取到的不是覆盖素材：' + JSON.stringify(overlay.face));
    need(!!overlay.serverOnly.err, '素材加载后仍读取到素材包之外的服务器素材（应被完全覆盖）');
    need(overlay.st && overlay.st.loaded === true && overlay.st.source === 'overlay' && overlay.st.files === 22 && overlay.st.faces === 1, '素材加载后状态未更新：' + JSON.stringify(overlay.st));
    await domClick('#coverSettings');
    await ev(() => document.getElementById('sndTab-materials').click());
    const stText = await waitFor(() => ev(() => {
      const st = document.getElementById('materialStatus');
      return st && st.dataset.loaded === '1' && st.textContent.includes('22 个文件') && st.textContent.includes('高清头像 1 张') ? st.textContent : null;
    }), 3000);
    need(stText, '素材页未显示已加载素材（22 个文件 / 高清头像 1 张）');
    await ev(() => {
      const h = window.EKD5_HOST;
      window.__matProgress = [];
      const orig = h.unloadMaterials.bind(h);
      h.unloadMaterials = (cb) => orig((p) => { window.__matProgress.push(p && p.stage); if (cb) cb(p); });
    });
    await ev(() => document.getElementById('materialUnload').click());
    need(await waitFor(async () => await ev(() => getComputedStyle(document.getElementById('confirmOverlay')).display !== 'none'), 2000), '卸载素材没有确认提示');
    await domClick('#confirmOk');
    const unloaded = await waitFor(() => ev(() => {
      const msg = document.getElementById('materialMsg');
      const progress = document.getElementById('materialProgress');
      return msg && msg.textContent.includes('素材已卸载') ? {
        msg: msg.textContent,
        progressVisible: !!(progress && getComputedStyle(progress).display !== 'none'),
        stage: progress ? progress.dataset.stage : '',
        log: (window.__matProgress || []).slice(),
      } : null;
    }), 5000, 50);
    need(unloaded, '卸载素材后没有显示完成状态');
    need(unloaded.progressVisible && unloaded.stage === 'done', '卸载完成后进度条未显示：' + JSON.stringify(unloaded));
    for (const st of ['removing', 'done']) need(unloaded.log.includes(st), '卸载进度缺少阶段 ' + st + '：' + unloaded.log.join(','));
    await ev(() => { window.__matReloadMark = 1; });
    const reloaded2 = await waitFor(() => ev(() => {
      const cover = document.getElementById('cover');
      return !window.__matReloadMark && !!window.EKD5_HOST && !!cover && !cover.hidden;
    }), 8000, 100);
    need(reloaded2, '素材卸载完成后没有重新加载页面');
    await waitLoaded();
    const after = await ev(async () => {
      const h = window.EKD5_HOST;
      let err = null, baseErr = null;
      try { await h.readAsset('hd/manifest.json'); } catch (e) { err = String(e && e.message ? e.message : e); }
      try { await h.readAsset('DATA.E5'); } catch (e) { baseErr = String(e && e.message ? e.message : e); }
      const st = await h.materialsStatus();
      return { err, baseErr, st };
    });
    need(!!after.err, '卸载素材后仍能读取到素材清单（应回退原版头像）');
    need(!!after.baseErr, '卸载素材后仍能读取到基础资料（应全部卸载）');
    need(after.st && after.st.loaded === false && after.st.source === 'uninstalled', '卸载素材后状态仍为已加载：' + JSON.stringify(after.st));
    await domClick('#coverSettings');
    await ev(() => document.getElementById('sndTab-materials').click());
    const unloadedText = await waitFor(() => ev(() => {
      const st = document.getElementById('materialStatus');
      return st && st.dataset.loaded === '0' && st.textContent.includes('未加载素材') ? st.textContent : null;
    }), 3000);
    need(unloadedText, '素材页卸载后未显示未加载素材');
    const fcPromise2 = page.waitForEvent('filechooser');
    await ev(() => document.getElementById('materialLoad').click());
    const fc2 = await fcPromise2;
    await fc2.setFiles({ name: 'test-material.zip', mimeType: 'application/zip', buffer: zipBuf });
    need(await waitFor(() => ev(() => {
      const msg = document.getElementById('materialMsg');
      return !!(msg && msg.textContent.includes('素材加载完成'));
    }), 5000, 50), '卸载后重新加载素材没有完成');
    await ev(() => { window.__matReloadMark = 1; });
    const reloaded3 = await waitFor(() => ev(() => {
      const cover = document.getElementById('cover');
      return !window.__matReloadMark && !!window.EKD5_HOST && !!cover && !cover.hidden;
    }), 8000, 100);
    need(reloaded3, '卸载后重新加载素材没有重新加载页面');
    await waitLoaded();
    const reloadedState = await ev(async () => {
      const h = window.EKD5_HOST;
      const bytes = Array.from(new Uint8Array(await h.readAsset('DATA.E5')));
      const st = await h.materialsStatus();
      return { bytes, st };
    });
    need(reloadedState.bytes.join(',') === Array.from(baseMarker).join(','), '卸载后重新加载素材仍未恢复基础资料');
    need(reloadedState.st && reloadedState.st.loaded === true && reloadedState.st.source === 'overlay', '卸载后重新加载素材状态异常：' + JSON.stringify(reloadedState.st));
    await domClick('#coverSettings');
    await ev(() => document.getElementById('sndTab-materials').click());
    await domClick('#sndClose');
    if (baseManifestBefore) {
      const baseManifestAfter = fs.readFileSync(baseManifestPath);
      need(baseManifestAfter.equals(baseManifestBefore), '加载/卸载素材修改了服务器基础 data/hd/manifest.json');
    }
    if (baseDataBefore) {
      const afterStat = fs.existsSync(baseDataPath) ? fs.statSync(baseDataPath) : null;
      need(afterStat && afterStat.size === baseDataBefore.size && afterStat.mtimeMs === baseDataBefore.mtimeMs, '加载/卸载素材修改了基础资料 DATA.E5');
    }
    return { progress: success.log, unloadProgress: unloaded.log, status: stText, after: after.st.source };
  });
  if (failed) throw new Error(failed);
  if (typeof page.context === 'function' && typeof page.waitForFunction === 'function') {
  await step('T4 首页退出确认：点击确定退出离开游戏', async () => {
    const p2 = await page.context().newPage();
    const errs2 = []; p2.on('pageerror', (e) => errs2.push(String(e)));
    await p2.goto(page.url().replace(/\?.*$/, ''), { waitUntil: 'load', timeout: 20000 });
    await p2.waitForFunction(() => { const c = document.getElementById('cover'); return c && !c.hidden; }, { timeout: 15000 });
    await p2.evaluate(() => document.getElementById('coverExit').click());
    await p2.waitForFunction(() => getComputedStyle(document.getElementById('exitOverlay')).display !== 'none', { timeout: 3000 });
    await p2.evaluate(() => document.getElementById('exitConfirm').click());
    const left = await waitFor(async () => { try { return p2.url() === 'about:blank' || p2.isClosed(); } catch (_) { return p2.isClosed(); } }, 3000, 100);
    const url = p2.isClosed() ? 'closed' : p2.url();
    await p2.close().catch(() => {});
    need(left, '点击确定退出后没有离开游戏页面（url=' + url + '）');
    need(errs2.length === 0, '退出页有页面错误');
    return { url };
  });
  }

  need(errors.length === 0, '页面有未捕获错误: ' + errors.slice(0, 3).join(' | '));

  const summary = { label, mode, ok: true, totalMs: Date.now() - t0, tests: results.map((r) => ({ name: r.name, ok: r.ok, ms: r.ms })) };
  if (args.out) fs.writeFileSync(args.out, JSON.stringify({ ...summary, results }, null, 2));
  log('ALL PASS', summary.totalMs + 'ms');
  if (mode === 'web') { await browser.close(); server.close(); }
  process.exit(0);
}

main().catch((e) => {
  const msg = e && e.message ? e.message : String(e);
  console.error(`[${label}] FAILED after ${((Date.now() - t0) / 1000).toFixed(1)}s: ${msg}`);
  if (args.out) fs.writeFileSync(args.out, JSON.stringify({ label, mode, ok: false, error: msg, totalMs: Date.now() - t0, results }, null, 2));
  process.exit(1);
});
