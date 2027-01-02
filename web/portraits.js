// 只处理引擎请求的资源。解码画布仅用于读取单个文件的原始 RGBA。
// 返回的 request() 另外带 pending() / whenIdle()：调用方可在高清头像加载完成前先不展示原版回退帧，
// 避免先出现低清旧头像、再跳到高清头像的闪烁。
window.loadPortraits = function (host, wasm) {
  let manifest;
  let busy = false;
  let active;
  let suspended = false;
  const queue = [];
  const interrupted = new Set();
  const idleWaiters = [];

  async function catalog(signal) {
    const bytes = await host.readAsset("hd/manifest.json", signal);
    const data = JSON.parse(new TextDecoder().decode(bytes));
    return data.version === 1 ? data.assets : {};
  }

  async function decode(file, signal) {
    const blob = new Blob([await host.readAsset("hd/" + file, signal)]);
    let image;
    if (window.createImageBitmap) {
      try { image = await createImageBitmap(blob); } catch (_) {}
    }
    if (!image) {
      const url = URL.createObjectURL(blob);
      try {
        image = new Image();
        image.src = url;
        await image.decode();
      } finally {
        URL.revokeObjectURL(url);
      }
    }
    const { width, height } = image;
    try {
      if (width < 64 || width > 1024 || width % 64 || height !== width / 64 * 80) {
        throw new Error("头像尺寸无效");
      }
      const canvas = document.createElement("canvas");
      canvas.width = width;
      canvas.height = height;
      const ctx = canvas.getContext("2d", { willReadFrequently: true });
      ctx.drawImage(image, 0, 0);
      return ctx.getImageData(0, 0, width, height);
    } finally {
      image.close?.();
    }
  }

  function settle() {
    if (busy || queue.length) return;
    while (idleWaiters.length) idleWaiters.shift()();
  }

  async function pump() {
    if (busy || !queue.length || suspended || document.hidden) return;
    busy = true;
    try {
      while (queue.length && !suspended && !document.hidden) {
        const id = queue.shift();
        active = new AbortController();
        const { signal } = active;
        try {
          if (manifest === undefined) manifest = await catalog(signal);
          if (!manifest) {
            interrupted.add(id);
            continue;
          }
          const entry = manifest["face/" + id];
          const file = entry?.files?.[0]?.file;
          if (entry?.w !== 64 || entry?.h !== 80 || typeof file !== "string" ||
              !/^(?:[a-z0-9_-]+\/)*[a-z0-9_-]+\.(?:webp|png|jpe?g)$/i.test(file)) continue;
          const { data, width, height } = await decode(file, signal);
          const ptr = wasm.alloc(data.length);
          new Uint8Array(wasm.memory.buffer, ptr, data.length).set(data);
          wasm.provide_portrait(id, width, height, ptr, data.length);
        } catch (_) {
          // 系统挂起时可能中断解码。恢复时只重试未成功的资源。
          if (signal.aborted) queue.unshift(id);
          else {
            if (manifest === undefined) manifest = null;
            interrupted.add(id);
          }
        } finally {
          active = null;
        }
      }
    } finally {
      busy = false;
      settle();
    }
  }

  function resume() {
    if (document.hidden) return;
    suspended = false;
    if (manifest === null) manifest = undefined;
    queue.push(...interrupted);
    interrupted.clear();
    pump();
    settle();
  }
  // 页面恢复可能早于旧请求的失败回调，取消信号保证该头像重新排队。
  const suspend = () => {
    suspended = true;
    active?.abort();
  };
  document.addEventListener("visibilitychange", () => document.hidden ? suspend() : resume());
  window.addEventListener("pagehide", suspend);
  window.addEventListener("pageshow", resume);
  function request() {
    const ptr = wasm.take_portrait_requests();
    const count = wasm.out_len() / 2;
    if (!count) return request;
    queue.push(...new Uint16Array(wasm.memory.buffer, ptr, count));
    pump();
    return request;
  }
  request.pending = () => busy || queue.length > 0;
  request.whenIdle = () => new Promise((resolve) => {
    if (!busy && !queue.length) resolve();
    else idleWaiters.push(resolve);
  });
  return request;
};
