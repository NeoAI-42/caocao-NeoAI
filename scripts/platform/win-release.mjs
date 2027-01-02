#!/usr/bin/env node
// macOS 发布编排（local-ci.sh 在 Windows 构建机可达时转入这里）：
//   1. 版本号/名称规则与 local-ci.sh 一致（main 正式包 bump，非 main 或 EKD5_TEST_BUILD=1 为测试包不改版本号）
//   2. 先清掉 Windows 上同名版本目录（防止旧产物造成脏缓存），再后台跑 Windows 发布
//   3. Windows 一产出网页安装包，本机立刻解压为 shell/dist 并并行构建 macOS arm64/x64 dmg + 冒烟
//   4. 等 Windows 完成并取回本次版本目录；Windows 没产出 APK 时回退本机 Android 构建
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const tmp = path.join(os.tmpdir(), "ekd5-release");
fs.mkdirSync(tmp, { recursive: true });
const t0 = Date.now();
const el = () => ((Date.now() - t0) / 1000).toFixed(1) + "s";
const SSH = ["-o", "BatchMode=yes", "-o", "ConnectTimeout=6", "-o", "LogLevel=ERROR"];

function fail(msg) { console.error("[release] " + msg + " @" + el()); process.exit(1); }
function run(cmd, args, opts = {}) {
  const r = spawnSync(cmd, args, { stdio: "inherit", cwd: root, ...opts });
  if (r.error) fail("无法执行 " + cmd + "：" + r.error.message);
  if (r.status !== 0) fail(cmd + " " + args.join(" ") + " 失败（退出码 " + r.status + "）");
  return r;
}
function runShell(cmdline, cwd, env) {
  const r = spawnSync(cmdline, { shell: true, stdio: "inherit", cwd, env: env ? { ...process.env, ...env } : process.env });
  if (r.error) fail("无法执行 " + cmdline + "：" + r.error.message);
  if (r.status !== 0) fail(cmdline + " 失败（退出码 " + r.status + "）");
}
function gitOut(args) {
  const r = spawnSync("git", args, { cwd: root, encoding: "utf8" });
  return r.status === 0 ? String(r.stdout || "").trim() : "";
}
function findPython() {
  for (const c of ["python3", "python"]) {
    const r = spawnSync(c, ["-c", "import sys;print(sys.version_info[0])"], { encoding: "utf8" });
    if (r.status === 0 && String(r.stdout || "").trim() === "3") return c;
  }
  return null;
}
function loadDotEnv() {
  const file = path.join(root, ".env.local");
  if (!fs.existsSync(file)) return;
  for (const line of fs.readFileSync(file, "utf8").split(/\r?\n/)) {
    const m = line.match(/^\s*([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(.*?)\s*$/);
    if (m && process.env[m[1]] === undefined) process.env[m[1]] = m[2].replace(/^['"]|['"]$/g, "");
  }
}
function q(s) { return "'" + String(s).replace(/'/g, "'\\''") + "'"; }
loadDotEnv();

// ---------- 版本号与名称 ----------
const branch = gitOut(["rev-parse", "--abbrev-ref", "HEAD"]) || "unknown";
const sha = gitOut(["rev-parse", "--short", "HEAD"]) || "dev";
const testBuild = process.env.EKD5_TEST_BUILD === "1" || branch !== "main";
let version;
if (process.env.EKD5_VERSION) version = process.env.EKD5_VERSION;
else {
  const mode = testBuild ? "show" : "bump";
  const r = spawnSync(process.execPath, [path.join(root, "scripts", "platform", "version.mjs"), mode], { encoding: "utf8" });
  if (r.status !== 0) fail("version.mjs " + mode + " 失败：" + (r.stderr || r.stdout || ""));
  version = String(r.stdout || "").trim();
}
let name;
if (process.env.EKD5_NAME) name = process.env.EKD5_NAME;
else if (testBuild) name = "曹操传原版-高清重置-v" + version + "-test-" + branch.replace(/[^A-Za-z0-9._-]/g, "-") + "-" + sha;
else name = "曹操传原版-高清重置-v" + version;
const outDir = path.join(root, "dists", ...(testBuild ? ["test"] : []), name);
if (fs.existsSync(outDir)) fs.rmSync(outDir, { recursive: true, force: true });
for (const sub of ["电脑安装包", "手机安装包", "网页安装包", "游戏源码"]) fs.mkdirSync(path.join(outDir, sub), { recursive: true });
console.log("[release] 版本 " + version + "（" + name + "）→ " + outDir);

// ---------- 0. 远端同名版本目录先清空（避免旧产物被误当本次结果） ----------
function remoteHost() {
  const hosts = String(process.env.EKD5_WIN_HOST || "").split(/[,\s]+/).map((s) => s.trim()).filter(Boolean);
  const dir = String(process.env.EKD5_WIN_DIR || "").trim();
  if (!dir) return null;
  for (const host of hosts) {
    const r = spawnSync("ssh", [...SSH, host, "echo ekd5-ok"], { encoding: "utf8", timeout: 15000 });
    if (r.status === 0 && String(r.stdout || "").includes("ekd5-ok")) return { host, dir };
  }
  return null;
}
const rh = remoteHost();
const relSub = (testBuild ? "test/" : "") + name;
const remoteDir = rh ? rh.dir.replace(/\/+$/, "") + "/dists/" + relSub : "";
if (rh) {
  const rm = spawnSync("ssh", [...SSH, rh.host, "rm -rf " + q(remoteDir)], { encoding: "utf8" });
  if (rm.status === 0) console.log("[release] 已清空 Windows 上的同名版本目录");
}

// ---------- 1. Windows 构建机后台发布 ----------
const remoteEnv = { ...process.env, EKD5_VERSION: version, EKD5_NAME: name, EKD5_TEST_BUILD: testBuild ? "1" : "0" };
const remoteChild = spawn(process.execPath, [path.join(root, "scripts", "platform", "win-remote.mjs"), "release"], { stdio: "inherit", cwd: root, env: remoteEnv });
const remoteDone = new Promise((resolve) => remoteChild.on("close", (c) => resolve(c === null ? 1 : c)));
let remoteExit = null;

// ---------- 2. 尽早拿到 Windows 网页包并开始 macOS 构建 ----------
const remoteWebZip = remoteDir ? remoteDir + "/网页安装包/" + name + "-网页版.zip" : "";
const webZipLocal = path.join(outDir, "网页安装包", name + "-网页版.zip");
async function fetchWebZipWhenReady() {
  if (!rh) return false;
  const deadline = Date.now() + 30 * 60 * 1000;
  while (Date.now() < deadline) {
    const r = spawnSync("ssh", [...SSH, rh.host, "test -f " + q(remoteWebZip) + " && cat " + q(remoteWebZip)], { maxBuffer: 64 * 1024 * 1024 });
    if (r.status === 0 && r.stdout && r.stdout.length > 1000) {
      fs.mkdirSync(path.dirname(webZipLocal), { recursive: true });
      fs.writeFileSync(webZipLocal, r.stdout);
      console.log("[release] 已取到 Windows 网页包 @" + el());
      return true;
    }
    if (remoteExit !== null) return fs.existsSync(webZipLocal);
    await new Promise((res) => setTimeout(res, 2500));
  }
  return fs.existsSync(webZipLocal);
}

let dataZip = process.env.EKD5_DATA_ZIP || "";
function ensureDataZip() {
  if (dataZip) return dataZip;
  const py = findPython();
  if (!py) fail("需要 python3 生成 macOS 冒烟用资料包（或设置 EKD5_DATA_ZIP）");
  dataZip = path.join(tmp, "ekd5-data-" + process.pid + ".zip");
  fs.rmSync(dataZip, { force: true });
  const code = [
    "import os,sys,zipfile",
    "src,out=sys.argv[1],sys.argv[2]",
    "ex={'hd_ai_src','hd_ai_out','hd_src','hd_preview','hd_codex','hd_handoff','codex_hd_test'}",
    "with zipfile.ZipFile(out,'w',zipfile.ZIP_DEFLATED,compresslevel=6) as z:",
    "  for base,dirs,files in os.walk(src):",
    "    dirs[:]=[d for d in dirs if d not in ex and not d.startswith('.')]",
    "    for f in files:",
    "      if f.startswith('.') or f.endswith('.DS_Store'): continue",
    "      p=os.path.join(base,f)",
    "      z.write(p,os.path.relpath(p,src).replace(os.sep,'/'))",
  ].join("\n");
  run(py, ["-c", code, path.join(root, "data"), dataZip]);
  return dataZip;
}

let macBuilt = false;
function buildMacPackages() {
  if (macBuilt) return;
  if (!fs.existsSync(path.join(root, "shell", "dist", "index.html"))) fail("本机 Web 前端未就绪");
  ensureDataZip();
  for (const TARGET of ["aarch64-apple-darwin", "x86_64-apple-darwin"]) {
    const isArm = TARGET === "aarch64-apple-darwin";
    const ARCH = isArm ? "arm64" : "x64";
    const LABEL = isArm ? "苹果电脑（Apple芯片）安装包" : "苹果电脑（Intel芯片）安装包";
    console.log("[release] macOS " + ARCH + " 构建 @" + el());
    runShell("npx tauri build --target " + TARGET + " --bundles app", path.join(root, "shell"));
    const appBase = path.join(root, "shell", "src-tauri", "target", TARGET, "release", "bundle", "macos");
    let appPath = path.join(appBase, "曹操传原版-高清重置.app");
    if (!fs.existsSync(appPath)) {
      const found = fs.existsSync(appBase) ? fs.readdirSync(appBase).find((f) => f.endsWith(".app")) : null;
      if (found) appPath = path.join(appBase, found);
    }
    if (!fs.existsSync(appPath)) fail("未找到 macOS 应用包：" + appBase);
    const plistBin = path.join(appPath, "Contents", "Info.plist");
    let binName = "ekd5-app";
    const pr = spawnSync("/usr/libexec/PlistBuddy", ["-c", "Print :CFBundleExecutable", plistBin], { encoding: "utf8" });
    if (pr.status === 0 && pr.stdout.trim()) binName = pr.stdout.trim();
    const appBin = path.join(appPath, "Contents", "MacOS", binName);
    const lipo = spawnSync("lipo", ["-archs", appBin], { encoding: "utf8" });
    const archs = String(lipo.stdout || "").trim();
    const lipoArch = isArm ? "arm64" : "x86_64";
    console.log("  " + TARGET + ": " + archs);
    if (!archs.split(/\s+/).includes(lipoArch)) fail("应用包架构不符：期望 " + lipoArch + "，实际 " + archs);
    const banned = [];
    const walk = (dir) => {
      for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
        const p = path.join(dir, ent.name);
        if (ent.isDirectory()) walk(p);
        else if (/\.(e5|eex|wav|m4a|mp4)$/i.test(ent.name)) banned.push(p);
      }
    };
    walk(appPath);
    if (banned.length) fail("应用包包含原版资料：" + banned.slice(0, 3).join(", "));
    const dmg = path.join(outDir, "电脑安装包", name + "-" + LABEL + ".dmg");
    run("sh", [path.join(root, "scripts", "platform", "make-dmg.sh"), appPath, dmg, "曹操传原版-高清重置"]);
    run("sh", [path.join(root, "scripts", "platform", "smoke-app.sh"), appBin, dataZip, "macos-" + ARCH]);
  }
  macBuilt = true;
  console.log("[release] macOS 打包完成 @" + el());
}

// 本机前端与 Windows 发布并行构建；macOS/IOS 共用同一份 shell/dist
runShell("sh scripts/build-web.sh && node scripts/platform/stage.mjs", root);
console.log("[release] 本机 Web 前端就绪 @" + el());
ensureDataZip();
let iosDone;
if (process.env.EKD5_SKIP_IOS === "1") {
  console.log("[release] 跳过 iOS 模拟器冒烟（EKD5_SKIP_IOS=1）");
  iosDone = Promise.resolve(0);
} else {
  console.log("[release] iOS 真机 IPA 构建 + 模拟器完整冒烟 @" + el());
  const iosEnv = { ...process.env, EKD5_IOS_OUT_DIR: path.join(outDir, "手机安装包"), EKD5_IOS_PREFIX: name, EKD5_IOS_SKIP_WEB: "1", EKD5_DATA_ZIP: dataZip };
  const iosChild = spawn("sh", ["-c", "sh scripts/platform/ios-device.sh build && sh scripts/platform/ios-device.sh smoke " + q(dataZip)], { cwd: root, env: iosEnv, stdio: "inherit" });
  iosDone = new Promise((resolve) => iosChild.on("close", (c) => resolve(c === null ? 1 : c)));
}
buildMacPackages();

// ---------- 3. 等 iOS 与 Windows 发布完成（含 dists 取回） ----------
const iosExit = await iosDone;
if (iosExit !== 0) fail("iOS 构建/冒烟失败（退出码 " + iosExit + "）");
if (!process.env.EKD5_DATA_ZIP) { try { fs.rmSync(dataZip, { force: true }); } catch (_) {} }
remoteExit = await remoteDone;
console.log("[release] Windows 发布结束（退出码 " + remoteExit + "）@" + el());
if (remoteExit !== 0) fail("Windows 发布构建失败（退出码 " + remoteExit + "）");
if (!macBuilt) fail("macOS 未构建");

// ---------- 4. Android 回退 ----------
const apkPath = path.join(outDir, "手机安装包", name + "-Android.apk");
if (process.env.EKD5_SKIP_ANDROID === "1") {
  console.log("[release] 跳过 Android（EKD5_SKIP_ANDROID=1）");
} else if (!fs.existsSync(apkPath)) {
  console.log("[release] Windows 未产出 APK，回退本机 Android 构建 @" + el());
  const lr = spawnSync(process.execPath, [path.join(root, "scripts", "platform", "win-ci.mjs"), "android"], { stdio: "inherit", cwd: root, env: remoteEnv });
  if (lr.status !== 0 || !fs.existsSync(apkPath)) fail("Android 在 Windows 和本机都未产出 APK");
}

console.log("[release] 完成 @" + el() + "，产物：");
const lines = [];
const walkOut = (dir, prefix) => {
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    if (ent.name.startsWith(".")) continue;
    const rel = prefix ? prefix + "/" + ent.name : ent.name;
    if (ent.isDirectory()) walkOut(path.join(dir, ent.name), rel);
    else lines.push(rel + " (" + (fs.statSync(path.join(dir, ent.name)).size / 1048576).toFixed(1) + " MB)");
  }
};
walkOut(outDir, "");
for (const line of lines) console.log("  " + line);
