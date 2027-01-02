// 存档导入/导出文件工具：单存档信封 JSON、多存档 ZIP（store，无依赖）、自动存档压缩包装。
// 仅处理纯字节/字符串，不访问 DOM、存储或游戏引擎。
(function () {
  "use strict";
  const EXPORT_FORMAT = "ekd5-save-export";
  const EXPORT_ZIP_FORMAT = "ekd5-save-export-zip";
  const APP = "ekd5-remake";
  const enc = new TextEncoder(), dec = new TextDecoder();
  const utf8Encode = (s) => enc.encode(s);
  const utf8Decode = (b) => dec.decode(b);

  function bytesToB64(u8) {
    let s = "";
    const step = 0x8000;
    for (let i = 0; i < u8.length; i += step) s += String.fromCharCode.apply(null, u8.subarray(i, Math.min(u8.length, i + step)));
    return btoa(s);
  }
  function b64ToBytes(b64) {
    const s = atob(String(b64 || ""));
    const u8 = new Uint8Array(s.length);
    for (let i = 0; i < s.length; i++) u8[i] = s.charCodeAt(i);
    return u8;
  }

  function crc32(u8) {
    let c, crc = 0xffffffff;
    for (let i = 0; i < u8.length; i++) {
      c = (crc ^ u8[i]) & 0xff;
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
      crc = (crc >>> 8) ^ c;
    }
    return (crc ^ 0xffffffff) >>> 0;
  }

  async function pipeBytes(bytes, Ctor, format) {
    if (typeof Ctor === "undefined") throw new Error("当前环境不支持压缩流");
    const out = new Blob([bytes]).stream().pipeThrough(new Ctor(format));
    return new Uint8Array(await new Response(out).arrayBuffer());
  }

  // ---------- 自动存档包装（压缩后仍能标识为自动存档，并保存轮转序号） ----------
  async function wrapAuto(raw, meta) {
    let encKind = "plain";
    let bytes = utf8Encode(raw);
    if (typeof CompressionStream !== "undefined") {
      try { bytes = await pipeBytes(bytes, CompressionStream, "gzip"); encKind = "gzip"; } catch (_) { bytes = utf8Encode(raw); encKind = "plain"; }
    }
    return JSON.stringify({ ekd5auto: 1, ...(meta.trainer ? { trainer: true } : {}), seq: meta.seq | 0, stage: meta.stage | 0, label: String(meta.label || ""), time: String(meta.time || ""), enc: encKind, data: bytesToB64(bytes) });
  }
  async function unwrapAuto(obj) {
    let bytes = b64ToBytes(obj.data || "");
    if (obj.enc === "gzip") bytes = await pipeBytes(bytes, DecompressionStream, "gzip");
    else if (obj.enc && obj.enc !== "plain") throw new Error("不支持的自动存档压缩方式");
    return utf8Decode(bytes);
  }
  function isAutoWrapper(obj) { return !!(obj && typeof obj === "object" && obj.ekd5auto === 1); }
  // 存档存储值 → 原始 QuickSave JSON 字符串（手动存档原样返回）
  async function toPlainSave(raw) {
    if (typeof raw !== "string") return raw;
    const t = raw.trimStart();
    if (!t.startsWith("{")) return raw;
    let obj;
    try { obj = JSON.parse(t); } catch (_) { return raw; }
    if (isAutoWrapper(obj)) return unwrapAuto(obj);
    return raw;
  }

  // ---------- 存档元信息（同步，不依赖解压） ----------
  function quickMeta(obj) {
    const stage = Number.isFinite(+obj.stage) ? +obj.stage : null;
    let label = "";
    if (obj.battle && typeof obj.battle === "object") {
      if (obj.battle.turn !== undefined) label = "第" + obj.battle.turn + "回合";
      else if (obj.battle.objective) label = "战斗 · " + obj.battle.objective;
      else label = "战斗";
    } else if (Array.isArray(obj.place) && (obj.place[1] || obj.place[0])) {
      label = obj.place[1] || obj.place[0];
    } else if (obj.camp_section !== undefined && obj.camp_section !== null) {
      label = "本阵";
    }
    const trainer = !!(obj.trainer && obj.trainer.modified);
    return { stage, label, time: "", autoTurn: false, trainer };
  }
  function parseMeta(raw) {
    if (typeof raw !== "string") return { stage: null, label: "", time: "", autoTurn: false, trainer: false };
    const t = raw.trim();
    if (t.startsWith("{")) {
      try {
        const j = JSON.parse(t);
        if (isAutoWrapper(j)) return { stage: Number.isFinite(+j.stage) ? +j.stage : null, label: String(j.label || "自动"), time: String(j.time || ""), autoTurn: true, seq: j.seq | 0, trainer: j.trainer === true };
        if (j && j.stage !== undefined) return quickMeta(j);
      } catch (_) {}
    }
    const m = /^([12345]);(\d+);/.exec(t);
    if (m) {
      const fields = t.split(";");
      const trainer = m[1] === "5" && fields[19] === "1";
      return { stage: +m[2], label: "阶段存档", time: "", autoTurn: false, trainer };
    }
    return { stage: null, label: "", time: "", autoTurn: false, trainer: false };
  }

  // ---------- 单存档信封 ----------
  function makeEnvelope(entry) {
    const o = { format: EXPORT_FORMAT, version: 1, app: APP, exportedAt: new Date().toISOString(), kind: entry.kind };
    if (entry.slot !== undefined && entry.slot !== null) o.slot = entry.slot;
    if (entry.time) o.time = entry.time;
    if (entry.stage !== undefined && entry.stage !== null) o.stage = entry.stage;
    if (entry.label) o.label = entry.label;
    if (entry.autoTurn) o.autoTurn = true;
    o.data = entry.raw;
    return JSON.stringify(o, null, 2);
  }

  function entryFromEnvelope(o, source) {
    if (!o || typeof o !== "object" || o.format !== EXPORT_FORMAT || typeof o.data !== "string") return null;
    const kinds = ["slot", "stageAuto", "branch", "carry"];
    if (!kinds.includes(o.kind)) return null;
    const meta = parseMeta(o.data);
    return {
      kind: o.kind,
      slot: Number.isFinite(+o.slot) && +o.slot > 0 ? +o.slot : undefined,
      time: typeof o.time === "string" && o.time ? o.time : (meta.time || ""),
      stage: Number.isFinite(+o.stage) ? +o.stage : meta.stage,
      label: typeof o.label === "string" && o.label ? o.label : meta.label,
      autoTurn: !!meta.autoTurn,
      raw: o.data,
      source: source || "",
    };
  }

  function parseSaveText(text, source) {
    const entries = [], errors = [];
    let obj;
    try { obj = JSON.parse(text); } catch (_) {
      return { entries, errors: [{ source, message: "不是有效的 JSON 文件" }] };
    }
    const pushSlot = (slot, raw, time, src) => {
      if (typeof raw !== "string" || !raw.trim()) return;
      const meta = parseMeta(raw);
      entries.push({ kind: "slot", slot: slot > 0 && slot <= 999 ? slot : undefined, time: time || meta.time || "", stage: meta.stage, label: meta.label, autoTurn: meta.autoTurn, raw, source: src });
    };
    const pushSpecial = (kind, raw, src) => {
      if (typeof raw !== "string" || !raw.trim()) return;
      const meta = parseMeta(raw);
      entries.push({ kind, time: "", stage: meta.stage, label: meta.label, autoTurn: false, raw, source: src });
    };
    if (obj && obj.format === EXPORT_FORMAT && typeof obj.data === "string") {
      const e = entryFromEnvelope(obj, source);
      if (e) entries.push(e); else errors.push({ source, message: "存档格式无效" });
    } else if (obj && obj.schema === 1 && obj.app === APP && obj.slots && typeof obj.slots === "object") {
      // 旧版服务器同步包（slots 映射）
      for (const [k, v] of Object.entries(obj.slots)) {
        const slot = parseInt(k, 10);
        pushSlot(slot, v, obj.slotTimes && obj.slotTimes[k], source);
      }
      pushSpecial("stageAuto", obj.auto, source);
      pushSpecial("branch", obj.branch, source);
      pushSpecial("carry", obj.carry, source);
    } else if (obj && Array.isArray(obj.saves)) {
      for (const it of obj.saves) {
        const e = entryFromEnvelope(it, source);
        if (e) entries.push(e);
      }
      if (!entries.length) errors.push({ source, message: "没有可导入的存档" });
    } else if (obj && obj.stage !== undefined && (Array.isArray(obj.officers) || obj.battle)) {
      // 本作裸 QuickSave JSON（或旧手动存档）
      pushSlot(undefined, text.trim(), "", source);
    } else {
      errors.push({ source, message: "不是可识别的存档文件" });
    }
    return { entries, errors };
  }

  // ---------- ZIP（写：store 不压缩；读：支持 store 与 deflate） ----------
  function zipStore(files) {
    const chunks = [], central = [];
    let offset = 0;
    const now = new Date();
    const dosTime = (now.getHours() << 11) | (now.getMinutes() << 5) | (now.getSeconds() >> 1);
    const dosDate = ((Math.max(1980, now.getFullYear()) - 1980) << 9) | ((now.getMonth() + 1) << 5) | now.getDate();
    for (const f of files) {
      const name = utf8Encode(f.name);
      const data = typeof f.data === "string" ? utf8Encode(f.data) : f.data;
      const crc = crc32(data);
      const lh = new Uint8Array(30 + name.length);
      const dv = new DataView(lh.buffer);
      dv.setUint32(0, 0x04034b50, true);
      dv.setUint16(4, 20, true);
      dv.setUint16(6, 0x0800, true);
      dv.setUint16(8, 0, true);
      dv.setUint16(10, dosTime, true);
      dv.setUint16(12, dosDate, true);
      dv.setUint32(14, crc, true);
      dv.setUint32(18, data.length, true);
      dv.setUint32(22, data.length, true);
      dv.setUint16(26, name.length, true);
      dv.setUint16(28, 0, true);
      lh.set(name, 30);
      chunks.push(lh, data);
      central.push({ name, crc, size: data.length, offset });
      offset += lh.length + data.length;
    }
    const cdStart = offset;
    let cdSize = 0;
    for (const c of central) {
      const ch = new Uint8Array(46 + c.name.length);
      const dv = new DataView(ch.buffer);
      dv.setUint32(0, 0x02014b50, true);
      dv.setUint16(4, 20, true);
      dv.setUint16(6, 20, true);
      dv.setUint16(8, 0x0800, true);
      dv.setUint16(10, 0, true);
      dv.setUint16(12, dosTime, true);
      dv.setUint16(14, dosDate, true);
      dv.setUint32(16, c.crc, true);
      dv.setUint32(20, c.size, true);
      dv.setUint32(24, c.size, true);
      dv.setUint16(28, c.name.length, true);
      dv.setUint16(30, 0, true);
      dv.setUint16(32, 0, true);
      dv.setUint16(34, 0, true);
      dv.setUint16(36, 0, true);
      dv.setUint32(38, 0, true);
      dv.setUint32(42, c.offset, true);
      ch.set(c.name, 46);
      chunks.push(ch);
      cdSize += ch.length;
    }
    const eocd = new Uint8Array(22);
    const ev = new DataView(eocd.buffer);
    ev.setUint32(0, 0x06054b50, true);
    ev.setUint16(4, 0, true);
    ev.setUint16(6, 0, true);
    ev.setUint16(8, central.length, true);
    ev.setUint16(10, central.length, true);
    ev.setUint32(12, cdSize, true);
    ev.setUint32(16, cdStart, true);
    ev.setUint16(20, 0, true);
    chunks.push(eocd);
    const total = chunks.reduce((a, b) => a + b.length, 0);
    const out = new Uint8Array(total);
    let p = 0;
    for (const c of chunks) { out.set(c, p); p += c.length; }
    return out;
  }

  async function zipExtract(bytes) {
    const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    let eocd = -1;
    const min = Math.max(0, bytes.length - 22 - 65535);
    for (let i = bytes.length - 22; i >= min; i--) {
      if (dv.getUint32(i, true) === 0x06054b50) { eocd = i; break; }
    }
    if (eocd < 0) throw new Error("不是有效的 ZIP 文件");
    const count = dv.getUint16(eocd + 10, true);
    const cdSize = dv.getUint32(eocd + 12, true);
    const cdOff = dv.getUint32(eocd + 16, true);
    if (count === 0xffff || cdOff === 0xffffffff || cdSize === 0xffffffff) throw new Error("不支持 ZIP64 压缩包");
    const out = [];
    let p = cdOff;
    for (let i = 0; i < count; i++) {
      if (p + 46 > bytes.length || dv.getUint32(p, true) !== 0x02014b50) throw new Error("ZIP 中央目录损坏");
      const flags = dv.getUint16(p + 8, true);
      const method = dv.getUint16(p + 10, true);
      const compSize = dv.getUint32(p + 20, true);
      const nameLen = dv.getUint16(p + 28, true);
      const extraLen = dv.getUint16(p + 30, true);
      const commentLen = dv.getUint16(p + 32, true);
      const localOff = dv.getUint32(p + 42, true);
      const name = utf8Decode(bytes.subarray(p + 46, p + 46 + nameLen));
      p += 46 + nameLen + extraLen + commentLen;
      if (flags & 1) throw new Error("不支持加密的 ZIP 文件");
      if (localOff + 30 > bytes.length || dv.getUint32(localOff, true) !== 0x04034b50) throw new Error("ZIP 文件头损坏");
      const lName = dv.getUint16(localOff + 26, true);
      const lExtra = dv.getUint16(localOff + 28, true);
      const start = localOff + 30 + lName + lExtra;
      if (start + compSize > bytes.length) throw new Error("ZIP 数据不完整");
      const comp = bytes.subarray(start, start + compSize);
      let data;
      if (method === 0) data = comp.slice();
      else if (method === 8) data = await pipeBytes(comp, DecompressionStream, "deflate-raw");
      else throw new Error("不支持的 ZIP 压缩方式：" + method);
      out.push({ name, data });
    }
    return out;
  }

  function isZipBytes(bytes) {
    return bytes.length >= 4 && bytes[0] === 0x50 && bytes[1] === 0x4b && (bytes[2] === 3 || bytes[2] === 5 || bytes[2] === 7);
  }

  function entryFileName(entry, used) {
    let base;
    if (entry.kind === "slot") base = entry.slot ? "slot-" + String(entry.slot).padStart(3, "0") + (entry.autoTurn ? "-auto" : "") : "slot";
    else base = entry.kind === "stageAuto" ? "auto-stage" : entry.kind;
    let name = base, n = 2;
    while (used.has(name)) name = base + "-" + (n++);
    used.add(name);
    return "saves/" + name + ".json";
  }

  // 多存档打包为 ZIP（每个存档一个带信封的 JSON 文件 + manifest.json）
  function bundleZip(entries) {
    const used = new Set(), files = [];
    const manifest = { format: EXPORT_ZIP_FORMAT, version: 1, app: APP, exportedAt: new Date().toISOString(), saves: [] };
    for (const e of entries) {
      const file = entryFileName(e, used);
      files.push({ name: file, data: makeEnvelope(e) });
      manifest.saves.push({ file, kind: e.kind, slot: e.slot, time: e.time || "", stage: e.stage, label: e.label || "", autoTurn: !!e.autoTurn });
    }
    files.unshift({ name: "manifest.json", data: JSON.stringify(manifest, null, 2) });
    return zipStore(files);
  }

  async function parseZipBytes(bytes, source) {
    const entries = [], errors = [];
    const files = await zipExtract(bytes);
    let found = 0;
    for (const f of files) {
      if (!/\.json$/i.test(f.name) || /(^|\/)manifest\.json$/i.test(f.name)) continue;
      found++;
      const r = parseSaveText(utf8Decode(f.data), source + " · " + f.name);
      entries.push(...r.entries);
      errors.push(...r.errors);
    }
    if (!found) errors.push({ source, message: "ZIP 中没有存档文件" });
    return { entries, errors };
  }

  window.EKD5SaveIO = {
    EXPORT_FORMAT, EXPORT_ZIP_FORMAT,
    utf8Encode, utf8Decode, bytesToB64, b64ToBytes,
    wrapAuto, unwrapAuto, isAutoWrapper, toPlainSave,
    parseMeta, makeEnvelope, parseSaveText, parseZipBytes,
    isZipBytes, zipStore, zipExtract, bundleZip,
  };
})();
