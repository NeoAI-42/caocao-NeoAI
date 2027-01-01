// Playwright 浏览器启动选项（共享）：优先环境变量 CHROME_PATH；macOS/Windows 用系统 Chrome（或 Edge）；
// 都没有时用 Playwright 自带 Chromium（需要 npx playwright install chromium）。
import fs from "node:fs";
import path from "node:path";

function candidates() {
  const list = [];
  if (process.platform === "darwin") list.push("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome");
  if (process.platform === "win32") {
    const pf = process.env.ProgramFiles || "C:/Program Files";
    const pf86 = process.env["ProgramFiles(x86)"] || "C:/Program Files (x86)";
    list.push(
      path.join(pf, "Google", "Chrome", "Application", "chrome.exe"),
      path.join(pf86, "Google", "Chrome", "Application", "chrome.exe"),
      path.join(pf86, "Microsoft", "Edge", "Application", "msedge.exe"),
      path.join(pf, "Microsoft", "Edge", "Application", "msedge.exe"),
    );
  }
  return list;
}

export function browserLaunchOptions(extra = {}) {
  // Windows 无头 Chrome 的 GPU 画布容易 context lost（刚画完就被清空）；无头测试统一走软件渲染
  const args = ["--no-sandbox", ...(process.platform === "win32" ? ["--disable-gpu"] : [])];
  const opts = { headless: true, args, ...extra };
  if (process.env.CHROME_PATH) {
    opts.executablePath = process.env.CHROME_PATH;
  } else {
    const found = candidates().find((p) => fs.existsSync(p));
    if (found) opts.executablePath = found;
  }
  return opts;
}
