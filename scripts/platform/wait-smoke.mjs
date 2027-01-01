#!/usr/bin/env node
// 等待并校验冒烟测试结果文件。用法：node wait-smoke.mjs <result.json> [timeoutSec]
import fs from "node:fs";
const [file, secArg] = process.argv.slice(2);
if (!file) { console.error("usage: wait-smoke.mjs <result.json> [timeoutSec]"); process.exit(2); }
const timeout = Number(secArg || 120) * 1000;
const requireData = process.env.EKD5_REQUIRE_DATA === "1";
const requireFull = process.env.EKD5_REQUIRE_FULL === "1";
const deadline = Date.now() + timeout;
while (Date.now() < deadline) {
  if (fs.existsSync(file)) {
    let j = null;
    try { j = JSON.parse(fs.readFileSync(file, "utf8")); } catch (_) {}
    if (j && typeof j.ok === "boolean") {
      let d = {};
      try { d = JSON.parse(j.detail || "{}"); } catch (_) {}
      const fullOk = !requireFull || (d.full && d.full.ok === true);
      const ok = j.ok === true && d.wasm === true && d.storeOk === true && fullOk && (!requireData || (d.dataReady === true && d.nonblank > 0));
      console.log("smoke result:", JSON.stringify(j));
      if (ok) process.exit(0);
      console.error("smoke criteria not met, requireData=" + requireData);
      process.exit(1);
    }
  }
  await new Promise((r) => setTimeout(r, 500));
}
console.error("smoke timeout waiting for " + file);
process.exit(1);
