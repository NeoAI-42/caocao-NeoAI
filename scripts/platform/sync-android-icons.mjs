#!/usr/bin/env node
// 把仓库内已生成好的 Android 图标（src-tauri/icons/android，由 icon-source.jpg 经 tauri icon 生成）
// 同步进 tauri android init 生成的工程资源目录，避免 APK 使用模板默认图标。
// 必须在 `tauri android init` 之后、`tauri android build` 之前执行，可重复执行。
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "../..");
const src = path.join(root, "shell", "src-tauri", "icons", "android");
const res = path.join(root, "shell", "src-tauri", "gen", "android", "app", "src", "main", "res");

if (!fs.existsSync(res)) {
  console.error("未找到 " + res + "，请先执行 npx tauri android init");
  process.exit(1);
}
const expect = ["mipmap-mdpi", "mipmap-hdpi", "mipmap-xhdpi", "mipmap-xxhdpi", "mipmap-xxxhdpi"];
for (const d of expect) {
  for (const f of ["ic_launcher.png", "ic_launcher_round.png", "ic_launcher_foreground.png"]) {
    if (!fs.existsSync(path.join(src, d, f))) {
      console.error("缺少 Android 图标源文件：" + path.join(src, d, f) + "（请用 tauri icon 从 shell/src-tauri/resources/icon-source.jpg 重新生成）");
      process.exit(1);
    }
  }
}

// 清掉模板默认图标与旧的自适应 XML，避免与仓库图标混用
for (const name of fs.readdirSync(res)) {
  if (name.startsWith("mipmap-")) fs.rmSync(path.join(res, name), { recursive: true, force: true });
}
for (const rel of ["drawable/ic_launcher_background.xml", "drawable-v24/ic_launcher_foreground.xml"]) {
  fs.rmSync(path.join(res, rel), { force: true });
}

function copyDir(from, to) {
  fs.mkdirSync(to, { recursive: true });
  for (const ent of fs.readdirSync(from, { withFileTypes: true })) {
    const f = path.join(from, ent.name);
    const t = path.join(to, ent.name);
    if (ent.isDirectory()) copyDir(f, t);
    else fs.copyFileSync(f, t);
  }
}
copyDir(src, res);

const got = fs.readFileSync(path.join(res, "mipmap-xxxhdpi", "ic_launcher.png"));
const want = fs.readFileSync(path.join(src, "mipmap-xxxhdpi", "ic_launcher.png"));
if (!got.equals(want)) {
  console.error("Android 图标同步校验失败");
  process.exit(1);
}
console.log("android icons: synced from icons/android -> " + path.relative(root, res));
