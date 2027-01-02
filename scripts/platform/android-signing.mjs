// 安卓发布包固定签名（所有构建机必须使用同一把 ekd5-debug.keystore）。
// v1.0.11 / v1.0.12 起对外分发的 APK 都是这把证书（SHA-256 见下）；重新生成或换机器自动生成 debug.keystore
// 会让小米等手机的“覆盖安装/更新”报签名不一致，必须卸载重装。
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";

export const ANDROID_CERT_SHA256 = "F3:F1:8C:9C:D5:06:10:34:B8:30:3B:3C:44:77:42:65:D1:E0:DD:C4:A7:FE:FF:D0:E0:B6:BA:9C:A5:73:1C:BD";
export const ANDROID_CERT_SHA256_COMPACT = ANDROID_CERT_SHA256.replace(/:/g, "").toLowerCase();

export function androidKeystorePath() {
  return process.env.EKD5_ANDROID_KEYSTORE || path.join(os.homedir(), ".android", "ekd5-debug.keystore");
}

function keytoolCandidates() {
  const exe = process.platform === "win32" ? "keytool.exe" : "keytool";
  const out = [];
  if (process.env.JAVA_HOME) out.push(path.join(process.env.JAVA_HOME, "bin", exe));
  out.push(path.join(os.homedir(), "jdk-17", "Contents", "Home", "bin", exe));
  out.push(exe);
  return out;
}

export function verifyAndroidKeystore(keystore = androidKeystorePath()) {
  if (!fs.existsSync(keystore)) {
    return { ok: false, error: "找不到安卓共享签名 keystore：" + keystore + "。请从 winA 复制 ~/.android/ekd5-debug.keystore 到同一路径；不要重新生成，否则已安装用户无法直接更新。" };
  }
  let text = "";
  let lastError = "";
  for (const bin of keytoolCandidates()) {
    if (bin.includes(path.sep) && !fs.existsSync(bin)) continue;
    const r = spawnSync(bin, ["-list", "-v", "-keystore", keystore, "-storepass", "android", "-alias", "androiddebugkey"], { encoding: "utf8" });
    if (r.error) { lastError = r.error.message; continue; }
    text = String(r.stdout || "") + String(r.stderr || "");
    if (/SHA256:/i.test(text)) break;
  }
  const m = /SHA256:\s*([0-9A-F:]+)/i.exec(text);
  const digest = m ? m[1].toUpperCase() : "";
  if (!digest) {
    return { ok: false, error: "无法读取安卓签名证书指纹（" + keystore + "）" + (lastError ? "：" + lastError : "") };
  }
  if (digest !== ANDROID_CERT_SHA256) {
    return { ok: false, digest, error: "安卓签名证书指纹不一致：当前 " + digest + "，必须为 " + ANDROID_CERT_SHA256 + "。请使用共享的 " + keystore + "，不要重新生成，否则小米等手机更新会提示签名不一致。" };
  }
  return { ok: true, digest, keystore };
}

export function verifyAndroidApk(apk, apksigner, env = process.env) {
  if (!fs.existsSync(apk)) return { ok: false, error: "找不到 APK：" + apk };
  if (!apksigner || !fs.existsSync(apksigner)) return { ok: false, error: "找不到 apksigner：" + apksigner };
  const r = spawnSync(apksigner, ["verify", "--verbose", "--print-certs", "--min-sdk-version", "23", apk], {
    encoding: "utf8", env, shell: process.platform === "win32", maxBuffer: 8 * 1024 * 1024,
  });
  const out = String(r.stdout || "") + "\n" + String(r.stderr || "");
  if (r.error) return { ok: false, error: "apksigner 执行失败：" + r.error.message };
  for (const scheme of ["v1 scheme (JAR signing)", "v2 scheme (APK Signature Scheme v2)", "v3 scheme (APK Signature Scheme v3)"]) {
    if (!out.includes("Verified using " + scheme + ": true")) return { ok: false, error: "APK 签名校验失败（缺少 " + scheme + "）：\n" + out };
  }
  // 旧版 apksigner 输出 “Signer #1 certificate SHA-256 digest”，37+ 输出 “V3.0 Signer: certificate SHA-256 digest”
  const m = /certificate SHA-256 digest:\s*([0-9a-f]{64})/i.exec(out);
  const digest = m ? m[1].toLowerCase() : "";
  if (digest !== ANDROID_CERT_SHA256_COMPACT) {
    return { ok: false, digest, error: "APK 签名证书不符：实际 " + (digest || "未识别") + "，要求 " + ANDROID_CERT_SHA256_COMPACT + "（" + ANDROID_CERT_SHA256 + "）。请固定使用共享的 ekd5-debug.keystore。" };
  }
  return { ok: true, digest, output: out };
}
