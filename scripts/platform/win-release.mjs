#!/usr/bin/env node
// macOS 发布编排（local-ci.sh 在 Windows 构建机可达时转入这里）：
//   1. 版本号/名称规则与 local-ci.sh 一致（main 正式包 bump，非 main 或 EKD5_TEST_BUILD=1 为测试包不改版本号）
//   2. 测试、Web 安装包、资源包、Android APK+冒烟、Windows 安装包+冒烟 全部交给 Windows（win-remote release）
//   3. 本机只做 macOS arm64/x64 安装包与原生冒烟（macOS 无法在 Windows 构建）
//   4. Windows 上缺 Android 工具链导致没有 APK 时，回退本机 Android 构建（win-ci android）
// 全部通过才结束；任何一步失败都会返回非零退出码。
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const tmp = path.join(os.tmpdir(), "ekd5-release");
fs.mkdirSync(tmp, { recursive: true });

function fail(msg) { console.error("[release] " + msg); process.exit(1); }
function run(cmd, args, opts = {}) {
  const r = spawnSync(cmd, args, { stdio: "inherit", cwd: root, ...opts });
  if (r.error) fail("无法执行 " + cmd + "：" + r.error.message);
  if (r.status !== 0) fail(cmd + " " + args.join(" ") + " 失败（退出码 " + r.status + "）");
  return r;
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

// ---------- 版本号与名称（与 local-ci.sh / win-ci.mjs 规则一致） ----------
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
for (const sub of ["电脑安装包", "手机安装包", "网页安装包", "游戏源码"]) fs.mkdirSync(path.join(outDir, sub), { recursive: true });
console.log("[release] 版本 " + version + "（" + name + "）→ " + outDir);

// ---------- 1. Windows 构建机：测试 + Web/资源包/Android/Windows 安装包 ----------
const remoteEnv = { ...process.env, EKD5_VERSION: version, EKD5_NAME: name, EKD5_TEST_BUILD: testBuild ? "1" : "0" };
const rr = spawnSync(process.execPath, [path.join(root, "scripts", "platform", "win-remote.mjs"), "release"], { stdio: "inherit", cwd: root, env: remoteEnv });
if (rr.status !== 0) fail("Windows 发布构建失败（退出码 " + rr.status + "）");

// ---------- 2. Android 回退：Windows 缺工具链没产出 APK 时，用本机工具链补 ----------
const apkPath = path.join(outDir, "手机安装包", name + "-Android.apk");
if (process.env.EKD5_SKIP_ANDROID === "1") {
  console.log("[release] 跳过 Android（EKD5_SKIP_ANDROID=1）");
} else if (!fs.existsSync(apkPath)) {
  console.log("[release] Windows 未产出 APK，回退本机 Android 构建");
  const lr = spawnSync(process.execPath, [path.join(root, "scripts", "platform", "win-ci.mjs"), "android"], { stdio: "inherit", cwd: root, env: remoteEnv });
  if (lr.status !== 0 || !fs.existsSync(apkPath)) fail("Android 在 Windows 和本机都未产出 APK");
}

// ---------- 3. 本机 macOS：arm64/x64 安装包 + 原生冒烟 ----------
let dataZip = process.env.EKD5_DATA_ZIP || "";
if (!dataZip) {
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
}
if (!fs.existsSync(path.join(root, "data", "DATA.E5"))) {
  if (process.env.EKD5_DATA_ZIP) fail("EKD5_DATA_ZIP 存在但仓库 data/ 缺失：macOS 冒烟需要 data/ 资料");
}

// macOS tauri 构建直接使用 Windows 产出的前端包（同一份白名单产物），不在本机重新编译 WASM
const webZip = path.join(outDir, "网页安装包", name + "-网页版.zip");
if (!fs.existsSync(webZip)) fail("缺少 Web 安装包：" + webZip + "（Windows 发布未完成？）");
const distDir = path.join(root, "shell", "dist");
fs.rmSync(distDir, { recursive: true, force: true });
fs.mkdirSync(distDir, { recursive: true });
run("unzip", ["-q", "-o", webZip, "-d", distDir]);

for (const TARGET of ["aarch64-apple-darwin", "x86_64-apple-darwin"]) {
  const isArm = TARGET === "aarch64-apple-darwin";
  const ARCH = isArm ? "arm64" : "x64";
  const LABEL = isArm ? "苹果电脑（Apple芯片）安装包" : "苹果电脑（Intel芯片）安装包";
  console.log("[release] macOS " + ARCH + " 构建");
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
  // 安装包不得夹带原版资料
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
if (!process.env.EKD5_DATA_ZIP) fs.rmSync(dataZip, { force: true });

console.log("[release] 完成，产物：");
for (const line of (() => {
  const out = [];
  const walk = (dir, prefix) => {
    for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
      if (ent.name.startsWith(".")) continue;
      const rel = prefix ? prefix + "/" + ent.name : ent.name;
      if (ent.isDirectory()) walk(path.join(dir, ent.name), rel);
      else out.push(rel + " (" + (fs.statSync(path.join(dir, ent.name)).size / 1048576).toFixed(1) + " MB)");
    }
  };
  walk(outDir, "");
  return out;
})()) console.log("  " + line);

function runShell(cmdline, cwd) {
  const r = spawnSync(cmdline, { shell: true, stdio: "inherit", cwd });
  if (r.error) fail("无法执行 " + cmdline + "：" + r.error.message);
  if (r.status !== 0) fail(cmdline + " 失败（退出码 " + r.status + "）");
}
