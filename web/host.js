// 宿主适配层：游戏代码只通过这里访问资料与存档。
// 浏览器(PWA) 继续走 fetch / localStorage；原生外壳(Tauri 2) 走 invoke 命令与应用私有目录。
// 本文件不依赖任何打包工具，index.html 在 install.js / ekd5.js 之前加载。
(function () {
  "use strict";
  const NATIVE = !!(window.__TAURI__ && window.__TAURI__.core && typeof window.__TAURI__.core.invoke === "function");
  window.EKD5_NATIVE = NATIVE;
  const invoke = NATIVE ? (cmd, args) => window.__TAURI__.core.invoke(cmd, args) : null;
  const reportError = (msg) => { try { if (NATIVE) invoke("client_log", { msg: String(msg) }); } catch (_) {} };
  window.addEventListener("error", (e) => reportError("error: " + e.message + " @" + e.filename + ":" + e.lineno));
  window.addEventListener("unhandledrejection", (e) => reportError("rejection: " + ((e.reason && (e.reason.stack || e.reason.message)) || e.reason)));

  function browserStore() {
    return {
      get(k) { try { return localStorage.getItem(k); } catch (_) { return null; } },
      set(k, v) { try { localStorage.setItem(k, v); return true; } catch (_) { return false; } },
      del(k) { try { localStorage.removeItem(k); } catch (_) {} },
      flush() { return Promise.resolve(true); },
    };
  }

  // 存档文件导入导出（浏览器：Blob 下载 / 文件选择；原生：Tauri 对话框命令）
  function bytesToB64(u8) {
    let s = "";
    for (let i = 0; i < u8.length; i += 0x8000) s += String.fromCharCode.apply(null, u8.subarray(i, Math.min(u8.length, i + 0x8000)));
    return btoa(s);
  }
  function b64ToBytes(b64) {
    const s = atob(String(b64 || ""));
    const u8 = new Uint8Array(s.length);
    for (let i = 0; i < s.length; i++) u8[i] = s.charCodeAt(i);
    return u8;
  }
  function browserSaveFile(name, bytes, mime) {
    const blob = new Blob([bytes], { type: mime || "application/octet-stream" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url; a.download = name; a.style.display = "none";
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
    return true;
  }
  function browserPickFiles(accept) {
    return new Promise((resolve) => {
      const input = document.createElement("input");
      input.type = "file"; input.accept = accept || ""; input.multiple = true;
      input.style.cssText = "position:fixed;left:-9999px;top:0;width:1px;height:1px;opacity:0";
      document.body.appendChild(input);
      let done = false, blurred = false;
      const finish = async () => {
        if (done) return;
        done = true;
        window.removeEventListener("blur", onBlur);
        window.removeEventListener("focus", onFocus);
        const out = [];
        for (const f of Array.from(input.files || [])) {
          try { out.push({ name: f.name, bytes: new Uint8Array(await f.arrayBuffer()) }); } catch (_) {}
        }
        input.remove();
        resolve(out);
      };
      // 部分浏览器取消选择时不触发 cancel 事件：窗口重新获得焦点且没有选中文件时视为取消
      const onBlur = () => { blurred = true; };
      const onFocus = () => {
        if (!blurred) return;
        setTimeout(() => { if (!done && (!input.files || input.files.length === 0)) finish(); }, 350);
      };
      window.addEventListener("blur", onBlur);
      window.addEventListener("focus", onFocus);
      input.addEventListener("change", finish);
      input.addEventListener("cancel", finish);
      input.click();
    });
  }

  function nativeStore(snapshot, onError) {
    let map;
    try { map = new Map(Object.entries(JSON.parse(snapshot || "{}"))); } catch (_) { map = new Map(); }
    let queue = Promise.resolve();
    const persistNow = () => {
      const json = JSON.stringify(Object.fromEntries(map));
      return invoke("store_save", { json }).then(() => true, (e) => {
        if (onError) onError(e);
        return false;
      });
    };
    return {
      get(k) { return map.has(k) ? map.get(k) : null; },
      set(k, v) { map.set(String(k), String(v)); queue = queue.then(persistNow); return true; },
      del(k) { if (map.delete(String(k))) queue = queue.then(persistNow); },
      flush() { return queue; },
    };
  }

  function showImportOverlay(host) {
    const wrap = document.createElement("div");
    wrap.id = "ekd5ImportOverlay";
    wrap.style.cssText = "position:fixed;inset:0;z-index:99999;display:flex;align-items:center;justify-content:center;padding:24px;box-sizing:border-box;overflow:auto;background:#231712 url('ui/wood.jpg') center/cover;color:#e4cfac;font-family:'Songti SC','STSong','SimSun','Noto Serif SC','PingFang SC',serif";
    const box = document.createElement("div");
    box.style.cssText = "max-width:520px;width:100%;box-sizing:border-box;background:#d5bc91 url('ui/paper.jpg') center/cover;color:#39281a;border:1px solid #ad8b57;outline:5px solid #2a1912;padding:22px 24px;box-shadow:0 0 0 6px #7d6141,0 10px 25px rgba(19,11,8,.47)";
    const title = document.createElement("div");
    title.textContent = "导入游戏资料";
    title.style.cssText = "font-size:24px;font-weight:700;letter-spacing:4px;text-align:center;margin-bottom:12px;color:#4c2e1b";
    const desc = document.createElement("div");
    desc.textContent = "请导入游戏资料包或素材包（.zip / .7z），导入后即可开始游戏。";
    desc.style.cssText = "font-size:15px;line-height:1.7";
    const status = document.createElement("div");
    status.style.cssText = "margin-top:12px;font-size:14px;line-height:1.6;min-height:20px;color:#8c3020;font-weight:600;word-break:break-all";
    const bar = document.createElement("div");
    bar.style.cssText = "display:none;margin-top:14px;height:12px;border:1px solid #a98a5e;background:rgba(60,38,22,.18);overflow:hidden";
    const fill = document.createElement("div");
    fill.style.cssText = "height:100%;width:0%;background:#8c3927;transition:width .18s ease";
    bar.appendChild(fill);
    const detail = document.createElement("div");
    detail.style.cssText = "margin-top:8px;font-size:13px;line-height:1.5;color:#634a32;min-height:18px;word-break:break-all";
    const progressStyle = document.createElement("style");
    progressStyle.textContent = "@keyframes ekd5ImportIndet{0%{transform:translateX(-110%)}100%{transform:translateX(340%)}}";
    if (!document.getElementById("ekd5ImportProgressStyle")) {
      progressStyle.id = "ekd5ImportProgressStyle";
      document.head.appendChild(progressStyle);
    }
    box.appendChild(title); box.appendChild(desc); box.appendChild(status); box.appendChild(bar); box.appendChild(detail);
    // 原生端导入时会上报阶段进度（ekd5-import-progress），界面实时显示解压百分比/已用时
    let startedAt = 0;
    let elapsedTimer = null;
    let progressState = { stage: "", done: 0, total: 0, count: 0 };
    const fmtMb = (n) => (n / 1048576).toFixed(1) + " MB";
    const fmtElapsed = () => {
      const s = Math.max(0, Math.round((Date.now() - startedAt) / 1000));
      return s >= 60 ? Math.floor(s / 60) + " 分 " + (s % 60) + " 秒" : s + " 秒";
    };
    function refreshDetail() {
      const st = progressState.stage;
      const parts = [];
      if (st === "copying") parts.push(progressState.done > 0 ? "已读取 " + fmtMb(progressState.done) : "正在读取资料包…");
      else if (st === "extracting") {
        if (progressState.total > 0) {
          const pct = Math.min(100, Math.round(progressState.done * 100 / progressState.total));
          parts.push("已解压 " + pct + "%（" + fmtMb(progressState.done) + " / " + fmtMb(progressState.total) + "）");
        } else {
          parts.push(progressState.done > 0 ? "已解压 " + fmtMb(progressState.done) : "正在解压资料…");
        }
        if (progressState.count > 0) parts.push(progressState.count + " 个文件");
      } else if (st === "validating") parts.push("正在校验资料文件…");
      else if (st === "installing") parts.push("正在安装资料…");
      else if (st === "done") parts.push("共 " + progressState.count + " 个文件");
      if (startedAt) parts.push("已用时 " + fmtElapsed());
      detail.textContent = parts.join(" · ");
      if (window.__ekd5ImportBusy) bar.style.display = "block";
      if (st === "done") {
        fill.style.animation = "none";
        fill.style.transform = "none";
        fill.style.width = "100%";
        fill.style.background = "#3f7a3a";
      } else if (st === "extracting" && progressState.total > 0) {
        const pct = Math.min(100, Math.round(progressState.done * 100 / progressState.total));
        fill.style.animation = "none";
        fill.style.transform = "none";
        fill.style.width = pct + "%";
      } else {
        fill.style.width = "30%";
        fill.style.animation = "ekd5ImportIndet 1.2s linear infinite";
      }
    }
    function applyProgress(p) {
      if (!p || !p.stage || !window.__ekd5ImportBusy) return;
      progressState = { stage: p.stage, done: p.done || 0, total: p.total || 0, count: p.count || 0 };
      const stageText = { copying: "正在读取资料包…", extracting: "正在解压资料…", validating: "正在校验资料…", installing: "正在安装资料…", done: "资料导入完成" };
      if (p.stage !== "done") status.textContent = stageText[p.stage] || "正在导入…";
      refreshDetail();
    }
    function startHeartbeat() {
      startedAt = Date.now();
      progressState = { stage: "", done: 0, total: 0, count: 0 };
      fill.style.animation = "none";
      fill.style.transform = "none";
      fill.style.width = "0%";
      fill.style.background = "#8c3927";
      refreshDetail();
      if (elapsedTimer) clearInterval(elapsedTimer);
      elapsedTimer = setInterval(() => { if (startedAt) refreshDetail(); }, 500);
    }
    function stopHeartbeat() {
      if (elapsedTimer) { clearInterval(elapsedTimer); elapsedTimer = null; }
      startedAt = 0;
      bar.style.display = "none";
      detail.textContent = "";
    }
    if (NATIVE) {
      try {
        const ev = window.__TAURI__ && window.__TAURI__.event;
        if (ev && typeof ev.listen === "function") {
          ev.listen("ekd5-import-progress", (e) => applyProgress(e && e.payload)).catch(() => {});
        }
      } catch (_) {}
    }
    // 加密资料包的密码框：默认密码由原生端先自动尝试，失败后才显示
    const pwBox = document.createElement("div");
    pwBox.style.cssText = "display:none;margin-top:12px";
    const pwInput = document.createElement("input");
    pwInput.type = "password";
    pwInput.autocomplete = "off";
    pwInput.placeholder = "输入资料包密码";
    pwInput.style.cssText = "display:block;width:100%;box-sizing:border-box;padding:10px 12px;border:1px solid #927650;background:rgba(255,248,230,.75);color:#39281a;font-family:inherit;font-size:16px";
    const pwRow = document.createElement("div");
    pwRow.style.cssText = "display:flex;gap:10px;margin-top:10px";
    const pwOk = document.createElement("button");
    pwOk.textContent = "解压并导入";
    pwOk.style.cssText = "flex:1;padding:10px 12px;border-radius:2px;border:1px solid #71301c;border-top-color:#a34c31;background:#8c3927 url('ui/seal.jpg') center/cover;color:#fff1d4;font-family:inherit;font-size:15px;font-weight:700;cursor:pointer";
    const pwCancel = document.createElement("button");
    pwCancel.textContent = "取消";
    pwCancel.style.cssText = "padding:10px 14px;border-radius:2px;border:1px solid #927650;background:rgba(255,248,230,.28);color:#39281a;font-family:inherit;font-size:15px;font-weight:600;cursor:pointer";
    pwRow.appendChild(pwOk); pwRow.appendChild(pwCancel);
    pwBox.appendChild(pwInput); pwBox.appendChild(pwRow);
    const mainButtons = [];
    let pendingKind = "zip";
    function showPw(show) {
      pwBox.style.display = show ? "block" : "none";
      if (show) { pwInput.value = ""; pwInput.focus(); }
    }
    async function run(kind, password) {
      if (window.__ekd5ImportBusy) return;
      window.__ekd5ImportBusy = true;
      pendingKind = kind;
      for (const b of mainButtons) b.disabled = true;
      pwOk.disabled = true;
      pwCancel.disabled = true;
      if (password === undefined) showPw(false);
      status.style.color = "#8c3020";
      startHeartbeat();
      status.textContent = password === undefined ? "请在系统窗口中选择资料包…" : "正在重新解压导入…";
      try {
        const r = await host.importData(kind, password);
        if (r && r.ok) {
          const elapsed = fmtElapsed();
          stopHeartbeat();
          progressState = { stage: "done", done: 0, total: 0, count: r.count || 0 };
          refreshDetail();
          detail.textContent = "共 " + (r.count || 0) + " 个文件 · 已用时 " + elapsed;
          bar.style.display = "block";
          fill.style.animation = "none";
          fill.style.transform = "none";
          fill.style.width = "100%";
          fill.style.background = "#3f7a3a";
          status.style.color = "#1f6b2a";
          status.textContent = "资料导入完成（" + (r.count || 0) + " 个文件），正在进入游戏…";
          setTimeout(() => location.reload(), 1500);
          return;
        }
        if (r && r.needPassword) {
          stopHeartbeat();
          status.textContent = r.message || "资料包已加密，请输入密码";
          showPw(true);
          pwOk.disabled = false;
          pwCancel.disabled = false;
          window.__ekd5ImportBusy = false;
          return;
        }
        stopHeartbeat();
        if (r && r.cancelled) status.textContent = "已取消。";
        else status.textContent = "导入失败：" + ((r && r.message) || "未知错误");
      } catch (e) {
        stopHeartbeat();
        status.textContent = "导入失败：" + (e && e.message ? e.message : e);
      }
      showPw(false);
      for (const b of mainButtons) b.disabled = false;
      window.__ekd5ImportBusy = false;
    }
    pwOk.addEventListener("click", () => {
      const pw = pwInput.value;
      if (!pw) { status.textContent = "请输入密码。"; pwInput.focus(); return; }
      run(pendingKind, pw);
    });
    pwCancel.addEventListener("click", () => {
      showPw(false);
      status.textContent = "已取消。";
      if (host.cancelImport) host.cancelImport();
      for (const b of mainButtons) b.disabled = false;
      window.__ekd5ImportBusy = false;
    });
    pwInput.addEventListener("keydown", (e) => { if (e.key === "Enter") pwOk.click(); });
    const mk = (label, kind, primary) => {
      const b = document.createElement("button");
      b.textContent = label;
      b.style.cssText = primary
        ? "display:block;width:100%;margin-top:12px;padding:12px 14px;border-radius:2px;border:1px solid #71301c;border-top-color:#a34c31;background:#8c3927 url('ui/seal.jpg') center/cover;color:#fff1d4;font-family:inherit;font-size:16px;font-weight:700;letter-spacing:1px;cursor:pointer"
        : "display:block;width:100%;margin-top:12px;padding:12px 14px;border-radius:2px;border:1px solid #927650;background:rgba(255,248,230,.28);color:#39281a;font-family:inherit;font-size:16px;font-weight:600;cursor:pointer";
      b.addEventListener("click", () => run(kind));
      mainButtons.push(b);
      return b;
    };
    box.appendChild(mk("选择资料包", "zip", true));
    if (host.canPickFolder) box.appendChild(mk("选择资料文件夹（桌面端）", "dir", false));
    box.appendChild(pwBox);
    wrap.appendChild(box);
    document.body.appendChild(wrap);
    // 键盘操作：方向键在按钮/密码框间移动，Esc 取消密码输入，打开时聚焦首个按钮
    const bindings = (() => { try { const j = JSON.parse(localStorage.getItem("ekd5-keys") || "null"); return (j && j.bindings) || {}; } catch (_) { return {}; } })();
    const upCodes = new Set([bindings.up || "ArrowUp"]);
    const downCodes = new Set([bindings.down || "ArrowDown"]);
    const cancelCodes = new Set([bindings.cancel || "Escape", "KeyX", "Backspace"]);
    window.addEventListener("keydown", (e) => {
      if (!document.body.contains(wrap)) return;
      const list = [...box.querySelectorAll("button, input")].filter((el) => !el.disabled && el.getClientRects().length > 0);
      if (!list.length) return;
      if (downCodes.has(e.code) || upCodes.has(e.code)) {
        e.preventDefault();
        let i = list.indexOf(document.activeElement);
        if (i < 0) i = 0;
        const n = (i + (downCodes.has(e.code) ? 1 : -1) + list.length) % list.length;
        try { list[n].focus({ preventScroll: true }); } catch (_) {}
      } else if (cancelCodes.has(e.code) && pwBox.style.display !== "none") {
        e.preventDefault();
        pwCancel.click();
      }
    });
    const firstMain = mainButtons.find((b) => !b.disabled);
    if (firstMain) try { firstMain.focus({ preventScroll: true }); } catch (_) {}
  }

  async function create(opts) {
    const o = opts || {};
    const dataPrefix = o.dataPrefix || "data/";
    const versionQuery = o.versionQuery || "";
    const mats = !NATIVE && window.Ekd5Materials ? window.Ekd5Materials : null;
    if (mats && typeof mats.configure === "function") mats.configure({ dataPrefix, versionQuery });
    if (!NATIVE) {
      const smoke = new URLSearchParams(location.search).has("smoke");
      const host = {
        isNative: false, platform: "web", canPickFolder: false, dataReady: true, smoke, smokeSave: null,
        log(m) { console.log("[ekd5]", m); },
        store: browserStore(),
        async readAsset(name, signal) {
          if (mats) {
            const hit = await mats.readAsset(name);
            if (hit && hit.unavailable) throw new Error("素材文件不存在：" + name);
            if (hit && hit.bytes) return hit.bytes;
          }
          const r = await fetch(dataPrefix + name + versionQuery, { signal });
          if (!r.ok) throw new Error("HTTP " + r.status + " " + name);
          return r.arrayBuffer();
        },
        async saveFile(name, bytes, mime) { return browserSaveFile(name, bytes, mime); },
        async pickFiles(accept) { return browserPickFiles(accept); },
        async importData() { return { ok: false, cancelled: true, message: "浏览器版请把资料放在 data/ 目录" }; },
        cancelImport() {},
        async materialsStatus() {
          return mats && typeof mats.status === "function" ? mats.status() : { loaded: false, count: 0, source: "none" };
        },
        async loadMaterials(onProgress) {
          if (!mats || typeof mats.install !== "function") return { ok: false, cancelled: false, count: 0, bytes: 0, message: "当前环境不支持素材设置" };
          return mats.install(onProgress);
        },
        async unloadMaterials(onProgress) {
          if (!mats || typeof mats.uninstall !== "function") return { ok: false, cancelled: false, count: 0, bytes: 0, message: "当前环境不支持素材设置" };
          return mats.uninstall(onProgress);
        },
        async ensureData() {},
        async quit() { return false; },
        async smokeReady(report) {
          window.__EKD5_SMOKE__ = report;
          document.documentElement.setAttribute("data-smoke", report.ok ? "ok" : "fail");
        },
      };
      window.EKD5_HOST = host;
      return host;
    }
    let init;
    try { init = await invoke("host_init"); } catch (e) { reportError("host_init failed: " + e); throw e; }
    reportError("host_init ok " + JSON.stringify({ dataReady: init.dataReady, platform: init.platform, smoke: init.smoke }));
    const host = {
      isNative: true,
      log(m) { reportError(m); },
      platform: init.platform || "desktop",
      canPickFolder: !!init.canPickFolder,
      dataReady: !!init.dataReady,
      smoke: !!init.smoke,
      smokeSave: init.smokeSave || null,
      store: nativeStore(init.saves, (e) => reportError("store_save failed: " + e)),
      async readAsset(name) { return invoke("read_asset", { name }); },
      async saveFile(name, bytes, mime) {
        const path = await invoke("save_save_file", { name, data: bytesToB64(bytes), mime: mime || "" });
        return !!path;
      },
      async pickFiles() {
        const res = await invoke("pick_save_files");
        return (Array.isArray(res) ? res : []).map((f) => ({ name: f.name || "save", bytes: b64ToBytes(f.data) }));
      },
      async importData(kind, password) { return kind === "dir" ? invoke("import_data_dir") : invoke("import_data_zip", { password: password === undefined ? null : password }); },
      cancelImport() { try { invoke("cancel_pending_import"); } catch (_) {} },
      async materialsStatus() { return invoke("material_status"); },
      async loadMaterials(onProgress) {
        let unlisten = null;
        try {
          const ev = window.__TAURI__ && window.__TAURI__.event;
          if (onProgress && ev && typeof ev.listen === "function") {
            unlisten = await ev.listen("ekd5-material-progress", (e) => onProgress(e && e.payload));
          }
        } catch (_) {}
        try {
          return await invoke("install_material_zip");
        } finally {
          if (unlisten) { try { unlisten(); } catch (_) {} }
        }
      },
      async unloadMaterials(onProgress) {
        let unlisten = null;
        try {
          const ev = window.__TAURI__ && window.__TAURI__.event;
          if (onProgress && ev && typeof ev.listen === "function") {
            unlisten = await ev.listen("ekd5-material-progress", (e) => onProgress(e && e.payload));
          }
        } catch (_) {}
        try {
          return await invoke("uninstall_materials");
        } finally {
          if (unlisten) { try { unlisten(); } catch (_) {} }
        }
      },
      async quit() { await invoke("quit_app"); },
      async ensureData() {
        if (host.dataReady || host.smoke) return;
        await new Promise(() => showImportOverlay(host));
      },
      async smokeReady(report) {
        try { await invoke("smoke_report", { ok: !!report.ok, detail: JSON.stringify(report) }); } catch (e) { reportError("smoke_report failed: " + e); }
      },
    };
    window.EKD5_HOST = host;
    return host;
  }

  window.Ekd5Host = { create, isNative: NATIVE };
})();
