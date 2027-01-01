#!/usr/bin/env node
// 跨平台构建/测试任务执行器（Windows Git Bash、macOS、Linux 都能运行）。
// 一般由 scripts/platform/win-remote.mjs 调用：Windows 构建机可达就在 Windows 上跑这个任务，
// 不可达时在本机跑同一个任务（回退）。
// 也可以直接运行：node scripts/platform/win-ci.mjs <任务>
// 任务：doctor | test | web | stage | smoke | e2e | camp | play | play-all | gate | package | ci
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const isWin = process.platform === "win32";
const exe = isWin ? "ekd5.exe" : "ekd5";
const tmp = path.join(os.tmpdir(), "ekd5-winci");
fs.mkdirSync(tmp, { recursive: true });

// 保证 cargo 在 PATH 里（Windows 上 ~/.cargo/bin 一般已加入，但 Git Bash/新终端不一定）
const cargoBin = path.join(os.homedir(), ".cargo", "bin");
if (fs.existsSync(cargoBin)) {
  const parts = (process.env.PATH || "").split(path.delimiter);
  if (!parts.includes(cargoBin)) process.env.PATH = cargoBin + path.delimiter + (process.env.PATH || "");
}

const task = process.argv[2] || "gate";
const labelArg = process.env.EKD5_LABEL || task;

function fail(msg) { console.error("[win-ci] " + msg); process.exit(1); }
function quoteArg(a) { return /\s/.test(String(a)) ? '"' + a + '"' : String(a); }

function run(cmd, args = [], opts = {}) {
  const r = spawnSync(cmd, args, { stdio: "inherit", cwd: root, ...opts });
  if (r.error) fail("无法执行 " + cmd + "：" + r.error.message);
  if (r.status !== 0) fail("失败： " + cmd + " " + args.join(" ") + "（退出码 " + r.status + "）");
  return r;
}

function runShell(cmdline, opts = {}) {
  const r = spawnSync(cmdline, { shell: true, stdio: "inherit", cwd: root, ...opts });
  if (r.error) fail("无法执行 " + cmdline + "：" + r.error.message);
  if (r.status !== 0) fail("失败： " + cmdline + "（退出码 " + r.status + "）");
  return r;
}

function npm(args, opts = {}) {
  runShell("npm " + args.map(quoteArg).join(" "), opts);
}
function npx(args, opts = {}) {
  runShell("npx " + args.map(quoteArg).join(" "), opts);
}
function nodeScript(rel, args = [], opts = {}) {
  run(process.execPath, [path.join(root, rel), ...args], opts);
}
function cargo(args) { run("cargo", args); }

function findPython() {
  for (const c of ["python3", "python"]) {
    const r = spawnSync(c, ["-c", "import sys;print(sys.version_info[0])"], { encoding: "utf8" });
    if (r.status === 0 && String(r.stdout || "").trim() === "3") return c;
  }
  return null;
}

function hasData() {
  return ["DATA.E5", "FONT.E5", "FACE.E5", "IMSG.E5"].every((f) => fs.existsSync(path.join(root, "data", f)));
}

function zipDir(src, out, excludeDirs = []) {
  const py = findPython();
  if (!py) fail("需要 python（python3 或 python）来生成 zip：" + out);
  fs.mkdirSync(path.dirname(out), { recursive: true });
  const code = [
    "import os,sys,zipfile",
    "src,out=sys.argv[1],sys.argv[2]",
    "ex=set(sys.argv[3:])",
    "with zipfile.ZipFile(out,'w',zipfile.ZIP_DEFLATED,compresslevel=6) as z:",
    "  for base,dirs,files in os.walk(src):",
    "    dirs[:]=[d for d in dirs if d not in ex and not d.startswith('.')]",
    "    for f in files:",
    "      if f.startswith('.'): continue",
    "      p=os.path.join(base,f)",
    "      z.write(p,os.path.relpath(p,src).replace(os.sep,'/'))",
  ].join("\n");
  run(py, ["-c", code, src, out, ...excludeDirs]);
}

function ensureShellDeps() {
  if (!fs.existsSync(path.join(root, "shell", "node_modules"))) npm(["ci", "--prefix", "shell"]);
}

// ---------- 任务 ----------

function taskTest() {
  console.log("== [1] Rust 单元测试（cargo test --workspace --locked）");
  cargo(["test", "--workspace", "--locked"]);
}

function taskWeb() {
  console.log("== 构建 WASM → web/ekd5_web.wasm");
  cargo(["build", "--release", "--target", "wasm32-unknown-unknown", "-p", "ekd5-web"]);
  const built = path.join(root, "target", "wasm32-unknown-unknown", "release", "ekd5_web.wasm");
  if (!fs.existsSync(built)) fail("缺少构建产物 " + built);
  fs.copyFileSync(built, path.join(root, "web", "ekd5_web.wasm"));
  // web/data 只是本机开发服务器的资料链接；Windows 上建不了原生符号链接，测试/打包用显式参数指定 data/
  if (!isWin) {
    const link = path.join(root, "web", "data");
    if (!fs.existsSync(link)) {
      try { fs.symlinkSync("../data", link, "dir"); } catch (_) { /* 已有或无权创建都不影响构建 */ }
    }
  }
  if (hasData()) {
    const py = findPython();
    if (py) {
      const r = spawnSync(py, [path.join(root, "scripts", "guide-data.py")], { cwd: root, stdio: "ignore" });
      if (r.status !== 0) console.warn("[win-ci] guide-data 生成失败（忽略）");
    } else {
      console.warn("[win-ci] 未找到 python3，跳过 guide-data 预生成");
    }
  }
  console.log("[win-ci] WASM 构建完成：" + path.join("web", "ekd5_web.wasm"));
}

function taskStage() {
  console.log("== 组装外壳前端 shell/dist");
  nodeScript("scripts/platform/stage.mjs");
}

function taskSmoke() {
  console.log("== 浏览器层冒烟（npm --prefix shell run smoke:web）");
  ensureShellDeps();
  npm(["--prefix", "shell", "run", "smoke:web"]);
}

function taskE2e() {
  console.log("== 打包前端端到端（package-e2e --mode web）");
  if (!hasData()) fail("缺少 data/ 原版资料（DATA.E5/FONT.E5/FACE.E5/IMSG.E5）");
  nodeScript("shell/tests/package-e2e.mjs", ["--mode", "web", "--root", "web", "--data", "data", "--label", labelArg]);
}

function taskCamp() {
  console.log("== 引擎级本阵基准（camp-baseline）");
  const bin = path.join(root, "target", "release", exe);
  if (!fs.existsSync(bin)) fail("缺少 CLI：" + bin + "（先 cargo build --release -p ekd5-cli）");
  run(bin, ["camp-baseline", "data", "shell/tests/fixtures/camp-save.json"]);
}

function taskPlay() {
  console.log("== 前两关自动通关（三条路线）");
  nodeScript("scripts/platform/play-first-two.mjs", ["--out", path.join(tmp, "first-two")]);
}

function taskPlayAll() {
  console.log("== 全流程自动通关（play-all）");
  const bin = path.join(root, "target", "release", exe);
  if (!fs.existsSync(bin)) fail("缺少 CLI：" + bin + "（先 cargo build --release -p ekd5-cli）");
  const out = path.join(tmp, "play-all");
  fs.rmSync(out, { recursive: true, force: true });
  run(bin, ["play-all", "data", out, "40000000"]);
}

function taskGate() {
  taskTest();
  console.log("== [2] 构建 CLI 与 Web WASM");
  cargo(["build", "--release", "--locked", "-p", "ekd5-cli"]);
  taskWeb();
  taskE2e();
  taskCamp();
  taskPlay();
  console.log("[win-ci] 核心功能基准全部通过（" + process.platform + "）");
}

function ensureDataZipForSmoke() {
  const fromEnv = process.env.EKD5_DATA_ZIP;
  if (fromEnv) {
    if (!fs.existsSync(fromEnv)) fail("EKD5_DATA_ZIP 不存在：" + fromEnv);
    return path.resolve(fromEnv);
  }
  if (!hasData()) fail("缺少 data/ 原版资料：无法生成冒烟用资料包");
  const zip = path.join(tmp, "ekd5-smoke-data.zip");
  const marker = path.join(root, "data", "DATA.E5");
  const newest = Math.max(...["DATA.E5", "FACE.E5", "IMSG.E5", "FONT.E5", "hd"].map((f) => {
    const p = path.join(root, "data", f);
    try { return fs.statSync(p).mtimeMs; } catch (_) { return 0; }
  }));
  if (!fs.existsSync(zip) || fs.statSync(zip).mtimeMs < newest) {
    console.log("== 打包冒烟用资料包 " + zip);
    zipDir(path.join(root, "data"), zip, ["hd_ai_src", "hd_ai_out", "hd_src", "hd_preview", "hd_codex", "hd_handoff", "codex_hd_test"]);
  }
  return zip;
}

function packageVersion() {
  try {
    const r = spawnSync(process.execPath, [path.join(root, "scripts", "platform", "version.mjs"), "show"], { encoding: "utf8" });
    if (r.status === 0) return String(r.stdout || "").trim();
  } catch (_) {}
  try { return JSON.parse(fs.readFileSync(path.join(root, "shell", "package.json"), "utf8")).version; } catch (_) {}
  return "dev";
}

// 经 ssh 启动的进程在会话 0，WebView2 无法渲染 → 用计划任务（/it）投到当前登录用户的交互桌面里跑冒烟
function runWindowsSmoke(appExe, dataZip) {
  const tmpDir = process.env.TEMP || process.env.TMP || path.join(os.homedir(), "AppData", "Local", "Temp");
  const stamp = String(Date.now());
  const marker = path.join(tmpDir, "ekd5-winci-smoke-" + stamp + ".txt");
  const logFile = path.join(tmpDir, "ekd5-winci-smoke-" + stamp + ".log");
  const wrapper = path.join(tmpDir, "ekd5-winci-smoke-" + stamp + ".ps1");
  const taskName = "ekd5-winci-smoke-" + stamp;
  const smokeScript = path.join(root, "scripts", "platform", "smoke-app.ps1");
  const ps = [
    "$ErrorActionPreference = 'Continue'",
    "& powershell -NoProfile -ExecutionPolicy Bypass -File '" + smokeScript + "' -AppExe '" + appExe + "' -DataZip '" + dataZip + "' -Label windows *> '" + logFile + "'",
    "$code = $LASTEXITCODE",
    "Set-Content -Path '" + marker + "' -Value $code",
    "exit $code",
  ].join("\r\n");
  fs.writeFileSync(wrapper, ps, "utf8");
  const r1 = spawnSync("schtasks", ["/create", "/tn", taskName, "/tr", 'powershell -NoProfile -ExecutionPolicy Bypass -File "' + wrapper + '"', "/sc", "once", "/st", "23:59", "/it", "/f"], { encoding: "utf8" });
  if (r1.status !== 0) fail("创建冒烟计划任务失败：" + (r1.stdout || "") + (r1.stderr || ""));
  const r2 = spawnSync("schtasks", ["/run", "/tn", taskName], { encoding: "utf8" });
  if (r2.status !== 0) fail("启动冒烟计划任务失败：" + (r2.stdout || "") + (r2.stderr || ""));
  const deadline = Date.now() + 300000;
  let code = null;
  while (Date.now() < deadline) {
    if (fs.existsSync(marker)) {
      const txt = fs.readFileSync(marker, "utf8").trim();
      if (/^\d+$/.test(txt)) { code = Number(txt); break; }
    }
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 2000);
  }
  spawnSync("schtasks", ["/delete", "/tn", taskName, "/f"], { encoding: "utf8" });
  if (code === null) {
    console.error("[win-ci] 等待冒烟超时（300s）");
    if (fs.existsSync(logFile)) console.error(fs.readFileSync(logFile, "utf8").split("\n").slice(-40).join("\n"));
    fail("Windows 原生冒烟超时");
  }
  if (fs.existsSync(logFile)) {
    const tail = fs.readFileSync(logFile, "utf8").split(/\r?\n/).filter(Boolean).slice(-8);
    for (const line of tail) console.log(line);
  }
  for (const f of [marker, wrapper, logFile]) { try { fs.unlinkSync(f); } catch (_) {} }
  if (code !== 0) fail("Windows 原生冒烟失败（退出码 " + code + "）");
}

function taskPackage() {
  if (!isWin) fail("Windows 安装包只能在 Windows 上构建（请通过 win-remote.mjs 在 Windows 构建机执行）");
  taskWeb();
  taskStage();
  ensureShellDeps();
  console.log("== 构建 Windows 安装包（tauri build --bundles nsis）");
  npx(["tauri", "build", "--bundles", "nsis"], { cwd: path.join(root, "shell") });
  const bundleDir = path.join(root, "shell", "src-tauri", "target", "release", "bundle", "nsis");
  const exes = fs.existsSync(bundleDir)
    ? fs.readdirSync(bundleDir).filter((f) => f.toLowerCase().endsWith(".exe")).map((f) => path.join(bundleDir, f))
    : [];
  if (!exes.length) fail("没有找到 NSIS 安装包：" + bundleDir);
  exes.sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs);
  const installer = exes[0];
  const appExe = path.join(root, "shell", "src-tauri", "target", "release", "ekd5-app.exe");
  const dataZip = ensureDataZipForSmoke();
  console.log("== Windows 原生冒烟（smoke-app.ps1）");
  runWindowsSmoke(appExe, dataZip);
  const ver = packageVersion();
  const outDir = path.join(root, "dists");
  fs.mkdirSync(outDir, { recursive: true });
  const dst = path.join(outDir, "曹操传原版-高清重置-v" + ver + "-Windows电脑安装包.exe");
  fs.copyFileSync(installer, dst);
  console.log("[win-ci] Windows 安装包：" + dst);
}

function taskCi() {
  taskGate();
  taskPlayAll();
  taskPackage();
  console.log("[win-ci] CI 完成（" + process.platform + "）");
}

function taskDoctor() {
  const show = (name, cmd, args) => {
    const cmdline = [cmd, ...args].join(" ");
    const r = isWin ? spawnSync(cmdline, { encoding: "utf8", shell: true }) : spawnSync(cmd, args, { encoding: "utf8" });
    console.log(name + ": " + (r.status === 0 ? String(r.stdout || "").trim().split("\n")[0] : "不可用"));
  };
  console.log("platform: " + process.platform + " " + process.arch + " | node " + process.version);
  show("cargo", "cargo", ["-V"]);
  show("rustc", "rustc", ["-V"]);
  show("python", findPython() || "python3", ["-V"]);
  show("npm", isWin ? "npm.cmd" : "npm", ["-v"]);
  console.log("data: " + (hasData() ? "就绪（data/）" : "缺少 data/ 原版资料"));
  const targets = spawnSync("rustup", ["target", "list", "--installed"], { encoding: "utf8" });
  console.log("rust targets: " + (targets.status === 0 ? targets.stdout.trim().split(/\s+/).join(", ") : "未知"));
}

const tasks = {
  doctor: taskDoctor,
  test: taskTest,
  web: taskWeb,
  stage: taskStage,
  smoke: taskSmoke,
  e2e: taskE2e,
  camp: taskCamp,
  play: taskPlay,
  "play-all": taskPlayAll,
  gate: taskGate,
  package: taskPackage,
  ci: taskCi,
};

if (!tasks[task]) {
  console.error("未知任务：" + task + "（可用：" + Object.keys(tasks).join(" | ") + "）");
  process.exit(2);
}
tasks[task]();
