#!/usr/bin/env node
// Windows 优先的构建/测试入口：
//   1. 读取本机配置（环境变量优先，其次仓库根目录的 .env.local，两者都不进 Git）：
//        EKD5_WIN_HOST   Windows 构建机 ssh 主机别名，可用逗号/空格写多个候选，按顺序探测
//        EKD5_WIN_DIR    Windows 构建机上的工作目录（Git Bash 风格路径，如 /c/work/ekd5）
//   2. 任一候选 ssh 可达 → 同步源码（远端缺 data/ 时同步资料）→ 远端执行 scripts/platform/win-ci.mjs 任务
//      → 任务结束后取回远端 dists/
//   3. 未配置或全部不可达 → 本机执行同一任务（回退），并明确打印原因
// 用法：node scripts/platform/win-remote.mjs <任务> [--local] [--probe]
// 任务同 win-ci.mjs：doctor | test | web | stage | smoke | e2e | camp | play | play-all | gate | package | ci | webpkg | respack | android | release
// 环境变量：EKD5_LOCAL=1 强制本机执行；EKD5_WIN_HOST / EKD5_WIN_DIR 见上。
import fs from "node:fs";
import path from "node:path";
import { spawn, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const args = process.argv.slice(2);
const flags = new Set(args.filter((a) => a.startsWith("--")));
const task = args.find((a) => !a.startsWith("--")) || "gate";

function loadDotEnv() {
  const file = path.join(root, ".env.local");
  if (!fs.existsSync(file)) return;
  for (const line of fs.readFileSync(file, "utf8").split(/\r?\n/)) {
    const m = line.match(/^\s*([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(.*?)\s*$/);
    if (!m) continue;
    if (process.env[m[1]] === undefined) process.env[m[1]] = m[2].replace(/^['"]|['"]$/g, "");
  }
}
loadDotEnv();

const hosts = String(process.env.EKD5_WIN_HOST || "").split(/[,\s]+/).map((s) => s.trim()).filter(Boolean);
const winDir = String(process.env.EKD5_WIN_DIR || "").trim();
const sshOpts = ["-o", "BatchMode=yes", "-o", "ConnectTimeout=6", "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=4", "-o", "LogLevel=ERROR"];

function q(s) { return "'" + String(s).replace(/'/g, "'\\''") + "'"; }

function sshSync(host, command, opts = {}) {
  return spawnSync("ssh", [...sshOpts, host, command], { encoding: "utf8", ...opts });
}

function sshPipe(host, command, localCmd, localArgs, cwd = root) {
  return new Promise((resolve) => {
    const src = spawn(localCmd, localArgs, { cwd, stdio: ["ignore", "pipe", "inherit"], env: { ...process.env, COPYFILE_DISABLE: "1" } });
    const dst = spawn("ssh", [...sshOpts, "-T", host, command], { stdio: ["pipe", "inherit", "inherit"] });
    src.stdout.pipe(dst.stdin);
    src.on("error", (e) => { console.error("[win-remote] " + localCmd + " 启动失败：" + e.message); });
    dst.on("error", (e) => { console.error("[win-remote] ssh 启动失败：" + e.message); });
    src.on("close", () => {});
    dst.on("close", (code) => resolve(code === null ? 1 : code));
  });
}

// 从远端拉取：ssh 的 stdout → 本地 tar 的 stdin
function sshPull(host, command, localCmd, localArgs, cwd = root) {
  return new Promise((resolve) => {
    const src = spawn("ssh", [...sshOpts, "-T", host, command], { stdio: ["ignore", "pipe", "inherit"] });
    const dst = spawn(localCmd, localArgs, { cwd, stdio: ["pipe", "inherit", "inherit"] });
    src.stdout.pipe(dst.stdin);
    src.on("error", (e) => { console.error("[win-remote] ssh 启动失败：" + e.message); });
    dst.on("error", (e) => { console.error("[win-remote] " + localCmd + " 启动失败：" + e.message); });
    dst.on("close", (code) => resolve(code === null ? 1 : code));
  });
}

function probeHost(host) {
  if (!winDir) return { ok: false, reason: "未配置 EKD5_WIN_DIR" };
  const r = sshSync(host, "echo ekd5-ok", { timeout: 20000 });
  if (r.status === 0 && String(r.stdout || "").includes("ekd5-ok")) return { ok: true };
  return { ok: false, reason: r.error ? r.error.message : "ssh 探测失败（退出码 " + r.status + "）" };
}

function pickHost() {
  for (const host of hosts) {
    const p = probeHost(host);
    if (p.ok) return { host };
    console.error("[win-remote] Windows 候选不可用：" + host + "（" + p.reason + "）");
  }
  return { host: null, reason: hosts.length ? "全部 Windows 候选不可达" : "未配置 EKD5_WIN_HOST" };
}

function runLocal(why) {
  console.log("[win-remote] 本机执行任务 " + task + "（" + why + "）");
  const r = spawnSync(process.execPath, [path.join(root, "scripts", "platform", "win-ci.mjs"), task], { stdio: "inherit", cwd: root });
  process.exit(r.status === null ? 1 : r.status);
}

async function syncSource(host) {
  console.log("[win-remote] 同步源码 → " + host + ":" + winDir);
  const items = [".agents", ".githooks", ".github", ".git", ".gitignore", ".gitlab-ci.yml", "AGENTS.md", "CLAUDE.md", "Cargo.lock", "Cargo.toml", "LICENSE", "README.md", "THIRD_PARTY_NOTICES.md", "crates", "docs", "re", "scripts", "shell", "web"];
  const excludes = ["shell/node_modules", "shell/src-tauri/target", "shell/src-tauri/gen", "shell/dist", "shell/test-results", "web/data", "web/ekd5_web.wasm", "web/guide-data.js", "re/out", "._*", "*/._*", ".DS_Store", "*/.DS_Store"];
  const tarArgs = ["-C", root, "-czf", "-", ...excludes.flatMap((e) => ["--exclude", e]), ...items];
  // macOS 打包产生的 ._* AppleDouble 残留会让 Windows 上的 Rust/Tauri 构建读到非 UTF-8 文件而失败，解包后清理
  const prune = "\\( -name node_modules -o -name target \\) -prune -o";
  const clean = "cd " + q(winDir) + " && find . " + prune + " -name '._*' -type f -exec rm -f {} + && find . " + prune + " -name '.DS_Store' -type f -exec rm -f {} +";
  const code = await sshPipe(host, "mkdir -p " + q(winDir) + " && tar -xzf - -C " + q(winDir) + " && " + clean, "tar", tarArgs);
  if (code !== 0) { console.error("[win-remote] 源码同步失败（exit " + code + "）"); process.exit(code || 1); }
}

function remoteHasData(host) {
  const r = sshSync(host, "cd " + q(winDir) + " && [ -f data/DATA.E5 ] && [ -f data/FONT.E5 ] && [ -f data/FACE.E5 ] && [ -f data/IMSG.E5 ] && [ -f data/hd/manifest.json ]");
  return r.status === 0;
}

async function syncData(host) {
  console.log("[win-remote] 同步 data/ 资料 → " + host + ":" + winDir + "/data");
  const excludes = ["data/hd_ai_src", "data/hd_ai_out", "data/hd_src", "data/hd_preview", "data/hd_codex", "data/hd_handoff", "data/codex_hd_test", ".DS_Store"];
  const tarArgs = ["-C", root, "-czf", "-", ...excludes.flatMap((e) => ["--exclude", e]), "data"];
  const code = await sshPipe(host, "mkdir -p " + q(winDir) + " && tar -xzf - -C " + q(winDir), "tar", tarArgs);
  if (code !== 0) { console.error("[win-remote] data 同步失败（exit " + code + "）"); process.exit(code || 1); }
}

function fetchDists(host) {
  // 发布流程只取回本次版本目录（远端 dists 可能积累几百 MB 旧测试包，整目录取回很慢）
  const rel = process.env.EKD5_NAME
    ? "dists/" + (process.env.EKD5_TEST_BUILD === "1" ? "test/" : "") + process.env.EKD5_NAME
    : "dists";
  const check = sshSync(host, "cd " + q(winDir) + " && [ -d " + q(rel) + " ]");
  if (check.status !== 0) return 0;
  // 产物本身是压缩包（apk/zip/exe），tar 不再二次 gzip：省两端 CPU，局域网传输更快
  return sshPull(host, "cd " + q(winDir) + " && tar -cf - " + q(rel), "tar", ["-xf", "-", "-C", root]);
}

// 同一远端工作目录上的 cargo/tauri 并发会互相等文件锁甚至死锁 → 用目录锁串行化，30 分钟未释放视为残留
async function acquireRemoteLock(host) {
  const lock = ".ekd5-win-lock";
  let waited = 0;
  for (;;) {
    const cmd = "cd " + q(winDir) + " && (mkdir " + lock + " 2>/dev/null && echo ok) || ( [ -n \"$(find " + lock + " -maxdepth 0 -mmin +30 2>/dev/null)\" ] && rm -rf " + lock + " && echo retry ) || echo busy";
    const r = sshSync(host, cmd);
    const out = String(r.stdout || "").trim();
    if (out === "ok") return;
    if (out === "busy") {
      if (waited % 60 === 0) console.log("[win-remote] 等待其他 Windows 任务释放工作区锁…");
      waited++;
      await new Promise((res) => setTimeout(res, 5000));
    }
  }
}

function runRemote(host) {
  console.log("[win-remote] 远端执行任务 " + task + " @ " + host + ":" + winDir);
  const fwd = ["EKD5_NAME", "EKD5_VERSION", "EKD5_TEST_BUILD", "EKD5_SKIP_ANDROID", "EKD5_SKIP_WINDOWS", "EKD5_LABEL", "EKD5_DATA_ZIP"]
    .filter((k) => process.env[k] !== undefined && process.env[k] !== "")
    .map((k) => k + "=" + q(process.env[k])).join(" ");
  const cmd = "cd " + q(winDir) + " && export PATH=\"$HOME/.cargo/bin:$PATH\" && " + (fwd ? fwd + " " : "") + "node scripts/platform/win-ci.mjs " + task + "; code=$?; rm -rf .ekd5-win-lock; exit $code";
  const r = spawnSync("ssh", [...sshOpts, "-T", host, cmd], { stdio: "inherit", cwd: root });
  if (r.status !== 0) {
    console.error("[win-remote] 远端任务失败（退出码 " + r.status + "）");
    process.exit(r.status === null ? 1 : r.status);
  }
}

async function main() {
  if (flags.has("--probe")) {
    const picked = pickHost();
    if (picked.host) { console.log("reachable: " + picked.host); process.exit(0); }
    console.error("unreachable: " + picked.reason);
    process.exit(3);
  }
  if (flags.has("--local") || process.env.EKD5_LOCAL === "1") return runLocal("已指定本机执行");
  const picked = pickHost();
  if (!picked.host) return runLocal(picked.reason);
  await acquireRemoteLock(picked.host);
  try {
    await syncSource(picked.host);
    if (!remoteHasData(picked.host)) {
      if (!fs.existsSync(path.join(root, "data", "DATA.E5"))) {
        console.error("[win-remote] 远端缺少 data/ 且本机也没有 data/DATA.E5，无法同步资料");
        process.exit(1);
      }
      await syncData(picked.host);
    }
    runRemote(picked.host);
    if (task === "package" || task === "ci" || task === "release") {
      const code = await fetchDists(picked.host);
      if (code !== 0) console.error("[win-remote] dists 取回失败（exit " + code + "）");
      else console.log("[win-remote] 已取回远端 dists/");
    }
  } catch (e) {
    sshSync(picked.host, "cd " + q(winDir) + " && rm -rf .ekd5-win-lock");
    throw e;
  }
}

main().catch((e) => { console.error("[win-remote] " + (e && e.stack || e)); process.exit(1); });
