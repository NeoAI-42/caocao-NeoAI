#!/usr/bin/env node
// 把安卓的系统栏安全区与返回键桥接写入 MainActivity：
// - 在 edge-to-edge 下把状态栏/导航栏/挖孔 insets 以 CSS px 暴露给 WebView（window.Ekd5Android.getInsets）
// - 返回键先交给页面 __ekd5HandleBack（关闭攻略等浮层），未处理再交还系统
// 必须在 tauri android init 之后、tauri android build 之前执行（可重复执行；gen/ 不进仓库）。
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const androidDir = path.join(root, "shell", "src-tauri", "gen", "android", "app", "src", "main", "java");
const MARKER = "EKD5_ANDROID_MAIN_PATCH";

function findMainActivity(dir) {
  if (!fs.existsSync(dir)) return null;
  for (const name of fs.readdirSync(dir)) {
    const p = path.join(dir, name);
    let st;
    try { st = fs.statSync(p); } catch (_) { continue; }
    if (st.isDirectory()) { const hit = findMainActivity(p); if (hit) return hit; }
    else if (name === "MainActivity.kt") return p;
  }
  return null;
}

const TEMPLATE = [
  "__PACKAGE__",
  "",
  "// " + MARKER + "（由 scripts/platform/patch-android-main.mjs 写入，重新 init 后需再次执行）",
  "import android.graphics.Color",
  "import android.os.Bundle",
  "import android.webkit.JavascriptInterface",
  "import android.webkit.WebView",
  "import androidx.activity.OnBackPressedCallback",
  "import androidx.activity.SystemBarStyle",
  "import androidx.activity.enableEdgeToEdge",
  "import androidx.core.view.ViewCompat",
  "import androidx.core.view.WindowInsetsCompat",
  "",
  "class MainActivity : TauriActivity() {",
  "  private var webView: WebView? = null",
  "  // 系统栏安全区（CSS px）；原生线程更新，JavaBridge 线程读取",
  "  @Volatile private var insetsJson = \"{\\\"top\\\":0,\\\"right\\\":0,\\\"bottom\\\":0,\\\"left\\\":0}\"",
  "  private var topInset = 0f",
  "  private var rightInset = 0f",
  "  private var bottomInset = 0f",
  "  private var leftInset = 0f",
  "  private var insetsKnown = false",
  "",
  "  inner class InsetsBridge {",
  "    @JavascriptInterface",
  "    fun getInsets(): String = insetsJson",
  "  }",
  "",
  "  override fun onCreate(savedInstanceState: Bundle?) {",
  "    // 游戏界面始终深色，系统栏使用浅色图标，避免浅色系统主题下状态栏/导航键看不清",
  "    enableEdgeToEdge(",
  "      statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),",
  "      navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT)",
  "    )",
  "    super.onCreate(savedInstanceState)",
  "    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {",
  "      override fun handleOnBackPressed() {",
  "        val wv = webView",
  "        if (wv == null) {",
  "          isEnabled = false",
  "          onBackPressedDispatcher.onBackPressed()",
  "          isEnabled = true",
  "          return",
  "        }",
  "        wv.evaluateJavascript(",
  "          \"(function(){try{return !!(window.__ekd5HandleBack&&window.__ekd5HandleBack());}catch(e){return false;}})()\"",
  "        ) { result ->",
  "          if (result != \"true\") {",
  "            isEnabled = false",
  "            onBackPressedDispatcher.onBackPressed()",
  "            isEnabled = true",
  "          }",
  "        }",
  "      }",
  "    })",
  "    ViewCompat.setOnApplyWindowInsetsListener(window.decorView) { v, insets ->",
  "      val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())",
  "      val density = resources.displayMetrics.density.takeIf { it > 0f } ?: 1f",
  "      setSafeInsets(bars.top / density, bars.right / density, bars.bottom / density, bars.left / density)",
  "      ViewCompat.onApplyWindowInsets(v, insets)",
  "    }",
  "    ViewCompat.requestApplyInsets(window.decorView)",
  "  }",
  "",
  "  override fun onWebViewCreate(webView: WebView) {",
  "    this.webView = webView",
  "    webView.addJavascriptInterface(InsetsBridge(), \"Ekd5Android\")",
  "    ViewCompat.requestApplyInsets(window.decorView)",
  "    pushInsets()",
  "  }",
  "",
  "  private fun setSafeInsets(top: Float, right: Float, bottom: Float, left: Float) {",
  "    if (insetsKnown && top == topInset && right == rightInset && bottom == bottomInset && left == leftInset) return",
  "    topInset = top",
  "    rightInset = right",
  "    bottomInset = bottom",
  "    leftInset = left",
  "    insetsKnown = true",
  "    insetsJson = \"{\\\"top\\\":\" + top + \",\\\"right\\\":\" + right + \",\\\"bottom\\\":\" + bottom + \",\\\"left\\\":\" + left + \"}\"",
  "    pushInsets()",
  "  }",
  "",
  "  private fun pushInsets() {",
  "    val wv = webView ?: return",
  "    wv.post { wv.evaluateJavascript(\"window.__ekd5NativeInsets&&window.__ekd5NativeInsets()\", null) }",
  "  }",
  "}",
  "",
].join("\n");

export function patchAndroidMain() {
  const file = findMainActivity(androidDir);
  if (!file) {
    console.error("未找到安卓 MainActivity.kt（" + androidDir + "），请先执行 npx tauri android init");
    return false;
  }
  const src = fs.readFileSync(file, "utf8");
  if (src.includes(MARKER)) {
    console.log("android main: insets/back already patched");
    return true;
  }
  const m = src.match(/^package\s+([A-Za-z0-9_.]+)/m);
  if (!m) {
    console.error("无法从 MainActivity.kt 解析 package：" + file);
    return false;
  }
  fs.writeFileSync(file, TEMPLATE.replace("__PACKAGE__", "package " + m[1]));
  console.log("android main: insets/back patched");
  return true;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (!patchAndroidMain()) process.exit(1);
}
