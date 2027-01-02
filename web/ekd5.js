// ekd5 Web 胶水层：WASM 引擎驱动、输入、文件获取、声音。
(async () => {
  const DATA = "data/";
  const BUILD_VER = "dev";
  const APP_VER = BUILD_VER !== "dev" ? BUILD_VER : (document.querySelector('meta[name="app-version"]')?.content || "dev");
  const sndMarkEl = document.getElementById("sndMark");
  if (sndMarkEl) sndMarkEl.textContent = "Neo-v" + APP_VER;
  const VER_Q = BUILD_VER === "dev" ? "" : "?v=" + BUILD_VER;
  // 宿主适配层：浏览器走 fetch/localStorage，原生外壳走 Tauri 命令（见 web/host.js）
  const host = await window.Ekd5Host.create({ dataPrefix: DATA, versionQuery: VER_Q });
  const store = host.store;
  await host.ensureData();
  const cover = document.getElementById("cover");
  const app = document.getElementById("app");
  const urlParams = new URLSearchParams(location.search);
  const testBattle = urlParams.has("battle") ? parseInt(urlParams.get("battle"), 10) : null;
  const isTestMode = testBattle !== null && !Number.isNaN(testBattle);
  let want = null;
  if (!isTestMode && !host.smoke) {
    try { want = sessionStorage.getItem("ekd5-load"); sessionStorage.removeItem("ekd5-load"); } catch (_) {}
    cover.hidden = !!want;
  }
  const TICK_MS = 1000 / 30;
  const KEY = { DECIDE: 0x20, CANCEL: 0x40, UP: 0x1000, RIGHT: 0x2000, DOWN: 0x4000, LEFT: 0x8000, DRAG: 0x10000, INFO: 0x20000, TAB: 0x40000, PAGEUP: 0x80000, PAGEDOWN: 0x100000 };
  // 快捷键动作表：主键可改，兼容别名固定；设置页的快捷键子页由此表自动生成
  const ACTIONS = [
    { id: "up", label: "上", group: "游戏操作", def: "ArrowUp", aliases: [], bit: KEY.UP, repeat: true },
    { id: "down", label: "下", group: "游戏操作", def: "ArrowDown", aliases: [], bit: KEY.DOWN, repeat: true },
    { id: "left", label: "左", group: "游戏操作", def: "ArrowLeft", aliases: [], bit: KEY.LEFT, repeat: true },
    { id: "right", label: "右", group: "游戏操作", def: "ArrowRight", aliases: [], bit: KEY.RIGHT, repeat: true },
    { id: "confirm", label: "确认", group: "游戏操作", def: "Enter", aliases: ["Space", "KeyZ"], bit: KEY.DECIDE },
    { id: "cancel", label: "取消", group: "游戏操作", def: "Escape", aliases: ["KeyX", "Backspace"], bit: KEY.CANCEL },
    { id: "info", label: "查看信息", group: "游戏操作", def: "KeyE", aliases: [], bit: KEY.INFO },
    { id: "menu", label: "菜单", group: "系统热键", def: "KeyQ", aliases: [] },
    { id: "save", label: "保存", group: "系统热键", def: "KeyS", aliases: [] },
    { id: "load", label: "读取", group: "系统热键", def: "KeyL", aliases: [] },
    { id: "settings", label: "设置", group: "系统热键", def: "KeyO", aliases: [] },
    { id: "skip", label: "按住快进（对话）", group: "系统热键", def: "KeyR", aliases: [] },
    { id: "speed", label: "速度", group: "系统热键", def: "KeyF", aliases: [] },
    { id: "map", label: "地图", group: "系统热键", def: "KeyM", aliases: [] },
    { id: "region", label: "切换区域/页签", group: "列表与画面", def: "Tab", aliases: [], bit: KEY.TAB },
    { id: "pageUp", label: "上一页", group: "列表与画面", def: "PageUp", aliases: [], bit: KEY.PAGEUP },
    { id: "pageDown", label: "下一页", group: "列表与画面", def: "PageDown", aliases: [], bit: KEY.PAGEDOWN },
  ];
  const ACTION_MAP = Object.fromEntries(ACTIONS.map((a) => [a.id, a]));
  const ACTION_GROUPS = ["游戏操作", "系统热键", "列表与画面"];
  const KEY_BINDINGS_KEY = "ekd5-keys";
  const MODIFIER_CODES = new Set(["ShiftLeft", "ShiftRight", "ControlLeft", "ControlRight", "AltLeft", "AltRight", "MetaLeft", "MetaRight", "CapsLock"]);
  const RESERVED_KEYS = new Set(["F5", "F11", "F12", "Unidentified"]);
  let keyBindings = (() => {
    const out = {};
    try {
      const raw = JSON.parse(store.get(KEY_BINDINGS_KEY) || "null");
      if (raw && raw.bindings && typeof raw.bindings === "object") {
        for (const a of ACTIONS) {
          const v = raw.bindings[a.id];
          if (typeof v === "string" && v && !RESERVED_KEYS.has(v) && !MODIFIER_CODES.has(v)) out[a.id] = v;
        }
      }
    } catch (_) {}
    return out;
  })();
  const primaryOf = (a) => keyBindings[a.id] || a.def;
  function saveKeyBindings() {
    try { store.set(KEY_BINDINGS_KEY, JSON.stringify({ v: 1, bindings: keyBindings })); } catch (_) {}
  }
  function actionOfCode(code) {
    for (const a of ACTIONS) {
      if (primaryOf(a) === code || a.aliases.includes(code)) return a.id;
    }
    return null;
  }
  function keyLabel(code) {
    if (!code) return "—";
    const map = { ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→", Enter: "Enter", NumpadEnter: "Enter", Space: "Space", Escape: "Esc", Backspace: "Backspace", Tab: "Tab", PageUp: "PageUp", PageDown: "PageDown", Insert: "Insert", Delete: "Delete", Home: "Home", End: "End", Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]", Backslash: "\\", Semicolon: ";", Quote: "'", Comma: ",", Period: ".", Slash: "/", Backquote: "`" };
    if (map[code]) return map[code];
    if (/^Key[A-Z]$/.test(code)) return code.slice(3);
    if (/^Digit[0-9]$/.test(code)) return code.slice(5);
    if (/^Numpad/.test(code)) return "Num" + code.slice(6);
    if (/^F[0-9]{1,2}$/.test(code)) return code;
    return code;
  }
  function bindingConflict(actionId, code) {
    for (const a of ACTIONS) {
      if (a.id !== actionId && primaryOf(a) === code) return a;
      if (a.aliases.includes(code)) return a;
    }
    return null;
  }
  const status = document.getElementById("status");
  const canvas = document.getElementById("screen");
  canvas.tabIndex = -1;
  const ctx = canvas.getContext("2d");
  let frameW = 640, frameH = 480;
  const stage = document.getElementById("stage");
  let frameImage;
  const FONT_FAM = '"Microsoft YaHei","SimSun","Noto Sans SC","Noto Sans CJK SC","PingFang SC","Malgun Gothic",sans-serif';
  const fixGlyph = (ch) => { const c = ch.codePointAt(0); return c >= 0xE000 && c <= 0xF8FF ? "·" : ch; };
  // 仅栅格化字形。宿主没有文字位置、颜色或图层信息。
  const glyphCanvas = document.createElement("canvas");
  const glyphCtx = glyphCanvas.getContext("2d", { willReadFrequently: true });
  const imports = { host: { glyph(code, width, height, small, dest) {
    glyphCanvas.width = width;
    glyphCanvas.height = height;
    const ch = fixGlyph(String.fromCodePoint(code));
    const size = height * (small ? 0.54 : 0.92);
    glyphCtx.font = `${small ? 500 : 600} ${size}px ${FONT_FAM}`;
    glyphCtx.textAlign = "center";
    glyphCtx.textBaseline = "middle";
    glyphCtx.fillStyle = "white";
    glyphCtx.fillText(ch, width / 2, height / 2, width * .95);
    const pixels = glyphCtx.getImageData(0, 0, width, height).data;
    const mask = new Uint8Array(instance.exports.memory.buffer, dest, width * height);
    for (let i = 0; i < mask.length; i++) mask[i] = pixels[i * 4 + 3];
  } } };

  function readFrame() {
    const ptr = w.frame();
    const scale = w.frame_scale();
    frameW = w.frame_w();
    frameH = w.frame_h();
    const width = frameW * scale, height = frameH * scale;
    const memory = w.memory.buffer;
    if (!frameImage || frameImage.width !== width || frameImage.height !== height ||
        frameImage.data.buffer !== memory || frameImage.data.byteOffset !== ptr) {
      frameImage = new ImageData(new Uint8ClampedArray(memory, ptr, width * height * 4), width, height);
    }
    return frameImage;
  }

  let safe = [0, 0, 0, 0];
  let band = 0, lastLayout = "";
  function availableSize() {
    const appEl = document.getElementById("app");
    const barEl = document.getElementById("bar");
    const fameEl = document.getElementById("fame");
    if (!appEl) return { x: 0, y: 0, width: 0, height: 0 };
    const cs = getComputedStyle(appEl);
    const px = (v) => { const n = parseFloat(v); return Number.isFinite(n) ? n : 0; };
    const W = appEl.clientWidth - px(cs.paddingLeft) - px(cs.paddingRight);
    const H = appEl.clientHeight - px(cs.paddingTop) - px(cs.paddingBottom);
    const port = document.body.classList.contains("port");
    if (port) {
      const gap = px(cs.rowGap || cs.gap);
      const h = H - (fameEl ? fameEl.offsetHeight : 0) - (barEl ? barEl.offsetHeight : 0) - gap * 2;
      return { x: 0, y: 0, width: Math.max(0, W), height: Math.max(0, h) };
    }
    const gap = px(cs.columnGap || cs.gap);
    const w = W - (fameEl ? fameEl.offsetWidth : 0) - (barEl ? barEl.offsetWidth : 0) - gap * 2;
    return { x: 0, y: 0, width: Math.max(0, w), height: Math.max(0, H) };
  }

  function sizeScreen() {
    if (!frameW || !frameH) return;
    const { width: availW, height: availH } = availableSize();
    if (availW <= 0 || availH <= 0) return;
    // 舞台尺寸 = 这一帧真实可见内容的宽高比（剧情 640×400 / 普通 640×480），
    // 不让舞台比画面大，这样舞台上每一条边都是真实游戏帧，不再用任何背景填充。
    const visibleH = Math.max(1, frameH - band * 2);
    const ratio = frameW / visibleH;
    const sw = Math.min(availW, availH * ratio);
    const sh = sw / ratio;
    const layout = [sw, sh, frameW, frameH, band].join(",");
    if (lastLayout === layout) return;
    lastLayout = layout;
    stage.style.width = sw.toFixed(3) + "px";
    stage.style.height = sh.toFixed(3) + "px";
    const scale = sw / frameW;
    canvas.style.width = (frameW * scale).toFixed(3) + "px";
    canvas.style.height = (frameH * scale).toFixed(3) + "px";
    canvas.style.left = "0px";
    canvas.style.top = (-band * scale).toFixed(3) + "px";
    canvas.style.clipPath = "";
    canvas.classList.toggle("story", band > 0);
  }

  function present(img) {
    if (canvas.width !== img.width || canvas.height !== img.height) {
      canvas.width = img.width;
      canvas.height = img.height;
    }
    band = w.frame_letterbox();
    sizeScreen();
    ctx.putImageData(img, 0, 0);
  }
  // 战场大视野：窗口越大，逻辑视口越大（1 逻辑像素≈1 CSS 像素；过小时回退 640×480 放大）
  // 两段式：基准 1440×1080 以内窗口变大只扩视野；超过后视野封顶，多出的空间整体放大画面（图标/UI/文字）
  const BASE_VIEW_W = 1440, BASE_VIEW_H = 1080;
  function requestViewport() {
    if (typeof w.set_viewport !== "function") return;
    let { width: cw, height: ch } = availableSize();
    if (!cw || !ch) return;
    const zoom = Math.max(1, cw / BASE_VIEW_W, ch / BASE_VIEW_H);
    let vw = Math.round(cw / zoom), vh = Math.round(ch / zoom);
    if (vw < 640 || vh < 480) { vw = 640; vh = 480; }
    w.set_viewport(vw, vh);
  }
  const setStatus = (t, mini = false) => { status.textContent = t; status.classList.toggle("mini", !!t && mini); };

  // WASM 加载：优先流式实例化；自定义协议 / 无 MIME 时退回 arrayBuffer 方式
  let instance;
  {
    const resp = await fetch("ekd5_web.wasm" + VER_Q, { cache: "no-store" });
    if (!resp.ok) throw new Error("WASM 加载失败：" + resp.status);
    const type = resp.headers.get("content-type") || "";
    try {
      if (resp.body && /application\/wasm/i.test(type)) instance = (await WebAssembly.instantiateStreaming(resp.clone(), imports)).instance;
    } catch (_) { instance = null; }
    if (!instance) instance = (await WebAssembly.instantiate(await resp.arrayBuffer(), imports)).instance;
  }
  const w = instance.exports;
// 随机数种子（原版每场战斗按时间确定）
  w.seed(((Date.now() ^ (Math.random() * 0x7fffffff)) >>> 0) || 1);
  const mem = () => new Uint8Array(w.memory.buffer);
  const enc = new TextEncoder(), dec = new TextDecoder();
  function putBytes(bytes) { const p = w.alloc(bytes.length); mem().set(bytes, p); return p; }
  function withStr(s, f) { const b = enc.encode(s); const p = putBytes(b); const r = f(p, b.length); w.dealloc(p, b.length); return r; }
  function readOut(ptr) { const n = w.out_len(); return n ? dec.decode(mem().slice(ptr, ptr + n)) : ""; }

  const trainerQuery = document.getElementById("trainerQuery");
  const trainerQueryLabel = document.getElementById("trainerQueryLabel");
  const trainerClear = document.getElementById("trainerClear");
  trainerClear.addEventListener("click", () => {
    trainerQuery.value = "";
    trainerQuery.focus({ preventScroll: true });
    trainerQuery.dispatchEvent(new Event("input"));
  });
  const trainerLevel = document.getElementById("trainerLevel");
  let trainerField = null, trainerPage = -1, composing = false;
  function syncTrainerField() {
    const kind = w.trainer_input_kind?.();
    const field = kind === 1 ? trainerQuery : kind === 2 ? trainerLevel : null;
    const page = field ? w.trainer_page() : -1;
    if (trainerField !== field || trainerPage !== page) {
      trainerPage = page;
      if (trainerField) trainerField.hidden = true;
      composing = false;
      trainerField = field;
      if (field) {
        field.hidden = false;
        field.value = readOut(w.trainer_input_value());
        if (field === trainerLevel) {
          field.focus({ preventScroll: true });
          field.select();
        }
      }
    }
    trainerQueryLabel.hidden = field !== trainerQuery;
    trainerClear.hidden = field !== trainerQuery || !field.value;
    if (!field) return;
    const scale = parseFloat(canvas.style.width) / frameW;
    function positionField(element, x, y, width) {
      element.style.left = x * scale + "px";
      element.style.top = (y - band) * scale + "px";
      element.style.width = width * scale + "px";
      element.style.height = 28 * scale + "px";
      element.style.fontSize = 16 * scale + "px";
    }
    if (field === trainerQuery) {
      const y = page < 2 ? 72 : 42;
      positionField(trainerQueryLabel, 464, y, 42);
      positionField(trainerQuery, 506, y, 82);
      if (field.value) positionField(trainerClear, 560, y, 28);
      field.style.paddingRight = (field.value ? 30 : 4) * scale + "px";
    } else {
      positionField(field, 320, 210, 156);
    }
  }
  for (const field of [trainerQuery, trainerLevel]) {
    const update = () => {
      if (field !== trainerField || composing) return;
      const value = field.value.replace(/[０-９]/g, c => String(c.charCodeAt(0) - 0xff10));
      withStr(value, (p, n) => w.trainer_set_input(p, n));
    };
    field.addEventListener("compositionstart", () => { composing = true; });
    field.addEventListener("compositionend", () => { composing = false; update(); });
    field.oninput = e => { if (!e.isComposing) update(); };
    field.onkeydown = e => {
      e.stopPropagation();
      if (composing || e.isComposing || e.keyCode === 229 || trainerBackupBusy) return;
      if (e.key === "Escape" || e.key === "Enter" || e.key === "Tab" ||
          (field === trainerQuery && ["ArrowUp", "ArrowDown", "PageUp", "PageDown"].includes(e.key))) {
        e.preventDefault();
        if (e.repeat) return;
        if (field === trainerQuery && (e.key === "Escape" || e.key === "Enter")) {
          canvas.focus({ preventScroll: true });
          return;
        }
        const action = ACTION_MAP[actionOfCode(e.code)];
        if (action?.bit) {
          keyPulse |= action.bit;
          keyPulseTicks = 2;
        }
      }
    };
    field.onkeyup = e => e.stopPropagation();
  }

// 右侧栏按钮可用状态：不可用时置灰禁用，避免按了才提示不能保存/无反应
  const barSave = document.getElementById("save"), barMenu = document.getElementById("menu");
  const barMap = document.getElementById("map"), barCancel = document.getElementById("cancel");
  const barLoad = document.getElementById("load");
  const barFlag = (name, fallback = true) => { try { return typeof w[name] === "function" ? !!w[name]() : fallback; } catch (_) { return fallback; } };
  const canSaveNow = () => barFlag("can_save");
  const canMenuNow = () => barFlag("can_menu");
  const canMapNow = () => barFlag("can_map");
  const canCancelNow = () => barFlag("can_cancel");
  function setBtnDisabled(btn, off) { if (btn && btn.disabled !== off) btn.disabled = off; }
  function updateBarState() {
    const save = canSaveNow(), menu = canMenuNow(), map = canMapNow(), cancel = canCancelNow();
    setBtnDisabled(barSave, !save);
    setBtnDisabled(barMenu, !menu);
    setBtnDisabled(barLoad, !!w.trainer_state?.());
    setBtnDisabled(barMap, !map);
    setBtnDisabled(barCancel, !cancel);
    if (!map && barMap.classList.contains("on")) {
      try { const on = w.toggle_minimap(); barMap.classList.toggle("on", !!on); } catch (_) {}
    }
  }
  updateBarState();

// ---------- 文件 ----------
  const inflight = new Set();
  const loadedFiles = new Set();
  let loading = 0;
// 大号文字（单挑名称·VS·胜负）：原版用加粗圆体 (CreateFont 高度 h，半角宽 h/2) → 用画布绘制 0/1 字形后再放大
  async function textMask(h, text) {
    text = [...text].map(fixGlyph).join("");
    const fam = '"Microsoft YaHei","SimHei","SimSun","Noto Sans SC",monospace';
    try { await document.fonts.load(`bold ${h}px "Nanum Gothic Coding"`, text); } catch (_) {}
    const half = (ch) => ch.charCodeAt(0) < 0x80;
    const w = [...text].reduce((a, ch) => a + (half(ch) ? h / 2 : h), 0) | 0;
    const cv = document.createElement("canvas"); cv.width = Math.max(1, w); cv.height = h;
    const c = cv.getContext("2d");
    c.fillStyle = "#fff"; c.textBaseline = "middle"; c.font = `bold ${h}px ${fam}`;
    let x = 0;
    for (const ch of text) {
      const cw = half(ch) ? h / 2 : h;
      c.save(); c.translate(x + cw / 2, h / 2);
      const m = c.measureText(ch).width; if (m > cw) c.scale(cw / m, 1);
      c.textAlign = "center"; c.fillText(ch, 0, h * 0.04); c.restore();
      x += cw;
    }
    const d = c.getImageData(0, 0, cv.width, h).data;
    const out = new Uint8Array(4 + cv.width * h);
    out[0] = cv.width & 255; out[1] = cv.width >> 8; out[2] = h & 255; out[3] = h >> 8;
    for (let i = 0; i < cv.width * h; i++) out[4 + i] = d[i * 4 + 3] > 110 ? 1 : 0;
    return out;
  }
  async function fetchFile(name, quiet = false) {
    if (inflight.has(name) || loadedFiles.has(name)) return 0;
    inflight.add(name); if (!quiet) loading++;
// 引擎会把文件名转成大写再请求，因此会以 "@TXT/" 传来（以前未命中此检查，向服务器发出 404 请求 → 改用位图字体绘制）
    if (/^@txt\//i.test(name)) {
      try {
        const [, h, ...rest] = name.split("/");
        const b = await textMask(parseInt(h, 10), rest.join("/"));
        const p = putBytes(b);
        withStr(name, (np, nl) => w.provide(np, nl, p, b.length));
        return b.length;
      } catch (e) { withStr(name, (np, nl) => w.missing(np, nl)); return 0; }
      finally { inflight.delete(name); if (!quiet) loading--; }
    }
    try {
      const b = new Uint8Array(await host.readAsset(name));
      const p = putBytes(b);
      withStr(name, (np, nl) => w.provide(np, nl, p, b.length));
      loadedFiles.add(name);
      return b.length;
    } catch (e) {
      withStr(name, (np, nl) => w.missing(np, nl));
      return 0;
    } finally {
      inflight.delete(name); if (!quiet) loading--;
    }
  }

// ---------- 声音 ----------
// 音效使用 Web Audio：每个文件只下载并解码一次后直接播放（每次用 new Audio 读取会延迟且卡顿）
  let audioOk = false, actx = null;
  const sfx = new Map();
  function sfxBuffer(name) {
    let p = sfx.get(name);
    if (!p) {
      p = host.readAsset(name).then((b) => new Promise((ok, no) => actx.decodeAudioData(b, ok, no)));
      p.catch(() => sfx.delete(name));
      sfx.set(name, p);
    }
    return p;
  }
  function sfxPlay(name, vol, loop) {
    const h = { src: null, stopped: false, stop() { this.stopped = true; if (this.src) try { this.src.stop(); } catch (_) {} } };
    sfxBuffer(name).then((buf) => {
      if (h.stopped) return;
      const g = actx.createGain(); g.gain.value = vol; g.connect(actx.destination);
      const s = actx.createBufferSource(); s.buffer = buf; s.loop = !!loop; s.connect(g); s.start();
      h.src = s;
    }).catch(() => {});
    return h;
  }
// 声音设置（记忆）：开关背景音乐·音效、音量、与其他应用声音混合播放
  let bgmOn = true, sfxOn = true, mixOn = false, vol = 0.25;
// 每回合自动存档（默认开；关闭时写 ekd5-turn-autosave=0）占用末尾 300 个槽位（700~999），从 999 往回存
  let turnAutoSave = true;
  try { turnAutoSave = store.get("ekd5-turn-autosave") !== "0"; } catch (_) {}
  // 移动范围格子显示地形适性百分比（默认开；关闭时写 ekd5-terrain-pct=0）
  let terrainPct = true;
  try { terrainPct = store.get("ekd5-terrain-pct") !== "0"; } catch (_) {}
  // 功勋模式：默认关；只决定之后新开局的默认状态，存档自身保存模式
  let meritMode = false;
  try { meritMode = store.get("ekd5-merit-mode") === "1"; } catch (_) {}
  const AUTO_SLOT_FIRST = 700, AUTO_SLOT_LAST = 999, AUTO_SLOT_COUNT = 300;
  try {
    bgmOn = store.get("ekd5-bgm") !== "0"; sfxOn = store.get("ekd5-sfx") !== "0";
    mixOn = store.get("ekd5-mix") === "1";
    const v = parseFloat(store.get("ekd5-vol")); if (v > 0 && v <= 1) vol = v;
  } catch (_) {}
// 默认音量 25%（音乐 0.15 · 音效 0.25），总音量 × 各类基准；设置‘音量’25/50/75/100%，localStorage ekd5-vol 有合法值时沿用
  const BGM_BASE = 0.6, SFX_BASE = 1.0;
  function playWav(name, v = 1) {
    if (!audioOk || !actx || !sfxOn) return;
    sfxPlay(name, v * vol * SFX_BASE, false);
  }
// 循环音效（原版 op23 方式 0）与背景音乐（原版 CD 音轨 → data/BGMnn.m4a，循环）
// 背景音乐也改用 Web Audio（以前的 <audio> 在 iPhone 上无法改变音量，在 Android 上会让 YouTube 等其他应用的声音停止）
  let loopFx = null, loopWant = null, bgmTrack = -1, bgmWant = -1;
  let bgmNode = null, bgmGain = null, bgmStartAt = 0, bgmOffset = 0;
  const bgmBufs = new Map();
  function setLoop(name) {
    loopWant = name || null;
    if (loopFx) { loopFx.stop(); loopFx = null; }
    if (name && audioOk && actx && sfxOn) loopFx = sfxPlay(name, 0.6 * vol * SFX_BASE, true);
  }
  function bgmBuffer(n) {
    let p = bgmBufs.get(n);
    if (!p) {
      p = host.readAsset("BGM" + String(n).padStart(2, "0") + ".m4a").then((b) => new Promise((ok, no) => actx.decodeAudioData(b, ok, no)));
      p.catch(() => bgmBufs.delete(n));
      bgmBufs.set(n, p);
// 解码后的音乐会占用较多内存，因此只保留最近两首
      while (bgmBufs.size > 2) bgmBufs.delete(bgmBufs.keys().next().value);
    }
    return p;
  }
// 停止当前曲目（keep: 记住续播位置）
  function bgmStop(keep) {
    if (!bgmNode) return;
    if (keep && actx) bgmOffset = Math.max(0, actx.currentTime - bgmStartAt);
    try { bgmNode.stop(); } catch (_) {}
    try { bgmGain.disconnect(); } catch (_) {}
    bgmNode = null; bgmGain = null;
  }
  function bgmStart(retry = 0) {
    if (!audioOk || !bgmOn || !actx || bgmTrack < 0 || bgmNode) return;
    const n = bgmTrack;
    bgmBuffer(n).then((buf) => {
      if (n !== bgmTrack || bgmNode || !actx || !bgmOn) return;
      const g = actx.createGain(); g.gain.value = vol * BGM_BASE; g.connect(actx.destination);
      const s = actx.createBufferSource(); s.buffer = buf; s.loop = true; s.connect(g);
      const off = buf.duration > 0 ? bgmOffset % buf.duration : 0;
      s.start(0, off);
      bgmStartAt = actx.currentTime - off; bgmNode = s; bgmGain = g;
    }).catch(() => { if (retry < 2 && n === bgmTrack) setTimeout(() => bgmStart(retry + 1), 800); });
  }
  function setMusic(n) {
    bgmWant = n;
    if (!audioOk || !bgmOn) { bgmStop(false); bgmTrack = -1; return; }
    if (n !== bgmTrack) { bgmStop(false); bgmOffset = 0; bgmTrack = n; }
    if (n >= 0) bgmStart();
  }
  function applyVolume() {
    if (bgmGain) bgmGain.gain.value = vol * BGM_BASE;
    setLoop(loopWant);
  }
// iPhone 声音模式（与背景音乐开关分开）：
//  - 混合播放开（默认）= ambient：与 YouTube 等其他应用声音一起播放。但开启静音开关时游戏声音也会关闭（iOS 规则）
//  - 混合播放关 = playback：不受静音开关影响。但其他应用的声音会停止
// （以前关闭背景音乐就会切到 ambient，导致开启静音开关的 iPhone 连音效也完全无声）
  function setSession() { try { if (navigator.audioSession) navigator.audioSession.type = mixOn ? "ambient" : "playback"; } catch (_) {} }
  setSession();
// iPhone 的 AudioContext 也必须在触摸事件中创建或重新唤醒才会发声
// iPhone 在切换应用、锁屏、通话后 AudioContext 可能停在暂停状态（interrupted，或 running 但无声）
// → 回到画面后的首次触摸时重新创建（已解码的声音缓冲区照常使用）
  let ctxStale = false;
  let portraitWait = false, redrawOnly = false;
// 关闭屏幕或切到其他应用时停止音乐与视频，返回后继续
  const onHide = () => {
    ctxStale = true;
    releaseInputs();
    bgmStop(true);
    if (actx && actx.state === "running") actx.suspend().catch(() => {});
    const mv = document.getElementById("movie");
    if (mv && !mv.paused) mv.pause();
  };
  const onShow = () => {
    last = performance.now();
    applyOrient();
    if (!cover.hidden && started) {
      const img = readFrame();
      requestPortraits();
      if (!portraitWait) {
        if (requestPortraits.pending()) {
          portraitWait = true;
          acc = 0;
          requestPortraits.whenIdle().then(() => {
            portraitWait = false;
            redrawOnly = true;
            last = performance.now();
            acc = 0;
          });
        } else {
          present(img);
        }
      }
    }
    if (actx && actx.state !== "closed") actx.resume().then(() => bgmStart()).catch(() => {});
    const mv = document.getElementById("movie");
    if (mv && mv.classList.contains("on") && mv.paused) mv.play().catch(() => {});
  };
  document.addEventListener("visibilitychange", () => { if (document.hidden) onHide(); else onShow(); });
  addEventListener("pagehide", onHide);
  addEventListener("pageshow", () => { if (!document.hidden) onShow(); });
  function newCtx() {
    const old = actx;
    bgmStop(true);
    try { actx = new (window.AudioContext || window.webkitAudioContext)(); } catch (_) { actx = null; }
    if (old) try { old.close().catch(() => {}); } catch (_) {}
    if (actx && actx.state !== "running") actx.resume().catch(() => {});
    if (loopWant) setLoop(loopWant);
    bgmStart();
  }
  const unlockAudio = () => {
    if (!actx || ctxStale || actx.state === "closed" || actx.state === "interrupted") { ctxStale = false; newCtx(); }
    else if (actx.state !== "running") actx.resume().then(() => { if (actx.state !== "running") newCtx(); }).catch(newCtx);
    if (!audioOk) { audioOk = true; if (bgmWant >= 0) setMusic(bgmWant); }
  };

// ---------- 输入 ----------
  let held = 0, mouse = null, pulse = 0, pulseTicks = 0, keyPulse = 0, keyPulseTicks = 0, started = true;
  let coverFocus = 0;
  let keyCapture = null; // 改键捕获态：{ actionId, row }；优先级最高
  const repeatState = new Map();
  function stopRepeat(a) {
    const st = repeatState.get(a.id);
    if (!st) return;
    clearTimeout(st.t1); clearInterval(st.t2);
    repeatState.delete(a.id);
  }
  function stopAllRepeats() {
    for (const st of repeatState.values()) { clearTimeout(st.t1); clearInterval(st.t2); }
    repeatState.clear();
  }
  function startRepeat(a, code) {
    stopRepeat(a);
    const st = { code, bit: a.bit, t1: 0, t2: 0 };
    st.t1 = setTimeout(() => {
      st.t2 = setInterval(() => {
        if (repeatState.get(a.id) !== st) return;
        keyPulse |= a.bit;
        keyPulseTicks = Math.max(keyPulseTicks, 2);
      }, 100);
    }, 330);
    repeatState.set(a.id, st);
  }
  function setKeyboardMode() {
    if (!ptrDown) { mouse = null; hover = 0; }
  }
  function coverButtons() { return [...cover.querySelectorAll("button")].filter((b) => !b.disabled); }
  function focusCover(i) {
    const bs = coverButtons();
    if (!bs.length) return;
    coverFocus = ((i % bs.length) + bs.length) % bs.length;
    try { bs[coverFocus].focus({ preventScroll: true }); } catch (_) {}
  }
  function handleCoverKey(e) {
    const act = actionOfCode(e.code);
    if (!act) return;
    const bs = coverButtons();
    if (!bs.length) return;
    if (act === "up" || act === "down") {
      e.preventDefault();
      let cur = bs.indexOf(document.activeElement);
      if (cur < 0) cur = coverFocus;
      focusCover(cur + (act === "down" ? 1 : -1));
      unlockAudio();
      return;
    }
    if (act === "confirm") {
      e.preventDefault();
      if (e.repeat) return;
      let cur = bs.indexOf(document.activeElement);
      if (cur < 0) { focusCover(coverFocus); cur = coverFocus; }
      unlockAudio();
      bs[cur].click();
    }
  }
  function isNativeControl(el) {
    return !!(el && el.matches && el.matches("button, a[href], input, select, textarea, [role=button]"));
  }
  addEventListener("keydown", (e) => {
    const code = e.code;
    if (keyCapture) {
      e.preventDefault(); e.stopPropagation();
      handleCaptureKey(e);
      return;
    }
    const mv = document.getElementById("movie");
    if (mv && mv.classList.contains("on")) {
      const act = actionOfCode(code);
      if (act === "confirm" || act === "cancel") { e.preventDefault(); unlockAudio(); endMovie(); }
      return;
    }
    if (trainerBackupBusy) return;
    if (modalOpen()) { handleModalKey(e); return; }
    if (w.trainer_state?.() && (e.isComposing || e.keyCode === 229 || e.repeat)) return;
    if (trainerField && (e.key === "/" || ((e.ctrlKey || e.metaKey) && code === "KeyF"))) {
      e.preventDefault();
      trainerField.focus({ preventScroll: true });
      trainerField.select();
      return;
    }
    if (!cover.hidden) { handleCoverKey(e); return; }
    const act = actionOfCode(code);
    if (!act) return;
    if (w.trainer_state?.() && !ACTION_MAP[act].bit) { e.preventDefault(); return; }
    const ae = document.activeElement;
    // 焦点在原生按钮/链接等上时，Enter/Space 保留原生激活（Tab 兼容路径）
    if (isNativeControl(ae) && (code === "Enter" || code === "Space") && !e.ctrlKey && !e.metaKey && !e.altKey) return;
    unlockAudio(); started = true;
    e.preventDefault();
    const a = ACTION_MAP[act];
    if (a.bit) {
      if (e.repeat) return;
      keyPulse |= a.bit;
      keyPulseTicks = Math.max(keyPulseTicks, 2);
      if (!a.repeat) held |= a.bit;
      setKeyboardMode();
      if (a.repeat) startRepeat(a, code);
      return;
    }
    if (e.repeat) return;
    if (act === "skip") setSkip(true);
    else if (act === "menu") { if (canMenuNow()) w.open_menu(); }
    else if (act === "save") openSlots("save");
    else if (act === "load") openSlots("load");
    else if (act === "settings") { unlockAudio(); openSnd(!sndOpen); }
    else if (act === "speed") toggleFast();
    else if (act === "map") toggleMap();
  });
  addEventListener("keyup", (e) => {
    if (keyCapture) return;
    const act = actionOfCode(e.code);
    if (!act) return;
    const a = ACTION_MAP[act];
    if (a.bit) {
      if (!a.repeat) held &= ~a.bit;
      if (a.repeat) stopRepeat(a);
    }
    if (act === "skip") setSkip(false);
  });
  function clearKeyState() {
    stopAllRepeats();
    releaseInputs();
    if (keyCapture) cancelKeyCapture();
  }
  addEventListener("blur", clearKeyState);
  document.addEventListener("visibilitychange", () => { if (document.hidden) clearKeyState(); });
  addEventListener("pagehide", clearKeyState);
  function toGame(e) {
    const r = canvas.getBoundingClientRect();
    const cx = (v) => Math.min(frameW - 1, Math.max(0, Math.floor(v)));
    const cy = (v) => Math.min(frameH - 1, Math.max(0, Math.floor(v)));
// 如果应用经过旋转绘制（如竖屏手机锁定横屏等），坐标也一并旋转
    if (document.body.classList.contains("rotcw"))
      return [cx((e.clientY - r.top) * frameW / r.height), cy((r.right - e.clientX) * frameH / r.width)];
    if (document.body.classList.contains("rotccw"))
      return [cx((r.bottom - e.clientY) * frameW / r.height), cy((e.clientX - r.left) * frameH / r.width)];
    return [cx((e.clientX - r.left) * frameW / r.width), cy((e.clientY - r.top) * frameH / r.height)];
  }
// 按住期间视为拖动（指针专用位，不产生 DECIDE 按下；确认在抬起时发出）
  let ptrDown = 0;
// 查看信息（原版右键）：右键或长按（0.45 秒，几乎未移动时）
  let hover = 0, longT = null;
  let pointerMoved = false, pointerLong = false;
  let pointerId, origin, downPending = false;
  // 每个边沿保留自己的坐标。短按直接发送轻触，连续点击不会覆盖前一次抬手。
  const pointerQueue = [];
  const stopLong = () => { clearTimeout(longT); longT = null; };
  function queuePointer(flags, position = mouse, drag = 0, rightCancel = 0) {
    pointerQueue.push({ flags, position, hover, drag, rightCancel });
  }
  function releaseInputs() {
    held = 0; ptrDown = 0; pulse = 0; pulseTicks = 0; keyPulse = 0; keyPulseTicks = 0;
    const cancel = pointerId !== undefined || pointerQueue.length > 0;
    pointerQueue.length = 0;
    if (cancel) queuePointer(8, mouse || origin);
    downPending = false; pointerId = undefined; stopLong();
    wheelSteps = 0; wheelAcc = panX = panY = panRawY = 0;
    stopAllRepeats();
    try { setSkip(false); } catch (_) {}
  }
  function trackPointer(e) {
    mouse = toGame(e);
    if (pointerId === undefined || pointerLong) return;
    const dx = mouse[0] - origin[0], dy = mouse[1] - origin[1];
    // 战场以实际平移为准，控件允许少量手指抖动。
    const distance = Math.abs(dx) + Math.abs(dy);
    const panned = distance > 12 && !pointerQueue.length && w.drag_update?.(...mouse);
    if (panned || distance > 18) {
      pointerMoved = true;
      stopLong();
    }
  }
  canvas.addEventListener("pointermove", (e) => {
    if (!e.isPrimary || (pointerId !== undefined && e.pointerId !== pointerId)) return;
    trackPointer(e);
    if (e.pointerType === "mouse") hover = 1;
  });
  const onPointerLeave = (e) => {
    if (e.pointerType !== "mouse" || ptrDown) return;
    hover = 0; mouse = null; stopLong();
  };
  canvas.addEventListener("pointerleave", onPointerLeave);
  canvas.addEventListener("pointerout", onPointerLeave);
// 触摸设备通过链接进入时，首次触摸自动全屏（浏览器需有用户操作才允许）
  const standalone = matchMedia("(display-mode: fullscreen), (display-mode: standalone)").matches || navigator.standalone;
// 若以主屏幕应用方式启动则无需全屏按钮（由设置 schema 的 visible 判定）
  let autoFull = !standalone && matchMedia("(pointer: coarse)").matches && !!document.documentElement.requestFullscreen;
  function tryAutoFull() {
    if (!autoFull || document.fullscreenElement || (window.ekd5Install && window.ekd5Install.isOpen)) return;
    document.documentElement.requestFullscreen({ navigationUI: "hide" })
      .then(() => { autoFull = false; screen.orientation && screen.orientation.lock && screen.orientation.lock("landscape").catch(() => {}); })
      .catch(() => {});
  }
// 触摸只有抬手时(pointerup)才被认定为“用户操作”
  canvas.addEventListener("pointerup", tryAutoFull);
  addEventListener("touchend", () => { if (audioOk) unlockAudio(); }, { capture: true });
  addEventListener("touchend", tryAutoFull, { capture: true });
  addEventListener("click", tryAutoFull, { capture: true });
  canvas.addEventListener("pointerdown", (e) => {
    if (!e.isPrimary) return;
    if (pointerId !== undefined || trainerBackupBusy) return;
    if (trainerField === document.activeElement) canvas.focus({ preventScroll: true });
    e.preventDefault(); unlockAudio(); started = true;
    mouse = toGame(e);
    hover = e.pointerType === "mouse" ? 1 : 0;
    if (e.button === 2) {
      queuePointer(2, mouse, 0, KEY.CANCEL);
      return;
    }
    if (e.button !== 0 && e.pointerType === "mouse") return;
    pointerId = e.pointerId;
    try { canvas.setPointerCapture(pointerId); } catch (_) {}
    origin = mouse;
    pointerMoved = false; pointerLong = false;
    downPending = true; ptrDown = KEY.DRAG;
    wheelSteps = 0;
    if (!pointerQueue.length) w.drag_begin?.(...origin);
    if (!w.trainer_state?.()) longT = setTimeout(() => {
      if (pointerId === undefined || pointerMoved) return;
      pointerLong = true;
      downPending = false;
      ptrDown = 0;
      queuePointer(2, origin);
    }, 450);
  });
  function finishPointer(e, cancelled) {
    if (e.pointerId !== pointerId) return;
    stopLong();
    const outside = cancelled || document.elementFromPoint(e.clientX, e.clientY) !== canvas;
    if (!outside) trackPointer(e);
    if (!pointerLong) {
      if (outside) {
        queuePointer(8);
      } else {
        if (pointerMoved) {
          if (downPending) queuePointer(1, origin, KEY.DRAG);
          // 快速滑动可能完全落在两帧之间，列表仍需处理最后一个拖动位置。
          queuePointer(0, mouse, KEY.DRAG);
        }
        if (pointerMoved && w.trainer_state?.() === 2 && trainerField === trainerQuery) {
          const distance = mouse[1] - origin[1];
          if (Math.abs(distance) >= 24) {
            wheelSteps = Math.max(-10, Math.min(10, -Math.round(distance / 27)));
          }
        }
        // 拖动释放保留落点供装备拖放使用，只有轻触才发确认。
        queuePointer(pointerMoved ? 0 : 4);
      }
    }
    pointerId = undefined; downPending = false; ptrDown = 0;
    if (outside || e.pointerType !== "mouse") {
      hover = 0; mouse = null;
    }
  }
  canvas.addEventListener("pointerup", e => finishPointer(e, false));
  canvas.addEventListener("pointercancel", e => finishPointer(e, true));
  canvas.addEventListener("lostpointercapture", e => finishPointer(e, true));
// 整页禁用浏览器/WebView 原生右键菜单：苹果桌面端 WKWebView 右键按钮等非画布区域会弹出 Reload，误点会刷新页面丢掉当前进度；游戏内右键（取消·查看信息·结束回合）仍由画布指针事件处理
  addEventListener("contextmenu", (e) => e.preventDefault());
// 原生游戏手感：禁止选中文字、拖拽元素/文件、中键自动滚动、Ctrl/捏合缩放页面、iOS 长按菜单
  addEventListener("selectstart", (e) => { if (e.target !== trainerField) e.preventDefault(); });
  addEventListener("dragstart", (e) => e.preventDefault());
  addEventListener("dragover", (e) => e.preventDefault());
  addEventListener("drop", (e) => e.preventDefault());
  addEventListener("mousedown", (e) => { if (e.button === 1) e.preventDefault(); });
  addEventListener("wheel", (e) => { if (e.ctrlKey) e.preventDefault(); }, { passive: false });
// 屏蔽浏览器级快捷键（刷新·查找·打印·保存·查看源码·选择全部·缩放·F5/F7 等），改键设置与输入框除外
  addEventListener("keydown", (e) => {
    if (keyCapture) return;
    const t = e.target;
    if (t && t.closest && t.closest("input, textarea, select, [contenteditable]")) return;
    const mod = e.ctrlKey || e.metaKey || e.altKey;
    if (!mod) { if (e.key === "F5" || e.key === "F7" || e.key === "F3") e.preventDefault(); return; }
    if (/^[a-z0-9=+_-]$/i.test(e.key || "")) e.preventDefault();
  }, true);
// 鼠标滚轮/触控板滚动：战场地图按像素平滑平移；列表/菜单打开时回退为上/下方向步进
  let wheelAcc = 0, wheelSteps = 0, wheelGap = false;
  let panX = 0, panY = 0, panRawY = 0;
  canvas.addEventListener("wheel", (e) => {
    e.preventDefault();
    mouse = toGame(e);
    if (e.ctrlKey) return; // 触控板捏合缩放不当作滚动
    const unit = e.deltaMode === 1 ? 32 : e.deltaMode === 2 ? 240 : 1;
    const dy = e.deltaY * unit;
    const k = frameH / Math.max(1, canvas.clientHeight);
    panX += (e.deltaX * unit) * k;
    panY += dy * k;
    panRawY += dy;
  }, { passive: false });
  function holdBtn(id, bit) {
    const b = document.getElementById(id);
    if (!b) return;
    b.addEventListener("pointerdown", (e) => { if (b.disabled) return; e.preventDefault(); unlockAudio(); b.classList.add("on"); held |= bit; keyPulse |= bit; keyPulseTicks = Math.max(keyPulseTicks, 2); });
    const up = () => { b.classList.remove("on"); held &= ~bit; };
    b.addEventListener("pointerup", up); b.addEventListener("pointercancel", up); b.addEventListener("pointerleave", up);
  }
  holdBtn("cancel", KEY.CANCEL);
// 战斗菜单（原版菜单栏：武将·道具·地形一览、胜利条件、未行动部队查找、回合结束）
  barMenu.addEventListener("click", (e) => { e.preventDefault(); if (canMenuNow()) w.open_menu(); });
// 屏幕方向：自动（跟随手机方向）/ 锁定竖屏 / 锁定横屏。手机无法锁定方向时（iPhone 等）将应用旋转 90 度绘制
// 文字：清晰（默认，高分辨率字体）/ 原版（保持位图）
  let hires = true;
  try { hires = store.get("ekd5-font") !== "orig"; } catch (_) {}
  const applyFont = () => { w.set_hires(hires ? 1 : 0); };
  applyFont();
  try { store.del?.("ekd5-hd-tier"); } catch (_) {}
  let portraits = true;
  try { portraits = store.get("ekd5-hd") !== "0"; } catch (_) {}
  const requestPortraits = window.loadPortraits(host, w);
  const applyPortraits = () => w.set_portraits(portraits ? 1 : 0);
  applyPortraits();
  let orient = "auto";
  try { orient = store.get("ekd5-orient") || "auto"; } catch (_) {}
// 安卓 WebView 不提供 env(safe-area-inset-*)；原生把系统栏/刘海 insets 以 CSS px 传进来
  function nativeSafeInsets() {
    try {
      const api = window.Ekd5Android;
      if (!api || typeof api.getInsets !== "function") return null;
      const o = JSON.parse(String(api.getInsets()));
      if (!o) return null;
      const v = [o.top, o.right, o.bottom, o.left].map(Number);
      return v.every((n) => Number.isFinite(n) && n >= 0) ? v : null;
    } catch (_) { return null; }
  }
  function applyOrient() {
    const vv = window.visualViewport;
    const W = vv ? vv.width : innerWidth, H = vv ? vv.height : innerHeight;
    const devPort = H > W;
    const want = orient === "auto" ? (devPort ? "port" : "land") : orient;
    const devWant = want === "port" ? devPort : !devPort;
    let rot = "";
    if (!devWant) {
// 全屏时先尝试真正的方向锁定（Android）
      try { screen.orientation && screen.orientation.lock && screen.orientation.lock(want === "port" ? "portrait" : "landscape").catch(() => {}); } catch (_) {}
      rot = devPort ? "rotcw" : "rotccw";
    }
    const b = document.body.classList;
    b.toggle("port", want === "port");
    b.toggle("rotcw", rot === "rotcw");
    b.toggle("rotccw", rot === "rotccw");
// 旋转时使用实际窗口尺寸（100vh 可能因地址栏等与实际不符）
    const bs = document.body.style;
    const ox = vv ? vv.offsetLeft : 0, oy = vv ? vv.offsetTop : 0;
    const probe = getComputedStyle(document.getElementById("safeProbe"));
    let [t, r, d, l] = [probe.paddingTop, probe.paddingRight, probe.paddingBottom, probe.paddingLeft].map((v) => { const n = parseFloat(v); return Number.isFinite(n) ? n : 0; });
    const ni = nativeSafeInsets();
    if (ni) { t = Math.max(t, ni[0]); r = Math.max(r, ni[1]); d = Math.max(d, ni[2]); l = Math.max(l, ni[3]); }
    bs.setProperty("--safe-phys-left", l + "px");
    bs.setProperty("--safe-phys-bottom", d + "px");
    safe = rot === "rotcw" ? [r, d, l, t] : rot === "rotccw" ? [l, t, r, d] : [t, r, d, l];
    ["top", "right", "bottom", "left"].forEach((side, i) => bs.setProperty("--safe-" + side, safe[i] + "px"));
    b.toggle("compact", want === "land" && (rot ? W : H) - safe[0] - safe[2] <= 620);
    if (rot) {
      app.style.width = H + "px"; app.style.height = W + "px";
      app.style.left = (ox + (rot === "rotcw" ? W : 0)) + "px";
      app.style.top = (oy + (rot === "rotcw" ? 0 : H)) + "px";
      bs.setProperty("--vw", H + "px"); bs.setProperty("--vh", W + "px");
    } else {
// 按实际可见区域 (visualViewport) 定位并在其中居中 —— 100vh·100dvh 在 iPhone Safari 与主屏幕应用中会与实际不符
      app.style.left = ox + "px"; app.style.top = oy + "px";
      app.style.width = W + "px"; app.style.height = H + "px";
      bs.setProperty("--vw", W + "px"); bs.setProperty("--vh", H + "px");
    }
    window.dispatchEvent(new Event("ekd5-safearea"));
    requestViewport();
  }
  applyOrient();
  window.__ekd5NativeInsets = () => applyOrient();
  addEventListener("resize", applyOrient);
  if (window.visualViewport) { visualViewport.addEventListener("resize", applyOrient); visualViewport.addEventListener("scroll", applyOrient); }
  addEventListener("orientationchange", () => setTimeout(applyOrient, 200));
// 主屏幕应用 (PWA)
  if (!host.isNative && "serviceWorker" in navigator) { navigator.serviceWorker.register("sw.js").catch(() => {}); }
// 倍速只改变逻辑速度；自动推进对话为独立开关，避免高倍速误跳剧情
  const SPEEDS = [1, 1.5, 2, 4, 8];
  // 自动推进对话：默认 "game" 跟随游戏加速；"off" = 关闭，其余为固定倍率
  const AUTO_BASE_MS = 1500;
  const AUTO_DIALOG_SPEEDS = ["off", "1", "1.5", "2", "4", "8", "game"];
  // 旧迁移与手动选择共用标记，只在首次检查时修正带标记的 ×1.5
  const AUTO_DIALOG_V2_KEY = "ekd5-autodialog-v2";
  let speed = 1, autoDialog = "game", autoNext = 0, autoWaiting = false, skipHeld = false, skipNext = 0;
  try {
    const v = parseFloat(store.get("ekd5-speed") || (store.get("ekd5-fast") === "1" ? "4" : "1"));
    if (SPEEDS.includes(v)) speed = v;
    const a = store.get("ekd5-autodialog");
    if (AUTO_DIALOG_SPEEDS.includes(a)) autoDialog = a;
    else if (a === "0") autoDialog = "off";
    if (store.get(AUTO_DIALOG_V2_KEY) !== "1") {
      if (a === "1.5" && store.get("ekd5-autodialog-migrated") === "1") {
        autoDialog = "game";
        store.set("ekd5-autodialog", autoDialog);
      }
      store.set(AUTO_DIALOG_V2_KEY, "1");
    }
  } catch (_) {}
  const autoFactor = () => autoDialog === "game" ? speed : parseFloat(autoDialog) || 1;
  const autoInterval = () => AUTO_BASE_MS / Math.max(0.5, autoFactor());
  const fastBtn = document.getElementById("fast");
  const showSpeed = () => {
    fastBtn.classList.toggle("on", speed > 1);
    fastBtn.innerHTML = "按住快进<br>×" + speed;
  };
  showSpeed();
  const toggleFast = () => { speed = SPEEDS[(SPEEDS.indexOf(speed) + 1) % SPEEDS.length]; autoNext = 0; autoWaiting = false; showSpeed(); try { store.set("ekd5-speed", String(speed)); } catch (_) {} if (sndOpen) refreshSettingsValues(); };
// 速度按钮：点击切换速度，按住快进对话（合并原“速度”与“按住快进”）
  let fastHoldTimer = 0, fastHeld = false;
  const setSkip = (on) => { skipHeld = on; if (on) skipNext = 0; };
  const fastHoldUp = () => {
    clearTimeout(fastHoldTimer); fastHoldTimer = 0;
    if (fastHeld) { fastHeld = false; setSkip(false); }
  };
  fastBtn.addEventListener("pointerdown", (e) => {
    if (e.button != null && e.button !== 0) return;
    unlockAudio();
    fastHeld = false; clearTimeout(fastHoldTimer);
    fastHoldTimer = setTimeout(() => { fastHeld = true; setSkip(true); }, 260);
    try { fastBtn.setPointerCapture(e.pointerId); } catch (_) {}
  });
  fastBtn.addEventListener("pointerup", (e) => {
    const wasHeld = fastHeld; fastHoldUp();
    if (!wasHeld) { e.preventDefault(); toggleFast(); }
  });
  fastBtn.addEventListener("pointercancel", fastHoldUp);
  fastBtn.addEventListener("pointerleave", fastHoldUp);
  fastBtn.addEventListener("lostpointercapture", fastHoldUp);
// 键盘激活（Enter/空格）仍可切换速度
  fastBtn.addEventListener("click", (e) => { if (e.detail === 0) { e.preventDefault(); toggleFast(); } });
// 全图（原版小地图窗口）
  const mapBtn = document.getElementById("map");
  const toggleMap = () => { if (!canMapNow()) return; const on = w.toggle_minimap(); mapBtn.classList.toggle("on", !!on); };
  mapBtn.addEventListener("click", (e) => { e.preventDefault(); toggleMap(); });
// 攻略（游戏内，首次打开时从本机资料生成）
  const guideBtn = document.getElementById("guide");
  guideBtn.addEventListener("click", (e) => {
    e.preventDefault(); unlockAudio();
    if (guideOpen) { window.Ekd5Guide.close(); return; }
    guideOpen = true; refreshPause();
    window.Ekd5Guide.open(host, () => { guideOpen = false; refreshPause(); restoreFocus(); });
  });
// ---------- 设置窗口（模态：暂停游戏·Esc/遮罩关闭·焦点恢复） ----------
  const sndOverlay = document.getElementById("sndOverlay"), sndPanel = document.getElementById("sndPanel");
  const sndTabs = document.getElementById("sndTabs"), sndBody = document.getElementById("sndBody"), sndClose = document.getElementById("sndClose");
  let sndOpen = false, sndTab = "sound", guideOpen = false;
  const settingGroups = [
    { id: "sound", label: "声音" },
    { id: "play", label: "操作" },
    { id: "display", label: "画面" },
    { id: "materials", label: "素材" },
    { id: "more", label: "更多" },
  ];
  const settingGroupHelp = {
    sound: "开启“与其他应用混音”后，会与 YouTube 等其他应用的声音同时播放。\niPhone 开启混音时，若打开静音开关，游戏声音也会静音。",
    play: "“按住快进”按钮：点击切换战斗速度，按住可快进对话（F 键切换速度，R 键按住快进）。自动推进对话只影响对话与字幕等待。\n每回合自动存档默认开启：每次轮到曹操军时自动保存一个存档（最多300个，从999号槽往回存，存满后覆盖最早的自动存档，不会覆盖手动存档）。\n功勋模式不是原版能力，是本项目新增的可选养成方式，只对之后开始的新游戏生效，旧存档不受影响；开启后战斗胜利获得共享功勋，可在本阵“功勋分配”中手动提升武将能力。\n金手指只能在本阵修改存档。每次打开都要确认警告，首次实际修改前会自动备份，修改后存档锁定为已修改。",
    display: "“铺满”会把 4:3 画面拉伸填满屏幕；切换屏幕方向会立即重新布局。",
  };
  const devBuild = () => BUILD_VER === "dev" || new URLSearchParams(location.search).has("dev");
  // 每项声明式配置：新增设置只需加一条；get/set 读写运行时变量，visible 控制平台可见性
  const settingsSchema = [
    { id: "sndBgm", group: "sound", label: "背景音乐", kind: "segments", key: "ekd5-bgm",
      options: [["1", "开"], ["0", "关"]], get: () => (bgmOn ? "1" : "0"), set: (v) => { bgmOn = v === "1"; },
      onChange: () => { unlockAudio(); setMusic(bgmWant); refreshSettingsValues(); } },
    { id: "sndSfx", group: "sound", label: "音效", kind: "segments", key: "ekd5-sfx",
      options: [["1", "开"], ["0", "关"]], get: () => (sfxOn ? "1" : "0"), set: (v) => { sfxOn = v === "1"; },
      onChange: () => { unlockAudio(); setLoop(loopWant); refreshSettingsValues(); } },
    { id: "sndVol", group: "sound", label: () => "音量" + ([0.25, 0.5, 0.75, 1].some((s) => Math.abs(s - vol) < 0.01) ? "" : "（当前 " + Math.round(vol * 100) + "%）"), kind: "segments", key: "ekd5-vol",
      options: [["0.25", "25%"], ["0.5", "50%"], ["0.75", "75%"], ["1", "100%"]],
      get: () => String(vol), set: (v) => { vol = parseFloat(v); },
      onChange: () => { unlockAudio(); applyVolume(); if (audioOk) playWav("SE02.WAV"); refreshSettingsValues(); } },
    { id: "sndMix", group: "sound", label: "与其他应用混音", kind: "segments", key: "ekd5-mix",
      options: [["1", "开"], ["0", "关"]], get: () => (mixOn ? "1" : "0"), set: (v) => { mixOn = v === "1"; },
      onChange: () => { setSession(); ctxStale = true; unlockAudio(); refreshSettingsValues(); } },
    { id: "autoDialog", group: "play", label: "自动推进对话", kind: "segments", key: "ekd5-autodialog",
      options: [["off", "关"], ["1", "×1"], ["1.5", "×1.5"], ["2", "×2"], ["4", "×4"], ["8", "×8"], ["game", () => `同速（×${speed}）`]],
      get: () => autoDialog, set: (v) => { autoDialog = v; autoNext = 0; autoWaiting = false; },
      onChange: () => refreshSettingsValues() },
    { id: "turnAutoSave", group: "play", label: "每回合自动存档", kind: "segments", key: "ekd5-turn-autosave",
      options: [["1", "开"], ["0", "关"]], get: () => (turnAutoSave ? "1" : "0"),
      set: (v) => { turnAutoSave = v === "1"; try { w.set_turn_autosave(turnAutoSave ? 1 : 0); } catch (_) {} } },
    { id: "meritMode", group: "play", label: "功勋模式（新游戏）", kind: "segments", key: "ekd5-merit-mode",
      options: [["1", "开"], ["0", "关"]], get: () => (meritMode ? "1" : "0"),
      set: (v) => {
        const on = v === "1";
        const turnedOn = on && !meritMode;
        meritMode = on;
        try { w.set_merit_mode_pref(meritMode ? 1 : 0); } catch (_) {}
        if (turnedOn) setTimeout(showMeritOnboarding, 0);
      } },
    { id: "trainer", group: "play", label: "金手指（仅修改存档）", kind: "action", actionText: "打开",
      run: openTrainer },
    { id: "speedReset", group: "play", kind: "action", label: () => `当前速度：×${speed}`, actionText: "重置为 ×1",
      disabled: () => speed === 1,
      run: () => { speed = 1; autoNext = 0; autoWaiting = false; showSpeed(); try { store.set("ekd5-speed", "1"); } catch (_) {} refreshSettingsValues(); } },
    { id: "keysBtn", group: "play", label: "快捷键", kind: "action", actionText: "修改",
      run: () => { openKeys(); } },
    { id: "orient", group: "display", label: "屏幕方向", kind: "segments", key: "ekd5-orient",
      options: [["auto", "自动"], ["land", "横屏"], ["port", "竖屏"]], get: () => orient, set: (v) => { orient = v; },
      onChange: () => { applyOrient(); refreshSettingsValues(); } },
    { id: "fontBtn", group: "display", label: "文字", kind: "segments", key: "ekd5-font",
      options: [["new", "清晰"], ["orig", "原版"]], get: () => (hires ? "new" : "orig"), set: (v) => { hires = v === "new"; },
      onChange: () => { applyFont(); refreshSettingsValues(); } },
    { id: "hdBtn", group: "display", label: "头像", kind: "segments", key: "ekd5-hd",
      options: [["1", "高清"], ["0", "原版"]], get: () => portraits ? "1" : "0",
      set: (v) => { portraits = v === "1"; }, onChange: applyPortraits },
    { id: "terrainPct", group: "display", label: "地形适性%", kind: "segments", key: "ekd5-terrain-pct",
      options: [["1", "开"], ["0", "关"]], get: () => (terrainPct ? "1" : "0"),
      set: (v) => { terrainPct = v === "1"; try { w.set_terrain_pct(terrainPct ? 1 : 0); } catch (_) {} } },
    { id: "full", group: "display", label: "全屏", kind: "action",
      actionText: () => (document.fullscreenElement ? "退出全屏" : "进入全屏"),
      visible: () => !standalone && !!document.documentElement.requestFullscreen,
      run: async () => {
        try {
          if (!document.fullscreenElement) { await document.documentElement.requestFullscreen({ navigationUI: "hide" }); try { await screen.orientation.lock("landscape"); } catch (_) {} }
          else await document.exitFullscreen();
        } catch (_) {}
        setTimeout(refreshSettingsValues, 120);
      } },
    { id: "syncBtn", group: "more", label: "服务器同步", kind: "action", actionText: "打开",
      visible: () => !host.isNative,
      run: () => { openSnd(false); openSync(); } },
    { id: "installBtn", group: "more", label: "安装到主屏幕", kind: "action", actionText: "查看指引",
      visible: () => !host.isNative && !!window.ekd5Install && !window.ekd5Install.standalone,
      run: () => { openSnd(false); if (window.ekd5Install && window.ekd5Install.open) window.ekd5Install.open(); } },
    { id: "testToolBtn", group: "more", label: "战场测试工具", kind: "action", actionText: "打开",
      visible: () => devBuild(), run: () => { location.href = "test.html"; } },
  ];
  const settingVisible = (item) => { try { return item.visible ? !!item.visible() : true; } catch (_) { return true; } };
  const groupVisible = (gid) => gid === "materials" || settingsSchema.some((it) => it.group === gid && settingVisible(it));
  const labelOf = (item) => (typeof item.label === "function" ? item.label() : item.label);
  function renderSettingsTabs() {
    sndTabs.replaceChildren();
    for (const g of settingGroups) {
      if (!groupVisible(g.id)) continue;
      const b = document.createElement("button");
      b.type = "button"; b.textContent = g.label; b.id = "sndTab-" + g.id;
      b.setAttribute("role", "tab"); b.setAttribute("aria-controls", "sndBody");
      b.dataset.group = g.id;
      const sel = g.id === sndTab;
      b.setAttribute("aria-selected", sel ? "true" : "false");
      b.tabIndex = sel ? 0 : -1;
      b.addEventListener("click", () => selectSettingsTab(g.id));
      sndTabs.append(b);
    }
    if (!groupVisible(sndTab)) {
      const first = settingGroups.find((g) => groupVisible(g.id));
      sndTab = first ? first.id : "sound";
      for (const b of sndTabs.children) {
        const sel = b.dataset.group === sndTab;
        b.setAttribute("aria-selected", sel ? "true" : "false");
        b.tabIndex = sel ? 0 : -1;
      }
    }
  }
  function selectSettingsTab(gid) {
    if (!groupVisible(gid)) return;
    if (materialState.busy) return;
    sndTab = gid;
    for (const b of sndTabs.children) {
      const sel = b.dataset.group === gid;
      b.setAttribute("aria-selected", sel ? "true" : "false");
      b.tabIndex = sel ? 0 : -1;
    }
    renderSettingsBody();
  }
  let materialEls = null;
  const materialState = {
    busy: false, reloading: false, stage: "", done: 0, total: 0, count: 0,
    startedAt: 0, finishedAt: 0, status: null, statusLoading: true,
    message: "", msgClass: "",
  };
  let materialTimer = 0, materialReloadTimer = 0, materialStatusSeq = 0;
  const MAT_STAGE_TEXT = { picking: "正在读取素材包…", copying: "正在读取素材包…", extracting: "正在解压素材包…", validating: "正在校验素材…", installing: "正在安装素材…", removing: "正在卸载素材…", cleaning: "正在清理旧素材…", done: "素材处理完成" };
  function fmtMbBytes(n) { return (n / 1048576).toFixed(1) + " MB"; }
  function materialElapsed() {
    const end = materialState.finishedAt || Date.now();
    const s = materialState.startedAt ? Math.max(0, Math.round((end - materialState.startedAt) / 1000)) : 0;
    return s >= 60 ? Math.floor(s / 60) + " 分 " + (s % 60) + " 秒" : s + " 秒";
  }
  function materialPct() { return materialState.total > 0 ? Math.min(100, Math.round(materialState.done * 100 / materialState.total)) : 0; }
  function renderMaterialsStatus() {
    if (!materialEls) return;
    const { statusEl, loadBtn, unloadBtn } = materialEls;
    if (materialState.statusLoading) {
      statusEl.textContent = "读取中…";
      statusEl.dataset.loaded = "";
    } else {
      const st = materialState.status || { loaded: false, files: 0, faces: 0 };
      if (st.loaded) {
        const files = Number(st.files) || 0;
        const faces = Number(st.faces) || 0;
        const parts = [];
        if (files > 0) parts.push(files + " 个文件");
        if (faces > 0) parts.push("高清头像 " + faces + " 张");
        const detail = parts.length ? "（" + parts.join("，") + "）" : "";
        const suffix = st.source === "base" ? "（内置素材）" : st.source === "overlay" ? "（本地素材包）" : "";
        statusEl.textContent = "已加载素材" + detail + suffix + (st.message ? "（" + st.message + "）" : "");
        statusEl.dataset.loaded = "1";
      } else {
        const suffix = st.source === "uninstalled" ? "（已卸载）" : "";
        statusEl.textContent = "未加载素材" + suffix + (st.message ? "（" + st.message + "）" : "");
        statusEl.dataset.loaded = "0";
      }
    }
    loadBtn.disabled = materialState.busy;
    const st0 = materialState.status;
    const hasAssets = !!(st0 && (st0.loaded || (Number(st0.files) || 0) > 0));
    unloadBtn.disabled = materialState.busy || materialState.statusLoading || !hasAssets;
  }
  function renderMaterialProgress() {
    if (!materialEls) return;
    const { progressEl, fillEl, detailEl, msgEl } = materialEls;
    const st = materialState;
    const show = st.busy || st.stage === "done";
    progressEl.style.display = show ? "block" : "none";
    if (show) {
      const parts = [];
      const label = MAT_STAGE_TEXT[st.stage] || (st.busy ? "正在处理素材…" : "素材处理完成");
      if (st.stage === "extracting" || st.stage === "installing" || st.stage === "removing" || st.stage === "copying" || st.stage === "cleaning") {
        if (st.total > 0) {
          const pct = materialPct();
          const verb = st.stage === "extracting" ? "已解压" : st.stage === "installing" ? "已安装" : st.stage === "removing" ? "已卸载" : st.stage === "copying" ? "已读取" : "已清理";
          parts.push((MAT_STAGE_TEXT[st.stage] || "").replace("…", "") + " " + pct + "%（" + verb + " " + fmtMbBytes(st.done) + " / " + fmtMbBytes(st.total) + "）");
        } else {
          parts.push(label);
          if (st.done > 0) parts.push((st.stage === "extracting" ? "已解压 " : st.stage === "installing" ? "已安装 " : "已处理 ") + fmtMbBytes(st.done));
        }
        if (st.count > 0) parts.push(st.count + " 个文件");
      } else {
        parts.push(label);
        if (st.count > 0 && st.stage === "done") parts.push("共 " + st.count + " 个文件");
      }
      if (st.startedAt) parts.push("已用时 " + materialElapsed());
      detailEl.textContent = parts.join(" · ");
      progressEl.dataset.stage = st.stage || (st.busy ? "busy" : "");
      if (st.stage === "done") {
        fillEl.style.animation = "none";
        fillEl.style.transform = "none";
        fillEl.style.width = "100%";
        fillEl.style.background = "#3f7a3a";
        progressEl.dataset.percent = "100";
      } else if (st.total > 0) {
        const pct = materialPct();
        fillEl.style.animation = "none";
        fillEl.style.transform = "none";
        fillEl.style.width = pct + "%";
        fillEl.style.background = "#8c3927";
        progressEl.dataset.percent = String(pct);
      } else {
        fillEl.style.animation = "none";
        fillEl.style.transform = "none";
        fillEl.style.width = "30%";
        fillEl.style.background = "#8c3927";
        fillEl.style.animation = "ekd5MatIndet 1.2s linear infinite";
        progressEl.dataset.percent = "";
      }
    } else {
      progressEl.dataset.stage = "";
      progressEl.dataset.percent = "";
    }
    msgEl.textContent = st.message || "";
    msgEl.className = "matMsg" + (st.msgClass ? " " + st.msgClass : "");
  }
  function renderMaterialPanelState() {
    if (!materialEls || !materialEls.wrap.isConnected) return;
    renderMaterialsStatus();
    renderMaterialProgress();
    sndClose.disabled = materialState.busy;
  }
  function startMaterialTimer() {
    if (materialTimer) clearInterval(materialTimer);
    materialTimer = setInterval(() => { if (materialState.busy && materialEls) renderMaterialProgress(); }, 500);
  }
  function stopMaterialTimer() { if (materialTimer) { clearInterval(materialTimer); materialTimer = 0; } }
  async function refreshMaterialStatus() {
    const seq = ++materialStatusSeq;
    materialState.statusLoading = true;
    renderMaterialPanelState();
    let st;
    try { st = await host.materialsStatus(); } catch (e) { st = { loaded: false, files: 0, faces: 0, source: "none", message: (e && e.message ? e.message : String(e)) }; }
    if (seq !== materialStatusSeq) return;
    materialState.status = st && typeof st === "object" ? st : { loaded: false, files: 0, faces: 0, source: "none" };
    materialState.statusLoading = false;
    if (sndTab === "materials") renderMaterialPanelState();
  }
  function renderMaterialsPanel() {
    sndBody.replaceChildren();
    sndBody.setAttribute("aria-labelledby", "sndTab-materials");
    const wrap = document.createElement("div"); wrap.className = "matPanel"; wrap.dataset.setting = "materials";
    const statusRow = document.createElement("div"); statusRow.className = "sndRow"; statusRow.dataset.setting = "materialStatus";
    const statusLab = document.createElement("div"); statusLab.className = "sndLabel"; statusLab.textContent = "当前素材"; statusRow.append(statusLab);
    const statusEl = document.createElement("div"); statusEl.className = "matStatus"; statusEl.id = "materialStatus"; statusRow.append(statusEl); wrap.append(statusRow);
    const actions = document.createElement("div"); actions.className = "matActions";
    const loadBtn = document.createElement("button"); loadBtn.type = "button"; loadBtn.className = "sndAction"; loadBtn.id = "materialLoad"; loadBtn.textContent = "加载素材…";
    loadBtn.addEventListener("click", () => { startMaterialInstall(); });
    const unloadBtn = document.createElement("button"); unloadBtn.type = "button"; unloadBtn.className = "sndAction"; unloadBtn.id = "materialUnload"; unloadBtn.textContent = "卸载素材";
    unloadBtn.addEventListener("click", () => { startMaterialUninstall(); });
    actions.append(loadBtn, unloadBtn); wrap.append(actions);
    const progressEl = document.createElement("div"); progressEl.className = "matProgress"; progressEl.id = "materialProgress";
    progressEl.setAttribute("role", "progressbar"); progressEl.setAttribute("aria-label", "素材处理进度");
    const bar = document.createElement("div"); bar.className = "matBar";
    const fillEl = document.createElement("div"); fillEl.className = "matFill"; fillEl.id = "materialBarFill"; bar.append(fillEl);
    const detailEl = document.createElement("div"); detailEl.className = "matDetail"; detailEl.id = "materialDetail"; detailEl.setAttribute("aria-live", "polite");
    progressEl.append(bar, detailEl); wrap.append(progressEl);
    const msgEl = document.createElement("div"); msgEl.className = "matMsg"; msgEl.id = "materialMsg"; msgEl.setAttribute("aria-live", "polite"); wrap.append(msgEl);
    const help = document.createElement("div"); help.className = "matHelp";
    help.textContent = "素材包应包含完整的游戏素材（DATA.E5、FONT.E5、FACE.E5、IMSG.E5 等基础资料，可附带 hd/manifest.json 与高清图片，可带 data/ 目录整体打包）。加载素材会完全覆盖现有素材；卸载素材会删除全部素材（包括基础资料与高清素材），之后可以重新加载素材。\n" +
      (host.isNative ? "支持未加密的 .zip / .7z 素材包，安装到应用资料目录。" : "浏览器版支持未加密的 .zip 素材包，素材保存在本浏览器中。") + "\n加载或卸载完成后会自动刷新页面。";
    wrap.append(help);
    sndBody.append(wrap);
    materialEls = { wrap, statusEl, loadBtn, unloadBtn, progressEl, fillEl, detailEl, msgEl };
    renderMaterialPanelState();
    refreshMaterialStatus();
  }
  function materialProgressHandler(p) {
    if (!p || !p.stage) return;
    materialState.stage = p.stage;
    materialState.done = p.done || 0;
    materialState.total = p.total || 0;
    materialState.count = p.count || 0;
    if (materialEls) renderMaterialProgress();
  }
  function materialOpStart(stage) {
    materialState.busy = true; materialState.reloading = false;
    materialState.stage = stage; materialState.done = 0; materialState.total = 0; materialState.count = 0;
    materialState.startedAt = Date.now(); materialState.finishedAt = 0;
    materialState.message = ""; materialState.msgClass = "";
    sndClose.disabled = true;
    startMaterialTimer();
    renderMaterialPanelState();
  }
  function materialOpFail(prefix, msg) {
    materialState.busy = false; materialState.reloading = false;
    materialState.stage = ""; materialState.done = 0; materialState.total = 0; materialState.count = 0;
    materialState.startedAt = 0; materialState.finishedAt = 0;
    materialState.message = prefix + (msg || "未知错误"); materialState.msgClass = "err";
    stopMaterialTimer();
    sndClose.disabled = false;
    renderMaterialPanelState();
  }
  function materialOpDone(msg, count, bytes) {
    materialState.stage = "done"; materialState.done = materialState.total || materialState.done || 0;
    materialState.count = count || materialState.count || 0;
    materialState.finishedAt = Date.now();
    materialState.message = msg + (bytes ? " · " + fmtMbBytes(bytes) : "") + "，正在重新加载页面…";
    materialState.msgClass = "ok"; materialState.reloading = true;
    stopMaterialTimer();
    renderMaterialPanelState();
    clearTimeout(materialReloadTimer);
    materialReloadTimer = setTimeout(() => location.reload(), 1500);
  }
  async function startMaterialInstall() {
    if (materialState.busy) return;
    materialOpStart("picking");
    try {
      const r = await host.loadMaterials(materialProgressHandler);
      if (r && r.ok) { materialOpDone("素材加载完成（" + (r.count || 0) + " 个文件）", r.count || 0, r.bytes || 0); return; }
      if (r && r.cancelled) {
        materialState.busy = false; materialState.stage = ""; materialState.startedAt = 0; materialState.message = "已取消。"; materialState.msgClass = "";
        stopMaterialTimer(); sndClose.disabled = false; renderMaterialPanelState(); return;
      }
      materialOpFail("加载失败：", (r && r.message) || "未知错误");
    } catch (e) { materialOpFail("加载失败：", e && e.message ? e.message : String(e)); }
  }
  async function startMaterialUninstall() {
    if (materialState.busy) return;
    let ok = false;
    try { ok = await askConfirm("确定要卸载全部素材吗？\n将删除所有已加载的素材（包括基础资料与高清素材），之后需要重新加载素材才能开始游戏。", { okText: "卸载", cancelText: "取消" }); } catch (_) { ok = false; }
    if (!ok || materialState.busy) return;
    materialOpStart("removing");
    try {
      const r = await host.unloadMaterials(materialProgressHandler);
      if (r && r.ok) { materialOpDone("素材已卸载（" + (r.count || 0) + " 个文件）", r.count || 0, r.bytes || 0); return; }
      if (r && r.cancelled) {
        materialState.busy = false; materialState.stage = ""; materialState.startedAt = 0; materialState.message = "已取消。"; materialState.msgClass = "";
        stopMaterialTimer(); sndClose.disabled = false; renderMaterialPanelState(); return;
      }
      materialOpFail("卸载失败：", (r && r.message) || "未知错误");
    } catch (e) { materialOpFail("卸载失败：", e && e.message ? e.message : String(e)); }
  }
  function renderSettingsBody() {
    sndBody.replaceChildren();
    materialEls = null;
    sndBody.setAttribute("aria-labelledby", "sndTab-" + sndTab);
    if (sndTab === "materials") { renderMaterialsPanel(); return; }
    const items = settingsSchema.filter((it) => it.group === sndTab && settingVisible(it));
    for (const item of items) {
      const row = document.createElement("div");
      row.className = "sndRow"; row.dataset.setting = item.id;
      const lab = document.createElement("div");
      lab.className = "sndLabel"; lab.textContent = labelOf(item);
      row.append(lab);
      if (item.kind === "segments") {
        const box = document.createElement("div");
        box.className = "sndChoices"; box.setAttribute("role", "group"); box.setAttribute("aria-label", labelOf(item));
        for (const [val, text] of item.options) {
          const b = document.createElement("button");
          b.type = "button"; b.dataset.value = val; b.textContent = typeof text === "function" ? text() : text;
          b.addEventListener("click", () => applySetting(item, val));
          box.append(b);
        }
        row.append(box);
      } else {
        const b = document.createElement("button");
        b.type = "button"; b.className = "sndAction"; b.dataset.action = "1";
        b.textContent = typeof item.actionText === "function" ? item.actionText() : (item.actionText || "打开");
        b.addEventListener("click", () => { try { item.run && item.run(); } catch (_) {} refreshSettingsValues(); });
        row.append(b);
      }
      sndBody.append(row);
    }
    const help = settingGroupHelp[sndTab];
    if (help) {
      const h = document.createElement("div");
      h.className = "sndHelp"; h.style.whiteSpace = "pre-line"; h.textContent = help;
      sndBody.append(h);
    }
    refreshSettingsValues();
  }
  function refreshSettingsValues() {
    if (!sndBody) return;
    for (const item of settingsSchema) {
      if (item.group !== sndTab || !settingVisible(item)) continue;
      const row = sndBody.querySelector(`[data-setting="${item.id}"]`);
      if (!row) continue;
      const lab = row.querySelector(".sndLabel");
      if (lab) lab.textContent = labelOf(item);
      if (item.kind === "segments") {
        const cur = String(item.get());
        for (const b of row.querySelectorAll("button[data-value]")) {
          const opt = item.options.find(([v]) => v === b.dataset.value);
          if (opt) b.textContent = typeof opt[1] === "function" ? opt[1]() : opt[1];
          b.setAttribute("aria-pressed", b.dataset.value === cur ? "true" : "false");
        }
      } else {
        const b = row.querySelector("button[data-action]");
        if (b) {
          b.textContent = typeof item.actionText === "function" ? item.actionText() : (item.actionText || "打开");
          b.disabled = item.disabled ? !!item.disabled() : false;
        }
      }
    }
  }
  function applySetting(item, value) {
    if (item.options && !item.options.some(([v]) => v === value)) return;
    try { item.set(value); } catch (_) {}
    if (item.key) { try { store.set(item.key, value); } catch (_) {} }
    try { item.onChange && item.onChange(); } catch (_) {}
    refreshSettingsValues();
  }
  function openSnd(on) {
    if (!on && materialState.busy) return;
    if (on === sndOpen) return;
    sndOpen = on;
    if (on) { renderSettingsTabs(); renderSettingsBody(); }
    sndOverlay.style.display = on ? "flex" : "none";
    if (on) { releaseInputs(); rememberFocus(sndOverlay); focusFirst(sndPanel); }
    else restoreFocus();
    refreshPause();
  }
  document.getElementById("snd").addEventListener("click", (e) => { e.preventDefault(); unlockAudio(); openSnd(!sndOpen); });
  sndClose.addEventListener("click", () => openSnd(false));
  sndOverlay.addEventListener("pointerdown", (e) => { if (e.target === sndOverlay) openSnd(false); });
  const exitOverlay = document.getElementById("exitOverlay"), exitPanel = document.getElementById("exitPanel");
  let exitOpen = false;
  async function exitGame() {
    // 原生端由宿主命令直接结束进程（仅关闭窗口在 macOS 上也可能只关窗不退出应用）
    if (window.EKD5_NATIVE) {
      try { await host.quit(); return; } catch (_) {}
    }
    try { window.close(); } catch (_) {}
    setTimeout(() => { try { location.href = "about:blank"; } catch (_) {} }, 150);
  }
  function openExit(on) {
    if (on === exitOpen) return;
    exitOpen = on;
    exitOverlay.style.display = on ? "flex" : "none";
    if (on) { releaseInputs(); rememberFocus(exitOverlay); focusFirst(exitPanel); }
    else restoreFocus();
    refreshPause();
  }
  document.getElementById("exitCancel").addEventListener("click", () => openExit(false));
  document.getElementById("exitConfirm").addEventListener("click", () => { openExit(false); exitGame(); });
  exitOverlay.addEventListener("pointerdown", (e) => { if (e.target === exitOverlay) openExit(false); });
  document.addEventListener("fullscreenchange", () => { if (sndOpen) refreshSettingsValues(); });

// ---------- 新版本提醒（主屏幕应用没有刷新按钮） ----------
// 部署时 version.txt 会改变，同一编号也以 BUILD_VER 刻入本文件。
// 启动时一次：若与服务器编号不同（仍保留旧画面）则立即刷新 —— 尚未开始游戏故安全。仅尝试一次。
// 之后每 10 分钟及返回应用时：若已变化则显示按钮（仅在点击时刷新 —— 会先保存当前游戏进度）
  const updBtn = document.getElementById("update");
  let myVer = BUILD_VER === "dev" ? null : BUILD_VER;
  async function checkVer(first) {
    if (host.isNative) return;
    try {
      const resp = await fetch("version.txt", { cache: "no-store" });
      if (!resp.ok) return;
      const v = (await resp.text()).trim();
      if (!v) return;
      if (myVer === null) { myVer = v; return; }
      if (v === myVer) return;
      let tried = null;
      try { tried = sessionStorage.getItem("ekd5-ver-reload"); } catch (_) {}
      if (first && tried !== v) {
        try { sessionStorage.setItem("ekd5-ver-reload", v); } catch (_) {}
        location.reload();
      } else {
        updBtn.style.display = "block";
      }
    } catch (_) {}
  }
  checkVer(true);
  setInterval(() => checkVer(false), 600000);
  document.addEventListener("visibilitychange", () => { if (!document.hidden) checkVer(false); });
  updBtn.addEventListener("click", () => location.reload());

// ---------- 轮次通用记录（结局·宝物图鉴） ----------
  try { const c = store.get("ekd5-common"); if (c) withStr(c, (p, n) => w.set_common(p, n)); } catch (_) {}

// ---------- 存档槽（保持该画面原样：战斗中的我方回合·本阵）—— 100 格分页 + 阶段开始自动存档 ----------
  const toastEl = document.getElementById("toast");
  let toastTimer = 0;
  function toast(t) { toastEl.textContent = t; toastEl.style.display = "block"; clearTimeout(toastTimer); toastTimer = setTimeout(() => toastEl.style.display = "none", 1800); }
  const NSLOT = 999;
  const ls = store;
// 旧版单格存档 → 1 号格
  if (ls.get("ekd5-quick") && !ls.get("ekd5-slot-1")) {
    ls.set("ekd5-slot-1", ls.get("ekd5-quick")); ls.set("ekd5-slot-1-time", ls.get("ekd5-quick-time") || "");
    ls.del("ekd5-quick"); ls.del("ekd5-quick-time");
  }
  function slotInfo(i) {
    const q = ls.get("ekd5-slot-" + i);
    if (!q) return null;
    let d = "";
    try {
      const j = JSON.parse(q);
      const marker = j.trainer === true || j.trainer?.modified ? " · 金手指" : "";
      if (EKD5SaveIO.isAutoWrapper(j)) return { text: `${j.stage}阶段 · ${j.label || "自动"}${marker}`, time: j.time || ls.get("ekd5-slot-" + i + "-time") || "", auto: true };
      const where = j.battle ? (j.battle.objective ? "战斗 · " + j.battle.objective : "战斗") : (j.place && (j.place[1] || j.place[0])) || "本阵"; d = `${j.stage}阶段 · ${where}${marker}`;
    } catch (_) { d = "?"; }
    return { text: d, time: ls.get("ekd5-slot-" + i + "-time") || "" };
  }
  let paused = false, slotsOpen = false, installOpen = false, syncOpen = false, ioOpen = false, keysOpen = false, confirmOpen = false;
  const ioOverlay = document.getElementById("ioOverlay");
  const slotsEl = document.getElementById("slots"), slotList = document.getElementById("slotList"), slotTitle = document.getElementById("slotTitle");
  const slotExtra = document.getElementById("slotExtra");
  const slotPrev = document.getElementById("slotPrev"), slotNext = document.getElementById("slotNext"), slotPageSel = document.getElementById("slotPageSel"), slotPager = document.getElementById("slotPager");
  const keysOverlay = document.getElementById("keysOverlay"), keysBody = document.getElementById("keysBody"), keysMsg = document.getElementById("keysMsg");
  const confirmOverlay = document.getElementById("confirmOverlay"), confirmText = document.getElementById("confirmText"), confirmOk = document.getElementById("confirmOk"), confirmCancel = document.getElementById("confirmCancel");
  let slotMode = "save", slotPage = 0, lastFocus = null;
  let keysPrevFocus = null, confirmResolve = null, confirmPrevFocus = null;
  function installShown() { return installOpen || !!(window.ekd5Install && window.ekd5Install.isOpen); }
  function modalOpen() { return confirmOpen || keysOpen || syncOpen || ioOpen || slotsOpen || sndOpen || exitOpen || installShown() || guideOpen; }
  function refreshPause() { paused = modalOpen(); }
  function topModal() {
    if (guideOpen) return window.Ekd5Guide && window.Ekd5Guide.element ? window.Ekd5Guide.element() : null;
    if (confirmOpen) return confirmOverlay;
    if (keysOpen) return keysOverlay;
    if (installShown()) return document.getElementById("installPanel");
    if (ioOpen) return ioOverlay;
    if (syncOpen) return document.getElementById("syncOverlay");
    if (slotsOpen) return slotsEl;
    if (exitOpen) return exitOverlay;
    if (sndOpen) return sndOverlay;
    return null;
  }
  function focusFirst(root) {
    if (!root) return;
    const f = root.querySelector("button:not(:disabled), [href], input, select, textarea");
    if (f) try { f.focus({ preventScroll: true }); } catch (_) {}
  }
  function rememberFocus(root) {
    const a = document.activeElement;
    if (a && a !== document.body && root && !root.contains(a)) lastFocus = a;
  }
  function restoreFocus() {
    if (topModal() !== null) return;
    lastFocus = null;
    if (!cover.hidden) { focusCover(coverFocus); return; }
    try { canvas.focus({ preventScroll: true }); } catch (_) {}
  }
  const modalIndex = new WeakMap();
  let modalActiveEl = null;
  function modalFocusables(root) {
    if (!root) return [];
    return [...root.querySelectorAll("button, [href], input, select, textarea")]
      .filter((el) => !el.disabled && el.getClientRects().length > 0 && el.tabIndex !== -1);
  }
  function markModalActive(el) {
    modalActiveEl = el || null;
  }
  function ensureModalFocus(root, preferred) {
    const list = modalFocusables(root);
    if (!list.length) { markModalActive(null); return { list, index: -1 }; }
    let i = list.indexOf(document.activeElement);
    if (i < 0) i = Math.min(Math.max(preferred ?? modalIndex.get(root) ?? 0, 0), list.length - 1);
    try { list[i].focus({ preventScroll: true }); } catch (_) {}
    modalIndex.set(root, i); markModalActive(list[i]);
    return { list, index: i };
  }
  function focusModalIndex(root, i, clamp) {
    const list = modalFocusables(root);
    if (!list.length) return;
    if (clamp) i = Math.max(0, Math.min(list.length - 1, i));
    else i = ((i % list.length) + list.length) % list.length;
    modalIndex.set(root, i); markModalActive(list[i]);
    try { list[i].focus({ preventScroll: true }); list[i].scrollIntoView({ block: "nearest" }); } catch (_) {}
  }
  function trapModalFocus(e) {
    const root = topModal();
    if (!root) return;
    const list = modalFocusables(root);
    if (!list.length) { e.preventDefault(); return; }
    const i = list.indexOf(document.activeElement);
    if (i < 0) { e.preventDefault(); list[0].focus(); }
    else if (e.shiftKey && i === 0) { e.preventDefault(); list[list.length - 1].focus(); }
    else if (!e.shiftKey && i === list.length - 1) { e.preventDefault(); list[0].focus(); }
  }
  function modalHorizontal(root, list, index, dir) {
    const el = list[index];
    if (!el) return;
    if (el.closest && el.closest("#sndTabs")) {
      const tabs = [...document.querySelectorAll("#sndTabs button")].filter((b) => b.getClientRects().length > 0);
      const i = tabs.indexOf(el);
      if (i < 0) return;
      const n = tabs[(i + dir + tabs.length) % tabs.length];
      n.focus(); n.click(); markModalActive(n);
      return;
    }
    const group = el.closest && el.closest(".sndChoices");
    if (group) {
      const bs = [...group.querySelectorAll("button")].filter((b) => b.getClientRects().length > 0);
      const i = bs.indexOf(el);
      if (i < 0) return;
      const n = bs[(i + dir + bs.length) % bs.length];
      n.focus(); n.click(); markModalActive(n);
      return;
    }
    if (el.tagName === "INPUT" && el.type === "radio") {
      const rs = [...root.querySelectorAll('input[type="radio"][name="' + el.name + '"]')].filter((r) => r.getClientRects().length > 0);
      const i = rs.indexOf(el);
      if (i < 0) return;
      const n = rs[(i + dir + rs.length) % rs.length];
      n.focus(); n.click(); markModalActive(n);
      return;
    }
    const actionGroup = el.closest && el.closest("#confirmActions, #exitActions, #keysActions");
    if (actionGroup) {
      const bs = [...actionGroup.querySelectorAll("button")].filter((b) => !b.disabled && b.getClientRects().length > 0);
      const i = bs.indexOf(el);
      if (i >= 0) {
        const n = bs[(i + dir + bs.length) % bs.length];
        n.focus(); markModalActive(n);
      }
      return;
    }
    if (root.id === "slots") {
      changeSlotPage(dir);
      ensureModalFocus(root, modalIndex.get(root) || 0);
      return;
    }
  }
  function handleModalKey(e) {
    const root = topModal();
    if (!root) return;
    if (e.code === "Tab") { trapModalFocus(e); return; }
    const act = actionOfCode(e.code);
    if (!act) return;
    const { list, index } = ensureModalFocus(root);
    if (index < 0) { if (act === "cancel") { e.preventDefault(); closeTopModal(); } return; }
    e.preventDefault();
    if (e.repeat && (act === "confirm" || act === "cancel" || act === "pageUp" || act === "pageDown")) return;
    if (act === "up") { focusModalIndex(root, index - 1); return; }
    if (act === "down") { focusModalIndex(root, index + 1); return; }
    if (act === "pageUp") {
      if (root.id === "slots") { changeSlotPage(-1); ensureModalFocus(root, modalIndex.get(root) || 0); return; }
      focusModalIndex(root, index - 8, true); return;
    }
    if (act === "pageDown") {
      if (root.id === "slots") { changeSlotPage(1); ensureModalFocus(root, modalIndex.get(root) || 0); return; }
      focusModalIndex(root, index + 8, true); return;
    }
    if (act === "left" || act === "right") { modalHorizontal(root, list, index, act === "left" ? -1 : 1); return; }
    if (act === "cancel") { closeTopModal(); return; }
    if (act === "confirm") {
      if (e.repeat) return;
      const el = list[index], idx = index;
      if (el && el.tagName === "INPUT" && !/^(checkbox|radio)$/.test(el.type)) return;
      if (el) { try { el.click(); } catch (_) {} }
      setTimeout(() => {
        if (!modalOpen() || keyCapture) return;
        const r = topModal();
        if (r === root) ensureModalFocus(r, idx);
      }, 0);
      return;
    }
  }
  function closeTopModal() {
    if (guideOpen) { window.Ekd5Guide.close(); return; }
    if (confirmOpen) { finishConfirm(false); return; }
    if (keysOpen) { closeKeys(); return; }
    if (installShown()) { if (window.ekd5Install && window.ekd5Install.close) window.ekd5Install.close(); return; }
    if (ioOpen) { closeIo(); return; }
    if (syncOpen) { closeSync(); return; }
    if (slotsOpen) { closeSlots(); return; }
    if (exitOpen) { openExit(false); return; }
    if (sndOpen) openSnd(false);
  }
  // 安卓硬件返回键：先关攻略/兵种浮层（guide.js 的处理器），再依次关游戏内弹窗（设置·读取·确认框等），都没有打开时才交还系统
  const guideBackHandler = window.__ekd5HandleBack;
  window.__ekd5HandleBack = function () {
    try { if (guideBackHandler && guideBackHandler()) return true; } catch (_) {}
    if (confirmOpen || keysOpen || installShown() || ioOpen || syncOpen || slotsOpen || exitOpen || sndOpen) {
      closeTopModal();
      return true;
    }
    if (movie.classList.contains("on") || moviePending) { endMovie(); return true; }
    if (w.trainer_state?.() || canCancelNow()) {
      if (trainerBackupBusy) return true;
      if (trainerField === trainerQuery && document.activeElement === trainerQuery) {
        canvas.focus({ preventScroll: true });
      } else {
        releaseInputs();
        keyPulse = KEY.CANCEL;
        keyPulseTicks = 1;
      }
      return true;
    }
    return false;
  };
  // ---------- 游戏内确认框（替代系统 confirm）与快捷键设置子页 ----------
  function askConfirm(text, opts) {
    opts = opts || {};
    return new Promise((resolve) => {
      if (confirmResolve) { const old = confirmResolve; confirmResolve = null; old(false); }
      confirmResolve = resolve;
      confirmPrevFocus = document.activeElement;
      confirmText.textContent = text;
      confirmOk.textContent = opts.okText || "确定";
      confirmCancel.hidden = !!opts.notice;
      confirmCancel.textContent = opts.cancelText || "取消";
      confirmOpen = true;
      confirmOverlay.style.display = "flex";
      releaseInputs(); refreshPause();
      const def = opts.notice || opts.defaultCancel === false ? confirmOk : confirmCancel;
      setTimeout(() => { try { def.focus({ preventScroll: true }); markModalActive(def); } catch (_) {} }, 0);
    });
  }
  function finishConfirm(ok) {
    if (!confirmResolve) return;
    const fn = confirmResolve; confirmResolve = null;
    confirmOpen = false;
    confirmOverlay.style.display = "none";
    refreshPause();
    const prev = confirmPrevFocus; confirmPrevFocus = null;
    if (prev && document.contains(prev) && prev.getClientRects().length > 0) { try { prev.focus({ preventScroll: true }); } catch (_) {} markModalActive(prev); }
    else restoreFocus();
    fn(!!ok);
  }
  confirmOk.addEventListener("click", () => finishConfirm(true));
  confirmCancel.addEventListener("click", () => finishConfirm(false));
  confirmOverlay.addEventListener("pointerdown", (e) => { if (e.target === confirmOverlay) finishConfirm(false); });
  function openGuideTab(tab, growth) {
    if (sndOpen) openSnd(false);
    if (guideOpen) return;
    guideOpen = true;
    refreshPause();
    window.Ekd5Guide.openAt(host, tab, () => { guideOpen = false; refreshPause(); restoreFocus(); }, growth);
  }
  function showMeritOnboarding() {
    askConfirm([
      "功勋模式已开启（不是原版能力，是本项目新增的可选养成方式）",
      "只对之后新开的游戏生效，旧存档不受影响。",
      "",
      "是什么：战斗胜利获得全队共享的“功勋”，可在本阵手动给武将加能力，是吃果之外的新养成方式。",
      "功勋怎么来：每次战斗胜利结算一次（失败、撤退、超时不发）。",
      "入口在哪：进入本阵后按 Esc（手机点右侧「菜单」按钮）打开本阵菜单，选择「功勋分配」。",
      "怎么加：选武将 → 选能力（武力/统率/智力/敏捷/运气）→ 用「+1 / +5 / 下一档 / 最大可用」加点 → 点「确定」提交。点「返回」不提交不扣功勋；「重置本武将」会返还已投入的功勋。",
      "规则：1 个内部能力点 = 面板 +2，基础值最高 50（面板 100），越加越贵。",
    ].join("\n"), { okText: "查看攻略", cancelText: "知道了" }).then((ok) => { if (ok) openGuideTab("growth", "merit"); });
  }
  async function openTrainer() {
    const notice = "金手指只能在本阵（战斗之间的重新整备）修改存档，请回到本阵再试。";
    if (!w.can_open_trainer()) {
      await askConfirm(notice, { notice: true });
      return;
    }
    const confirmed = await askConfirm([
      "使用金手指会严重影响游戏体验。",
      "首次实际修改前会自动备份当前存档。修改后存档将永久锁定为已修改，旧版本游戏无法读取。",
      "未修改就关闭窗口，存档保持原状。",
      "确认打开金手指吗？",
    ].join("\n"), { okText: "确认打开" });
    if (!confirmed || !sndOpen) return;
    openSnd(false);
    if (!w.open_trainer()) {
      openSnd(true);
      await askConfirm(notice, { notice: true });
      return;
    }
    canvas.focus({ preventScroll: true });
    updateBarState();
    syncTrainerField();
  }
  function renderKeys() {
    keysBody.replaceChildren();
    for (const grp of ACTION_GROUPS) {
      const acts = ACTIONS.filter((a) => a.group === grp);
      if (!acts.length) continue;
      const h = document.createElement("div"); h.className = "keysGroup"; h.textContent = grp; keysBody.append(h);
      for (const a of acts) {
        const b = document.createElement("button"); b.type = "button"; b.className = "keysRow"; b.dataset.action = a.id;
        const nm = document.createElement("span"); nm.className = "keysName"; nm.textContent = a.label;
        const val = document.createElement("span"); val.className = "keysVal";
        val.textContent = keyLabel(primaryOf(a)) + (a.aliases.length ? "  (" + a.aliases.map(keyLabel).join(" / ") + " 固定)" : "");
        const ed = document.createElement("span"); ed.className = "keysEdit"; ed.textContent = "修改";
        b.append(nm, val, ed);
        b.addEventListener("click", () => startKeyCapture(a.id));
        keysBody.append(b);
      }
    }
  }
  function focusKeysRow(actionId) {
    if (!actionId) return;
    const row = keysBody.querySelector('.keysRow[data-action="' + actionId + '"]');
    if (row) { try { row.focus({ preventScroll: true }); } catch (_) {} markModalActive(row); }
  }
  function startKeyCapture(actionId) {
    if (keyCapture || !keysOpen) return;
    const row = keysBody.querySelector('.keysRow[data-action="' + actionId + '"]');
    if (!row) return;
    keyCapture = { actionId, row };
    row.classList.add("capturing");
    const val = row.querySelector(".keysVal");
    if (val) val.textContent = "请按键…（Esc 取消）";
    keysMsg.textContent = "请按下新的主键；Esc 取消（不支持修饰键组合）";
    try { row.blur(); } catch (_) {}
    markModalActive(null);
  }
  function cancelKeyCapture(keepFocus) {
    if (!keyCapture) return;
    const { actionId } = keyCapture;
    keyCapture = null;
    renderKeys();
    keysMsg.textContent = "";
    if (keepFocus !== false) { focusKeysRow(actionId); ensureModalFocus(keysOverlay); }
  }
  function handleCaptureKey(e) {
    if (!keyCapture) return;
    const code = e.code;
    if (code === "Escape") { cancelKeyCapture(); return; }
    if (e.repeat) return;
    if (MODIFIER_CODES.has(code)) { keysMsg.textContent = "不能只绑定修饰键，请按其他键"; return; }
    if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) { keysMsg.textContent = "只支持单键，不支持修饰键组合"; return; }
    if (RESERVED_KEYS.has(code)) { keysMsg.textContent = "该键是浏览器保留键，不能使用"; return; }
    const conflict = bindingConflict(keyCapture.actionId, code);
    if (conflict) { keysMsg.textContent = "该键已被「" + conflict.label + "」使用，请换一个键"; return; }
    const id = keyCapture.actionId;
    keyBindings[id] = code;
    saveKeyBindings();
    keyCapture = null;
    renderKeys();
    keysMsg.textContent = "已保存：" + ACTION_MAP[id].label + " = " + keyLabel(code);
    focusKeysRow(id);
    ensureModalFocus(keysOverlay);
  }
  function openKeys() {
    if (keysOpen) return;
    keysPrevFocus = document.activeElement;
    keysOpen = true;
    keysMsg.textContent = "";
    renderKeys();
    keysOverlay.style.display = "flex";
    releaseInputs(); refreshPause();
    const first = keysBody.querySelector(".keysRow");
    if (first) { try { first.focus({ preventScroll: true }); } catch (_) {} markModalActive(first); }
  }
  function closeKeys() {
    if (!keysOpen) return;
    if (keyCapture) { keyCapture = null; keysMsg.textContent = ""; }
    keysOpen = false;
    keysOverlay.style.display = "none";
    refreshPause();
    const prev = keysPrevFocus; keysPrevFocus = null;
    if (prev && document.contains(prev) && prev.getClientRects().length > 0) { try { prev.focus({ preventScroll: true }); } catch (_) {} markModalActive(prev); }
    else restoreFocus();
  }
  document.getElementById("keysClose").addEventListener("click", closeKeys);
  document.getElementById("keysReset").addEventListener("click", async () => {
    if (keyCapture) return;
    const ok = await askConfirm("把所有主键恢复默认？固定别名不变。", { okText: "恢复默认", cancelText: "取消" });
    if (!ok) return;
    keyBindings = {};
    saveKeyBindings();
    renderKeys();
    keysMsg.textContent = "已恢复默认快捷键";
    const first = keysBody.querySelector(".keysRow");
    if (first) { try { first.focus({ preventScroll: true }); } catch (_) {} markModalActive(first); }
  });
  keysOverlay.addEventListener("pointerdown", (e) => {
    if (e.target !== keysOverlay) return;
    if (keyCapture) cancelKeyCapture(); else closeKeys();
  });
  window.addEventListener("ekd5-modal", (e) => {
    const d = e.detail || {};
    if (d.name === "install") { installOpen = !!d.open; if (d.open) releaseInputs(); refreshPause(); if (!d.open) restoreFocus(); }
  });
  const saveWarnEl = document.getElementById("saveWarn");
  let lastAutoOk = 0;
  function showSaveWarn() {
    if (!saveWarnEl) return;
    const t = lastAutoOk ? `（上次成功：${new Date(lastAutoOk).toLocaleTimeString("zh-CN")}）` : "";
    saveWarnEl.textContent = `自动存档失败：浏览器存储不可用或已满，请检查存储空间或清理旧存档${t}`;
    saveWarnEl.style.display = "block";
  }
  function hideSaveWarn() { if (saveWarnEl) saveWarnEl.style.display = "none"; }
  function closeSlots() {
    if (!slotsOpen) return;
    slotsOpen = false;
    slotsEl.style.display = "none";
    refreshPause();
    restoreFocus();
  }
  function leaveCover() {
    if (cover.hidden) return;
    cover.hidden = true;
    releaseInputs();
  }
  function confirmTitle() {
    leaveCover();
    keyPulse = KEY.DECIDE;
    keyPulseTicks = 1;
  }
  function beginLoaded() {
    try { w.start_loaded(); } catch (_) {}
    if (!isTestMode && !host.smoke) w.enable_movies();
    leaveCover();
  }
  async function restoreSlotRaw(raw, kind) {
    if (!raw) return false;
    try {
      // 每回合自动存档为压缩包装格式，先还原为 QuickSave JSON
      const plain = await EKD5SaveIO.toPlainSave(raw);
      if (kind === "slot") return !!withStr(plain, (p, n) => w.quick_restore(p, n));
      return !!withStr(plain, (p, n) => w.restore(p, n));
    } catch (_) { return false; }
  }
  // 在当前页面内重新初始化引擎（保留已加载的资料缓存），不再整页刷新。
  function resetEngineForLoad() {
    stopPreload();
    bgmStop(false); bgmTrack = -1; bgmWant = -1; bgmOffset = 0;
    if (loopFx) { loopFx.stop(); loopFx = null; }
    loopWant = null;
    releaseInputs();
    mouse = null; hover = 0;
    fameShown = -1; fameStep = 0; gcol = null; fameDrawn = -2;
    last = performance.now(); acc = 0;
    if (typeof w.reset_engine === "function") w.reset_engine();
    applyFont();
    applyPortraits();
    try { w.set_turn_autosave(!isTestMode && turnAutoSave ? 1 : 0); } catch (_) {}
    try { w.set_terrain_pct(terrainPct ? 1 : 0); } catch (_) {}
    try { w.set_merit_mode_pref(meritMode ? 1 : 0); } catch (_) {}
    try { requestViewport(); } catch (_) {}
    try { const c = store.get("ekd5-common"); if (c) withStr(c, (p, n) => w.set_common(p, n)); } catch (_) {}
    try { const a = ls.get("ekd5-save"); if (a && a[0] === "{") withStr(a, (p, n) => w.set_regroup(p, n)); } catch (_) {}
  }
  let loadBusy = false, trainerBackupBusy = false;
  function previousTrainerBackups() {
    const value = JSON.parse(ls.get("ekd5-trainer-backup-history") || "[]");
    if (!Array.isArray(value)) throw new Error("备份历史格式错误");
    return value;
  }
  async function persistTrainerBackup(raw) {
    const key = "ekd5-trainer-backup";
    const previous = ls.get(key);
    const time = ls.get(key + "-time") || "";
    const oldHistory = ls.get(key + "-history");
    let historyWritten = false, backupWritten = false;
    trainerBackupBusy = true;
    releaseInputs();
    try {
      if (previous && previous !== raw) {
        const history = previousTrainerBackups();
        if (!history.some(entry => entry.raw === previous)) {
          history.unshift({ raw: previous, time });
          if (!ls.set(key + "-history", JSON.stringify(history))) throw new Error("无法保留上次备份");
          historyWritten = true;
        }
      }
      backupWritten = ls.set(key, raw);
      if (!backupWritten || ls.get(key) !== raw) throw new Error("无法写入备份");
      ls.set(key + "-time", new Date().toLocaleString("zh-CN"));
      if (await ls.flush() === false) throw new Error("无法持久化备份");
      if (!isTestMode) toast("已自动备份打开金手指前的存档");
    } catch (_) {
      if (backupWritten) {
        if (previous) ls.set(key, previous);
        else ls.del(key);
        if (time) ls.set(key + "-time", time);
        else ls.del(key + "-time");
      }
      if (historyWritten) {
        if (oldHistory) ls.set(key + "-history", oldHistory);
        else ls.del(key + "-history");
      }
      // 首次修改不能在缺少可恢复备份时继续。直接用本次事件的原始数据回滚。
      resetEngineForLoad();
      if (withStr(raw, (p, n) => w.quick_restore(p, n))) {
        beginLoaded();
        toast("备份写入失败，已恢复修改前状态");
      } else {
        toast("备份写入失败，请重新读取存档");
      }
    } finally {
      trainerBackupBusy = false;
    }
  }
  // 游戏内读取任意存档：原地复位引擎并恢复，不重载页面、不重新读取资料。
  function rawForLoad(v) {
    if (v === "auto") return { raw: ls.get("ekd5-save"), kind: "restore" };
    if (v === "branch") return { raw: ls.get("ekd5-branch"), kind: "restore" };
    if (v === "carry") return { raw: ls.get("ekd5-branch"), kind: "restore" };
    if (v.startsWith("trainerHistory:")) return { raw: previousTrainerBackups()[Number(v.split(":")[1])]?.raw, kind: "slot" };
    if (v === "trainerBackup") return { raw: ls.get("ekd5-trainer-backup"), kind: "slot" };
    return { raw: ls.get("ekd5-slot-" + v), kind: "slot" };
  }
  async function loadFromDisk(v) {
    if (loadBusy) return false;
    loadBusy = true;
    try {
      const { raw, kind } = rawForLoad(v);
      if (!raw) { toast("读取失败：该存档不存在"); return false; }
      let plain;
      try { plain = await EKD5SaveIO.toPlainSave(raw); } catch (_) { toast("读取失败：存档无效或版本不兼容"); return false; }
      if (!plain) { toast("读取失败：存档无效或版本不兼容"); return false; }
      if (slotsOpen) closeSlots();
      resetEngineForLoad();
      let ok = kind === "slot" ? !!withStr(plain, (p, n) => w.quick_restore(p, n)) : !!withStr(plain, (p, n) => w.restore(p, n));
      if (ok && v === "carry") { try { ok = !!withStr(ls.get("ekd5-carry") || "", (p, n) => w.set_carry(p, n)); } catch (_) { ok = false; } }
      if (!ok) {
        resetEngineForLoad();
        try { await Promise.all(["LOGO.E5", "LOGO_P.E5"].map((n) => fetchFile(n))); } catch (_) {}
        initCover();
        cover.hidden = false;
        if (!isTestMode && !host.smoke) w.enable_movies();
        toast("读取失败：存档无效或版本不兼容");
        return false;
      }
      beginLoaded();
      return true;
    } catch (e) {
      try { console.warn("[ekd5] 读取存档失败", e); toast("读取失败：存档无效或版本不兼容"); } catch (_) {}
      return false;
    } finally { loadBusy = false; }
  }
  async function onSlotClick(i) {
    const mode = slotMode;
    if (mode === "save") {
      const s = readOut(w.quick_save());
      if (!s) { toast("现在无法保存（战斗中我方回合 · 本阵可保存）"); return; }
      const info = slotInfo(i);
      if (info && !(await askConfirm(`${i}号格将覆盖，确定吗？`))) return;
      if (ls.set("ekd5-slot-" + i, s)) {
        ls.set("ekd5-slot-" + i + "-time", new Date().toLocaleString("zh-CN"));
        toast(`${i}号格已保存`);
        closeSlots();
      } else {
        toast("保存失败（浏览器存储不可用或已满）");
      }
    } else if (mode === "start") {
      await loadFromDisk(String(i));
    } else {
      if (!ls.get("ekd5-slot-" + i)) { toast("读取失败：该存档不存在"); return; }
      await loadFromDisk(String(i));
    }
  }
  // mode: "save" | "load" | "start"
  let slotPerPage = 10;
  function measureSlotPageSize() {
    if (!slotsOpen) return 10;
    const gap = Math.max(0, parseFloat(getComputedStyle(slotList).rowGap) || 0);
    const probe = document.createElement("button");
    probe.type = "button";
    probe.className = "slot";
    probe.style.visibility = "hidden";
    probe.style.pointerEvents = "none";
    probe.innerHTML = '<b>0</b> 0<small>00</small>';
    slotList.appendChild(probe);
    const rowH = probe.getBoundingClientRect().height;
    probe.remove();
    const listH = slotList.clientHeight;
    if (rowH > 0 && listH > 0) return Math.max(1, Math.min(30, Math.floor((listH + gap) / (rowH + gap))));
    return 10;
  }
  function renderSlotPage(keepFirstSlot) {
    const mode = slotMode;
    const loadMode = mode !== "save";
    slotTitle.textContent = mode === "save" ? "保存到哪一格？" : "读取存档";
    slotPager.style.display = "";
    slotList.innerHTML = "";
    slotExtra.innerHTML = "";
    const addExtra = (label, fn) => { const b = document.createElement("button"); b.className = "slot small"; b.textContent = label; b.addEventListener("click", fn); slotExtra.appendChild(b); };
    addExtra("关闭", closeSlots);
    addExtra("导入/导出", openIo);
    slotPerPage = measureSlotPageSize();
    const pages = Math.ceil(NSLOT / slotPerPage);
    if (keepFirstSlot) slotPage = Math.floor((Math.max(1, keepFirstSlot) - 1) / slotPerPage);
    slotPage = Math.max(0, Math.min(pages - 1, slotPage));
    const addSlot = (i, info) => {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "slot" + (info && info.auto ? " autoSlot" : "");
      b.innerHTML = `<b>${i}</b>${info && info.auto ? ' <span class="autoTag">自动</span>' : ''} ${info ? info.text + "<small>" + (info.time || "") + "</small>" : "<span style='opacity:.5'>空</span>"}`;
      if (!info && mode !== "save") b.disabled = true;
      b.addEventListener("click", () => { if (info || mode === "save") onSlotClick(i); });
      slotList.appendChild(b);
    };
    const addEntry = (tag, label, fn, cls = "") => {
      const b = document.createElement("button");
      b.className = "slot" + (cls ? " " + cls : "");
      b.innerHTML = `<b>${tag}</b> ${label}`;
      b.addEventListener("click", fn);
      slotList.appendChild(b);
    };
    const auto = ls.get("ekd5-save");
    const branch = ls.get("ekd5-branch");
    const carry = ls.get("ekd5-carry");
    const trainerBackup = ls.get("ekd5-trainer-backup");
    const addAuto = () => {
      if (!hasStageSave(auto)) return false;
      let label = auto.split(";")[1] + "阶段开始";
      if (auto[0] === "{") { try { label = (JSON.parse(auto).stage + 1) + "阶段出击前本阵"; } catch (_) { label = "本阵"; } }
      if (EKD5SaveIO.parseMeta(auto).trainer) label += " · 金手指";
      addEntry("自动", `自动保存（${label}）`, async () => {
        await loadFromDisk("auto");
      });
      return true;
    };
    const addBranch = () => {
      if (!branch) return false;
      addEntry("分歧", "史实·幻想分歧（64阶段）", async () => {
        await loadFromDisk("branch");
      });
      return true;
    };
    const addCarry = () => {
      if (!branch || !carry) return false;
      addEntry("续战", "从分歧点继续（保留结局时武将）", async () => {
        await loadFromDisk("carry");
      });
      return true;
    };
    const addTrainerBackup = () => {
      if (!trainerBackup) return false;
      const t = ls.get("ekd5-trainer-backup-time") || "";
      addEntry("备份", "金手指开启前备份" + (t ? "（" + t + "）" : ""), async () => {
        await loadFromDisk("trainerBackup");
      }, "trainerBackup");
      try {
        previousTrainerBackups().forEach((entry, i) => {
          const label = "金手指历史备份 " + (i + 1);
          addEntry("备份", label, () => loadFromDisk("trainerHistory:" + i), "trainerBackup");
        });
      } catch (_) { toast("金手指历史备份无法读取"); }
      return true;
    };
    // 读取与保存使用相同的 999 格分页显示（每页条数按可用高度自适应，空槽也显示）
    slotPageSel.textContent = `第 ${slotPage + 1}/${pages} 页`;
    slotPrev.disabled = pages <= 1;
    slotNext.disabled = pages <= 1;
    const start = slotPage * slotPerPage + 1;
    const end = Math.min(NSLOT, start + slotPerPage - 1);
    if (loadMode) {
      // 特殊存档（自动/分歧/续战）与云端存档只在第一页顶部显示
      if (slotPage === 0) {
        addAuto();
        addBranch();
        addCarry();
        addTrainerBackup();
        if (serverLoaded) for (const m of serverSaves) addEntry("云端", serverEntryLabel(m), () => onServerSavePick(m.id), "cloud");
      }
      for (let i = start; i <= end; i++) addSlot(i, slotInfo(i));
      return;
    }
    for (let i = start; i <= end; i++) addSlot(i, slotInfo(i));
  }
  function openSlots(mode) {
    if (trainerBackupBusy || w.trainer_state?.()) return;
    if (mode === "save" && !canSaveNow()) { toast("现在不能保存（战斗中我方回合 · 本阵可保存）"); return; }
    slotMode = mode;
    slotPage = 0;
    if (!slotsOpen) rememberFocus(slotsEl);
    slotsOpen = true;
    slotsEl.style.display = "flex";
    releaseInputs();
    refreshPause();
    renderSlotPage();
    focusFirst(slotsEl);
    if (mode !== "save") refreshServerSaves();
  }
  const slotPages = () => Math.ceil(NSLOT / slotPerPage);
  function changeSlotPage(dir) {
    const pages = slotPages();
    slotPage = ((slotPage + dir) % pages + pages) % pages;
    renderSlotPage();
  }
  if (slotPrev) slotPrev.addEventListener("click", () => changeSlotPage(-1));
  if (slotNext) slotNext.addEventListener("click", () => changeSlotPage(1));
  let slotReflowPending = false;
  function scheduleSlotReflow() {
    if (!slotsOpen || slotReflowPending) return;
    slotReflowPending = true;
    requestAnimationFrame(() => {
      slotReflowPending = false;
      if (!slotsOpen) return;
      const first = slotPage * slotPerPage + 1;
      renderSlotPage(first);
    });
  }
  addEventListener("resize", scheduleSlotReflow);
  if (window.visualViewport) window.visualViewport.addEventListener("resize", scheduleSlotReflow);
  addEventListener("orientationchange", () => setTimeout(scheduleSlotReflow, 250));
  slotsEl.addEventListener("pointerdown", (e) => { if (e.target === slotsEl) closeSlots(); });
  document.getElementById("save").addEventListener("click", (e) => { e.preventDefault(); openSlots("save"); });
  document.getElementById("load").addEventListener("click", (e) => { e.preventDefault(); openSlots("load"); });
// ---------- 每回合自动存档（700~999，300档环形；不覆盖手动存档） ----------
  function isAutoSlotValue(raw) {
    if (!raw) return false;
    try { return EKD5SaveIO.isAutoWrapper(JSON.parse(raw)); } catch (_) { return false; }
  }
  function turnSaveSlots() {
    let newestSlot = 0, maxSeq = 0, oldestSlot = 0, minSeq = Infinity;
    const writable = new Set();
    for (let i = AUTO_SLOT_FIRST; i <= AUTO_SLOT_LAST; i++) {
      const v = ls.get("ekd5-slot-" + i);
      if (!v) { writable.add(i); continue; }
      try {
        const j = JSON.parse(v);
        if (EKD5SaveIO.isAutoWrapper(j)) {
          const seq = Number(j.seq) || 0;
          writable.add(i);
          if (seq < minSeq) { oldestSlot = i; minSeq = seq; }
          if (!newestSlot || seq > maxSeq) { newestSlot = i; maxSeq = seq; }
        }
      } catch (_) {}
    }
    return { newestSlot, maxSeq, oldestSlot, writable };
  }
  async function storeTurnAutoSave(rawQuick) {
    if (!rawQuick || !rawQuick.trim().startsWith("{")) return { ok: false, reason: "无存档数据" };
    let q;
    try { q = JSON.parse(rawQuick); } catch (_) { return { ok: false, reason: "存档格式错误" }; }
    const { newestSlot, maxSeq, oldestSlot, writable } = turnSaveSlots();
    const start = newestSlot ? (newestSlot > AUTO_SLOT_FIRST ? newestSlot - 1 : AUTO_SLOT_LAST) : AUTO_SLOT_LAST;
    let target = 0;
    for (let k = 0; k < AUTO_SLOT_COUNT; k++) {
      let s = start - k;
      while (s < AUTO_SLOT_FIRST) s += AUTO_SLOT_COUNT;
      if (writable.has(s)) { target = s; break; }
      // 手动存档：跳过，绝不覆盖
    }
    if (!target) return { ok: false, reason: "自动存档位都被手动存档占用" };
    const meta = { trainer: !!q.trainer?.modified, seq: maxSeq + 1, stage: Number.isFinite(+q.stage) ? +q.stage : 0, time: new Date().toLocaleString("zh-CN"), label: "" };
    if (q.battle && typeof q.battle === "object") meta.label = "第" + (Number.isFinite(+q.battle.turn) ? +q.battle.turn : 0) + "回合";
    else if (Array.isArray(q.place) && (q.place[1] || q.place[0])) meta.label = q.place[1] || q.place[0];
    else meta.label = q.camp_section !== undefined && q.camp_section !== null ? "本阵" : "自动";
    const wrapped = await EKD5SaveIO.wrapAuto(rawQuick, meta);
    const current = ls.get("ekd5-slot-" + target);
    if (current && !isAutoSlotValue(current)) return { ok: false, reason: "存档位已被手动存档占用" };
    if (!ls.set("ekd5-slot-" + target, wrapped)) {
      // 大名册可能在 300 格用完前耗尽浏览器配额。只尝试原位替换最早的自动档。
      if (!oldestSlot || oldestSlot === target || !isAutoSlotValue(ls.get("ekd5-slot-" + oldestSlot))
          || !ls.set("ekd5-slot-" + oldestSlot, wrapped)) {
        return { ok: false, reason: "存储空间不足" };
      }
      target = oldestSlot;
    }
    ls.set("ekd5-slot-" + target + "-time", meta.time);
    return { ok: true, slot: target };
  }
  let turnAutoChain = Promise.resolve();
  function enqueueTurnAutoSave(raw) {
    turnAutoChain = turnAutoChain.then(async () => {
      try {
        if (isTestMode || !turnAutoSave) return;
        const r = await storeTurnAutoSave(raw);
        if (!r.ok) console.warn("[ekd5] 每回合自动存档未保存：" + (r.reason || ""));
      } catch (e) { console.warn("[ekd5] 每回合自动存档失败", e); }
    }).catch(() => {});
    return turnAutoChain;
  }

// ---------- 导入/导出（存档窗口内的「导入/导出」） ----------
  const ioPanelEl = document.getElementById("ioPanel"), ioListEl = document.getElementById("ioList"),
    ioPreviewEl = document.getElementById("ioPreview"), ioImportBox = document.getElementById("ioImport"),
    ioMsgEl = document.getElementById("ioMsg"), ioCloseBtn = document.getElementById("ioClose"),
    ioPickBtn = document.getElementById("ioPick"), ioImportBtn = document.getElementById("ioImportBtn"),
    ioExportSelBtn = document.getElementById("ioExportSel"), ioExportAllBtn = document.getElementById("ioExportAll"),
    ioModesEl = document.getElementById("ioModes");
  let ioLocal = [], ioExportSel = new Set(), ioImportItems = [], ioImportChecked = [], ioImportMode = "free";

  function fmtSaveMeta(stage, label) {
    const s = Number.isFinite(+stage) && stage !== null && stage !== "" ? +(stage) + "阶段" : "";
    return [s, label || ""].filter(Boolean).join(" · ") || "存档";
  }
  function localEntryLabel(e) {
    if (e.kind === "slot") return (e.autoTurn ? "自动 · " : "") + e.slot + "号 · " + fmtSaveMeta(e.stage, e.label);
    const name = { stageAuto: "阶段自动存档", branch: "分歧存档", carry: "周目续战" }[e.kind] || e.kind;
    return name + (e.stage !== null && e.stage !== undefined ? " · " + e.stage + "阶段" : "");
  }
  function importEntryLabel(e) {
    if (e.kind === "slot") return "存档槽" + (e.slot ? " " + e.slot + "号" : "") + (e.autoTurn ? "（自动）" : "") + " · " + fmtSaveMeta(e.stage, e.label);
    return ({ stageAuto: "阶段自动存档", branch: "分歧存档", carry: "周目续战" }[e.kind] || e.kind) + (e.stage !== null && e.stage !== undefined ? " · " + e.stage + "阶段" : "");
  }
  function specialKey(kind) { return kind === "stageAuto" ? "ekd5-save" : kind === "branch" ? "ekd5-branch" : "ekd5-carry"; }
  function specialName(kind) { return kind === "stageAuto" ? "自动存档位" : kind === "branch" ? "分歧存档位" : "周目续战资料位"; }

  function collectLocalSaveEntries() {
    const out = [];
    const auto = ls.get("ekd5-save");
    if (hasStageSave(auto)) {
      const m = EKD5SaveIO.parseMeta(auto);
      out.push({ id: "special-stageAuto", kind: "stageAuto", raw: auto, stage: m.stage, label: m.label || "阶段自动存档", time: "" });
    }
    const branch = ls.get("ekd5-branch");
    if (branch) { const m = EKD5SaveIO.parseMeta(branch); out.push({ id: "special-branch", kind: "branch", raw: branch, stage: m.stage, label: m.label || "分歧存档", time: "" }); }
    const carry = ls.get("ekd5-carry");
    if (carry) { const m = EKD5SaveIO.parseMeta(carry); out.push({ id: "special-carry", kind: "carry", raw: carry, stage: m.stage, label: m.label || "周目续战", time: "" }); }
    for (let i = 1; i <= NSLOT; i++) {
      const raw = ls.get("ekd5-slot-" + i);
      if (!raw) continue;
      const info = slotInfo(i), m = EKD5SaveIO.parseMeta(raw);
      const label = info ? info.text.replace(/^\d+阶段\s*·\s*/, "") : m.label;
      out.push({ id: "slot-" + i, kind: "slot", slot: i, raw, stage: m.stage, label, time: (info && info.time) || m.time || "", autoTurn: !!(m.autoTurn || (info && info.auto)) });
    }
    return out;
  }
  function ioRow(text, sub, cls, checked, onChange) {
    const lab = document.createElement("label");
    lab.className = "ioItem" + (cls ? " " + cls : "");
    const cb = document.createElement("input");
    cb.type = "checkbox"; cb.checked = checked;
    cb.addEventListener("change", () => onChange(cb.checked));
    const sp = document.createElement("span");
    sp.textContent = text;
    if (sub) { const sm = document.createElement("small"); sm.textContent = sub; sp.append(sm); }
    lab.append(cb, sp);
    return lab;
  }
  function updateIoButtons() {
    if (ioExportSelBtn) ioExportSelBtn.disabled = ioExportSel.size === 0;
    if (ioExportAllBtn) ioExportAllBtn.disabled = ioLocal.length === 0;
  }
  function renderIoList() {
    ioListEl.replaceChildren();
    if (!ioLocal.length) {
      const d = document.createElement("div"); d.className = "ioEmpty"; d.textContent = "本机没有可导出的存档";
      ioListEl.append(d);
    } else {
      for (const e of ioLocal) {
        ioListEl.append(ioRow(localEntryLabel(e), e.time || "", e.autoTurn ? "autoItem" : "", ioExportSel.has(e.id), (on) => {
          if (on) ioExportSel.add(e.id); else ioExportSel.delete(e.id);
          updateIoButtons();
        }));
      }
    }
    updateIoButtons();
  }
  function downloadStamp() {
    const d = new Date(), p = (n) => String(n).padStart(2, "0");
    return d.getFullYear() + p(d.getMonth() + 1) + p(d.getDate()) + "-" + p(d.getHours()) + p(d.getMinutes()) + p(d.getSeconds());
  }
  function exportEntries(entries) {
    if (!entries.length) { ioMsgEl.textContent = "没有选择要导出的存档"; return; }
    if (entries.length === 1) {
      const e = entries[0];
      const json = EKD5SaveIO.makeEnvelope(e);
      const base = e.kind === "slot" ? "ekd5-save-slot-" + (e.slot || "x") + (e.autoTurn ? "-auto" : "") : "ekd5-save-" + e.kind;
      const name = base + "-" + downloadStamp() + ".json";
      host.saveFile(name, EKD5SaveIO.utf8Encode(json), "application/json").catch(() => {});
      ioMsgEl.textContent = "已导出 " + name;
    } else {
      const bytes = EKD5SaveIO.bundleZip(entries);
      const name = "ekd5-saves-" + downloadStamp() + ".zip";
      host.saveFile(name, bytes, "application/zip").catch(() => {});
      ioMsgEl.textContent = "已打包导出 " + entries.length + " 个存档（" + name + "）";
    }
  }
  function computeImportTargets() {
    const targets = new Array(ioImportItems.length).fill(null);
    const used = new Set();
    for (let s = 1; s <= NSLOT; s++) if (ls.get("ekd5-slot-" + s)) used.add(s);
    for (let idx = 0; idx < ioImportItems.length; idx++) {
      if (ioImportChecked[idx] === false) continue;
      const e = ioImportItems[idx];
      if (e.kind !== "slot") { targets[idx] = e.kind; continue; }
      if (ioImportMode === "orig" && e.slot) { targets[idx] = e.slot; continue; }
      let free = 0;
      for (let s = 1; s <= NSLOT; s++) if (!used.has(s)) { free = s; break; }
      if (free) { targets[idx] = free; used.add(free); } else targets[idx] = 0;
    }
    return targets;
  }
  function importTargetText(e, t) {
    if (e.kind !== "slot") {
      const k = specialKey(e.kind);
      return "写入" + specialName(e.kind) + (ls.get(k) ? "（覆盖）" : "");
    }
    if (!t) return "无空闲槽位";
    const cur = ls.get("ekd5-slot-" + t);
    return t + "号" + (cur ? (isAutoSlotValue(cur) ? "（覆盖自动存档）" : "（覆盖手动存档）") : "（空）");
  }
  function updateIoImportBtn() {
    if (!ioImportBtn) return;
    const n = ioImportItems.reduce((a, _, i) => a + (ioImportChecked[i] === false ? 0 : 1), 0);
    ioImportBtn.disabled = n === 0;
    ioImportBtn.textContent = n ? "开始导入（" + n + "）" : "开始导入";
  }
  function renderImportPreview() {
    ioPreviewEl.replaceChildren();
    if (!ioImportItems.length) {
      ioImportBox.style.display = "none";
      ioImportBtn.style.display = "none";
      updateIoImportBtn();
      return;
    }
    ioImportBox.style.display = "";
    ioImportBtn.style.display = "";
    const targets = computeImportTargets();
    ioImportItems.forEach((e, idx) => {
      const sub = [e.source || "", e.time || ""].filter(Boolean).join(" · ");
      ioPreviewEl.append(ioRow(importEntryLabel(e) + " → " + importTargetText(e, targets[idx]), sub, e.autoTurn ? "autoItem" : "", ioImportChecked[idx] !== false, (on) => {
        ioImportChecked[idx] = on;
        renderImportPreview();
      }));
    });
    updateIoImportBtn();
  }
  async function importFilesPicked(files) {
    ioMsgEl.textContent = "正在读取…";
    const entries = [], errors = [];
    for (const f of files) {
      try {
        let r;
        if (EKD5SaveIO.isZipBytes(f.bytes) || /\.zip$/i.test(f.name)) r = await EKD5SaveIO.parseZipBytes(f.bytes, f.name);
        else r = EKD5SaveIO.parseSaveText(EKD5SaveIO.utf8Decode(f.bytes), f.name);
        entries.push(...r.entries); errors.push(...r.errors);
      } catch (e) { errors.push({ source: f.name, message: String(e && e.message || e) }); }
    }
    if (!entries.length) {
      ioImportItems = []; ioImportChecked = [];
      ioMsgEl.textContent = "导入失败：" + (errors.length ? errors.map((e) => e.source + " " + e.message).join("；") : "没有可导入的存档");
      renderImportPreview();
      return;
    }
    ioImportItems = entries;
    ioImportChecked = entries.map(() => true);
    ioImportMode = "free";
    const freeRadio = ioModesEl.querySelector('input[value="free"]');
    if (freeRadio) freeRadio.checked = true;
    ioMsgEl.textContent = "已读取 " + entries.length + " 个存档" + (errors.length ? "（" + errors.length + " 项无法读取）" : "") + "，确认后点「开始导入」。";
    renderImportPreview();
  }
  async function commitImport() {
    const targets = computeImportTargets();
    const selected = ioImportItems.map((e, i) => ({ e, i })).filter(({ i }) => ioImportChecked[i] !== false);
    if (!selected.length) { ioMsgEl.textContent = "没有选择要导入的存档"; return; }
    if (selected.some(({ i }) => ioImportItems[i].kind === "slot" && !targets[i])) {
      ioMsgEl.textContent = "空闲槽位不足，请改用「按原槽位导入」或减少选择";
      return;
    }
    const overwrite = [];
    for (const { e, i } of selected) {
      if (e.kind === "slot") {
        const t = targets[i];
        if (ls.get("ekd5-slot-" + t)) overwrite.push(localEntryLabel({ kind: "slot", slot: t, stage: null, label: "", autoTurn: isAutoSlotValue(ls.get("ekd5-slot-" + t)) }));
      } else if (ls.get(specialKey(e.kind))) overwrite.push(specialName(e.kind));
    }
    if (overwrite.length && !(await askConfirm("将覆盖 " + overwrite.length + " 个已有存档：\n" + overwrite.slice(0, 8).join("\n") + (overwrite.length > 8 ? "\n…" : "") + "\n\n确定继续吗？"))) return;
    let okCount = 0;
    const errs = [];
    for (const { e, i } of selected) {
      try {
        if (e.kind === "slot") {
          const plain = await EKD5SaveIO.toPlainSave(e.raw);
          let q; try { q = JSON.parse(plain); } catch (_) { throw new Error("存档数据损坏"); }
          if (!q || (q.v === undefined && q.stage === undefined)) throw new Error("不是有效的存档");
          const t = targets[i];
          if (!ls.set("ekd5-slot-" + t, plain)) throw new Error("存储空间不足");
          ls.set("ekd5-slot-" + t + "-time", e.time || new Date().toLocaleString("zh-CN"));
          okCount++;
        } else {
          const k = specialKey(e.kind);
          if (!ls.set(k, e.raw)) throw new Error("存储空间不足");
          if (k === "ekd5-save") ls.del("ekd5-save-time");
          okCount++;
        }
      } catch (err) { errs.push(importEntryLabel(e) + "：" + (err && err.message || err)); }
    }
    ioMsgEl.textContent = "已导入 " + okCount + " 个存档" + (errs.length ? "，失败 " + errs.length + " 个：\n" + errs.join("\n") : "");
    ioImportItems = []; ioImportChecked = [];
    renderImportPreview();
    ioLocal = collectLocalSaveEntries();
    ioExportSel = new Set([...ioExportSel].filter((id) => ioLocal.some((e) => e.id === id)));
    renderIoList();
    if (slotsOpen) renderSlotPage();
    if (okCount) toast("已导入 " + okCount + " 个存档");
  }
  function openIo() {
    if (!ioOpen) {
      ioOpen = true;
      ioExportSel = new Set();
      ioImportItems = []; ioImportChecked = [];
      ioMsgEl.textContent = "";
      ioLocal = collectLocalSaveEntries();
      renderIoList();
      renderImportPreview();
    }
    ioOverlay.style.display = "flex";
    releaseInputs();
    refreshPause();
    focusFirst(ioPanelEl);
    updateIoButtons();
  }
  function closeIo() {
    if (!ioOpen) return;
    ioOpen = false;
    ioOverlay.style.display = "none";
    refreshPause();
    if (slotsOpen) focusFirst(slotsEl); else restoreFocus();
  }
  if (ioCloseBtn) ioCloseBtn.addEventListener("click", closeIo);
  if (ioOverlay) ioOverlay.addEventListener("pointerdown", (e) => { if (e.target === ioOverlay) closeIo(); });
  if (ioExportSelBtn) ioExportSelBtn.addEventListener("click", () => {
    const sel = ioLocal.filter((e) => ioExportSel.has(e.id));
    exportEntries(sel);
  });
  if (ioExportAllBtn) ioExportAllBtn.addEventListener("click", () => exportEntries(ioLocal.slice()));
  if (ioPickBtn) ioPickBtn.addEventListener("click", async () => {
    if (ioPickBtn.disabled) return;
    ioPickBtn.disabled = true;
    try {
      const files = await host.pickFiles(".json,.zip,application/json,application/zip");
      if (files && files.length) await importFilesPicked(files);
    } catch (e) { ioMsgEl.textContent = "选择文件失败：" + (e && e.message || e); }
    finally { ioPickBtn.disabled = false; }
  });
  if (ioImportBtn) ioImportBtn.addEventListener("click", () => { commitImport(); });
  if (ioModesEl) ioModesEl.addEventListener("change", (e) => {
    if (e.target && e.target.name === "ioMode") { ioImportMode = e.target.value === "orig" ? "orig" : "free"; renderImportPreview(); }
  });

// ---------- 服务器同步（上传/下载存档；设置里的“服务器同步”） ----------
  const SYNC_API = "api/sync";
  let serverSaves = [], serverLoaded = false, serverError = "";
  let syncAuto = false, syncTimer = 0, syncBusy = false, syncLastResult = "";
  try { syncAuto = store.get("ekd5-sync-auto") === "1"; } catch (_) {}
  const syncOverlay = document.getElementById("syncOverlay"), syncListEl = document.getElementById("syncList"), syncStatusEl = document.getElementById("syncStatus"), syncAutoBtn = document.getElementById("syncAuto");
  function detectDeviceName() {
    const ua = navigator.userAgent || "";
    if (/iPhone/.test(ua)) return "iPhone-iOS";
    if (/iPad/.test(ua)) return "iPad-iPadOS";
    if (/Android/.test(ua)) return /Mobile/.test(ua) ? "Android-phone" : "Android-tablet";
    if (/Macintosh/.test(ua)) return "Mac";
    if (/Windows/.test(ua)) return "Windows";
    if (/Linux/.test(ua)) return "Linux";
    return "unknown";
  }
  function appVersion() { return typeof BUILD_VER !== "undefined" && BUILD_VER && BUILD_VER !== "dev" ? BUILD_VER : "dev"; }
  function localSaveCount(b) {
    let n = b && b.slots ? Object.keys(b.slots).length : 0;
    if (b && b.auto) n++;
    if (b && b.branch) n++;
    if (b && b.carry) n++;
    return n;
  }
  function collectLocalBundle() {
    const slots = {}, slotTimes = {};
    for (let i = 1; i <= NSLOT; i++) {
      const v = ls.get("ekd5-slot-" + i);
      if (!v) continue;
      slots[i] = v;
      const t = ls.get("ekd5-slot-" + i + "-time");
      if (t) slotTimes[i] = t;
    }
    return {
      schema: 1, app: "ekd5-remake", version: appVersion(), device: detectDeviceName(),
      userAgent: (navigator.userAgent || "").slice(0, 300), createdAt: new Date().toISOString(),
      slots, slotTimes, auto: ls.get("ekd5-save") || null, branch: ls.get("ekd5-branch") || null, carry: ls.get("ekd5-carry") || null,
    };
  }
  function bundleSignature(b) {
    const slots = b && b.slots ? Object.keys(b.slots).sort().map((k) => [k, b.slots[k]]) : [];
    const s = JSON.stringify([slots, b && b.slotTimes ? b.slotTimes : {}, b && b.auto || "", b && b.branch || "", b && b.carry || ""]);
    let h = 2166136261;
    for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 16777619); }
    return (h >>> 0).toString(16);
  }
  function syncNoteLabel(n) { return ({ manual: "手动", auto: "自动", "before-server-sync": "同步前备份" })[n] || n || "手动"; }
  function syncMetaLabel(m) {
    const bits = [];
    if (m.timeText) bits.push(String(m.timeText).slice(5, 16));
    if (m.device) bits.push(m.device);
    bits.push((m.saveCount || 0) + "个存档");
    bits.push(syncNoteLabel(m.note));
    return bits.join(" · ");
  }
  function serverEntryLabel(m) { return syncMetaLabel(m); }
  function renderSyncStatus() {
    if (!syncStatusEl) return;
    const last = ls.get("ekd5-sync-last-time") || "";
    syncStatusEl.textContent = (serverError ? serverError + "。" : "") + "自动同步：" + (syncAuto ? "开" : "关") + "。" + (last ? "上次成功上传：" + last + "。" : "尚未上传过。") + (syncLastResult ? syncLastResult : "");
    if (syncAutoBtn) syncAutoBtn.textContent = "自动同步到服务器：" + (syncAuto ? "开（每 1 分钟，有变化才上传）" : "关");
  }
  function syncEmpty(text) { const d = document.createElement("div"); d.className = "slotEmpty"; d.textContent = text; return d; }
  function renderSyncList() {
    if (!syncListEl) return;
    syncListEl.innerHTML = "";
    if (!serverLoaded) { syncListEl.appendChild(syncEmpty("正在读取服务器存档…")); return; }
    if (serverError) { syncListEl.appendChild(syncEmpty(serverError)); return; }
    if (!serverSaves.length) { syncListEl.appendChild(syncEmpty("服务器上还没有存档，先点上面的“上传到服务器”。")); return; }
    for (const m of serverSaves) {
      const b = document.createElement("button");
      b.className = "slot";
      const tag = document.createElement("b"); tag.textContent = "云端"; tag.className = "cloud";
      b.appendChild(tag); b.appendChild(document.createTextNode(" " + syncMetaLabel(m)));
      const sm = document.createElement("small"); sm.textContent = (m.app || "") + (m.version ? " " + m.version : "");
      b.appendChild(sm);
      b.addEventListener("click", () => onServerSavePick(m.id));
      syncListEl.appendChild(b);
    }
  }
  async function refreshServerSaves() {
    try {
      const r = await fetch(SYNC_API + "/list", { cache: "no-store" });
      const j = await r.json();
      if (!r.ok || !j || !j.ok) throw new Error((j && j.error) || ("HTTP " + r.status));
      serverSaves = Array.isArray(j.saves) ? j.saves : [];
      serverError = "";
    } catch (_) {
      serverError = "无法连接服务器同步（请用带同步接口的本地服务打开）";
      serverSaves = [];
    }
    serverLoaded = true;
    if (syncOpen) { renderSyncList(); renderSyncStatus(); }
    if (slotsOpen && slotMode !== "save") renderSlotPage();
  }
  async function requestUpload(bundle, note) {
    const r = await fetch(SYNC_API + "/upload", {
      method: "POST", headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ app: bundle.app, version: bundle.version, device: bundle.device, userAgent: bundle.userAgent, note: note || "manual", data: bundle }),
    });
    let j = null;
    try { j = await r.json(); } catch (_) {}
    if (!r.ok || !j || !j.ok) throw new Error((j && j.error) || ("HTTP " + r.status));
    return j.save;
  }
  async function uploadLocalSaves(note, opts = {}) {
    if (syncBusy) { if (!opts.silent) toast("正在同步，请稍候"); return false; }
    const bundle = collectLocalBundle();
    if (!localSaveCount(bundle)) { if (!opts.silent) toast("本地没有可上传的存档"); return false; }
    const sig = bundleSignature(bundle);
    if (opts.skipIfUnchanged && sig === ls.get("ekd5-sync-last-sig")) return "unchanged";
    syncBusy = true;
    if (!opts.silent) { syncLastResult = "正在上传…"; if (syncOpen) renderSyncStatus(); }
    try {
      const meta = await requestUpload(bundle, note || "manual");
      ls.set("ekd5-sync-last-sig", sig);
      ls.set("ekd5-sync-last-time", meta.timeText || new Date().toLocaleString());
      ls.set("ekd5-sync-last-id", meta.id || "");
      syncLastResult = "上传成功：" + (meta.timeText || meta.id || "");
      if (!opts.silent) toast("已上传到服务器（" + (meta.id || "成功") + "）");
      refreshServerSaves();
      return meta;
    } catch (e) {
      syncLastResult = "上传失败：" + (e && e.message ? e.message : e);
      if (!opts.silent) toast(syncLastResult);
      return false;
    } finally {
      syncBusy = false;
      if (syncOpen) renderSyncStatus();
    }
  }
  function applyServerBundle(data) {
    for (let i = 1; i <= NSLOT; i++) { ls.del("ekd5-slot-" + i); ls.del("ekd5-slot-" + i + "-time"); }
    ls.del("ekd5-save"); ls.del("ekd5-save-time"); ls.del("ekd5-branch"); ls.del("ekd5-carry");
    const slots = data && data.slots && typeof data.slots === "object" ? data.slots : {};
    let n = 0;
    for (const k of Object.keys(slots)) {
      const i = Number(k), v = slots[k];
      if (!Number.isInteger(i) || i < 1 || i > NSLOT || typeof v !== "string" || !v) continue;
      ls.set("ekd5-slot-" + i, v);
      const t = data.slotTimes && data.slotTimes[k];
      if (t) ls.set("ekd5-slot-" + i + "-time", String(t));
      n++;
    }
    if (typeof data.auto === "string" && data.auto) { ls.set("ekd5-save", data.auto); n++; }
    if (typeof data.branch === "string" && data.branch) { ls.set("ekd5-branch", data.branch); n++; }
    if (typeof data.carry === "string" && data.carry) { ls.set("ekd5-carry", data.carry); n++; }
    try { ls.set("ekd5-sync-last-sig", bundleSignature(collectLocalBundle())); } catch (_) {}
    return n;
  }
  async function onServerSavePick(id) {
    if (syncBusy) { toast("正在同步，请稍候"); return; }
    const local = collectLocalBundle();
    if (localSaveCount(local) > 0) {
      const ok = await askConfirm("从服务器同步会覆盖当前本地存档。\n\n继续前会先把当前本地存档上传到服务器做一份备份，然后再用服务器存档覆盖本地。\n\n确定继续吗？");
      if (!ok) return;
      const backup = await uploadLocalSaves("before-server-sync", { silent: true });
      if (!backup) { toast("覆盖前备份到服务器失败，已取消同步"); return; }
    }
    syncBusy = true;
    try {
      const r = await fetch(SYNC_API + "/download?id=" + encodeURIComponent(id), { cache: "no-store" });
      const j = await r.json();
      if (!r.ok || !j || !j.ok || !j.data) throw new Error((j && j.error) || ("HTTP " + r.status));
      const n = applyServerBundle(j.data);
      toast("已同步到本地（" + n + " 个存档），请选择要读取的存档");
      if (slotsOpen) renderSlotPage();
      else { closeSync(); openSlots("load"); }
    } catch (e) {
      toast("同步失败：" + (e && e.message ? e.message : e));
    } finally {
      syncBusy = false;
      if (syncOpen) renderSyncStatus();
    }
  }
  function openSync() {
    if (host.isNative) return;
    if (syncOpen) return;
    rememberFocus(syncOverlay);
    syncOpen = true;
    syncOverlay.style.display = "flex";
    releaseInputs();
    refreshPause();
    renderSyncStatus();
    serverLoaded = false;
    renderSyncList();
    focusFirst(syncOverlay);
    refreshServerSaves();
  }
  function closeSync() {
    if (!syncOpen) return;
    syncOpen = false;
    syncOverlay.style.display = "none";
    refreshPause();
    restoreFocus();
  }
  async function autoSyncTick() {
    if (host.isNative || !syncAuto || syncBusy) return;
    const b = collectLocalBundle();
    if (!localSaveCount(b)) return;
    const sig = bundleSignature(b);
    if (sig === ls.get("ekd5-sync-last-sig")) return;
    const r = await uploadLocalSaves("auto", { silent: true, skipIfUnchanged: true });
    if (r && r !== "unchanged" && r !== false) { /* 成功，最后签名已在 upload 中写入 */ }
  }
  function setSyncAuto(on) {
    syncAuto = !!on;
    try { store.set("ekd5-sync-auto", syncAuto ? "1" : "0"); } catch (_) {}
    if (syncTimer) { clearInterval(syncTimer); syncTimer = 0; }
    if (syncAuto) { syncTimer = setInterval(autoSyncTick, 60000); autoSyncTick(); }
    syncLastResult = syncAuto ? "自动同步已开启。" : "自动同步已关闭。";
    if (syncOpen) { renderSyncStatus(); renderSyncList(); }
  }
  function armAutoSync() {
    if (syncTimer) { clearInterval(syncTimer); syncTimer = 0; }
    if (syncAuto) syncTimer = setInterval(autoSyncTick, 60000);
  }
  {
    const syncUploadBtn = document.getElementById("syncUpload"), syncDownloadBtn = document.getElementById("syncDownload"), syncCloseBtn = document.getElementById("syncClose");
    if (syncUploadBtn) syncUploadBtn.addEventListener("click", async () => { await uploadLocalSaves("manual"); if (syncOpen) { renderSyncList(); renderSyncStatus(); } });
    if (syncDownloadBtn) syncDownloadBtn.addEventListener("click", async () => { serverLoaded = false; renderSyncList(); await refreshServerSaves(); if (syncListEl) try { syncListEl.scrollIntoView({ block: "nearest" }); } catch (_) {} });
    if (syncAutoBtn) syncAutoBtn.addEventListener("click", () => setSyncAuto(!syncAuto));
    if (syncCloseBtn) syncCloseBtn.addEventListener("click", closeSync);
    if (syncOverlay) syncOverlay.addEventListener("pointerdown", (e) => { if (e.target === syncOverlay) closeSync(); });
    if (syncAutoBtn) renderSyncStatus();
    armAutoSync();
  }
// 启动：战斗测试和刷新读档直接进入引擎，其余正常启动显示封面
// 代替整备存档：若自动存档为出阵前的本阵，则通知引擎（刷新后战败仍可整备。引擎会自行核对阶段）
  { const a = ls.get("ekd5-save"); if (a && a[0] === "{") withStr(a, (p, n) => w.set_regroup(p, n)); }
  try { w.set_turn_autosave(!isTestMode && turnAutoSave ? 1 : 0); } catch (_) {}
  try { w.set_terrain_pct(terrainPct ? 1 : 0); } catch (_) {}
  try { w.set_merit_mode_pref(meritMode ? 1 : 0); } catch (_) {}
  let testAutoTitle = false, testSkipIntro = false, testPulse = 0;
  if (isTestMode) {
    const testMap = parseInt(urlParams.get("map") || "0", 10) || 0;
    const rosterIds = (urlParams.get("roster") || "0,1,2,3,4,5,6,7,8,9,10,11,12,13,14").split(",").map(Number).filter((x) => !Number.isNaN(x));
    const lv = Math.min(45, Math.max(5, 5 + Math.round(testMap * 0.7)));
    const offs = rosterIds.map((id) => `${id}:${lv}:0:255.0:255.0:255:0:0`).join(",");
    const snap = `3;${testBattle};;${rosterIds.join(",")};${offs};50000;87.1,87.1,88.1,89.1;50;0;0;;-;-;15;0;0`;
    withStr(snap, (p, n) => w.restore(p, n));
    testAutoTitle = true;
    testSkipIntro = urlParams.get("skip") === "1";
    const backBtn = document.getElementById("testBackBtn");
    if (backBtn) { backBtn.href = "test.html#map=" + testMap; backBtn.style.display = "flex"; }
  } else {
    let failed = false, handled = false;
    if (want === "auto") {
      handled = true;
      failed = !(await restoreSlotRaw(ls.get("ekd5-save"), "restore"));
    } else if (want === "branch") {
      handled = true;
      failed = !(await restoreSlotRaw(ls.get("ekd5-branch"), "restore"));
    } else if (want === "carry") {
      handled = true;
      let ok = await restoreSlotRaw(ls.get("ekd5-branch"), "restore");
      if (ok) { try { ok = !!withStr(ls.get("ekd5-carry") || "", (p, n) => w.set_carry(p, n)); } catch (_) { ok = false; } }
      failed = !ok;
    } else if (want) {
      handled = true;
      failed = !(await restoreSlotRaw(ls.get("ekd5-slot-" + want), "slot"));
    }
    if (failed) {
      cover.hidden = false;
      try { await Promise.all(["LOGO.E5", "LOGO_P.E5"].map((n) => fetchFile(n))); } catch (_) {}
      initCover();
      if (!isTestMode && !host.smoke) w.enable_movies();
      toast("读取存档失败：存档无效、缺失或浏览器存储不可用");
    } else if (handled) {
      beginLoaded();
    }
  }

// ---------- 视频（原版 LOGO/OPEN/END.AVI → mp4）。点击即可跳过 ----------
  const movie = document.getElementById("movie");
  let movieBlobUrl = null;
  let moviePending = false;
  function endMovie() {
    if (!moviePending && !movie.classList.contains("on")) return;
    moviePending = false;
    movie.pause(); movie.removeAttribute("src"); movie.load(); movie.classList.remove("on");
    if (movieBlobUrl) { try { URL.revokeObjectURL(movieBlobUrl); } catch (_) {} movieBlobUrl = null; }
    if (bgmTrack >= 0 && bgmOn) bgmStart();
    w.movie_done();
  }
  function playMovie(name) {
    bgmStop(true);
    moviePending = true;
    const start = (src) => {
      movie.src = src; movie.muted = !audioOk; movie.volume = vol; movie.classList.add("on");
      movie.play().catch(() => { movie.muted = true; movie.play().catch(endMovie); });
    };
    if (host.isNative) {
      if (movieBlobUrl) { try { URL.revokeObjectURL(movieBlobUrl); } catch (_) {} movieBlobUrl = null; }
      host.readAsset(name).then((buf) => {
        const type = /\.webm$/i.test(name) ? "video/webm" : "video/mp4";
        movieBlobUrl = URL.createObjectURL(new Blob([buf], { type }));
        start(movieBlobUrl);
      }).catch(endMovie);
    } else start(DATA + name);
  }
  movie.addEventListener("ended", endMovie);
  movie.addEventListener("error", endMovie);
  movie.addEventListener("pointerdown", (e) => { e.preventDefault(); unlockAudio(); endMovie(); });


// ---------- 史实·幻想计量条（原版 FUN_00478905 / FUN_0040d717）：宽 200，填充（红）= 史实×2，其余（蓝）= 幻想，MARK 花纹
// 填充 0x00（低于 16 则为 0x40），其余 0xC0（85 以上则为 0x40）。变化时分五次闪烁移动
  const fameEl = document.getElementById("fame"), fameCv = document.getElementById("fameCv"), fameTopN = document.getElementById("fameTopN"), fameBotN = document.getElementById("fameBotN");
  const fctx = fameCv.getContext("2d");
  let fameShown = -1, fameStep = 0, fameDrawn = -2, gcol = null, gcolAge = 0;
  function drawFame(v) {
    if (!gcol || gcol.length < 72) { const p = w.gauge_colors(); const n = w.out_len(); if (n >= 72) gcol = mem().slice(p, p + 72); else return; }
    const row = (k, y) => `rgb(${gcol[k * 24 + y * 3]},${gcol[k * 24 + y * 3 + 1]},${gcol[k * 24 + y * 3 + 2]})`;
    const fill = Math.max(1, v * 2), a = v < 16 ? 2 : 0, b = v >= 85 ? 2 : 1;
    for (let y = 0; y < 8; y++) {
      fctx.fillStyle = row(a, y); fctx.fillRect(0, y, fill, 1);
      fctx.fillStyle = row(b, y); fctx.fillRect(fill, y, 200 - fill, 1);
    }
  }
  function updateFame(v) {
    if (fameShown < 0) fameShown = v;
    if (fameShown !== v) {
      if (++fameStep >= 3) { fameStep = 0; fameShown += Math.sign(v - fameShown) * Math.max(1, Math.ceil(Math.abs(v - fameShown) / 5)); }
      fameEl.classList.toggle("blink", Math.floor(performance.now() / 120) % 2 === 0);
    } else fameEl.classList.remove("blink");
// 每个场景调色板会变化，因此偶尔重新获取颜色
    if (++gcolAge > 30) { gcolAge = 0; gcol = null; fameDrawn = -2; }
    if (fameDrawn !== fameShown || !gcol) { drawFame(fameShown); fameDrawn = fameShown; }
    fameBotN.textContent = fameShown; fameTopN.textContent = 100 - fameShown;
  }

// ---------- 启动预载 ----------
// 只预热基础表和当前剧情所需的图像，后续阶段和大型演出由引擎按需请求。
  const startupFiles = ["DATA.E5", "MARK.E5", "ICONS.BIN", "JOBS.TXT", "TERRAIN.TXT",
    "R_00.EEX", "PMPALET.E5", "PMAP.E5", "FACE.E5", "PMAPOBJ.E5", "MMAP.E5"];
  let loadSince = 0;
  let preloadStopped = false;
  function stopPreload() { preloadStopped = true; }
  async function preloadOpening() {
    let next = 0;
    const worker = async () => {
      while (!preloadStopped && next < startupFiles.length) await fetchFile(startupFiles[next++], true);
    };
    await Promise.all(Array.from({ length: 4 }, worker));
  }
  // 剧情阶段（偶数）的下一阶段是战斗：提前取 HM 地图（map = (阶段+1)/2）
  function prefetchNextBattleMap(n) {
    if (n % 2 !== 0) return;
    const map = (n + 1) >> 1;
    if (map >= 0 && map < 58) fetchFile(`HM${String(map).padStart(2, "0")}.E5`);
  }

// ---------- 主循环 ----------
  let last = performance.now(), acc = 0;
  function step() {
    const pulseBits = (pulseTicks > 0 ? pulse : 0) | (keyPulseTicks > 0 ? keyPulse : 0);
    if (pulseTicks > 0) pulseTicks--;
    if (keyPulseTicks > 0 && --keyPulseTicks === 0) keyPulse = 0;
    const edge = pointerQueue.shift();
    const position = edge ? edge.position : downPending ? origin : mouse;
    const m = position || [0, 0];
    const flags = edge ? edge.flags : downPending ? 1 : 0;
    const drag = edge ? edge.drag : ptrDown;
    if (!edge && downPending) downPending = false;
    const now = performance.now();
    let auto = 0;
    const waitingText = w.waiting_text();
    if (!waitingText || autoDialog === "off") autoWaiting = false;
    else if (!autoWaiting) { autoWaiting = true; autoNext = now + autoInterval(); }
    if (testAutoTitle || (testSkipIntro && waitingText)) { if (++testPulse % 3 === 0) auto = KEY.DECIDE; }
    // 跳过按钮：只在对话/字幕等待时连续翻页，不会选菜单或选项
    else if (skipHeld && waitingText) {
      if (now >= skipNext) { auto = KEY.DECIDE; skipNext = now + 140; autoNext = now + autoInterval(); }
    } else if (waitingText && autoDialog !== "off" && autoWaiting && now >= autoNext) {
      auto = KEY.DECIDE; autoNext = now + autoInterval();
    }
    // 战场滚轮：按像素平滑平移相机；列表/菜单打开时回退为离散方向键
    if (panX !== 0 || panY !== 0) {
      let consumed = false;
      if (typeof w.wheel_pan === "function") {
        const ix = Math.trunc(panX * 0.35), iy = Math.trunc(panY * 0.35);
        if (ix === 0 && iy === 0) {
          panX *= 0.65; panY *= 0.65;
          consumed = true;
        } else {
          consumed = !!w.wheel_pan(ix, iy);
          if (consumed) { panX -= ix; panY -= iy; }
        }
        if (Math.abs(panX) < 0.5) panX = 0;
        if (Math.abs(panY) < 0.5) panY = 0;
      }
      if (!consumed) {
        wheelAcc += panRawY;
        while (Math.abs(wheelAcc) >= 32) {
          const s = wheelAcc > 0 ? 1 : -1;
          wheelAcc -= s * 32;
          wheelSteps = Math.max(-16, Math.min(16, wheelSteps + s));
        }
        panX = 0; panY = 0;
      }
      panRawY = 0;
    }
    let wheelBit = 0;
    if (wheelSteps !== 0 && !edge && !ptrDown) {
      if (!wheelGap) {
        const paging = w.trainer_state?.() === 2 && w.trainer_page() >= 2;
        wheelBit = wheelSteps > 0 ? (paging ? KEY.PAGEDOWN : KEY.DOWN) : (paging ? KEY.PAGEUP : KEY.UP);
        wheelSteps += wheelSteps > 0 ? -1 : 1;
        wheelGap = true;
      } else wheelGap = false;
    } else wheelGap = false;
    // 右键取消与查看信息共用一次事件，长按只查看信息。
    const rightCancel = edge?.rightCancel || 0;
    w.tick(held | pulseBits | drag | auto | wheelBit | rightCancel, m[0], m[1],
      position ? ((edge ? edge.hover : hover) ? 2 : 1) : 0, flags);
    syncTrainerField();
    updateFame(w.fame());
    const req = readOut(w.take_requests());
    if (req) req.split("\n").forEach(fetchFile);
    const ev = readOut(w.take_events());
    if (ev) for (const line of ev.split("\n")) {
      const e = JSON.parse(line);
      if ("effect" in e) playWav(e.effect, 0.7);
      else if ("loop" in e) setLoop(e.loop);
      else if ("music" in e) setMusic(e.music);
      else if ("movie" in e) playMovie(e.movie);
      else if ("common" in e) { if (!isTestMode) try { store.set("ekd5-common", e.common); } catch (_) {} }
      else if ("ending" in e) { if (!isTestMode) try { const k = "ekd5-endings", v = new Set((store.get(k) || "").split(",").filter(Boolean)); v.add(String(e.ending)); store.set(k, [...v].join(",")); } catch (_) {} }
      else if ("carry" in e) { if (!isTestMode) try { store.set("ekd5-carry", e.carry); } catch (_) {} }
      else if ("branch" in e) { if (!isTestMode) try { store.set("ekd5-branch", e.branch); } catch (_) {} }
      else if ("turn_save" in e) { if (typeof e.turn_save === "string" && e.turn_save) enqueueTurnAutoSave(e.turn_save); }
      else if ("trainer_backup" in e) {
        if (typeof e.trainer_backup === "string" && e.trainer_backup) {
          persistTrainerBackup(e.trainer_backup);
        }
      }
      else if ("save" in e) {
        if (!isTestMode) {
          if (e.save) {
            if (ls.set("ekd5-save", e.save)) {
              lastAutoOk = Date.now();
              ls.set("ekd5-save-time", String(lastAutoOk));
              hideSaveWarn();
            }
            else showSaveWarn();
          } else {
            ls.del("ekd5-save");
            ls.del("ekd5-save-time");
          }
        }
      }
      else if ("error" in e) console.error("[ekd5]", e.error);
      else if ("log" in e) {
        const sm = /^阶段 (\d+)/.exec(e.log);
        if (sm) {
          testAutoTitle = false;
          prefetchNextBattleMap(parseInt(sm[1], 10));
        }
        if (e.log.startsWith("我方回合 ") || e.log === "出击部署") testSkipIntro = false;
        console.log("[ekd5]", e.log);
      }
    }
  }
  const soundHint = document.getElementById("soundHint");
  let smokeFrames = 0, smokeSent = false;
  function smokeSampleNonblank() {
    try {
      const b = readFrame().data;
      let n = 0;
      for (let i = 0; i < b.length; i += 4 * 97) if (b[i] + b[i + 1] + b[i + 2] > 24) n++;
      return n;
    } catch (_) { return 0; }
  }
  async function smokePumpFrames(n) {
    for (let i = 0; i < n; i++) {
      try { step(); } catch (_) {}
      await new Promise((r) => setTimeout(r, 50));
    }
  }
  async function runFullSmoke(fixture) {
    const full = { importOk: !!host.dataReady, loadFixture: false, render: false, save: false, reload: false, ok: false };
    if (!host.dataReady) throw new Error("资料未就绪（导入失败）");
    const restored = await restoreSlotRaw(fixture, "slot");
    if (!restored) throw new Error("测试存档读取失败");
    full.loadFixture = true;
    beginLoaded();
    await smokePumpFrames(20);
    full.render = smokeSampleNonblank() > 0;
    const saved = readOut(w.quick_save());
    if (!saved || saved.length < 100) throw new Error("保存失败：quick_save 未返回存档");
    try {
      ls.set("ekd5-slot-2", saved);
      ls.set("ekd5-slot-2-time", "smoke");
      await Promise.resolve(store.flush());
      if (ls.get("ekd5-slot-2") !== saved) throw new Error("存档落盘回读不一致");
      full.save = true;
      if (!(await restoreSlotRaw(saved, "slot"))) throw new Error("保存后的存档无法读取");
      beginLoaded();
      await smokePumpFrames(15);
      full.reload = smokeSampleNonblank() > 0;
    } catch (e) {
      full.error = String((e && e.message) || e);
    }
    full.ok = full.importOk && full.loadFixture && full.render && full.save && full.reload;
    return full;
  }
  function frameOnce(now) {
    updateBarState();
    if (cover.hidden && started && !document.hidden && !paused && !modalOpen() && !trainerBackupBusy && !portraitWait) {
      if (!redrawOnly) {
        acc += Math.min(250, now - last);
        while (acc >= TICK_MS / speed && !trainerBackupBusy) { step(); acc -= TICK_MS / speed; }
        if (w.set_ui_time) w.set_ui_time(now);
      }
      redrawOnly = false;
      const img = readFrame();
      requestPortraits();
      // 高清头像还在读取时先不显示这一帧（画布保留上一帧），全部读完后再整帧重绘，
      // 避免先露出原版低清头像、再跳到高清头像的闪烁。
      if (requestPortraits.pending()) {
        portraitWait = true;
        acc = 0;
        requestPortraits.whenIdle().then(() => {
          portraitWait = false;
          redrawOnly = true;
          last = performance.now();
          acc = 0;
        });
        return true;
      }
      present(img);
// 浏览器在首次触摸前无法发声 → 期间仅显示小提示
      if (loading > 0) {
        if (!loadSince) loadSince = performance.now();
        if (now - loadSince > 300) setStatus("加载中…", true);
      } else {
        loadSince = 0;
        setStatus("");
      }
      soundHint.style.display = audioOk ? "none" : "block";
      if (host.smoke && !smokeSent) {
        smokeFrames++;
        let nonblank = 0;
        try {
          const d = img.data;
          for (let i = 0; i < d.length; i += 4 * 97) if (d[i] + d[i + 1] + d[i + 2] > 24) nonblank++;
        } catch (_) {}
        const done = (smokeFrames >= 20 && nonblank > 0) || smokeFrames >= 60;
        if (done) {
          smokeSent = true;
          let storeOk = false;
          try { store.set("ekd5-smoke-probe", "1"); storeOk = store.get("ekd5-smoke-probe") === "1"; } catch (_) {}
          const report = { ok: false, native: host.isNative, platform: host.platform, dataReady: !!host.dataReady, wasm: true, nonblank, storeOk, frames: smokeFrames };
          const finalize = () => {
            report.ok = storeOk && (!host.dataReady || nonblank > 0) && (!report.full || report.full.ok === true);
            host.log("smoke report " + JSON.stringify(report));
            Promise.resolve(store.flush()).catch(() => {}).then(() => host.smokeReady(report));
          };
          if (host.smokeSave) {
            runFullSmoke(host.smokeSave).then((full) => { report.full = full; finalize(); },
              (e) => { report.full = { ok: false, error: String((e && e.message) || e) }; finalize(); });
          } else {
            finalize();
          }
        }
      }
      return true;
    }
    return false;
  }
  function loop(now) {
    frameOnce(now);
    last = now;
    requestAnimationFrame(loop);
  }
  // 横竖屏共用同一张完整标题画面，由 CSS object-fit 适配窗口。
  function hasStageSave(auto) {
    return !!auto && !/^[12345];0;/.test(auto);
  }
  function initCover() {
    // 预热原版标题的 32 帧淡入，停在确认前。只取画面，等待玩家选择。
    for (let i = 0; i <= 32; i++) w.tick(0, 0, 0, 0, 0);
    const img = readFrame();
    const art = document.getElementById("coverArt");
    const band = img.height / 12;
    art.width = img.width;
    art.height = img.height - band * 2;
    art.getContext("2d").putImageData(img, 0, -band);

  }
  let coverReady = false, coverPending = null;
  function runCoverAction(id) {
    if (id === "coverStart") {
      confirmTitle();
    } else if (id === "coverLoad") {
      openSlots("start");
    } else if (id === "coverSettings") {
      openSnd(true);
    } else if (id === "coverExit") {
      openExit(true);
    }
  }
  function onCoverClick(e) {
    const button = e.target.closest("button");
    if (!button) return;
    if (!coverReady) {
      // 预载尚未完成时点击不丢：先记住，加载结束后自动执行并给出提示
      coverPending = button.id;
      toast("正在加载，请稍候…");
      return;
    }
    if (modalOpen()) return;
    unlockAudio();
    runCoverAction(button.id);
  }
  cover.addEventListener("click", onCoverClick);
  // 先让标题画面可见，其余资源继续沿用原有预载队列。
  const titleFiles = ["LOGO.E5", "LOGO_P.E5"];
  if (!cover.hidden) {
    await Promise.all(titleFiles.map(name => fetchFile(name)));
    initCover();
  }
  setStatus("");
  // 封面按钮立即可用；其余资源改为后台预载（不阻塞封面/开始游戏/读档）。
  coverReady = true;
  if (!cover.hidden) {
    cover.querySelectorAll("button").forEach(b => { b.disabled = false; });
    focusCover(0);
    if (coverPending) {
      const pending = coverPending;
      coverPending = null;
      if (!modalOpen()) runCoverAction(pending);
    }
  }
  if (!isTestMode && !host.smoke) w.enable_movies();
  requestAnimationFrame(loop);
  if (!isTestMode && !cover.hidden) preloadOpening().catch(() => {});
  // 冒烟测试：后台/无窗口环境下 requestAnimationFrame 可能不触发，用定时器兜底驱动若干帧
  if (host.smoke) {
    window.__ekd5SmokePump = () => {
      const now = performance.now();
      try { if (frameOnce(now)) last = now; } catch (e) { host.log("smoke frame error: " + ((e && e.stack) || e)); }
    };
    let tries = 0;
    const timer = setInterval(() => {
      if (smokeSent || ++tries > 100) { clearInterval(timer); return; }
      window.__ekd5SmokePump();
    }, 100);
  }
})();
