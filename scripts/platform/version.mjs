#!/usr/bin/env node
// 统一版本号工具（所有清单同步）。用法：
//   node scripts/platform/version.mjs show              打印当前版本
//   node scripts/platform/version.mjs bump [--minor|--major]   修订号 +1（正式包构建前调用）
//   node scripts/platform/version.mjs set v1.2.3        按指定版本同步（tag 构建）
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const tauriConf = path.join(root, "shell", "src-tauri", "tauri.conf.json");
const pkg = path.join(root, "shell", "package.json");
const pkgLock = path.join(root, "shell", "package-lock.json");
const indexHtml = path.join(root, "web", "index.html");
const cargoTomls = [
  path.join(root, "shell", "src-tauri", "Cargo.toml"),
  path.join(root, "crates", "ekd5", "Cargo.toml"),
  path.join(root, "crates", "ekd5-cli", "Cargo.toml"),
  path.join(root, "crates", "ekd5-web", "Cargo.toml"),
];
const cargoLocks = [
  path.join(root, "Cargo.lock"),
  path.join(root, "shell", "src-tauri", "Cargo.lock"),
];

function readVersion() {
  return JSON.parse(fs.readFileSync(tauriConf, "utf8")).version;
}
function norm(v) {
  const s = String(v || "").trim().replace(/^v/i, "");
  if (!/^\d+\.\d+\.\d+$/.test(s)) throw new Error("版本号必须为 X.Y.Z：" + v);
  return s;
}
function bump(cur, kind) {
  const [a, b, c] = norm(cur).split(".").map(Number);
  if (kind === "major") return (a + 1) + ".0.0";
  if (kind === "minor") return a + "." + (b + 1) + ".0";
  return a + "." + b + "." + (c + 1);
}
function setVersion(v) {
  const ver = norm(v);
  const conf = JSON.parse(fs.readFileSync(tauriConf, "utf8"));
  conf.version = ver;
  fs.writeFileSync(tauriConf, JSON.stringify(conf, null, 2) + "\n");
  const pj = JSON.parse(fs.readFileSync(pkg, "utf8"));
  pj.version = ver;
  fs.writeFileSync(pkg, JSON.stringify(pj, null, 2) + "\n");
  if (fs.existsSync(pkgLock)) {
    const lock = JSON.parse(fs.readFileSync(pkgLock, "utf8"));
    lock.version = ver;
    if (lock.packages && lock.packages[""]) lock.packages[""].version = ver;
    fs.writeFileSync(pkgLock, JSON.stringify(lock, null, 2) + "\n");
  }
  if (fs.existsSync(indexHtml)) {
    const html = fs.readFileSync(indexHtml, "utf8");
    const next = html.replace(/(<meta name="app-version" content=")[^"]*(")/, "$1" + ver + "$2");
    if (next === html) throw new Error("web/index.html 缺少 app-version meta");
    fs.writeFileSync(indexHtml, next);
  }
  for (const f of cargoTomls) {
    if (!fs.existsSync(f)) continue;
    let s = fs.readFileSync(f, "utf8");
    s = s.replace(/^(\[package\][\s\S]*?\nversion\s*=\s*")[^"]+(")/m, "$1" + ver + "$2");
    fs.writeFileSync(f, s);
  }
  for (const f of cargoLocks) {
    if (!fs.existsSync(f)) continue;
    let s = fs.readFileSync(f, "utf8");
    s = s.replace(/(name = "(?:ekd5|ekd5-cli|ekd5-web|ekd5-app)"\nversion = ")[^"]+(")/g, "$1" + ver + "$2");
    fs.writeFileSync(f, s);
  }
  return ver;
}

const [cmd = "show", arg = ""] = process.argv.slice(2);
try {
  if (cmd === "show") {
    console.log(readVersion());
  } else if (cmd === "bump") {
    const cur = readVersion();
    const kind = arg.replace(/^--/, "");
    const ver = bump(cur, kind === "minor" || kind === "major" ? kind : "patch");
    setVersion(ver);
    console.log(ver);
  } else if (cmd === "set") {
    if (!arg) throw new Error("缺少版本号");
    console.log(setVersion(arg));
  } else {
    throw new Error("未知命令：" + cmd);
  }
} catch (e) {
  console.error(String(e && e.message || e));
  process.exit(1);
}
