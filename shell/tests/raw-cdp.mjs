// 最小 CDP 页面驱动（供 Android WebView 等不支持 Playwright connectOverCDP 的环境使用）
import fs from 'node:fs';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
export async function connectRawCDP(wsUrl) {
  const ws = new WebSocket(wsUrl);
  await new Promise((ok, err) => { ws.onopen = ok; ws.onerror = err; });
  let nextId = 1;
  const pending = new Map();
  const handlers = new Map();
  ws.onmessage = (ev) => {
    const m = JSON.parse(ev.data);
    if (m.id && pending.has(m.id)) { const { resolve, reject } = pending.get(m.id); pending.delete(m.id); if (m.error) reject(new Error(m.error.message || JSON.stringify(m.error))); else resolve(m.result); }
    else if (m.method) { for (const cb of (handlers.get(m.method) || [])) { try { cb(m.params); } catch (_) {} } }
  };
  const send = (method, params = {}) => new Promise((resolve, reject) => { const id = nextId++; pending.set(id, { resolve, reject }); ws.send(JSON.stringify({ id, method, params })); });
  const on = (name, cb) => { if (!handlers.has(name)) handlers.set(name, []); handlers.get(name).push(cb); };
  await send('Runtime.enable'); await send('Page.enable');
  const page = {
    _pageErrors: [],
    on(name, cb) { if (name === 'pageerror') on('Runtime.exceptionThrown', (p) => { const d = p.exceptionDetails; page._pageErrors.push((d.exception && d.exception.description) || d.text || 'pageerror'); cb(new Error((d.exception && d.exception.description) || d.text || 'pageerror')); }); },
    async evaluate(fn, arg) {
      const expr = `(${fn.toString()})(${arg === undefined ? 'undefined' : JSON.stringify(arg)})`;
      const r = await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true, userGesture: true });
      if (r.exceptionDetails) { const d = r.exceptionDetails; throw new Error((d.exception && d.exception.description) || d.text || 'evaluate failed'); }
      return r.result ? r.result.value : undefined;
    },
    async screenshot({ path }) { const r = await send('Page.captureScreenshot', { format: 'png' }); if (path) fs.writeFileSync(path, Buffer.from(r.data, 'base64')); },
    async reload() {
      await send('Page.reload', { ignoreCache: false }).catch(() => {});
      const end = Date.now() + 12000;
      while (Date.now() < end) { await sleep(250); try { const ok = await page.evaluate(() => document.readyState === 'complete' && !!document.getElementById('screen')); if (ok) break; } catch (_) {} }
      await sleep(600);
    },
    locator(sel) {
      return { click: async () => {
        const r = await page.evaluate((sel) => { const el = document.querySelector(sel); if (!el) return null; const r = el.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2, w: r.width, h: r.height }; }, sel);
        if (!r || r.w <= 0 || r.h <= 0) throw new Error('元素不可见或不存在: ' + sel);
        await page.mouse.click(r.x, r.y);
      } };
    },
    mouse: {
      async click(x, y) {
        await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, button: 'none' });
        await send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', clickCount: 1 });
        await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', clickCount: 1 });
      },
    },
    keyboard: {
      async press(key) {
        const map = { ArrowLeft: ['ArrowLeft', 37], ArrowUp: ['ArrowUp', 38], ArrowRight: ['ArrowRight', 39], ArrowDown: ['ArrowDown', 40], Enter: ['Enter', 13], Escape: ['Escape', 27], ' ': ['Space', 32] };
        const [code, vk] = map[key] || [key, key.length === 1 ? key.toUpperCase().charCodeAt(0) : 0];
        const k = key === ' ' ? ' ' : (key.length === 1 ? key : key);
        await send('Input.dispatchKeyEvent', { type: 'rawKeyDown', code, key: k, windowsVirtualKeyCode: vk, nativeVirtualKeyCode: vk });
        await send('Input.dispatchKeyEvent', { type: 'keyUp', code, key: k, windowsVirtualKeyCode: vk, nativeVirtualKeyCode: vk });
      },
    },
  };
  const browser = { contexts: () => [{ pages: () => [page] }], close: async () => { try { ws.close(); } catch (_) {} } };
  return { browser, page };
}
