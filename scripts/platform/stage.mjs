#!/usr/bin/env node
// 组装原生外壳使用的前端目录 shell/dist：严格白名单，拒绝符号链接，绝不拷贝原版资料。
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { execSync } from "node:child_process";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const web = path.join(root, "web");
const out = path.join(root, "shell", "dist");

const ALLOW = [
  "index.html", "ekd5.js", "portraits.js", "host.js", "materials.js", "install.js", "saveio.js", "guide.js", "guide-data.js", "manifest.webmanifest", "sw.js", "ekd5_web.wasm",
  "fonts/nanum-gothic-coding.css", "fonts/NanumGothicCoding-Bold.ttf", "fonts/OFL.txt",
  "ui/wood.jpg", "ui/paper.jpg", "ui/plate.jpg", "ui/seal.jpg",
  "icons/icon-32.png", "icons/icon-180.png", "icons/icon-192.png", "icons/icon-512.png",
];
const BANNED = /\.(e5|eex|wav|m4a|mp4|avi|mp3)$/i;
// 攻略数据由 scripts/guide-data.py 从原版资料预生成，仓库与 CI 里通常不存在；缺省时游戏内显示“攻略数据未生成”。
const OPTIONAL = new Set(["guide-data.js"]);

function version() {
  if (process.env.EKD5_VERSION) return process.env.EKD5_VERSION;
  try {
    return execSync("git rev-parse --short HEAD", { cwd: root }).toString().trim() || "dev";
  } catch (_) {
    return "dev";
  }
}

function lstat(p) {
  try { return fs.lstatSync(p); } catch (_) { return null; }
}

const ver = version();
if (lstat(web + "/data")) {
  const st = lstat(web + "/data");
  if (!st.isSymbolicLink()) throw new Error("web/data 存在且不是符号链接，拒绝继续（请检查是否误放了资料）");
}

fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });

for (const rel of ALLOW) {
  const src = path.join(web, rel);
  const st = lstat(src);
  if (!st) {
    if (OPTIONAL.has(rel)) continue;
    if (rel === "ekd5_web.wasm") throw new Error("缺少 web/ekd5_web.wasm，请先执行 ./scripts/build-web.sh");
    throw new Error("缺少前端文件: " + rel);
  }
  if (st.isSymbolicLink() || !st.isFile()) throw new Error("拒绝非普通文件: " + rel);
  if (BANNED.test(rel)) throw new Error("禁止打包资料文件: " + rel);
  const dst = path.join(out, rel);
  fs.mkdirSync(path.dirname(dst), { recursive: true });
  fs.copyFileSync(src, dst);
}

// 随包附带许可证与第三方声明
for (const rel of ["LICENSE", "THIRD_PARTY_NOTICES.md"]) {
  const src = path.join(root, rel);
  const st = lstat(src);
  if (!st || !st.isFile()) throw new Error("缺少许可文件: " + rel);
  fs.copyFileSync(src, path.join(out, rel));
}

// 注入版本号（保持与现有 web 部署的 BUILD_VER 机制一致）
const jsPath = path.join(out, "ekd5.js");
let js = fs.readFileSync(jsPath, "utf8");
const marker = 'const BUILD_VER = "dev";';
if (!js.includes(marker)) throw new Error("未找到 BUILD_VER 替换目标");
js = js.replace(marker, 'const BUILD_VER = ' + JSON.stringify(ver) + ';');
fs.writeFileSync(jsPath, js);
const htmlPath = path.join(out, "index.html");
let html = fs.readFileSync(htmlPath, "utf8");
if (!html.includes('name="app-version"')) throw new Error("未找到 app-version meta");
html = html.replace(/(<meta name="app-version" content=")[^"]*(")/, "$1" + ver + "$2");
for (const name of ["ekd5.js", "portraits.js"]) {
  html = html.replace(`src="${name}"`, `src="${name}?v=${encodeURIComponent(ver)}"`);
}
fs.writeFileSync(htmlPath, html);

// 校验 index.html 引用的本地上场脚本/样式/图标都已打包（防止漏掉 saveio.js 等导致原生端脚本 404）
{
  const refs = [];
  for (const m of html.matchAll(/<script\b[^>]*\bsrc="([^"]+)"/gi)) refs.push(m[1]);
  for (const m of html.matchAll(/<link\b[^>]*\bhref="([^"]+)"/gi)) refs.push(m[1]);
  const missing = [];
  for (const raw of refs) {
    if (/^(https?:)?\/\//i.test(raw) || /^(data|blob):/i.test(raw) || raw.startsWith("#")) continue;
    const rel = raw.split("?")[0].split("#")[0];
    if (!rel) continue;
    const file = path.join(out, rel);
    if (!fs.existsSync(file) || !fs.statSync(file).isFile()) missing.push(rel);
  }
  if (missing.length) throw new Error("index.html 引用了未打包的前端文件: " + [...new Set(missing)].join(", "));
}

// 复核产物：普通文件、无资料扩展名、无 data 目录
function walk(dir, base = "") {
  let n = 0;
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    const rel = base ? base + "/" + ent.name : ent.name;
    const full = path.join(dir, ent.name);
    const st = fs.lstatSync(full);
    if (st.isSymbolicLink()) throw new Error("产物包含符号链接: " + rel);
    if (st.isDirectory()) {
      if (ent.name === "data") throw new Error("产物包含 data 目录");
      n += walk(full, rel);
    } else if (st.isFile()) {
      if (BANNED.test(rel)) throw new Error("产物包含资料文件: " + rel);
      n++;
    }
  }
  return n;
}
const count = walk(out);
console.log("staged " + count + " files → shell/dist (version " + ver + ")");
