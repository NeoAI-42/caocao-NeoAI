#!/usr/bin/env node
// 跨平台构建/测试任务执行器（Windows Git Bash、macOS、Linux 都能运行）。
// 一般由 scripts/platform/win-remote.mjs 调用：Windows 构建机可达就在 Windows 上跑这个任务，
// 不可达时在本机跑同一个任务（回退）。
// 也可以直接运行：node scripts/platform/win-ci.mjs <任务>
// 任务：doctor | test | web | stage | smoke | e2e | camp | play | play-all | gate | package | ci |
//       webpkg | respack | android | release
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn, spawnSync } from "node:child_process";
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

function zipForOutput(src, out, { prefix = "", excludeDirs = [] } = {}) {
  const py = findPython();
  if (!py) fail("需要 python（python3 或 python）来生成 zip：" + out);
  fs.mkdirSync(path.dirname(out), { recursive: true });
  const code = [
    "import os,sys,zipfile",
    "src,out,prefix=sys.argv[1],sys.argv[2],sys.argv[3]",
    "ex=set(sys.argv[4:])",
    "with zipfile.ZipFile(out,'w',zipfile.ZIP_DEFLATED,compresslevel=6) as z:",
    "  for base,dirs,files in os.walk(src):",
    "    dirs[:]=[d for d in dirs if not d.startswith('.')]",
    "    for f in files:",
    "      if f.startswith('.') or f.endswith('.DS_Store'): continue",
    "      p=os.path.join(base,f)",
    "      rel=os.path.relpath(p,src).replace(os.sep,'/')",
    "      parts=rel.split('/')",
    "      if any(part in ex for part in parts): continue",
    "      arc=(prefix + '/' + rel) if prefix else rel",
    "      z.write(p, arc)",
  ].join("\n");
  run(py, ["-c", code, src, out, prefix, ...excludeDirs]);
}

function pyZipOp(op, zip, arg) {
  const py = findPython();
  if (!py) fail("需要 python（python3 或 python）处理 zip：" + zip);
  const code = {
    list: "import sys,zipfile\nz=zipfile.ZipFile(sys.argv[1])\nbad=z.testzip()\nprint('BADZIP:'+str(bad) if bad else '')\nfor n in z.namelist(): print(n)",
    extract: "import sys,zipfile\nzipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])",
  }[op];
  return run(py, ["-c", code, zip, ...(arg ? [arg] : [])]);
}

function listZip(zip) {
  const py = findPython();
  if (!py) fail("需要 python（python3 或 python）检查 zip：" + zip);
  const code = "import sys,zipfile\nz=zipfile.ZipFile(sys.argv[1])\nbad=z.testzip()\nif bad: raise SystemExit('损坏条目: '+bad)\nfor n in z.namelist(): print(n)";
  const r = spawnSync(py, ["-c", code, zip], { encoding: "utf8", cwd: root });
  if (r.status !== 0) fail("zip 校验失败：" + zip + "\n" + (r.stderr || ""));
  return String(r.stdout || "").split(/\r?\n/).filter(Boolean);
}

function unzipTo(zip, dest) {
  const py = findPython();
  if (!py) fail("需要 python（python3 或 python）解压 zip：" + zip);
  fs.mkdirSync(dest, { recursive: true });
  const code = "import sys,zipfile\nzipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])";
  run(py, ["-c", code, zip, dest]);
}

const RESOURCE_EXCLUDES = ["hd_ai_src", "hd_ai_out", "hd_src", "hd_preview", "hd_codex", "hd_handoff", "codex_hd_test"];

function gitOut(args) {
  const r = spawnSync("git", args, { cwd: root, encoding: "utf8" });
  return r.status === 0 ? String(r.stdout || "").trim() : "";
}

// 与 local-ci.sh 的命名/版本规则一致：
// - 外层（Mac 编排或 Windows 直接运行 release）传入 EKD5_VERSION / EKD5_NAME 时直接沿用（版本只 bump 一次）
// - 否则 main 分支且非测试包时 bump 修订号；非 main 或 EKD5_TEST_BUILD=1 按测试包命名，不改版本号
function releaseInfo({ bump = false } = {}) {
  let version = process.env.EKD5_VERSION || "";
  let name = process.env.EKD5_NAME || "";
  const branch = gitOut(["rev-parse", "--abbrev-ref", "HEAD"]) || "unknown";
  const sha = gitOut(["rev-parse", "--short", "HEAD"]) || "dev";
  const testBuild = process.env.EKD5_TEST_BUILD === "1" || branch !== "main";
  if (!version) {
    const mode = bump && !testBuild ? "bump" : "show";
    const r = spawnSync(process.execPath, [path.join(root, "scripts", "platform", "version.mjs"), mode], { encoding: "utf8" });
    if (r.status !== 0) fail("version.mjs " + mode + " 失败：" + (r.stderr || r.stdout || ""));
    version = String(r.stdout || "").trim();
  }
  if (!name) {
    if (testBuild) {
      const safe = branch.replace(/[^A-Za-z0-9._-]/g, "-");
      name = "曹操传原版-高清重置-v" + version + "-test-" + safe + "-" + sha;
    } else {
      name = "曹操传原版-高清重置-v" + version;
    }
  }
  const outDir = path.join(root, "dists", ...(testBuild ? ["test"] : []), name);
  return { version, name, testBuild, outDir };
}

function ensureOutDirs(outDir) {
  for (const sub of ["电脑安装包", "手机安装包", "网页安装包", "游戏源码"]) fs.mkdirSync(path.join(outDir, sub), { recursive: true });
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
  const cargoTarget = process.env.CARGO_TARGET_DIR ? path.resolve(process.env.CARGO_TARGET_DIR) : path.join(root, "target");
  const built = path.join(cargoTarget, "wasm32-unknown-unknown", "release", "ekd5_web.wasm");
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

function taskCli() {
  console.log("== 构建 CLI（cargo build --release --locked -p ekd5-cli）");
  cargo(["build", "--release", "--locked", "-p", "ekd5-cli"]);
}

function taskPlayAll() {
  console.log("== 全流程自动通关（play-all）");
  const bin = path.join(root, "target", "release", exe);
  if (!fs.existsSync(bin)) fail("缺少 CLI：" + bin + "（先 cargo build --release -p ekd5-cli）");
  const out = path.join(tmp, "play-all");
  fs.rmSync(out, { recursive: true, force: true });
  run(bin, ["play-all", "data", out, "40000000"]);
}

function taskCombos() {
  console.log("== 全组合基准（原版 / 功勋 / 金手指×原版 / 金手指×功勋；全分支通关、宝物道具、人物加入）");
  nodeScript("scripts/platform/premerge-combos.mjs", ["--out", path.join(tmp, "combos")]);
}

function taskGate() {
  taskTest();
  console.log("== [2] 构建 CLI 与 Web WASM");
  cargo(["build", "--release", "--locked", "-p", "ekd5-cli"]);
  taskWeb();
  taskE2e();
  taskCamp();
  taskPlay();
  taskCombos();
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
  const info = releaseInfo();
  ensureOutDirs(info.outDir);
  if (!fs.existsSync(path.join(root, "web", "ekd5_web.wasm"))) taskWeb();
  if (!fs.existsSync(path.join(root, "shell", "dist", "ekd5_web.wasm"))) taskStage();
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
  const dst = path.join(info.outDir, "电脑安装包", info.name + "-Windows电脑安装包.exe");
  fs.copyFileSync(installer, dst);
  fs.writeFileSync(path.join(info.outDir, ".version"), info.version + "\n");
  console.log("[win-ci] Windows 安装包：" + dst);
}

function taskWebPkg() {
  const info = releaseInfo();
  ensureOutDirs(info.outDir);
  ensureShellDeps();
  if (!fs.existsSync(path.join(root, "web", "ekd5_web.wasm"))) taskWeb();
  if (!fs.existsSync(path.join(root, "shell", "dist", "ekd5_web.wasm"))) taskStage();
  if (process.env.EKD5_SKIP_SMOKE !== "1") taskSmoke();
  console.log("== Web 安装包：打包 → 解压 → E2E");
  const zip = path.join(tmp, info.name + "-网页版.zip");
  fs.rmSync(zip, { force: true });
  zipForOutput(path.join(root, "shell", "dist"), zip);
  const unzipped = path.join(tmp, "web-unzip");
  fs.rmSync(unzipped, { recursive: true, force: true });
  unzipTo(zip, unzipped);
  nodeScript("shell/tests/package-e2e.mjs", ["--mode", "web", "--root", unzipped, "--data", "data", "--label", "web"]);
  const dir = path.join(info.outDir, "网页安装包");
  fs.mkdirSync(dir, { recursive: true });
  const dst = path.join(dir, info.name + "-网页版.zip");
  fs.copyFileSync(zip, dst);
  fs.writeFileSync(path.join(info.outDir, ".version"), info.version + "\n");
  console.log("[win-ci] Web 安装包：" + dst);
}

function taskRespack() {
  const info = releaseInfo();
  ensureOutDirs(info.outDir);
  if (!hasData()) fail("缺少 data/ 原版资料，无法生成资源包");
  console.log("== 含高清素材的资源包（打包并校验）");
  const resName = "资源包（安装完游戏需要导入）.zip";
  const zip = path.join(tmp, "resource-pack.zip");
  fs.rmSync(zip, { force: true });
  zipForOutput(path.join(root, "data"), zip, { prefix: "data", excludeDirs: RESOURCE_EXCLUDES });
  const entries = listZip(zip);
  for (const must of ["data/DATA.E5", "data/FONT.E5", "data/FACE.E5", "data/IMSG.E5", "data/hd/manifest.json"]) {
    if (!entries.includes(must)) fail("资源包缺少 " + must);
  }
  const hdCount = entries.filter((e) => /^data\/hd\/ai\/face\/.*\.webp$/.test(e)).length;
  if (hdCount < 228) fail("资源包高清头像不足：" + hdCount);
  const bad = entries.find((e) => new RegExp("^data/(" + RESOURCE_EXCLUDES.join("|") + ")/").test(e));
  if (bad) fail("资源包包含应排除的临时/派生目录：" + bad);
  const dst = path.join(info.outDir, resName);
  fs.copyFileSync(zip, dst);
  fs.writeFileSync(path.join(info.outDir, ".version"), info.version + "\n");
  console.log("[win-ci] resource pack PASS: " + resName + "（" + entries.length + " 个条目，高清头像 " + hdCount + "）");
}

function androidEnv() {
  const sdk = process.env.ANDROID_HOME || process.env.ANDROID_SDK_ROOT || path.join(os.homedir(), "android-sdk");
  let jdk = process.env.JAVA_HOME || "";
  if (!jdk) {
    const cands = isWin
      ? []
      : [path.join(os.homedir(), "jdk-17", "Contents", "Home")];
    jdk = cands.find((d) => fs.existsSync(path.join(d, "bin", "java"))) || "";
  }
  const javaExe = path.join(jdk, "bin", isWin ? "java.exe" : "java");
  const ndk = process.env.ANDROID_NDK_HOME || process.env.NDK_HOME || path.join(sdk, "ndk", "27.2.12479018");
  const adb = path.join(sdk, "platform-tools", isWin ? "adb.exe" : "adb");
  const buildTools = ["37.0.0", "36.0.0", "35.0.0"].map((v) => path.join(sdk, "build-tools", v)).find((d) => fs.existsSync(path.join(d, isWin ? "apksigner.bat" : "apksigner")));
  return { sdk, jdk, java: javaExe, ndk, adb, buildTools };
}

function androidToolchainOk() {
  const t = androidEnv();
  return !!(t.jdk && fs.existsSync(t.java) && fs.existsSync(path.join(t.ndk, "source.properties")) && fs.existsSync(t.adb) && t.buildTools && findPython());
}

function ensureGradleWrapper() {
  const propsFile = path.join(root, "shell", "src-tauri", "gen", "android", "gradle", "wrapper", "gradle-wrapper.properties");
  if (!fs.existsSync(propsFile)) return;
  let props = fs.readFileSync(propsFile, "utf8");
  const m = /distributionUrl=(.*)/.exec(props);
  if (!m) return;
  let url = m[1].trim();
  while (url.startsWith("distributionUrl=")) url = url.slice("distributionUrl=".length);
  url = url.replace(/\\:/g, ":");
  if (!/^https:\/\//.test(url)) return;
  const probe = (u) => {
    const tmpOut = path.join(tmp, "gradle-probe.bin");
    const r = spawnSync("curl", ["-sL", "--max-time", "12", "-r", "0-1023", "-o", tmpOut, "-w", "%{http_code}", u], { encoding: "utf8" });
    return r.status === 0 && /^(200|206)$/.test(String(r.stdout || "").trim());
  };
  let target = url;
  if (url.startsWith("https://services.gradle.org/") && !probe(url)) {
    const file = url.split("/").pop();
    const mirrorBase = (process.env.EKD5_GRADLE_MIRROR || "https://mirrors.cloud.tencent.com/gradle/").replace(/\/?$/, "/");
    const mirror = mirrorBase + file;
    if (probe(mirror)) {
      target = mirror;
      console.log("[win-ci] services.gradle.org 不可达，Gradle Wrapper 改用镜像：" + mirror);
    } else {
      console.warn("[win-ci] services.gradle.org 与镜像均不可达，继续使用原地址");
    }
  }
  const line = "distributionUrl=" + target.replace(/:/g, "\\:");
  if (m[0].trim() !== line) {
    props = props.replace(/distributionUrl=.*/, line);
    fs.writeFileSync(propsFile, props);
    console.log("[win-ci] Gradle Wrapper distributionUrl → " + target);
  }
}

function findApks(dir) {
  const out = [];
  if (!fs.existsSync(dir)) return out;
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, ent.name);
    if (ent.isDirectory()) out.push(...findApks(p));
    else if (ent.name.toLowerCase().endsWith(".apk")) out.push(p);
  }
  return out;
}

function taskAndroid() {
  const info = releaseInfo();
  ensureOutDirs(info.outDir);
  const tc = androidEnv();
  if (!androidToolchainOk()) {
    fail("Android 工具链不完整（需要 JDK 17、Android SDK platform-tools/build-tools、NDK 27.2.12479018 与 python）：" + JSON.stringify({ sdk: tc.sdk, jdk: tc.jdk, ndk: tc.ndk, buildTools: tc.buildTools }));
  }
  const env = { ...process.env, JAVA_HOME: tc.jdk, ANDROID_HOME: tc.sdk, ANDROID_SDK_ROOT: tc.sdk, NDK_HOME: tc.ndk, ANDROID_NDK_HOME: tc.ndk };
  env.PATH = [path.join(tc.jdk, "bin"), path.dirname(tc.adb), (env.PATH || "")].join(path.delimiter);
  const shellDir = path.join(root, "shell");
  if (!fs.existsSync(path.join(root, "shell", "src-tauri", "gen", "android"))) {
    runShell("npx tauri android init --ci --skip-targets-install", { cwd: shellDir, env });
  }
  run(process.execPath, [path.join(root, "scripts", "platform", "sync-android-icons.mjs")], { env });
  run(process.execPath, [path.join(root, "scripts", "platform", "patch-android-signing.mjs")], { env });
  // gradle wrapper 默认 10 秒超时；services.gradle.org 不可达时改用镜像（只改本机生成的 gen/，不进仓库）
  ensureGradleWrapper();
  const buildApk = (targets, label) => {
    console.log("== Android 构建（" + label + "：" + targets.join("+") + "）");
    runShell("npx tauri android build --debug --apk --target " + targets.join(" "), { cwd: shellDir, env });
    const apks = findApks(path.join(root, "shell", "src-tauri", "gen", "android")).sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs);
    if (!apks.length) fail("没有找到 APK");
    return apks[0];
  };
  // Windows 模拟器镜像是 x86_64，冒烟包需要带 x86_64 原生库；macOS Apple Silicon 模拟器是 arm64，用 aarch64 即可
  const smokeTargets = isWin ? ["aarch64", "x86_64"] : ["aarch64"];
  const smokeApk = buildApk(smokeTargets, "冒烟包");
  const smokeEntries = listZip(smokeApk);
  const abiDir = { aarch64: "arm64-v8a", x86_64: "x86_64" };
  for (const abi of smokeTargets) {
    if (!smokeEntries.includes("lib/" + abiDir[abi] + "/libekd5_app_lib.so")) fail("冒烟包缺少 " + abiDir[abi] + " 库");
  }
  const dataZip = ensureDataZipForSmoke();
  run(process.execPath, [path.join(root, "scripts", "platform", "android-smoke.mjs"), "--apk", smokeApk, "--zip", dataZip, "--label", "android"], { env });
  // 发布给手机的 APK 只带 arm64-v8a（与 local-ci 一致）
  const finalApk = buildApk(["aarch64"], "发布包");
  const entries = listZip(finalApk);
  if (!entries.includes("lib/arm64-v8a/libekd5_app_lib.so")) fail("APK 缺少 arm64-v8a 原生库");
  if (entries.includes("lib/x86_64/libekd5_app_lib.so")) fail("发布 APK 仍包含 x86_64 库，体积异常");
  const apksigner = path.join(tc.buildTools, isWin ? "apksigner.bat" : "apksigner");
  const sigR = spawnSync(apksigner, ["verify", "--verbose", "--min-sdk-version", "23", finalApk], { encoding: "utf8", env, shell: isWin });
  const sig = String(sigR.stdout || "") + String(sigR.stderr || "");
  for (const scheme of ["v1 scheme (JAR signing)", "v2 scheme (APK Signature Scheme v2)", "v3 scheme (APK Signature Scheme v3)"]) {
    if (!sig.includes("Verified using " + scheme + ": true")) fail("APK 签名校验失败（缺少 " + scheme + "）：\n" + sig);
  }
  const aapt = path.join(tc.buildTools, isWin ? "aapt.exe" : "aapt");
  const badging = spawnSync(aapt, ["dump", "badging", finalApk], { encoding: "utf8", env, shell: isWin });
  console.log(String(badging.stdout || "").split(/\r?\n/).slice(0, 3).join("\n"));
  const dst = path.join(info.outDir, "手机安装包", info.name + "-Android.apk");
  fs.copyFileSync(finalApk, dst);
  fs.writeFileSync(path.join(info.outDir, ".version"), info.version + "\n");
  console.log("[win-ci] Android APK：" + dst);
}

// 子任务并发执行：每个任务起一个本脚本进程，stdout 继承
function spawnTask(name, envExtra = {}) {
  return new Promise((resolve) => {
    const child = spawn(process.execPath, [fileURLToPath(import.meta.url), name], {
      cwd: root,
      env: { ...process.env, ...envExtra },
      stdio: "inherit",
    });
    child.on("error", (e) => { console.error("[win-ci] 启动任务 " + name + " 失败：" + e.message); resolve(1); });
    child.on("close", (code) => resolve(code === null ? 1 : code));
  });
}

// 后台预热 Android 模拟器：让启动时间与前面的编译重叠（android-smoke 发现已连接设备会直接用它）
function prebootEmulator() {
  if (process.env.EKD5_SKIP_ANDROID === "1" || !androidToolchainOk()) return;
  const tc = androidEnv();
  const emulator = path.join(tc.sdk, "emulator", isWin ? "emulator.exe" : "emulator");
  if (!fs.existsSync(emulator)) return;
  const dev = spawnSync(tc.adb, ["devices"], { encoding: "utf8" });
  if (/^\S+\s+device$/m.test(String(dev.stdout || ""))) return;
  let avd = process.env.EKD5_ANDROID_AVD || "";
  if (!avd) {
    const list = spawnSync(emulator, ["-list-avds"], { encoding: "utf8" });
    const avds = String(list.stdout || "").split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
    if (avds.includes("ekd5test")) avd = "ekd5test";
    else if (avds.length) avd = avds[0];
  }
  if (!avd) return;
  console.log("== 预热 Android 模拟器（后台）");
  try {
    const p = spawn(emulator, ["-avd", avd, "-no-window", "-no-audio", "-no-boot-anim", "-gpu", "swiftshader_indirect", "-no-snapshot-save"], { stdio: "ignore", detached: true });
    p.unref();
  } catch (e) { console.warn("[win-ci] 模拟器预热失败（忽略）：" + e.message); }
}

async function taskRelease() {
  const t0 = Date.now();
  const el = () => ((Date.now() - t0) / 1000).toFixed(1) + "s";
  const info = releaseInfo({ bump: true });
  console.log("== 发布构建：版本 " + info.version + "（" + info.name + "）→ " + info.outDir);
  // 同名版本目录先清空，防止上一次运行的旧产物冒充本次结果
  fs.rmSync(info.outDir, { recursive: true, force: true });
  ensureOutDirs(info.outDir);
  ensureDataZipForSmoke();
  prebootEmulator();

  // 关键路径尽量并发：
  //   A. 测试 → CLI 构建 → play-all / 前两关（根 target）
  //   B. WASM 构建（独立 target-wasm 目录，避开根 target 锁）→ stage → 浏览器冒烟 / Web 安装包
  //   C. 资源包打包（纯 python zip）
  //   D. Android 构建+模拟器冒烟 / Windows 安装包（等 stage 后启动）
  const pWeb = spawnTask("web", { CARGO_TARGET_DIR: path.join(root, "target-wasm") });
  const pTest = spawnTask("test");
  const pRes = spawnTask("respack");
  const pCli = pTest.then((c) => (c === 0 ? spawnTask("cli") : 1));

  const webCode = await pWeb;
  console.log("[win-ci] web " + webCode + " @" + el());
  let stageCode = 1;
  if (webCode === 0) stageCode = await spawnTask("stage");
  console.log("[win-ci] stage " + stageCode + " @" + el());

  const jobs = [];
  if (stageCode === 0) {
    jobs.push(spawnTask("smoke"));
    jobs.push(spawnTask("webpkg", { EKD5_SKIP_SMOKE: "1" }));
    // shell/src-tauri/target 同一个 cargo 目标目录：android → package 串行，避免并发 cargo 争锁
    jobs.push((async () => {
      let c = 0;
      if (process.env.EKD5_SKIP_ANDROID === "1") console.log("[win-ci] 跳过 Android（EKD5_SKIP_ANDROID=1）");
      else if (androidToolchainOk()) c = await spawnTask("android");
      else console.log("[win-ci] 跳过 Android（本机缺少 JDK 17 / Android SDK / NDK / python 工具链）");
      if (c !== 0) return c;
      if (isWin && process.env.EKD5_SKIP_WINDOWS !== "1") return spawnTask("package");
      if (!isWin) console.log("[win-ci] 跳过 Windows 安装包（非 Windows 主机）");
      return 0;
    })());
  }
  const cliCode = await pCli;
  console.log("[win-ci] test/cli " + cliCode + " @" + el());
  if (cliCode === 0) {
    jobs.push(spawnTask("play-all"));
    jobs.push(spawnTask("play"));
  }
  const resCode = await pRes;
  console.log("[win-ci] respack " + resCode + " @" + el());
  const codes = await Promise.all(jobs);
  const failed = [webCode, stageCode, cliCode, resCode, ...codes].filter((c) => c !== 0);
  if (failed.length) fail("发布步骤有失败（退出码：" + failed.join(",") + "）@" + el());
  console.log("[win-ci] release 完成（" + process.platform + "）@" + el() + "：" + info.outDir);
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
  cli: taskCli,
  package: taskPackage,
  ci: taskCi,
  webpkg: taskWebPkg,
  respack: taskRespack,
  android: taskAndroid,
  release: taskRelease,
};

if (!tasks[task]) {
  console.error("未知任务：" + task + "（可用：" + Object.keys(tasks).join(" | ") + "）");
  process.exit(2);
}
Promise.resolve(tasks[task]()).catch((e) => fail(String(e && e.stack || e)));
