// 浏览器层冒烟测试：验证 host.js 适配层、WASM 加载与首个冒烟帧报告（无需原版资料）。
// 用法（在 shell 目录）：npx playwright install chromium && node tests/web-smoke.mjs
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const dist = path.join(root, "dist");
const repo = path.join(root, "..");
const APP_NAME = "曹操传原版-高清重置";
const MIME = {
  ".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".wasm": "application/wasm",
  ".css": "text/css; charset=utf-8", ".ttf": "font/ttf", ".json": "application/json",
  ".jpg": "image/jpeg", ".jpeg": "image/jpeg", ".png": "image/png",
  ".webmanifest": "application/manifest+json",
};

const server = http.createServer((req, res) => {
  const u = new URL(req.url, "http://127.0.0.1");
  let rel = decodeURIComponent(u.pathname);
  if (rel === "/") rel = "/index.html";
  const file = path.join(dist, rel);
  if (!file.startsWith(dist) || !fs.existsSync(file) || !fs.statSync(file).isFile()) {
    res.writeHead(404); res.end("not found"); return;
  }
  res.writeHead(200, { "Content-Type": MIME[path.extname(file)] || "application/octet-stream" });
  fs.createReadStream(file).pipe(res);
});
await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
const port = server.address().port;

// 本机优先用已安装的 Google Chrome；CI 里用 Playwright 自带 Chromium（无 CHROME_PATH）
let launchOpts = { headless: true, args: ["--no-sandbox"] };
if (process.env.CHROME_PATH) launchOpts.executablePath = process.env.CHROME_PATH;
else if (process.platform === "darwin" && fs.existsSync("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")) {
  launchOpts.executablePath = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
}
const browser = await chromium.launch(launchOpts);
let failed = false;
try {
  const page = await browser.newPage({ viewport: { width: 1024, height: 768 } });
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  // 改名后的静态元数据：窗口标题、PWA 名称与安装包脚本前缀。
  const tauri = JSON.parse(fs.readFileSync(path.join(root, "src-tauri", "tauri.conf.json"), "utf8"));
  if (tauri.productName !== APP_NAME) throw new Error("tauri productName 未改名：" + tauri.productName);
  if (!tauri.app || !tauri.app.windows || tauri.app.windows[0].title !== APP_NAME) throw new Error("窗口 title 未改名");
  const distHtml = fs.readFileSync(path.join(dist, "index.html"), "utf8");
  if (!distHtml.includes("<title>" + APP_NAME + "</title>")) throw new Error("index.html title 未改名");
  if (!distHtml.includes('name="apple-mobile-web-app-title" content="' + APP_NAME + '"')) throw new Error("apple-mobile-web-app-title 未改名");
  const distManifest = JSON.parse(fs.readFileSync(path.join(dist, "manifest.webmanifest"), "utf8"));
  if (distManifest.name !== APP_NAME || distManifest.short_name !== APP_NAME) throw new Error("manifest name/short_name 未改名");
  for (const rel of ["scripts/platform/local-ci.sh", ".github/workflows/build.yml"]) {
    const s = fs.readFileSync(path.join(repo, rel), "utf8");
    if (!s.includes(APP_NAME + "-v")) throw new Error(rel + " 缺少新名称产物前缀");
    if (s.includes("曹操传原版-Neo")) throw new Error(rel + " 仍残留旧名称");
  }
  await page.goto("http://127.0.0.1:" + port + "/index.html?smoke=1", { waitUntil: "load", timeout: 30000 });
  let report = null;
  for (let i = 0; i < 80 && !report; i++) {
    await page.waitForTimeout(250);
    report = await page.evaluate(() => window.__EKD5_SMOKE__ || null);
  }
  if (!report) throw new Error("未收到浏览器冒烟报告（页面错误：" + errors.join(" | ") + "）");
  console.log("web smoke report:", JSON.stringify(report));
  const ok = report.wasm === true && report.storeOk === true && report.native === false && report.frames >= 20;
  if (!ok) throw new Error("冒烟报告不符合预期");
  const brand = await page.evaluate(async () => {
    const meta = (n) => (document.querySelector('meta[name="' + n + '"]') || {}).content || "";
    const mf = await (await fetch("manifest.webmanifest")).json();
    const snap = () => {
      const el = document.getElementById("sndMark");
      const panel = document.getElementById("sndPanel");
      const ov = document.getElementById("sndOverlay");
      const cs = el ? getComputedStyle(el) : null;
      const ps = panel ? getComputedStyle(panel) : null;
      const r = el ? el.getBoundingClientRect() : null;
      const pr = panel ? panel.getBoundingClientRect() : null;
      const oc = ov ? getComputedStyle(ov) : null;
      const hit = el && r && r.width > 0 ? document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2) : null;
      const blockers = el && r && panel && r.width > 0 ? [...panel.querySelectorAll('button, input, select, a, .slot, .tog, .ioItem')].filter(b => {
        if (!b.offsetWidth || !b.offsetHeight) return false;
        const bs = getComputedStyle(b);
        if (bs.visibility === 'hidden' || bs.display === 'none') return false;
        const br = b.getBoundingClientRect();
        return !(br.right <= r.left || br.left >= r.right || br.bottom <= r.top || br.top >= r.bottom);
      }).map(b => b.id || (b.textContent || '').trim().slice(0, 20)) : [];
      return {
        bgMark: !!document.getElementById("bgMark"), present: !!el, text: el ? el.textContent.trim() : "",
        overlayDisplay: oc ? oc.display : "missing", display: cs ? cs.display : "missing", visibility: cs ? cs.visibility : "missing",
        opacity: cs ? parseFloat(cs.opacity) : 0, color: cs ? cs.color : "", panelColor: ps ? ps.color : "", fontFamily: cs ? cs.fontFamily : "", panelFontFamily: ps ? ps.fontFamily : "", fontSize: cs ? parseFloat(cs.fontSize) : 0,
        pointerEvents: cs ? cs.pointerEvents : "", position: cs ? cs.position : "",
        rect: r ? { left: r.left, top: r.top, right: r.right, bottom: r.bottom, width: r.width, height: r.height } : null,
        panelRect: pr ? { left: pr.left, top: pr.top, right: pr.right, bottom: pr.bottom, width: pr.width, height: pr.height } : null,
        hit: hit ? (hit.id || hit.tagName) : null, blockers,
      };
    };
    const closed = snap();
    const btn = document.getElementById("coverSettings");
    if (btn && !btn.disabled) btn.click();
    await new Promise((r) => setTimeout(r, 120));
    if (getComputedStyle(document.getElementById("sndOverlay")).display === "none") document.getElementById("sndOverlay").style.display = "flex";
    const opened = snap();
    document.getElementById("sndOverlay").style.display = "";
    const afterClose = snap();
    return {
      title: document.title, appleTitle: meta("apple-mobile-web-app-title"), appVersion: meta("app-version"),
      manifestName: mf.name, manifestShort: mf.short_name, closed, opened, afterClose,
    };
  });
  if (brand.title !== APP_NAME) throw new Error("页面 title 未改名：" + brand.title);
  if (brand.appleTitle !== APP_NAME) throw new Error("apple-mobile-web-app-title 未改名：" + brand.appleTitle);
  if (brand.manifestName !== APP_NAME || brand.manifestShort !== APP_NAME) throw new Error("manifest 名称未改名");
  if (brand.closed.bgMark || brand.opened.bgMark || brand.afterClose.bgMark) throw new Error("仍存在全局背景水印 #bgMark");
  if (!brand.closed.present || brand.closed.overlayDisplay !== "none" || brand.closed.rect.width !== 0 || brand.closed.rect.height !== 0) throw new Error("未打开设置时角标不应可见：" + JSON.stringify(brand.closed));
  if (!brand.opened.present) throw new Error("缺少设置面板角标 #sndMark");
  const expectedVer = process.env.EKD5_VERSION || brand.appVersion;
  if (!expectedVer || brand.appVersion !== expectedVer) throw new Error("app-version 与构建版本不一致：" + JSON.stringify({ appVersion: brand.appVersion, expectedVer }));
  const mark = brand.opened;
  if (mark.text !== "Neo-v" + expectedVer) throw new Error("角标文字与版本不一致：" + mark.text + "（期望 Neo-v" + expectedVer + "）");
  if (mark.overlayDisplay === "none" || mark.display === "none" || mark.visibility !== "visible" || mark.opacity <= 0.2) throw new Error("设置角标不可见");
  if (mark.pointerEvents !== "none") throw new Error("角标应 pointer-events:none");
  if (mark.position !== "absolute") throw new Error("角标应绝对定位在设置面板内");
  if (!(mark.fontSize >= 9 && mark.fontSize <= 14)) throw new Error("角标字号异常：" + mark.fontSize);
  if (mark.color !== mark.panelColor) throw new Error("角标颜色与设置面板不一致：" + JSON.stringify({ mark: mark.color, panel: mark.panelColor }));
  if (mark.fontFamily !== mark.panelFontFamily) throw new Error("角标字体与设置面板不一致：" + JSON.stringify({ mark: mark.fontFamily, panel: mark.panelFontFamily }));
  if (!(mark.rect.width > 20 && mark.rect.height >= 8)) throw new Error("角标尺寸异常：" + JSON.stringify(mark.rect));
  if (!(mark.rect.left >= mark.panelRect.left - 1 && mark.rect.top >= mark.panelRect.top - 1 && mark.rect.right <= mark.panelRect.right + 1 && mark.rect.bottom <= mark.panelRect.bottom + 1)) throw new Error("角标超出设置面板：" + JSON.stringify({ mark: mark.rect, panel: mark.panelRect }));
  if (!(mark.panelRect.right - mark.rect.right <= 24 && mark.panelRect.bottom - mark.rect.bottom <= 16)) throw new Error("角标不在设置面板右下角：" + JSON.stringify({ rightGap: mark.panelRect.right - mark.rect.right, bottomGap: mark.panelRect.bottom - mark.rect.bottom }));
  if (!(mark.rect.left >= mark.panelRect.left + mark.panelRect.width / 2 && mark.rect.top >= mark.panelRect.top + mark.panelRect.height / 2)) throw new Error("角标不在设置面板右下区域");
  if (mark.hit === "sndMark") throw new Error("角标拦截了点击");
  if (mark.blockers.length) throw new Error("角标遮挡了设置控件：" + mark.blockers.join(","));
  if (brand.afterClose.overlayDisplay !== "none" || brand.afterClose.rect.width !== 0 || brand.afterClose.rect.height !== 0) throw new Error("关闭设置后角标仍可见：" + JSON.stringify(brand.afterClose));
  // host 适配层在浏览器端确实走 localStorage
  await page.evaluate(() => { window.EKD5_HOST.store.set("ekd5-smoke-test", "v"); });
  const v = await page.evaluate(() => ({ get: window.EKD5_HOST.store.get("ekd5-smoke-test"), ls: localStorage.getItem("ekd5-smoke-test") }));
  if (v.get !== "v" || v.ls !== "v") throw new Error("host store 未写入 localStorage");
  if (errors.length) throw new Error("页面存在未捕获错误：" + errors.join(" | "));
  console.log("web smoke PASS");
} catch (e) {
  failed = true;
  console.error("web smoke FAIL:", e && e.stack || e);
} finally {
  await browser.close();
  server.close();
}
process.exit(failed ? 1 : 0);
