#!/usr/bin/env python3
"""把 AI 返回的重绘结果做成「原版 vs 重绘」并排对比图，供人工审核。

用法:
  python3 scripts/hd/compare_ai_hd.py --catalog data/hd_ai_src/catalog.json --in data/hd_ai_out --out data/hd_review

输入目录 <in> 与 import_ai_hd.py 相同：
  <in>/images/<key>.png|webp|jpg（整张；或直接 <in>/<key>.png）
  <in>/frames/<key>/00.png ...（多帧帧带逐帧）
输出：
  <out>/<kind>-NN.png   每页「左原版 / 右重绘」并排对比图（按类别分页）
  <out>/index.json      每个素材的识别结果：mode(same|hd)、scale、输出尺寸
类型识别（与 import_ai_hd.py 一致）：
  scale == 1 → same（原样型：与素材逻辑尺寸一致，不放大，走原版渲染路径）
  scale > 1  → hd（高清型：逻辑尺寸的整数倍，放大画面）
"""
import argparse, json
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw, ImageFont

EXTS = ['png', 'webp', 'jpg', 'jpeg']
BG = (236, 236, 236)


def find_full(base, key):
    cands = []
    for pre in ('', 'images/'):
        for ext in EXTS:
            p = base / f'{pre}{key}.{ext}'
            if p.is_file():
                cands.append(p)
    return cands


def find_frames(base, key):
    d = base / 'frames' / key
    if not d.is_dir():
        return []
    return [p for p in sorted(d.iterdir()) if p.is_file() and p.suffix.lower().lstrip('.') in EXTS]


def load_rgba(path):
    with Image.open(path) as im:
        return im.convert('RGBA')


def load_output(base, rec):
    """返回 (RGBA 图, scale, mode)；不合规抛 ValueError。"""
    w, h = int(rec['w']), int(rec['h'])
    frames = int(rec.get('frames', 1) or 1)
    fw, fh = int(rec.get('frame_w', w)), int(rec.get('frame_h', h))
    fulls = find_full(base, rec['key'])
    frames_files = find_frames(base, rec['key']) if frames > 1 else []
    if frames_files and not fulls:
        if len(frames_files) != frames:
            raise ValueError(f'帧数不符: 需要 {frames}，找到 {len(frames_files)}')
        imgs = [load_rgba(p) for p in frames_files]
        sw, sh = imgs[0].size
        for k, im in enumerate(imgs):
            if im.size != (sw, sh):
                raise ValueError(f'第 {k} 帧尺寸不一致: {im.size} vs {(sw, sh)}')
        scale = sw / fw
        if abs(sh - fh * scale) > max(1.0, 0.01 * fh * scale):
            raise ValueError(f'帧宽高比不符: {sw}x{sh} vs {fw}x{fh}')
        out = Image.fromarray(np.concatenate([np.array(im) for im in imgs], axis=0), 'RGBA')
    elif fulls:
        out = load_rgba(fulls[0])
        iw, ih = out.size
        scale = iw / w
        if scale <= 0 or abs(ih - h * scale) > max(1.0, 0.01 * h * scale):
            raise ValueError(f'尺寸比例不符: {iw}x{ih} vs 逻辑 {w}x{h}')
    else:
        raise ValueError('未找到输出图')
    if scale < 0.999:
        raise ValueError(f'输出比原图小({scale:.2f}x)，只能 1:1 原样或放大')
    if abs(scale - 1.0) <= 1e-6:
        if out.size != (w, h):
            raise ValueError(f'原样型须与逻辑尺寸一致: {out.size} vs {(w, h)}')
        mode = 'same'
    else:
        mode = 'hd'
    return out, scale, mode


def on_bg(im):
    base = Image.new('RGBA', im.size, BG + (255,))
    base.alpha_composite(im)
    return base.convert('RGB')


def make_block(rec, orig, out, scale, mode):
    w, h = int(rec['w']), int(rec['h'])
    k = min(320.0 / w, 520.0 / h)
    dw, dh = max(1, round(w * k)), max(1, round(h * k))
    left = on_bg(orig).resize((dw, dh), Image.NEAREST)
    right = on_bg(out).resize((dw, dh), Image.LANCZOS)
    gap = 8
    head = 20
    label = f"{rec['key']}  |  mode={mode}  scale={scale:g}x  out={out.width}x{out.height}"
    block = Image.new('RGB', (dw * 2 + gap, head + dh), (255, 255, 255))
    ImageDraw.Draw(block).text((2, 3), label, fill=(20, 20, 20), font=ImageFont.load_default())
    block.paste(left, (0, head))
    block.paste(right, (dw + gap, head))
    return block


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--catalog', default='data/hd_ai_src/catalog.json')
    ap.add_argument('--in', dest='indir', default='data/hd_ai_out')
    ap.add_argument('--out', dest='outdir', default='data/hd_review')
    ap.add_argument('--keys', default='', help='只看这些素材键（逗号分隔）；默认全部')
    ap.add_argument('--per-sheet', type=int, default=6, help='每页对比图放几个素材（默认 6）')
    a = ap.parse_args()
    cat_path, indir, outdir = Path(a.catalog), Path(a.indir), Path(a.outdir)
    cat = json.loads(cat_path.read_text('utf-8'))
    assets = cat.get('assets', {})
    ref_base = cat_path.parent
    keys_filter = {x.strip() for x in a.keys.split(',') if x.strip()}
    outdir.mkdir(parents=True, exist_ok=True)

    groups = {}
    index = {}
    errors = []
    for key, rec in assets.items():
        if keys_filter and key not in keys_filter:
            continue
        rec = dict(rec, key=key)
        try:
            fulls = find_full(indir, key)
            frames_files = find_frames(indir, key) if int(rec.get('frames', 1) or 1) > 1 else []
            if not fulls and not frames_files:
                continue
            out, scale, mode = load_output(indir, rec)
            ref_path = ref_base / rec['file']
            if not ref_path.is_file():
                raise ValueError(f'找不到参考图: {rec["file"]}')
            orig = load_rgba(ref_path)
            block = make_block(rec, orig, out, scale, mode)
        except Exception as e:
            errors.append(f'{key}: {e}')
            continue
        kind = key.split('/')[0]
        groups.setdefault(kind, []).append(block)
        index[key] = {'mode': mode, 'scale': round(scale, 4), 'w': out.width, 'h': out.height,
                      'frames': int(rec.get('frames', 1) or 1)}

    sheets = []
    n = max(1, int(a.per_sheet))
    for kind, blocks in groups.items():
        for page in range(0, len(blocks), n):
            chunk = blocks[page:page + n]
            w = max(b.width for b in chunk)
            h = sum(b.height for b in chunk) + 6 * (len(chunk) - 1)
            sheet = Image.new('RGB', (w, h), (255, 255, 255))
            y = 0
            for b in chunk:
                sheet.paste(b, (0, y))
                y += b.height + 6
            fn = f'{kind}-{page // n + 1:02d}.png'
            sheet.save(outdir / fn)
            sheets.append(fn)

    (outdir / 'index.json').write_text(json.dumps({
        'version': 1,
        'catalog': str(cat_path),
        'in': str(indir),
        'items': index,
    }, ensure_ascii=False, indent=1) + '\n', 'utf-8')

    hd = sum(1 for v in index.values() if v['mode'] == 'hd')
    same = sum(1 for v in index.values() if v['mode'] == 'same')
    print(f'对比图: {len(index)} 个素材（高清型 {hd}，原样型 {same}）→ {outdir}，{len(sheets)} 页')
    for s in sheets:
        print('  sheet:', outdir / s)
    if errors:
        print(f'有 {len(errors)} 个素材有问题:')
        for e in errors[:30]:
            print('  ERROR', e)
    print('index:', outdir / 'index.json')


if __name__ == '__main__':
    main()
