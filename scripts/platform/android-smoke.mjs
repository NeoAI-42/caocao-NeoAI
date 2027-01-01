#!/usr/bin/env node
// 安卓真机/模拟器冒烟：卸载重装 APK → 首次启动通过系统文件选择器导入资料包 → 等待重载 → 运行 package-e2e（开始游戏/保存/读取）。
// 用法：node scripts/platform/android-smoke.mjs --apk <apk> --zip <data.zip> [--label android] [--port 9333]
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import http from "node:http";
import net from "node:net";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { connectRawCDP } from "../../shell/tests/raw-cdp.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "../..");
const argv = process.argv.slice(2);
const args = {};
for (let i = 0; i < argv.length; i++) {
  if (argv[i].startsWith("--")) {
    const k = argv[i].slice(2);
    const v = argv[i + 1] && !argv[i + 1].startsWith("--") ? argv[++i] : "1";
    args[k] = v;
  }
}
const PKG = "com.ekd5.remake";
const ZIP_NAME = "ekd5-smoke-data.zip";
const SDK = process.env.ANDROID_HOME || process.env.ANDROID_SDK_ROOT || path.join(os.homedir(), "android-sdk");
const adbBin = process.env.ADB || path.join(SDK, "platform-tools", process.platform === "win32" ? "adb.exe" : "adb");
const emulatorBin = process.env.EMULATOR || path.join(SDK, "emulator", process.platform === "win32" ? "emulator.exe" : "emulator");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const apk = path.resolve(args.apk || "");
const zip = path.resolve(args.zip || "");
const label = args.label || "android";
let port = Number(args.port || 0);
function freePort() {
  return new Promise((resolve, reject) => {
    const s = net.createServer();
    s.on("error", reject);
    s.listen(0, "127.0.0.1", () => { const p = s.address().port; s.close(() => resolve(p)); });
  });
}
if (!args.apk || !fs.existsSync(apk)) { console.error("缺少 APK：--apk <apk>"); process.exit(2); }
if (!args.zip || !fs.existsSync(zip)) { console.error("缺少资料包：--zip <data.zip>"); process.exit(2); }
if (!fs.existsSync(adbBin)) { console.error("找不到 adb：" + adbBin); process.exit(2); }

function sh(bin, a, opts = {}) {
  return execFileSync(bin, a, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], ...opts });
}
function trySh(bin, a) { try { return sh(bin, a); } catch (_) { return ""; } }

let serialArgs = [];
function adb(...a) { return sh(adbBin, [...serialArgs, ...a]); }
function tryAdb(...a) { return trySh(adbBin, [...serialArgs, ...a]); }

function onlineDevices() {
  const out = trySh(adbBin, ["devices"]);
  return out.split("\n").slice(1).filter((l) => /\tdevice$/.test(l.trim())).map((l) => l.split("\t")[0].trim());
}
async function ensureDevice() {
  let devs = onlineDevices();
  if (devs.length) { serialArgs = ["-s", devs[0]]; return null; }
  if (!fs.existsSync(emulatorBin)) throw new Error("没有已连接的安卓设备/模拟器，且找不到 emulator：" + emulatorBin);
  let avd = process.env.EKD5_ANDROID_AVD || "";
  if (!avd) {
    const avds = trySh(emulatorBin, ["-list-avds"]).split(/\r?\n/).map((x) => x.trim()).filter(Boolean);
    if (avds.includes("ekd5test")) avd = "ekd5test"; else if (avds.length) avd = avds[0];
  }
  if (!avd) throw new Error("没有已连接的安卓设备/模拟器，也没有可用 AVD");
  console.log("[android-smoke] 启动模拟器 " + avd);
  const emu = spawn(emulatorBin, ["-avd", avd, "-no-window", "-no-audio", "-no-boot-anim", "-gpu", "swiftshader_indirect", "-no-snapshot-save"], { stdio: "ignore", detached: true });
  emu.unref();
  const end = Date.now() + 300000;
  while (Date.now() < end) {
    devs = onlineDevices();
    if (devs.length) {
      serialArgs = ["-s", devs[0]];
      if (tryAdb("shell", "getprop", "sys.boot_completed").trim() === "1") return emu.pid;
    }
    await sleep(2000);
  }
  stopEmulator(emu.pid);
  throw new Error("模拟器启动超时");
}

function stopEmulator(pid) {
  try { tryAdb("emu", "kill"); } catch (_) {}
  if (!pid) return;
  try {
    if (process.platform === "win32") spawnSync("taskkill", ["/PID", String(pid), "/T", "/F"]);
    else process.kill(pid);
  } catch (_) {}
}

function httpJson(url) {
  return new Promise((resolve) => {
    const req = http.get(url, (res) => {
      let s = ""; res.setEncoding("utf8"); res.on("data", (d) => (s += d));
      res.on("end", () => { try { resolve(JSON.parse(s)); } catch (_) { resolve(null); } });
    });
    req.on("error", () => resolve(null));
    req.setTimeout(1000, () => { req.destroy(); resolve(null); });
  });
}
async function devtoolsPage(pid) {
  const names = tryAdb("shell", "cat", "/proc/net/unix").split("\n").filter((l) => l.includes("webview_devtools_remote")).map((l) => l.trim().split(/\s+/).pop().replace(/^@/, ""));
  const sock = names.find((n) => n.endsWith("_" + pid)) || names[0] || ("webview_devtools_remote_" + pid);
  tryAdb("forward", "--remove", "tcp:" + port);
  tryAdb("forward", "tcp:" + port, "localabstract:" + sock);
  const list = await httpJson("http://127.0.0.1:" + port + "/json/list");
  if (!Array.isArray(list)) return null;
  const pages = list.filter((p) => p.webSocketDebuggerUrl && p.type === "page");
  return pages.find((p) => /tauri\.localhost/.test(p.url || "")) || null;
}
async function waitDevtools(timeoutMs = 30000) {
  const end = Date.now() + timeoutMs;
  let lastLog = 0;
  while (Date.now() < end) {
    const pid = tryAdb("shell", "pidof", PKG).trim();
    if (pid) {
      const p = await devtoolsPage(pid);
      if (p) return p;
    }
    if (process.env.EKD5_DEBUG && Date.now() - lastLog > 3000) {
      lastLog = Date.now();
      const names = tryAdb("shell", "cat", "/proc/net/unix").split("\n").filter((l) => l.includes("devtools")).map((l) => l.trim());
      console.error("[android-smoke][debug] pid=" + pid + " sockets=" + JSON.stringify(names) + " list=" + JSON.stringify(await httpJson("http://127.0.0.1:" + port + "/json/list")));
    }
    await sleep(700);
  }
  throw new Error("WebView devtools 不可用（调试包才会开启）");
}
async function connectPage(wsUrl) {
  const raw = await connectRawCDP(wsUrl);
  return raw.page;
}

function uiNodes(xml) {
  const nodes = [];
  for (const m of xml.matchAll(/<node\b[^>]*>/g)) {
    const tag = m[0];
    const attr = (name) => { const r = new RegExp(name + '="([^"]*)"').exec(tag); return r ? r[1] : ""; };
    const b = /bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/.exec(tag);
    if (!b) continue;
    const x1 = +b[1], y1 = +b[2], x2 = +b[3], y2 = +b[4];
    nodes.push({ text: attr("text"), desc: attr("content-desc"), x: Math.round((x1 + x2) / 2), y: Math.round((y1 + y2) / 2), x1, y1, x2, y2 });
  }
  return nodes;
}
function dumpUi() {
  for (let i = 0; i < 4; i++) {
    try {
      tryAdb("shell", "rm", "-f", "/sdcard/window_dump.xml");
      tryAdb("shell", "uiautomator", "dump", "/sdcard/window_dump.xml");
      const xml = tryAdb("shell", "cat", "/sdcard/window_dump.xml");
      if (xml.includes("<hierarchy")) return xml;
    } catch (_) {}
  }
  return "";
}
function tap(x, y) { tryAdb("shell", "input", "tap", String(x), String(y)); }
async function waitResumed(match, timeoutMs = 30000) {
  const end = Date.now() + timeoutMs;
  while (Date.now() < end) {
    const out = tryAdb("shell", "dumpsys", "activity", "activities");
    const line = out.split("\n").find((l) => l.includes("topResumedActivity") || l.includes("mResumedActivity")) || "";
    if (line.includes(match)) return true;
    await sleep(400);
  }
  return false;
}
async function pickFileInDocumentsUi(fileName) {
  const opened = await waitResumed("documentsui", 15000) || await waitResumed("DocumentsActivity", 2000);
  if (!opened) throw new Error("没有打开系统文件选择器");
  await sleep(800);
  let drawerTried = false;
  for (let attempt = 0; attempt < 25; attempt++) {
    const xml = dumpUi();
    const nodes = uiNodes(xml);
    const file = nodes.find((n) => n.text.includes(fileName))
      || nodes.find((n) => n.desc.includes(fileName) && !/preview|预览/i.test(n.desc));
    if (file) {
      if (process.env.EKD5_DEBUG) console.log("[android-smoke][debug] tap file node " + JSON.stringify(file));
      tap(file.x, file.y);
      if (process.env.EKD5_DEBUG) {
        await sleep(1500);
        try { fs.writeFileSync(path.join(os.tmpdir(), "ekd5-android-pick.png"), execFileSync(adbBin, [...serialArgs, "exec-out", "screencap", "-p"])); } catch (_) {}
        console.log("[android-smoke][debug] after tap resumed: " + (tryAdb("shell", "dumpsys", "activity", "activities").split("\n").find((l) => l.includes("topResumedActivity")) || "").slice(0, 160));
      }
      return;
    }
    if (!drawerTried) {
      const menu = nodes.find((n) => /show roots|open navigation|navigation drawer|roots/i.test(n.desc + " " + n.text))
        || nodes.find((n) => n.y1 < 140 && n.x1 < 80 && n.x2 - n.x1 < 120);
      if (menu) { tap(menu.x, menu.y); drawerTried = true; await sleep(800); continue; }
    }
    const downloads = nodes.find((n) => n.text.trim() === "Downloads" || n.text.trim() === "下载");
    if (downloads) { tap(downloads.x, downloads.y); await sleep(1200); drawerTried = true; continue; }
    await sleep(500);
  }
  throw new Error("文件选择器里找不到 " + fileName);
}

async function main() {
  if (!port) port = await freePort();
  const emuPid = await ensureDevice();
  try {
    console.log("[android-smoke] 安装 APK（卸载旧包模拟全新安装）");
    tryAdb("uninstall", PKG);
    adb("install", "-r", apk);
    tryAdb("shell", "pm", "clear", PKG);
    adb("push", zip, "/sdcard/Download/" + ZIP_NAME);
    tryAdb("shell", "input", "keyevent", "KEYCODE_WAKEUP");
    tryAdb("shell", "wm", "dismiss-keyguard");
    adb("shell", "am", "start", "-W", "-n", PKG + "/.MainActivity");
    const target = await waitDevtools(30000);
    let page = await connectPage(target.webSocketDebuggerUrl);
    const overlay = await (async () => { const end = Date.now() + 20000; while (Date.now() < end) { try { if (await page.evaluate(() => !!document.getElementById("ekd5ImportOverlay"))) return true; } catch (_) {} await sleep(400); } return false; })();
    if (!overlay) throw new Error("首次启动没有出现资料导入界面（可能数据未清空）");
    const clicked = await page.evaluate(() => { const b = [...document.querySelectorAll("button")].find((x) => (x.textContent || "").includes("选择资料包")); if (!b) return false; b.click(); return true; });
    if (!clicked) throw new Error("找不到“选择资料包”按钮");
    await pickFileInDocumentsUi(ZIP_NAME);
    console.log("[android-smoke] 已选择资料包，等待导入并重载");
    let ready = false;
    const end = Date.now() + 90000;
    let lastDbg = 0;
    while (Date.now() < end) {
      await sleep(1500);
      const pid = tryAdb("shell", "pidof", PKG).trim();
      const t = await devtoolsPage(pid);
      if (!t) {
        if (process.env.EKD5_DEBUG && Date.now() - lastDbg > 3000) { lastDbg = Date.now(); console.error("[android-smoke][debug] waiting pid=" + pid + " no devtools target"); }
        continue;
      }
      try {
        const p = await connectPage(t.webSocketDebuggerUrl);
        const ok = await p.evaluate(() => !!(window.EKD5_HOST && window.EKD5_HOST.dataReady) && !document.getElementById("ekd5ImportOverlay"));
        if (ok) { target.webSocketDebuggerUrl = t.webSocketDebuggerUrl; ready = true; break; }
        if (process.env.EKD5_DEBUG && Date.now() - lastDbg > 3000) {
          lastDbg = Date.now();
          const st = await p.evaluate(() => ({ href: location.href, ready: document.readyState, host: !!window.EKD5_HOST, dataReady: !!(window.EKD5_HOST && window.EKD5_HOST.dataReady), overlay: !!document.getElementById("ekd5ImportOverlay"), status: (document.querySelector("#ekd5ImportOverlay") && document.querySelector("#ekd5ImportOverlay").innerText || "").slice(0, 120) }));
          const tail = await p.evaluate(() => ((document.getElementById("ekd5ImportOverlay") || {}).innerText || "").slice(-160));
          console.error("[android-smoke][debug] waiting state " + JSON.stringify(st) + " tail=" + JSON.stringify(tail));
        }
      } catch (e) {
        if (process.env.EKD5_DEBUG && Date.now() - lastDbg > 3000) { lastDbg = Date.now(); console.error("[android-smoke][debug] evaluate failed: " + String(e && e.message || e)); }
      }
    }
    if (!ready) throw new Error("导入后应用没有重新进入可用状态");
    const e2e = path.join(root, "shell", "tests", "package-e2e.mjs");
    sh(process.execPath, [e2e, "--mode", "raw", "--cdp", target.webSocketDebuggerUrl, "--label", label], { stdio: "inherit" });
    console.log("[android-smoke] PASS");
  } finally {
    tryAdb("forward", "--remove", "tcp:" + port);
    tryAdb("uninstall", PKG);
    if (emuPid) stopEmulator(emuPid);
  }
}
main().catch((e) => { console.error("[android-smoke] FAIL:", e && e.stack || e); process.exit(1); });
