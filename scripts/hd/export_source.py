#!/usr/bin/env python3
"""导出高清化用的低像素源图与清单。需要 Pillow + numpy。

用法:
  python3 scripts/hd/export_source.py --data data --out data/hd_src --maps 0,1 --icons all
输出:
  <out>/icons/icon_<组>_<序号>.png   RGBA（索引 0 透明；本阵按钮按清晰模式的去字版本）
  <out>/maps/battle_<nn>.png         战斗地图整图（RGBA，原始分辨率）
  <out>/sources.json                 源清单
"""
import argparse, json, struct
from pathlib import Path
import numpy as np
from PIL import Image


def ls12_entries(d):
    out, p = [], 0x110
    while True:
        cs = struct.unpack_from('>I', d, p)[0]
        if cs == 0:
            break
        us, off = struct.unpack_from('>II', d, p + 4)
        out.append((cs, us, off))
        p += 12
    return out


def ls12_code(bs):
    c = n = 0
    while True:
        b = (bs['d'][bs['p']] >> (7 - bs['b'])) & 1
        bs['b'] += 1
        if bs['b'] == 8:
            bs['b'] = 0
            bs['p'] += 1
        c = (c << 1) | b
        n += 1
        if not b:
            break
    c2 = 0
    for _ in range(n):
        c2 = (c2 << 1) | ((bs['d'][bs['p']] >> (7 - bs['b'])) & 1)
        bs['b'] += 1
        if bs['b'] == 8:
            bs['b'] = 0
            bs['p'] += 1
    return c + c2


def ls12_unpack(d, cs, us, off):
    if cs == us:
        return d[off:off + us]
    dic, bs, o = d[0x10:0x110], {'d': d, 'p': off, 'b': 0}, bytearray()
    while len(o) < us:
        c = ls12_code(bs)
        if c < 256:
            o.append(dic[c])
        else:
            dist = c - 256
            ln = ls12_code(bs) + 3
            for _ in range(ln):
                o.append(o[-dist])
    return bytes(o[:us])


def pack_entry(path, i):
    d = path.read_bytes()
    es = ls12_entries(d)
    if i >= len(es):
        return None
    return ls12_unpack(d, *es[i])


SYS_LO = [(0, 0, 0), (128, 0, 0), (0, 128, 0), (128, 128, 0), (0, 0, 128), (128, 0, 128), (0, 128, 128), (192, 192, 192), (192, 220, 192), (166, 202, 240)]
SYS_HI = [(255, 251, 240), (160, 160, 164), (128, 128, 128), (255, 0, 0), (0, 255, 0), (255, 255, 0), (0, 0, 255), (255, 0, 255), (0, 255, 255), (255, 255, 255)]


def screen_palette(d):
    """与 crates/ekd5/src/palette.rs 一致：B,R,G 每字节取高 4 位，0..9 / 246..255 为系统色"""
    p = [(0, 0, 0)] * 256
    p[:10] = SYS_LO
    p[246:] = SYS_HI
    for i in range(10, 246):
        if i * 3 + 3 <= len(d):
            b, r, g = d[i * 3], d[i * 3 + 1], d[i * 3 + 2]
            p[i] = ((r >> 4) << 4, (g >> 4) << 4, (b >> 4) << 4)
    return p


def parse_icons(data_dir):
    d = (data_dir / 'ICONS.BIN').read_bytes()
    assert d[:4] == b'ICON', 'ICONS.BIN 格式不对'
    o, groups = 4, []
    for _ in range(5):
        n = struct.unpack_from('<H', d, o)[0]
        o += 2
        g = []
        for _ in range(n):
            w, h = struct.unpack_from('<HH', d, o)
            o += 4
            pal = d[o:o + 768]
            o += 768
            px = d[o:o + w * h]
            o += w * h
            g.append((w, h, pal, px))
        groups.append(g)
    return groups


def icon_image(g, w, h, pal, px):
    im = Image.new('RGBA', (w, h), (0, 0, 0, 0))
    src = np.frombuffer(px, dtype=np.uint8).reshape(h, w)
    rgb = np.zeros((h, w, 4), dtype=np.uint8)
    for c in range(256):
        q = (pal[c * 3], pal[c * 3 + 1], pal[c * 3 + 2])
        m = src == c
        if not m.any():
            continue
        if g == 4:
            bg = q == (217, 208, 171) or q == (186, 176, 136)
            rgb[m] = (0, 0, 0, 0) if bg else (q[0], q[1], q[2], 255)
        else:
            rgb[m] = (0, 0, 0, 0) if c == 0 else (q[0], q[1], q[2], 255)
    if g == 4:
        # 本阵按钮：清晰模式会擦掉图内文字（原版 48×48 图上 x 4..44、y 14..35）
        rgb[14:35, 4:44] = 0
    return Image.fromarray(rgb, 'RGBA')


def battle_map(data_dir, n):
    hexz = pack_entry(data_dir / 'HEXZMAP.E5', n)
    cols, rows = hexz[0] * 16 // 48, hexz[1] * 16 // 48
    hm = (data_dir / f'HM{n:02}.E5').read_bytes()
    pal = screen_palette(pack_entry(data_dir / 'SPALET.E5', n))
    want = cols * rows * 48 * 48
    if len(hm) < want:
        raise ValueError(f'HM{n:02}.E5 长度不足: {len(hm)} < {want}')
    tiles = np.frombuffer(hm, dtype=np.uint8, count=want).reshape(rows, cols, 48, 48)
    idx = tiles.transpose(0, 2, 1, 3).reshape(rows * 48, cols * 48)
    rgba = np.zeros((rows * 48, cols * 48, 4), dtype=np.uint8)
    flat = np.zeros((256, 3), dtype=np.uint8)
    for i, c in enumerate(pal):
        flat[i] = c
    rgba[:, :, :3] = flat[idx]
    rgba[:, :, 3] = 255
    return Image.fromarray(rgba, 'RGBA'), cols, rows


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--data', default='data')
    ap.add_argument('--out', default='data/hd_src')
    ap.add_argument('--maps', default='0,1', help='战斗地图编号，逗号分隔；空字符串表示不导出')
    ap.add_argument('--icons', default='all', help='all / none / 组:序号逗号列表，例如 0:0,0:1,3:0')
    a = ap.parse_args()
    data_dir, out = Path(a.data), Path(a.out)
    (out / 'icons').mkdir(parents=True, exist_ok=True)
    (out / 'maps').mkdir(parents=True, exist_ok=True)
    sources = []
    if a.icons != 'none':
        groups = parse_icons(data_dir)
        if a.icons == 'all':
            picks = [(g, i) for g, grp in enumerate(groups) for i in range(len(grp))]
        else:
            picks = [tuple(int(x) for x in t.split(':')) for t in a.icons.split(',') if t]
        for g, i in picks:
            w, h, pal, px = groups[g][i]
            name = f'icons/icon_{g}_{i}.png'
            icon_image(g, w, h, pal, px).save(out / name)
            sources.append({'key': f'icon/{g}/{i}', 'kind': 'icon', 'group': g, 'index': i, 'w': w, 'h': h, 'file': name})
    if a.maps:
        for t in a.maps.split(','):
            n = int(t)
            img, cols, rows = battle_map(data_dir, n)
            name = f'maps/battle_{n:02}.png'
            img.save(out / name)
            sources.append({'key': f'battle/{n}', 'kind': 'battle', 'map': n, 'w': cols * 48, 'h': rows * 48, 'cols': cols, 'rows': rows, 'file': name})
    (out / 'sources.json').write_text(json.dumps({'sources': sources}, ensure_ascii=False, indent=1), 'utf-8')
    print(f'{len(sources)} 件源图 → {out}')


if __name__ == '__main__':
    main()
