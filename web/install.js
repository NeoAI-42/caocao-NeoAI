// 主屏幕安装指引（仅首次显示，可在设置窗口中再次查看）。
// Android Chrome、三星 Internet、PC Chrome/Edge：通过[安装]按钮弹出浏览器安装窗口 (beforeinstallprompt)
// iPhone Safari/Chrome：无法弹出安装窗口，因此引导通过分享 → 添加到主屏幕
// KakaoTalk 等应用内浏览器：无法安装，提示改用 Safari/Chrome 打开
(() => {
  // 原生外壳里不需要"安装到主屏幕"引导
  if (window.EKD5_NATIVE) {
    window.ekd5Install = { open() {}, close() {}, isOpen: false, standalone: true };
    return;
  }
  const KEY = "ekd5-install-shown";
  const ua = navigator.userAgent;
  const standalone = matchMedia("(display-mode: fullscreen), (display-mode: standalone)").matches || navigator.standalone === true;
  const ios = /iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1);
  const android = /Android/.test(ua);
  const inApp = /KAKAOTALK|Instagram|FBAN|FBAV|FB_IAB|NAVER\(inapp|Line\/|DaumApps|everytimeApp|; wv\)/i.test(ua);
  const iosOther = ios && /CriOS|FxiOS|EdgiOS/.test(ua);
  const mobile = ios || android || matchMedia("(pointer: coarse)").matches;
  let deferred = null;
  const get = (k) => { try { return localStorage.getItem(k); } catch (_) { return null; } };
  const set = (k, v) => { try { localStorage.setItem(k, v); } catch (_) {} };

  window.ekd5Install = { open: null, close: null, isOpen: false, standalone };

  addEventListener("beforeinstallprompt", (e) => {
    e.preventDefault();
    deferred = e;
    // 如果指引已显示，则切换为[安装]按钮
    if (window.ekd5Install.isOpen) render();
  });
  addEventListener("appinstalled", () => { set(KEY, "1"); close(); });

  let panel, body, actions;
  function el(tag, attrs, html) {
    const n = document.createElement(tag);
    Object.assign(n, attrs || {});
    if (html != null) n.innerHTML = html;
    return n;
  }
  function build() {
    if (panel) return;
    panel = el("div", { id: "installPanel" });
    const box = el("div", { className: "installBox" });
    box.appendChild(el("div", { className: "installTitle" }, "📲 安装到主屏幕"));
    body = el("div", { className: "installBody" });
    actions = el("div", { className: "installActions" });
    box.appendChild(body);
    box.appendChild(actions);
    panel.appendChild(box);
    document.body.appendChild(panel);
    // 防止点击事件传递到游戏画面
    for (const t of ["pointerdown", "pointerup", "touchstart", "touchend", "click"]) panel.addEventListener(t, (e) => e.stopPropagation());
    panel.addEventListener("click", (e) => { if (e.target === panel) close(); });
  }
  function button(label, primary, fn) {
    const b = el("button", { className: primary ? "installBtn primary" : "installBtn" }, label);
    b.addEventListener("click", fn);
    actions.appendChild(b);
  }
  const why = "<p>安装到主屏幕后，没有地址栏，以<b>全屏</b>显示，像普通应用一样点击图标即可启动。</p>";
  function render() {
    build();
    actions.innerHTML = "";
    panel.querySelectorAll(".installArrow").forEach((a) => a.remove());
    if (inApp) {
      body.innerHTML = why +
        "<p>当前是在 KakaoTalk 等<b>应用内浏览器</b>中，无法安装。</p>" +
        "<ol><li>点击屏幕角落的 <b>⋮</b> 或 <b>…</b> 菜单</li>" +
        `<li>选择<b>${ios ? "用 Safari 打开" : "用其他浏览器打开"}</b></li>` +
        "<li>在打开的浏览器中重新按此说明操作。</li></ol>" +
        "<p class='installNote'>若新浏览器要求密码，请用最初收到的链接重新打开。</p>";
    } else if (deferred) {
      body.innerHTML = why + "<p>点击下方<b>[安装]</b>，在弹出的窗口中再点一次<b>安装</b>即可。</p>";
      button("安装", true, async () => {
        const d = deferred;
        deferred = null;
        if (!d) return;
        d.prompt();
        try { const r = await d.userChoice; if (r && r.outcome === "accepted") close(); else render(); } catch (_) { render(); }
      });
    } else if (ios && !iosOther) {
      body.innerHTML = why +
        "<ol><li>点击 Safari <b>底部</b>（或地址栏旁）的<b>分享按钮</b> <span class='installIcon'>⬆︎</span><br><span class='installNote'>若看不到，请在 <b>···</b> 菜单中查找</span></li>" +
        "<li>向上滚动列表，点击<b>添加到主屏幕</b></li>" +
        "<li>点击右上角<b>添加</b>。</li></ol>";
      panel.appendChild(el("div", { className: "installArrow bottom" }, "⬇︎"));
    } else if (ios) {
      body.innerHTML = why +
        "<ol><li>点击地址栏<b>右上方</b>的<b>分享按钮</b> <span class='installIcon'>⬆︎</span></li>" +
        "<li>点击<b>添加到主屏幕</b></li>" +
        "<li>点击右上角<b>添加</b>。</li></ol>" +
        "<p class='installNote'>若菜单中没有，说明 iOS 版本较旧，请用 Safari 打开后添加。</p>";
      panel.appendChild(el("div", { className: "installArrow top" }, "⬆︎"));
    } else {
      body.innerHTML = why +
        "<ol><li>点击浏览器右上角的 <b>⋮</b> 菜单</li>" +
        "<li>点击<b>安装应用</b>或<b>添加到主屏幕</b>。</li></ol>";
    }
    button(deferred && !inApp ? "稍后" : "确定", false, close);
    panel.style.display = "flex";
    const wasOpen = window.ekd5Install.isOpen;
    window.ekd5Install.isOpen = true;
    if (!wasOpen) window.dispatchEvent(new CustomEvent("ekd5-modal", { detail: { name: "install", open: true } }));
    const first = actions.querySelector("button");
    if (first) try { first.focus({ preventScroll: true }); } catch (_) {}
  }
  function close() {
    if (panel) panel.style.display = "none";
    const wasOpen = window.ekd5Install.isOpen;
    window.ekd5Install.isOpen = false;
    if (wasOpen) window.dispatchEvent(new CustomEvent("ekd5-modal", { detail: { name: "install", open: false } }));
  }
  window.ekd5Install.open = render;
  window.ekd5Install.close = close;

  // 首次访问时仅显示一次（若以已安装的应用打开则不显示）
  if (standalone || get(KEY)) return;
  addEventListener("load", () => {
    // Android 与 PC 会稍等安装窗口信号。PC 若没有信号则不显示指引
    setTimeout(() => {
      if (get(KEY) || standalone) return;
      if (!mobile && !deferred) return;
      set(KEY, "1");
      render();
    }, ios ? 1200 : 3000);
  });
})();
