#!/usr/bin/env python3
"""用 Real-ESRGAN（spandrel 加载 .pth）把源图 1:1 放大为高清素材包。需要 torch + spandrel + Pillow + numpy。

用法:
  python3 scripts/hd/ai_upscale.py --src data/hd_src --out data/hd --model /path/RealESRGAN_x4plus.pth
阶段:
  图标 → 4x、8x（PNG，RGBA）；战斗地图 → 2x、4x（WebP，RGB；4x 为原生模型输出，2x 由 4x 缩小）
输出:
  <out>/manifest.json、<out>/icons/*.png、<out>/maps/*.webp
"""
import argparse, json, time
from pathlib import Path
import numpy as np
import torch
from PIL import Image
from spandrel import ModelLoader


def device_of(arg):
    if arg:
        return torch.device(arg)
    return torch.device('mps' if torch.backends.mps.is_available() else 'cpu')


def load_net(model_path, device):
    desc = ModelLoader().load_from_file(str(model_path))
    net = desc.model.eval().to(device)
    return net, desc.scale


def run_rgb(net, rgb, device):
    """rgb: HxWx3 uint8 → 4x HxWx3 uint8"""
    x = torch.from_numpy(rgb.astype(np.float32) / 255.0).permute(2, 0, 1)[None].to(device)
    with torch.no_grad():
        y = net(x)
    torch.mps.synchronize() if device.type == 'mps' else None
    y = (y[0].clamp(0, 1).permute(1, 2, 0).cpu().numpy() * 255.0 + 0.5).astype(np.uint8)
    return y


def run_tiled(net, rgb, device, tile=256, pad=16):
    """地图大图分块推理：每块向外扩 pad 像素预测后裁掉，拼接无接缝"""
    h, w = rgb.shape[:2]
    s = 4
    out = np.zeros((h * s, w * s, 3), dtype=np.uint8)
    nt = 0
    total = ((h + tile - 1) // tile) * ((w + tile - 1) // tile)
    t0 = time.time()
    for y0 in range(0, h, tile):
        for x0 in range(0, w, tile):
            y1, x1 = min(y0 + tile, h), min(x0 + tile, w)
            py0, px0, py1, px1 = max(0, y0 - pad), max(0, x0 - pad), min(h, y1 + pad), min(w, x1 + pad)
            pred = run_rgb(net, rgb[py0:py1, px0:px1], device)
            oy, ox = (y0 - py0) * s, (x0 - px0) * s
            out[y0 * s:y1 * s, x0 * s:x1 * s] = pred[oy:oy + (y1 - y0) * s, ox:ox + (x1 - x0) * s]
            nt += 1
            print(f'    tile {nt}/{total} {time.time() - t0:.1f}s', flush=True)
    return out


def extend_rgb(rgb, opaque, iters=8):
    """把透明区域的 RGB 用邻近不透明像素的颜色补满，避免放大时出现黑边"""
    out = rgb.copy()
    known = opaque.copy()
    for _ in range(iters):
        if known.all():
            break
        acc = np.zeros((*known.shape, 3), dtype=np.float32)
        cnt = np.zeros(known.shape, dtype=np.float32)
        for dy, dx in ((-1, 0), (1, 0), (0, -1), (0, 1)):
            kk = np.roll(known, (dy, dx), axis=(0, 1))
            cc = np.roll(out, (dy, dx), axis=(0, 1)).astype(np.float32)
            if dy == 1: kk[0, :] = False
            if dy == -1: kk[-1, :] = False
            if dx == 1: kk[:, 0] = False
            if dx == -1: kk[:, -1] = False
            cnt += kk
            acc += cc * kk[:, :, None]
        fill = (~known) & (cnt > 0)
        out[fill] = (acc[fill] / cnt[fill][:, None]).astype(np.uint8)
        known = known | fill
    return out


def process_icon(net, device, src_png, out_dir, stem, w, h):
    im = Image.open(src_png).convert('RGBA')
    a = np.asarray(im)
    rgb = a[:, :, :3]
    alpha = a[:, :, 3]
    opaque = alpha > 0
    filled = extend_rgb(rgb, opaque)
    x4 = run_rgb(net, filled, device)
    a4 = np.asarray(Image.fromarray(alpha, 'L').resize((w * 4, h * 4), Image.LANCZOS))
    out4 = np.dstack([x4, a4])
    Image.fromarray(out4, 'RGBA').save(out_dir / f'{stem}@4x.png', optimize=True)
    # 8x 档：第二遍模型得到 16x，再缩到 8x（细节多于直接插值，体积又不会翻到 16x）
    x16 = Image.fromarray(run_rgb(net, x4, device), 'RGB')
    x8 = np.asarray(x16.resize((w * 8, h * 8), Image.LANCZOS))
    a8 = np.asarray(Image.fromarray(alpha, 'L').resize((w * 8, h * 8), Image.LANCZOS))
    out8 = np.dstack([x8, a8])
    Image.fromarray(out8, 'RGBA').save(out_dir / f'{stem}@8x.png', optimize=True)
    return [(4, w * 4, h * 4, f'{out_dir.name}/{stem}@4x.png'), (8, w * 8, h * 8, f'{out_dir.name}/{stem}@8x.png')]


def process_map(net, device, src_png, out_dir, n, w, h, quality):
    im = Image.open(src_png).convert('RGB')
    rgb = np.asarray(im)
    x4 = run_tiled(net, rgb, device)
    im4 = Image.fromarray(x4, 'RGB')
    f4 = f'{out_dir.name}/battle_{n:02}@4x.webp'
    im4.save(out_dir.parent / f4, 'WEBP', quality=quality, method=4)
    im2 = im4.resize((w * 2, h * 2), Image.LANCZOS)
    f2 = f'{out_dir.name}/battle_{n:02}@2x.webp'
    im2.save(out_dir.parent / f2, 'WEBP', quality=quality, method=4)
    return [(2, w * 2, h * 2, f2), (4, w * 4, h * 4, f4)]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--src', default='data/hd_src')
    ap.add_argument('--out', default='data/hd')
    ap.add_argument('--model', required=True, help='Real-ESRGAN x4 模型 .pth')
    ap.add_argument('--only', default='all', choices=['all', 'icons', 'maps'])
    ap.add_argument('--device', default='')
    ap.add_argument('--webp-quality', type=int, default=90)
    ap.add_argument('--tile', type=int, default=256)
    ap.add_argument('--limit-icons', type=int, default=0, help='只处理前 N 个图标（调试用）')
    a = ap.parse_args()
    src, out = Path(a.src), Path(a.out)
    (out / 'icons').mkdir(parents=True, exist_ok=True)
    (out / 'maps').mkdir(parents=True, exist_ok=True)
    meta = json.loads((src / 'sources.json').read_text('utf-8'))['sources']
    device = device_of(a.device)
    net, scale = load_net(a.model, device)
    assert scale == 4, f'需要 x4 模型，实际 scale={scale}'
    print('device', device, 'scale', scale, flush=True)
    assets = {}
    if (out / 'manifest.json').exists():
        try:
            assets = json.loads((out / 'manifest.json').read_text('utf-8')).get('assets', {})
        except Exception:
            assets = {}
    done = 0
    icons = [s for s in meta if s['kind'] == 'icon' and s['group'] != 4]
    if a.only in ('all', 'icons'):
        for s in icons:
            if a.limit_icons and done >= a.limit_icons:
                break
            stem = f"icon_{s['group']}_{s['index']}"
            t = time.time()
            files = process_icon(net, device, src / s['file'], out / 'icons', stem, s['w'], s['h'])
            assets[s['key']] = {'w': s['w'], 'h': s['h'], 'files': [{'scale': sc, 'w': ww, 'h': hh, 'file': ff} for sc, ww, hh, ff in files]}
            done += 1
            print(f"[{done}/{len(icons)}] {s['key']} {time.time() - t:.1f}s", flush=True)
    if a.only in ('all', 'maps'):
        for s in meta:
            if s['kind'] != 'battle':
                continue
            t = time.time()
            files = process_map(net, device, src / s['file'], out / 'maps', s['map'], s['w'], s['h'], a.webp_quality)
            assets[s['key']] = {'w': s['w'], 'h': s['h'], 'files': [{'scale': sc, 'w': ww, 'h': hh, 'file': ff} for sc, ww, hh, ff in files]}
            print(f"[map] {s['key']} {time.time() - t:.1f}s", flush=True)
    manifest = {
        'version': 1,
        'generator': 'Real-ESRGAN x4plus (scripts/hd/ai_upscale.py)',
        'tiers': [
            {'id': 'sd', 'label': '标准', 'maxScale': 2},
            {'id': 'hd', 'label': '高清', 'maxScale': 4},
            {'id': 'uhd', 'label': '超清', 'maxScale': 8},
        ],
        'assets': assets,
    }
    (out / 'manifest.json').write_text(json.dumps(manifest, ensure_ascii=False, indent=1), 'utf-8')
    print('manifest →', out / 'manifest.json', 'assets', len(assets))


if __name__ == '__main__':
    main()
