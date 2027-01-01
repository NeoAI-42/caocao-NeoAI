// 主屏幕应用安装用 Service Worker。不缓存（始终最新，密码锁保持不变）
self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));
self.addEventListener("fetch", () => {});
