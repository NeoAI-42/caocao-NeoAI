#!/usr/bin/env python3
"""把其他 AI 按 export_for_ai.py 的参考图重绘出的图片收回来，校验/拼帧并登记到高清 manifest。

用法:
  python3 scripts/hd/import_ai_hd.py --catalog data/hd_ai_src/catalog.json --in <AI输出目录> --hd data/hd

支持两种 AI 重绘产物（按输出尺寸自动识别）：
  - 高清型（mode=hd）：输出像素 = 逻辑尺寸 × N（N>1，如 4x/8x）
  - 原样型（mode=same）：输出像素 = 逻辑尺寸 × 1（与素材同尺寸，不放大，走原版渲染，不增加渲染负担）

支持两种回传布局（与导出目录同名）：
  <in>/images/<key>.png|webp|jpg    整张图（宽高为逻辑尺寸的整数/统一倍率）
  <in>/frames/<key>/00.png ...      多帧帧带的逐帧图（同倍率，按 00..NN 顺序；会自动纵向拼成整条帧带）
只处理 catalog 中存在的键；没有输出文件的键保持原样。
"""
import argparse, json, shutil, sys
from pathlib import Path
import numpy as np
from PIL import Image

EXTS = ['png', 'webp', 'jpg', 'jpeg']

def find_full(base, key):
    cands = []
    for pre in ('', 'images/'):
        for ext in EXTS:
            p = base / f'{pre}{key}.{ext}'
            if p.is_file(): cands.append(p)
    return cands

def find_frames(base, key):
    d = base / 'frames' / key
    if not d.is_dir(): return []
    out = []
    for p in sorted(d.iterdir()):
        if p.is_file() and p.suffix.lower().lstrip('.') in EXTS:
            out.append(p)
    return out

def load_rgba(path):
    with Image.open(path) as im:
        return im.convert('RGBA')

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--catalog', default='data/hd_ai_src/catalog.json')
    ap.add_argument('--in', dest='indir', default='data/hd_ai_out')
    ap.add_argument('--hd', default='data/hd')
    ap.add_argument('--only', default='')
    ap.add_argument('--keys', default='', help='只处理这些素材键（逗号分隔）；默认全部')
    ap.add_argument('--dry-run', action='store_true')
    a = ap.parse_args()
    cat_path, indir, hd = Path(a.catalog), Path(a.indir), Path(a.hd)
    cat = json.loads(cat_path.read_text('utf-8'))
    assets = cat.get('assets', {})
    only = {x.strip() for x in a.only.split(',') if x.strip()}
    keys = {x.strip() for x in a.keys.split(',') if x.strip()}
    hd.mkdir(parents=True, exist_ok=True)
    man_path = hd / 'manifest.json'
    man = json.loads(man_path.read_text('utf-8')) if man_path.exists() else {
        'version': 1,
        'tiers': [{'id': 'sd', 'label': '标准', 'maxScale': 2}, {'id': 'hd', 'label': '高清', 'maxScale': 4}, {'id': 'uhd', 'label': '超清', 'maxScale': 8}],
        'assets': {},
    }
    man.setdefault('assets', {})
    updated, skipped, errors = 0, 0, []
    same_n = hd_n = 0
    for key, rec in assets.items():
        if only and rec.get('kind') not in only and key.split('/')[0] not in only: continue
        if keys and key not in keys: continue
        w, h = int(rec['w']), int(rec['h'])
        frames = int(rec.get('frames', 1) or 1)
        fw, fh = int(rec.get('frame_w', w)), int(rec.get('frame_h', h))
        fulls = find_full(indir, key)
        frames_files = find_frames(indir, key) if frames > 1 else []
        if not fulls and not frames_files:
            skipped += 1; continue
        try:
            out_img = None; scale = None; ext = None
            if frames_files and not fulls:
                if len(frames_files) != frames:
                    raise ValueError(f'帧数不符: 需要 {frames}，找到 {len(frames_files)}')
                imgs = [load_rgba(p) for p in frames_files]
                sw, sh = imgs[0].size
                for k, im in enumerate(imgs):
                    if im.size != (sw, sh): raise ValueError(f'第 {k} 帧尺寸不一致: {im.size} vs {(sw, sh)}')
                scale = sw / fw
                if abs(sh - fh * scale) > max(1.0, 0.01 * fh * scale): raise ValueError(f'帧宽高比不符: {sw}x{sh} vs {fw}x{fh}')
                arr = np.concatenate([np.array(im) for im in imgs], axis=0)
                out_img = Image.fromarray(arr, 'RGBA'); ext = 'png'
            else:
                p = fulls[0]
                im = load_rgba(p)
                iw, ih = im.size
                scale = iw / w
                if scale <= 0 or abs(ih - h * scale) > max(1.0, 0.01 * h * scale):
                    raise ValueError(f'尺寸比例不符: {iw}x{ih} vs 逻辑 {w}x{h}')
                out_img = im; ext = p.suffix.lower().lstrip('.')
                if ext == 'jpeg': ext = 'jpg'
            if scale < 1:
                raise ValueError(f'输出比原图小({scale:.2f}x)，不适合作为高清素材')
            iw2, ih2 = out_img.size
            mode = 'same' if abs(scale - 1.0) <= 1e-6 else 'hd'
            if mode == 'same' and (iw2 != w or ih2 != h):
                raise ValueError(f'原样型输出尺寸须等于逻辑尺寸 {w}x{h}，实际 {iw2}x{ih2}')
            rel = f'ai/{key}.{ext}'
            dest = hd / rel
            if not a.dry_run:
                dest.parent.mkdir(parents=True, exist_ok=True)
                if ext == 'png':
                    out_img.save(dest, 'PNG', compress_level=6)
                elif ext == 'webp':
                    out_img.save(dest, 'WEBP', lossless=True, method=4)
                else:
                    if out_img.getchannel('A').getextrema()[0] < 255:
                        out_img.save(dest, 'PNG', compress_level=6); rel = f'ai/{key}.png'; ext = 'png'
                    else:
                        out_img.save(dest, 'JPEG', quality=95)
                entry = man['assets'].setdefault(key, {'w': w, 'h': h, 'files': []})
                entry['w'], entry['h'] = w, h
                files = [f for f in entry.get('files', []) if abs(float(f.get('scale', 0)) - scale) > 1e-4 and f.get('file') != rel]
                files.append({'scale': round(scale, 4), 'w': iw2, 'h': ih2, 'file': rel, 'mode': mode})
                files.sort(key=lambda f: float(f.get('scale', 0)))
                entry['files'] = files
            updated += 1
            if mode == 'same': same_n += 1
            else: hd_n += 1
        except Exception as e:
            errors.append(f'{key}: {e}')
    if not a.dry_run and updated:
        man_path.write_text(json.dumps(man, ensure_ascii=False, indent=1), 'utf-8')
    print(f'imported={updated} (hd={hd_n} same={same_n}) skipped={skipped} errors={len(errors)}' + (' (dry-run)' if a.dry_run else ''))
    for e in errors[:30]: print('  ERROR', e)
    if len(errors) > 30: print(f'  ... 其余 {len(errors) - 30} 个错误省略')
    sys.exit(1 if errors else 0)

if __name__ == '__main__':
    main()
