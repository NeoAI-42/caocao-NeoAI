#!/usr/bin/env python3
"""本地静态服务器 + 存档同步 API（局域网）。
静态目录: web/；同步数据目录: sync-data/saves/<时间_应用_设备>/（meta.json + save.json）。
也可通过 scripts/dev.sh 启动（会先构建 WASM）。
"""
import json, os, re, sys, threading
from datetime import datetime
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlparse, parse_qs

ROOT = Path(__file__).resolve().parent.parent
WEB = ROOT / 'web'
SAVES = ROOT / 'sync-data' / 'saves'
MAX_BODY = 32 * 1024 * 1024
LOCK = threading.Lock()

def clean_part(value, fallback):
    s = re.sub(r'[^A-Za-z0-9._-]+', '-', str(value or '')).strip('-._')
    s = s[:40]
    return s or fallback

def save_count(data):
    slots = data.get('slots') if isinstance(data, dict) else None
    n = len(slots) if isinstance(slots, dict) else 0
    for k in ('auto', 'branch', 'carry'):
        if isinstance(data, dict) and data.get(k): n += 1
    return n

def list_saves():
    out = []
    if not SAVES.is_dir(): return out
    for d in SAVES.iterdir():
        if not d.is_dir(): continue
        try: meta = json.loads((d / 'meta.json').read_text('utf-8'))
        except Exception: continue
        meta['id'] = d.name
        out.append(meta)
    out.sort(key=lambda m: (m.get('time', ''), m.get('id', '')), reverse=True)
    return out

class Handler(SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=str(WEB), **kwargs)
    def log_message(self, fmt, *args):
        pass
    def send_json(self, code, obj):
        body = json.dumps(obj, ensure_ascii=False).encode('utf-8')
        self.send_response(code)
        self.send_header('Content-Type', 'application/json; charset=utf-8')
        self.send_header('Content-Length', str(len(body)))
        self.send_header('Cache-Control', 'no-store')
        self.end_headers()
        self.wfile.write(body)
    def do_GET(self):
        u = urlparse(self.path)
        if u.path == '/api/sync/list':
            return self.send_json(200, {'ok': True, 'saves': list_saves()})
        if u.path == '/api/sync/download':
            sid = (parse_qs(u.query).get('id') or [''])[0]
            if not re.fullmatch(r'[A-Za-z0-9._-]+', sid or ''):
                return self.send_json(400, {'ok': False, 'error': '无效的存档编号'})
            d = SAVES / sid
            try:
                meta = json.loads((d / 'meta.json').read_text('utf-8'))
                data = json.loads((d / 'save.json').read_text('utf-8'))
            except Exception:
                return self.send_json(404, {'ok': False, 'error': '服务器存档不存在'})
            meta['id'] = sid
            return self.send_json(200, {'ok': True, 'save': meta, 'data': data})
        return super().do_GET()
    def do_POST(self):
        u = urlparse(self.path)
        if u.path != '/api/sync/upload':
            return self.send_json(404, {'ok': False, 'error': '未知接口'})
        try:
            n = int(self.headers.get('Content-Length') or 0)
        except ValueError:
            n = 0
        if n <= 0 or n > MAX_BODY:
            return self.send_json(413, {'ok': False, 'error': '存档内容过大或为空'})
        try:
            payload = json.loads(self.rfile.read(n).decode('utf-8'))
            data = payload.get('data') if isinstance(payload, dict) else None
            if not isinstance(data, dict) or save_count(data) <= 0:
                return self.send_json(400, {'ok': False, 'error': '没有可上传的存档'})
            app = clean_part(payload.get('app') or data.get('app'), 'ekd5-remake')
            device = clean_part(payload.get('device') or data.get('device'), 'unknown')
            now = datetime.now().astimezone()
            base = f"{now.strftime('%Y%m%d-%H%M%S')}_{app}_{device}"
            SAVES.mkdir(parents=True, exist_ok=True)
            with LOCK:
                name = base; k = 2
                while (SAVES / name).exists():
                    name = f'{base}_{k}'; k += 1
                folder = SAVES / name
                folder.mkdir(parents=False, exist_ok=False)
                meta = {
                    'id': name,
                    'time': now.isoformat(timespec='seconds'),
                    'timeText': now.strftime('%Y-%m-%d %H:%M:%S'),
                    'app': app,
                    'version': str(payload.get('version') or data.get('version') or ''),
                    'device': device,
                    'note': str(payload.get('note') or 'manual'),
                    'userAgent': str(payload.get('userAgent') or data.get('userAgent') or '')[:300],
                    'saveCount': save_count(data),
                    'slots': sorted(int(k) for k in (data.get('slots') or {}).keys() if str(k).isdigit()),
                    'size': n,
                }
                (folder / 'meta.json').write_text(json.dumps(meta, ensure_ascii=False, indent=2), 'utf-8')
                (folder / 'save.json').write_text(json.dumps(data, ensure_ascii=False), 'utf-8')
            return self.send_json(200, {'ok': True, 'save': meta})
        except Exception as e:
            return self.send_json(500, {'ok': False, 'error': f'上传失败: {e}'})

def main():
    port = int(os.environ.get('PORT') or (sys.argv[1] if len(sys.argv) > 1 else 8080))
    host = os.environ.get('EKD5_BIND', '127.0.0.1')
    server = ThreadingHTTPServer((host, port), Handler)
    print(f'ekd5 server listening on http://{host}:{port} (static={WEB}, saves={SAVES})', flush=True)
    try: server.serve_forever()
    except KeyboardInterrupt: pass

if __name__ == '__main__': main()