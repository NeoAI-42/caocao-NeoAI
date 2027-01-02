#!/usr/bin/env node
// 校验发布 APK 同时具备 v1/v2/v3 签名，且证书必须与已分发版本的固定证书一致。
// 用法：node scripts/platform/verify-android-apk.mjs <apk> [apksigner路径]
import fs from "node:fs";
import path from "node:path";
import { verifyAndroidApk } from "./android-signing.mjs";

const [apkArg, sigArg] = process.argv.slice(2);
if (!apkArg) {
  console.error("用法: node scripts/platform/verify-android-apk.mjs <apk> [apksigner路径]");
  process.exit(2);
}
let apksigner = sigArg;
if (!apksigner) {
  const sdk = process.env.ANDROID_HOME || process.env.ANDROID_SDK_ROOT || path.join(process.env.HOME || "", "android-sdk");
  const exe = process.platform === "win32" ? "apksigner.bat" : "apksigner";
  for (const v of ["37.0.0", "36.0.0", "35.0.0"]) {
    const p = path.join(sdk, "build-tools", v, exe);
    if (fs.existsSync(p)) { apksigner = p; break; }
  }
}
const res = verifyAndroidApk(path.resolve(apkArg), apksigner);
if (!res.ok) {
  console.error("[android-signing] " + res.error);
  process.exit(1);
}
console.log("[android-signing] APK v1+v2+v3 校验通过，证书 SHA-256=" + res.digest);
