#!/usr/bin/env node
// 安卓 APK 同时启用 v1(JAR) + v2 + v3 签名，并写入系统栏安全区/返回键桥接：
// - 所有正式构建机固定使用同一把签名证书（~/.android/ekd5-debug.keystore），
//   否则小米等手机更新时会报“签名不一致”，必须卸载旧版才能安装。
// - 只签 v2 时，Android 7.0 以下或部分厂商安装器会报“安装包未包含任何证书”。
// 必须在 tauri android init 之后、tauri android build 之前执行（可重复执行）。
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { patchAndroidMain } from "./patch-android-main.mjs";
import { ANDROID_CERT_SHA256, androidKeystorePath, verifyAndroidKeystore } from "./android-signing.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const appDir = path.join(root, "shell", "src-tauri", "gen", "android", "app");
const file = path.join(appDir, "build.gradle.kts");
if (!fs.existsSync(file)) {
  console.error("未找到 " + file + "，请先执行 npx tauri android init");
  process.exit(1);
}
const ephemeral = process.env.EKD5_ANDROID_EPHEMERAL_KEY === "1";
let storeName = "";
if (!ephemeral) {
  const k = verifyAndroidKeystore();
  if (!k.ok) {
    console.error("[android-signing] " + k.error);
    process.exit(1);
  }
  storeName = "ekd5-signing.jks";
  fs.copyFileSync(androidKeystorePath(), path.join(appDir, storeName));
}

let src = fs.readFileSync(file, "utf8");
// tauri android init 在 Windows 上生成 CRLF 行尾，匹配/插入都要兼容 \r\n
const eol = src.includes("\r\n") ? "\r\n" : "\n";
const lines = [
  "    signingConfigs {",
  "        getByName(\"debug\") {",
];
if (storeName) {
  lines.push(
    "            // 所有版本固定使用同一把发布签名；勿重新生成 keystore（指纹 " + ANDROID_CERT_SHA256 + "）",
    "            storeFile = file(\"" + storeName + "\")",
    "            storePassword = \"android\"",
    "            keyAlias = \"androiddebugkey\"",
    "            keyPassword = \"android\"",
  );
}
lines.push(
  "            // 老系统和部分厂商安装器只认 v1（JAR）签名，只签 v2 会报“安装包未包含任何证书”",
  "            enableV1Signing = true",
  "            enableV2Signing = true",
  "            enableV3Signing = true",
  "        }",
  "    }",
);
const block = lines.join(eol);
// 替换整个 signingConfigs 块（旧版脚本/tauri 生成内容都兼容），保持幂等
const signRe = /^[ \t]*signingConfigs\s*\{\r?\n[\s\S]*?^\s{4}\}\s*\r?\n/m;
if (signRe.test(src)) {
  src = src.replace(signRe, block + eol);
} else {
  const marker = /^[ \t]*android\s*\{\r?\n/m.exec(src);
  if (!marker) {
    console.error("未找到 android { 配置块：" + file);
    process.exit(1);
  }
  src = src.replace(marker[0], marker[0] + block + eol);
}
fs.writeFileSync(file, src);
console.log("android signing: " + (ephemeral ? "ephemeral CI debug key" : ANDROID_CERT_SHA256) + " + v1/v2/v3");
if (!patchAndroidMain()) process.exit(1);
