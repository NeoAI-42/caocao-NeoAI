// 浏览器端素材包：IndexedDB 保存完整素材包（基础资料 + hd 高清素材），不改动服务器 data/。
// 加载素材包后所有素材只从本地素材包读取（完全取代内置素材）；卸载素材后全部素材不可用，可重新加载。
// 原生端走 Tauri 命令（见 shell/src-tauri/src/lib.rs），本文件只在浏览器端使用。
(function () {
  "use strict";
  const MAX_ENTRIES = 4000;
  const MAX_FILE_BYTES = 32 * 1024 * 1024;
  const MAX_TOTAL_BYTES = 512 * 1024 * 1024;
  const MAX_MANIFEST_BYTES = 4 * 1024 * 1024;
  const REQUIRED_FILES = ["DATA.E5", "FONT.E5", "FACE.E5", "IMSG.E5"];
  const DB_NAME = "ekd5-materials";
  const DB_VERSION = 1;
  const STORE_FILES = "files";
  const STORE_META = "meta";
  const META_KEY = "state";
  const config = { dataPrefix: "data/", versionQuery: "" };
  let dbPromise = null;
  let metaLoaded = false;
  let metaCache = null;

  function configure(o) {
    if (!o) return;
    if (typeof o.dataPrefix === "string") config.dataPrefix = o.dataPrefix;
    if (typeof o.versionQuery === "string") config.versionQuery = o.versionQuery;
  }

  function errMsg(e) { return e && e.message ? e.message : String(e); }
  function tick() { return new Promise((resolve) => setTimeout(resolve, 0)); }
  function emit(cb, p) { try { if (cb) cb(p); } catch (_) {} }
  function fmtMb(n) { return (n / 1048576).toFixed(1) + " MB"; }

  function openDb() {
    if (dbPromise) return dbPromise;
    dbPromise = new Promise((resolve, reject) => {
      if (!window.indexedDB) { reject(new Error("当前浏览器不支持本地素材存储（IndexedDB）")); return; }
      const req = indexedDB.open(DB_NAME, DB_VERSION);
      req.onupgradeneeded = () => {
        const db = req.result;
        if (!db.objectStoreNames.contains(STORE_FILES)) db.createObjectStore(STORE_FILES);
        if (!db.objectStoreNames.contains(STORE_META)) db.createObjectStore(STORE_META);
      };
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error || new Error("无法打开本地素材数据库"));
      req.onblocked = () => reject(new Error("本地素材数据库被占用，请关闭其他页面后重试"));
    }).catch((e) => { dbPromise = null; throw e; });
    return dbPromise;
  }
  function reqPromise(req) {
    return new Promise((resolve, reject) => {
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error || new Error("本地素材数据库操作失败"));
    });
  }
  function txDone(tx) {
    return new Promise((resolve, reject) => {
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error || new Error("本地素材数据库事务失败"));
      tx.onabort = () => reject(tx.error || new Error("本地素材数据库事务已中止"));
    });
  }
  async function getMeta() {
    if (metaLoaded) return metaCache;
    const db = await openDb();
    const meta = await reqPromise(db.transaction(STORE_META, "readonly").objectStore(STORE_META).get(META_KEY));
    metaCache = meta || null;
    metaLoaded = true;
    return metaCache;
  }
  async function setMeta(meta) {
    const db = await openDb();
    const tx = db.transaction(STORE_META, "readwrite");
    tx.objectStore(STORE_META).put(meta, META_KEY);
    await txDone(tx);
    metaCache = meta;
    metaLoaded = true;
  }

  // 压缩包条目路径校验：拒绝绝对路径/上跳/空字节，隐藏文件与 __MACOSX 静默忽略。
  function normalizeZipPath(raw) {
    if (!raw || raw.indexOf("\0") >= 0) throw new Error("素材包包含非法路径");
    const s = raw.replace(/\\/g, "/");
    if (s.startsWith("/") || /^[A-Za-z]:/.test(s)) throw new Error("素材包包含非法路径：" + raw);
    const parts = [];
    for (const part of s.split("/")) {
      if (part === "" || part === ".") continue;
      if (part === "..") throw new Error("素材包包含非法路径：" + raw);
      parts.push(part);
    }
    if (!parts.length) return null;
    for (const part of parts) {
      if (part.startsWith(".") || part.toLowerCase() === "__macosx") return null;
    }
    return parts.join("/");
  }

  function parseZipEntries(buf) {
    const dv = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
    let eocd = -1;
    const min = Math.max(0, buf.length - 65557);
    for (let i = buf.length - 22; i >= min; i--) {
      if (dv.getUint32(i, true) === 0x06054b50) { eocd = i; break; }
    }
    if (eocd < 0) throw new Error("不是有效的 zip 素材包");
    const count = dv.getUint16(eocd + 10, true);
    const cdSize = dv.getUint32(eocd + 12, true);
    const cdOff = dv.getUint32(eocd + 16, true);
    if (count === 0xffff || cdSize === 0xffffffff || cdOff === 0xffffffff) throw new Error("暂不支持 ZIP64 素材包");
    if (count === 0) throw new Error("素材包是空的");
    if (count > MAX_ENTRIES) throw new Error("素材包条目过多（最多 " + MAX_ENTRIES + " 个文件）");
    if (cdOff > buf.length || cdSize > buf.length - cdOff) throw new Error("压缩包目录损坏");
    const entries = [];
    const seen = new Set();
    let p = cdOff;
    let totalDeclared = 0;
    const decoder = new TextDecoder("utf-8");
    for (let i = 0; i < count; i++) {
      if (p + 46 > buf.length || dv.getUint32(p, true) !== 0x02014b50) throw new Error("压缩包目录损坏");
      const flags = dv.getUint16(p + 8, true);
      const method = dv.getUint16(p + 10, true);
      const compSize = dv.getUint32(p + 20, true);
      const uncompSize = dv.getUint32(p + 24, true);
      const nlen = dv.getUint16(p + 28, true);
      const elen = dv.getUint16(p + 30, true);
      const clen = dv.getUint16(p + 32, true);
      const extAttr = dv.getUint32(p + 38, true);
      const localOffset = dv.getUint32(p + 42, true);
      if (p + 46 + nlen + elen + clen > buf.length) throw new Error("压缩包目录损坏");
      if (flags & 1) throw new Error("素材包已加密，浏览器版仅支持未加密的 .zip");
      const rawName = decoder.decode(buf.subarray(p + 46, p + 46 + nlen));
      if (compSize === 0xffffffff || uncompSize === 0xffffffff || localOffset === 0xffffffff) throw new Error("暂不支持 ZIP64 素材包");
      if (((extAttr >>> 16) & 0xf000) === 0xa000) throw new Error("素材包内不允许符号链接");
      const isDir = /[\\/]$/.test(rawName);
      const clean = normalizeZipPath(rawName);
      if (clean) {
        if (!isDir) {
          const key = clean.toLowerCase();
          if (seen.has(key)) throw new Error("压缩包内存在重名文件（忽略大小写）：" + clean);
          seen.add(key);
          if (uncompSize > MAX_FILE_BYTES) throw new Error("素材文件过大：" + clean);
          totalDeclared += uncompSize;
          if (totalDeclared > MAX_TOTAL_BYTES) throw new Error("素材包解压后大小超出限制");
          entries.push({ name: clean, method, compSize, uncompSize, localOffset });
        }
      }
      p += 46 + nlen + elen + clen;
    }
    return entries;
  }

  function safeRelImagePath(rel) {
    if (typeof rel !== "string" || !rel || rel.length > 160) return false;
    if (rel.startsWith("/") || rel.includes("\\")) return false;
    const parts = rel.split("/");
    for (let i = 0; i < parts.length; i++) {
      const part = parts[i];
      if (!part || part === "." || part === ".." || part.startsWith(".")) return false;
      if (i + 1 === parts.length) {
        const dot = part.lastIndexOf(".");
        if (dot <= 0) return false;
        const stem = part.slice(0, dot), ext = part.slice(dot + 1).toLowerCase();
        if (!/^[A-Za-z0-9_-]+$/.test(stem)) return false;
        if (ext !== "webp" && ext !== "png" && ext !== "jpg" && ext !== "jpeg") return false;
      } else if (!/^[A-Za-z0-9_-]+$/.test(part)) return false;
    }
    return true;
  }
  function isFaceRel(rel) {
    if (typeof rel !== "string") return false;
    let file = rel;
    if (file.startsWith("ai/face/")) file = file.slice(8);
    else if (file.startsWith("face/")) file = file.slice(5);
    else return false;
    const dot = file.indexOf(".");
    if (dot <= 0) return false;
    const id = file.slice(0, dot), ext = file.slice(dot + 1).toLowerCase();
    if (!/^[0-9]{1,3}$/.test(id)) return false;
    if (!(parseInt(id, 10) < 228)) return false;
    return ext === "webp" || ext === "png" || ext === "jpg" || ext === "jpeg";
  }
  function countManifestFaces(json) {
    if (!json || typeof json !== "object" || json.version !== 1) return 0;
    const assets = json.assets;
    if (!assets || typeof assets !== "object" || Array.isArray(assets)) return 0;
    let n = 0;
    for (const key of Object.keys(assets)) {
      const m = /^face\/([0-9]{1,3})$/.exec(key);
      if (!m || parseInt(m[1], 10) >= 228) continue;
      const entry = assets[key];
      const files = entry && entry.files;
      if (!entry || entry.w !== 64 || entry.h !== 80 || !Array.isArray(files) || !files.length) continue;
      const first = files[0] && files[0].file;
      if (isFaceRel(first)) n++;
    }
    return n;
  }

  function validateManifest(json) {
    if (!json || typeof json !== "object" || Array.isArray(json)) throw new Error("hd/manifest.json 格式无效");
    if (json.version !== 1) throw new Error("不支持的素材清单版本：" + json.version + "（需要 version=1）");
    const assets = json.assets;
    if (!assets || typeof assets !== "object" || Array.isArray(assets)) throw new Error("素材清单缺少 assets");
    let faceCount = 0;
    const refs = [];
    const seenRefs = new Set();
    const addRef = (rel) => { if (!seenRefs.has(rel)) { seenRefs.add(rel); refs.push(rel); } };
    for (const key of Object.keys(assets)) {
      const entry = assets[key];
      if (!entry || typeof entry !== "object" || Array.isArray(entry)) throw new Error("素材清单项无效：" + key);
      const files = entry.files;
      if (!Array.isArray(files) || !files.length) throw new Error("素材清单项缺少 files：" + key);
      const faceKey = key.startsWith("face/");
      let isFace = false;
      if (faceKey) {
        const m = /^face\/([0-9]{1,3})$/.exec(key);
        if (!m || parseInt(m[1], 10) >= 228) throw new Error("素材清单头像编号无效：" + key);
        if (entry.w !== 64 || entry.h !== 80) throw new Error("头像素材声明尺寸无效：" + key + "（应为 64×80）");
        isFace = true;
      }
      let firstFaceFile = null;
      for (let i = 0; i < files.length; i++) {
        const f = files[i];
        const rel = f && typeof f === "object" ? f.file : null;
        if (!safeRelImagePath(rel)) throw new Error("素材清单包含非法文件路径：" + String(rel) + "（" + key + "）");
        if (isFace && !isFaceRel(rel)) throw new Error("头像文件路径无效：" + rel + "（应为 ai/face/编号.webp 等）");
        if (isFace && i === 0) firstFaceFile = rel;
        addRef(rel);
      }
      if (isFace) {
        if (!firstFaceFile) throw new Error("头像素材缺少文件：" + key);
        faceCount++;
      }
    }
    if (!faceCount) throw new Error("素材包不包含任何头像素材（face/*）");
    return { faceCount, refs };
  }

  async function inflateRaw(comp, expected, maxBytes, onProgress) {
    if (typeof DecompressionStream !== "function") throw new Error("当前浏览器不支持解压 zip 素材包，请升级浏览器");
    const stream = new Blob([comp]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
    const reader = stream.getReader();
    const chunks = [];
    let total = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      total += value.length;
      if (total > expected || total > maxBytes) { try { await reader.cancel(); } catch (_) {} throw new Error("素材包文件大小异常"); }
      chunks.push(value);
      if (onProgress) onProgress(total);
    }
    if (total !== expected) throw new Error("素材包文件大小异常");
    const out = new Uint8Array(total);
    let off = 0;
    for (const c of chunks) { out.set(c, off); off += c.length; }
    return out;
  }
  async function extractEntry(buf, entry, maxBytes, onProgress) {
    const dv = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
    const off = entry.localOffset;
    if (off + 30 > buf.length || dv.getUint32(off, true) !== 0x04034b50) throw new Error("压缩包文件头损坏：" + entry.name);
    const nlen = dv.getUint16(off + 26, true), elen = dv.getUint16(off + 28, true);
    const start = off + 30 + nlen + elen;
    if (start + entry.compSize > buf.length) throw new Error("压缩包数据损坏：" + entry.name);
    if (entry.uncompSize > maxBytes) throw new Error("素材文件过大：" + entry.name);
    const comp = buf.subarray(start, start + entry.compSize);
    if (entry.method === 0) {
      if (entry.compSize !== entry.uncompSize) throw new Error("压缩包文件大小异常：" + entry.name);
      const out = buf.slice(start, start + entry.compSize);
      if (onProgress) onProgress(out.length);
      return out;
    }
    if (entry.method === 8) {
      return inflateRaw(comp, entry.uncompSize, maxBytes, onProgress);
    }
    throw new Error("不支持的 zip 压缩方式：" + entry.method + "（" + entry.name + "）");
  }

  // 在压缩包内查找包含全部必需资料的素材目录（返回带结尾 / 的前缀，平铺时为空串）。
  function findDataPrefix(entries) {
    const reqSets = new Map();
    for (const e of entries) {
      for (const name of REQUIRED_FILES) {
        if (e.name !== name && !e.name.endsWith("/" + name)) continue;
        const prefix = e.name.slice(0, e.name.length - name.length);
        if (!reqSets.has(prefix)) reqSets.set(prefix, new Set());
        reqSets.get(prefix).add(name);
      }
    }
    const complete = [];
    for (const [prefix, set] of reqSets) if (set.size === REQUIRED_FILES.length) complete.push(prefix);
    if (!complete.length) throw new Error("素材包缺少完整的游戏素材（需要 DATA.E5、FONT.E5、FACE.E5、IMSG.E5）");
    if (complete.length > 1) throw new Error("素材包里存在多个素材目录，请只保留一份素材");
    return complete[0];
  }

  async function parseMaterialZip(buf, onProgress) {
    emit(onProgress, { stage: "extracting", done: 0, total: 0, count: 0 });
    await tick();
    const entries = parseZipEntries(buf);
    const prefix = findDataPrefix(entries);
    const dataEntries = new Map();
    for (const e of entries) {
      if (!e.name.startsWith(prefix)) continue;
      const rel = e.name.slice(prefix.length);
      if (rel) dataEntries.set(rel, e);
    }
    let direct = 0;
    for (const rel of dataEntries.keys()) if (rel.indexOf("/") < 0) direct++;
    if (direct < 20) throw new Error("素材文件过少（" + direct + " 个），可能不是完整的素材包");
    let faceCount = 0;
    let hasHd = false;
    for (const rel of dataEntries.keys()) {
      if (rel === "hd" || rel.startsWith("hd/")) { hasHd = true; break; }
    }
    if (hasHd) {
      const manifestEntry = dataEntries.get("hd/manifest.json");
      if (!manifestEntry) throw new Error("素材包包含 hd 目录但缺少 hd/manifest.json");
      if (manifestEntry.uncompSize > MAX_MANIFEST_BYTES) throw new Error("hd/manifest.json 过大");
      const manifestBytes = await extractEntry(buf, manifestEntry, MAX_MANIFEST_BYTES);
      let text;
      try { text = new TextDecoder("utf-8", { fatal: true }).decode(manifestBytes); }
      catch (_) { throw new Error("hd/manifest.json 不是有效的 UTF-8 文本"); }
      let json;
      try { json = JSON.parse(text); } catch (e) { throw new Error("hd/manifest.json 不是有效的 JSON：" + errMsg(e)); }
      const info = validateManifest(json);
      faceCount = info.faceCount;
      for (const key of Object.keys(json.assets)) {
        if (!key.startsWith("face/")) continue;
        const rel = json.assets[key].files[0].file;
        if (!dataEntries.has("hd/" + rel)) throw new Error("素材包缺少清单引用的头像文件：" + rel);
      }
    }
    let total = 0;
    for (const e of dataEntries.values()) {
      if (e.uncompSize > MAX_FILE_BYTES) throw new Error("素材文件过大：" + e.name);
      total += e.uncompSize;
      if (total > MAX_TOTAL_BYTES) throw new Error("素材包解压后大小超出限制");
    }
    emit(onProgress, { stage: "validating", done: 0, total: 0, count: 0 });
    await tick();
    const files = new Map();
    let done = 0;
    let count = 0;
    let lastYield = Date.now();
    emit(onProgress, { stage: "extracting", done, total, count });
    for (const [rel, e] of dataEntries) {
      const baseDone = done;
      const bytes = await extractEntry(buf, e, MAX_FILE_BYTES, (partial) => {
        emit(onProgress, { stage: "extracting", done: baseDone + partial, total, count });
      });
      files.set(rel, bytes);
      done += bytes.length;
      count++;
      emit(onProgress, { stage: "extracting", done, total, count });
      if (Date.now() - lastYield >= 25) { lastYield = Date.now(); await tick(); }
    }
    return { files, faceCount, bytes: total, fileCount: files.size };
  }

  async function readFileBytes(file, onProgress) {
    if (file.size > MAX_TOTAL_BYTES) throw new Error("素材包过大（上限 " + fmtMb(MAX_TOTAL_BYTES) + "）");
    emit(onProgress, { stage: "copying", done: 0, total: file.size, count: 0 });
    if (!file.stream) {
      const buf = new Uint8Array(await file.arrayBuffer());
      emit(onProgress, { stage: "copying", done: buf.length, total: file.size || buf.length, count: 0 });
      return buf;
    }
    const reader = file.stream().getReader();
    const chunks = [];
    let done = 0, lastReport = 0, lastYield = Date.now();
    for (;;) {
      const { done: end, value } = await reader.read();
      if (end) break;
      chunks.push(value);
      done += value.length;
      if (done - lastReport >= 128 * 1024 || done === file.size) {
        lastReport = done;
        emit(onProgress, { stage: "copying", done, total: file.size, count: 0 });
        if (Date.now() - lastYield >= 25) { lastYield = Date.now(); await tick(); }
      }
    }
    const out = new Uint8Array(done);
    let off = 0;
    for (const c of chunks) { out.set(c, off); off += c.length; }
    emit(onProgress, { stage: "copying", done, total: done, count: 0 });
    return out;
  }

  function pickZipFile() {
    return new Promise((resolve) => {
      const input = document.createElement("input");
      input.type = "file";
      input.accept = ".zip,application/zip";
      input.style.cssText = "position:fixed;left:-9999px;top:0;width:1px;height:1px;opacity:0";
      document.body.appendChild(input);
      let done = false, blurred = false;
      const finish = () => {
        if (done) return;
        done = true;
        window.removeEventListener("blur", onBlur);
        window.removeEventListener("focus", onFocus);
        const f = (input.files && input.files[0]) || null;
        input.remove();
        resolve(f);
      };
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

  async function deleteKeysBatched(db, keys, onBatch) {
    for (let i = 0; i < keys.length; i += 32) {
      const batch = keys.slice(i, i + 32);
      const tx = db.transaction(STORE_FILES, "readwrite");
      const store = tx.objectStore(STORE_FILES);
      for (const k of batch) store.delete(k);
      await txDone(tx);
      if (onBatch) onBatch(batch.length);
    }
  }

  async function writeOverlay(parsed, onProgress) {
    const db = await openDb();
    const oldMeta = await getMeta();
    const gen = "g" + Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
    const items = [];
    for (const [rel, bytes] of parsed.files) items.push({ name: rel, bytes });
    const totalBytes = parsed.bytes;
    const writtenKeys = [];
    emit(onProgress, { stage: "installing", done: 0, total: totalBytes, count: 0 });
    let done = 0, count = 0;
    try {
      for (let i = 0; i < items.length;) {
        const batch = [];
        let batchBytes = 0;
        while (i < items.length && batch.length < 16 && batchBytes < 8 * 1024 * 1024) {
          batch.push(items[i]);
          batchBytes += items[i].bytes.length;
          i++;
        }
        const tx = db.transaction(STORE_FILES, "readwrite");
        const store = tx.objectStore(STORE_FILES);
        for (const it of batch) {
          const key = gen + "/" + it.name;
          store.put(it.bytes, key);
          writtenKeys.push(key);
        }
        await txDone(tx);
        done += batchBytes;
        count += batch.length;
        emit(onProgress, { stage: "installing", done, total: totalBytes, count });
        await tick();
      }
      const meta = { gen, kind: "full", uninstalled: false, files: items.length, faces: parsed.faceCount, bytes: totalBytes, installedAt: Date.now() };
      await setMeta(meta);
    } catch (e) {
      try { await deleteKeysBatched(db, writtenKeys); } catch (_) {}
      throw e;
    }
    // 清理旧素材与孤儿记录（失败不影响当前素材）
    try {
      const allKeys = await reqPromise(db.transaction(STORE_FILES, "readonly").objectStore(STORE_FILES).getAllKeys());
      const stale = (allKeys || []).filter((k) => typeof k === "string" && !k.startsWith(gen + "/"));
      if (stale.length) {
        emit(onProgress, { stage: "cleaning", done: 0, total: stale.length, count: 0 });
        let removed = 0;
        await deleteKeysBatched(db, stale, (n) => {
          removed += n;
          emit(onProgress, { stage: "cleaning", done: removed, total: stale.length, count: removed });
        });
      }
    } catch (_) {}
    emit(onProgress, { stage: "done", done: totalBytes, total: totalBytes, count: items.length });
    return { count: items.length, bytes: totalBytes };
  }

  async function install(onProgress) {
    let file;
    try { file = await pickZipFile(); } catch (e) { return { ok: false, cancelled: false, count: 0, bytes: 0, message: errMsg(e) }; }
    if (!file) return { ok: false, cancelled: true, count: 0, bytes: 0, message: null };
    try {
      const buf = await readFileBytes(file, onProgress);
      const parsed = await parseMaterialZip(buf, onProgress);
      const wrote = await writeOverlay(parsed, onProgress);
      return { ok: true, cancelled: false, count: wrote.count, bytes: wrote.bytes, faceCount: parsed.faceCount, message: null };
    } catch (e) {
      return { ok: false, cancelled: false, count: 0, bytes: 0, message: errMsg(e) };
    }
  }

  async function uninstall(onProgress) {
    try {
      const db = await openDb();
      const meta = await getMeta();
      const keys = await reqPromise(db.transaction(STORE_FILES, "readonly").objectStore(STORE_FILES).getAllKeys());
      const total = keys ? keys.length : 0;
      const bytes = meta && meta.kind === "full" ? Number(meta.bytes) || 0 : 0;
      emit(onProgress, { stage: "removing", done: 0, total: bytes, count: 0 });
      await tick();
      const newMeta = { gen: null, uninstalled: true, files: 0, faces: 0, bytes: 0, installedAt: 0 };
      await setMeta(newMeta);
      let removed = 0;
      try {
        if (keys && keys.length) {
          await deleteKeysBatched(db, keys, (n) => {
            removed += n;
            emit(onProgress, {
              stage: "removing",
              done: bytes > 0 && total > 0 ? Math.min(bytes, Math.round(bytes * removed / total)) : 0,
              total: bytes,
              count: removed,
            });
          });
        }
      } catch (_) {}
      emit(onProgress, { stage: "done", done: bytes, total: bytes, count: total });
      return { ok: true, cancelled: false, count: total, bytes, message: null };
    } catch (e) {
      return { ok: false, cancelled: false, count: 0, bytes: 0, message: errMsg(e) };
    }
  }

  // 读取任意素材：返回 null 表示回退到服务器内置 data/；unavailable 表示素材包中不存在或已卸载。
  async function readAsset(name) {
    let meta;
    try { meta = await getMeta(); } catch (_) { return null; }
    if (meta && meta.gen) {
      const legacy = meta.kind !== "full";
      if (legacy && !(name === "hd" || name.startsWith("hd/"))) return null;
      try {
        const db = await openDb();
        const val = await reqPromise(db.transaction(STORE_FILES, "readonly").objectStore(STORE_FILES).get(meta.gen + "/" + name));
        if (!val) return { unavailable: true };
        return { bytes: val instanceof Uint8Array ? val : new Uint8Array(val) };
      } catch (_) {
        return { unavailable: true };
      }
    }
    if (meta && meta.uninstalled) return { unavailable: true };
    return null;
  }

  async function status() {
    let meta;
    try { meta = await getMeta(); } catch (e) { return { loaded: false, files: 0, faces: 0, source: "none", message: errMsg(e) }; }
    if (meta && meta.gen) {
      if (meta.kind === "full") return { loaded: true, files: Number(meta.files) || 0, faces: Number(meta.faces) || 0, source: "overlay" };
      return { loaded: true, files: 0, faces: Number(meta.count) || 0, source: "overlay" };
    }
    if (meta && meta.uninstalled) return { loaded: false, files: 0, faces: 0, source: "uninstalled" };
    const missing = [];
    for (const name of REQUIRED_FILES) {
      try {
        const res = await fetch(config.dataPrefix + name + config.versionQuery, { cache: "no-store" });
        if (!res.ok) missing.push(name);
      } catch (_) { missing.push(name); }
    }
    if (missing.length) return { loaded: false, files: 0, faces: 0, source: "none", message: "缺少 " + missing.join("、") };
    let faces = 0;
    try {
      const res = await fetch(config.dataPrefix + "hd/manifest.json" + config.versionQuery, { cache: "no-store" });
      if (res.ok) faces = countManifestFaces(await res.json());
    } catch (_) {}
    return { loaded: true, files: 0, faces, source: "base" };
  }

  window.Ekd5Materials = { configure, install, uninstall, readAsset, status };
})();
