#!/usr/bin/env node
// 安卓 APK 同时启用 v1(JAR) + v2 + v3 签名，并写入系统栏安全区/返回键桥接：
// 只签 v2 时，Android 7.0 以下或部分厂商安装器会报“安装包未包含任何证书”。
// 必须在 tauri android init 之后、tauri android build 之前执行（可重复执行）。
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { patchAndroidMain } from "./patch-android-main.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const file = path.join(root, "shell", "src-tauri", "gen", "android", "app", "build.gradle.kts");
if (!fs.existsSync(file)) {
  console.error("未找到 " + file + "，请先执行 npx tauri android init");
  process.exit(1);
}
let src = fs.readFileSync(file, "utf8");
// tauri android init 在 Windows 上生成 CRLF 行尾，匹配/插入都要兼容 \r\n
const block = [
  "android {",
  "    signingConfigs {",
  "        getByName(\"debug\") {",
  "            // 老系统和部分厂商安装器只认 v1（JAR）签名，只签 v2 会报“安装包未包含任何证书”",
  "            enableV1Signing = true",
  "            enableV2Signing = true",
  "            enableV3Signing = true",
  "        }",
  "    }",
  "",
].join("\n");
if (!src.includes("enableV1Signing")) {
  const marker = src.match(/android \{\r?\n/);
  if (!marker) {
    console.error("未找到 android { 配置块：" + file);
    process.exit(1);
  }
  const eol = marker[0].endsWith("\r\n") ? "\r\n" : "\n";
  src = src.replace(marker[0], (eol === "\r\n" ? block.replace(/\n/g, "\r\n") : block) + eol);
  fs.writeFileSync(file, src);
  console.log("android signing: enabled v1 + v2 + v3");
} else if (!src.includes("enableV3Signing")) {
  src = src.replace("enableV2Signing = true", "enableV2Signing = true\n            enableV3Signing = true");
  fs.writeFileSync(file, src);
  console.log("android signing: added v3 (v1 + v2 + v3)");
} else {
  console.log("android signing: v1 + v2 + v3 already enabled");
}
if (!patchAndroidMain()) process.exit(1);
