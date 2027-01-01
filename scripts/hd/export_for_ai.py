#!/usr/bin/env python3
"""把 data/ 里的原版图片素材导出成标准图片（PNG/WebP）与清单，供其他 AI 读图/重绘。

特点：
- 输出的是已经套好调色板、处理了透明色的 RGBA 图片，颜色与游戏内渲染一致（用与引擎相同的调色板算法）。
- 键名与高清层 manifest 完全一致（icon/0/1、face/0、unit_mov/0、battle/0 ...），给 AI 返回的图可直接按同名放回。
- 对多帧帧带同时导出整条图片 images/<key>.png 和单帧 frames/<key>/NN.png；也支持 --scale 用最近邻放大参考图。
- 输出目录默认在 data/ 下（已被 .gitignore 忽略），不要提交导出的原版画面。

用法:
  python3 scripts/hd/export_for_ai.py --data data --out data/hd_ai_src --scale 4
  python3 scripts/hd/export_for_ai.py --only face,unit_mov --out data/hd_ai_src
"""
import argparse, json, struct, sys
from pathlib import Path
import numpy as np
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
import export_source as ex

UNIT_SPECS = [
    ('UNIT_MOV.E5', 'unit_mov', 48, 528, 11, '移动帧带（11 帧 48×48）'),
    ('UNIT_ATK.E5', 'unit_atk', 64, 768, 12, '攻击帧带（12 帧 64×64）'),
    ('UNIT_SPC.E5', 'unit_spc', 48, 240, 5, '受击/特殊帧带（5 帧 48×48）'),
]
USAGE = {
    'icon': 'UI/物品/策略/地形/本阵图标（ICONS.BIN）',
    'face': '头像（64×80，不透明，界面/对话用）',
    'unit_mov': '部队移动帧带（48×48×11，索引 0 透明）',
    'unit_atk': '部队攻击帧带（64×64×12，索引 0 透明）',
    'unit_spc': '部队受击/特殊帧带（48×48×5，索引 0 透明）',
    'pmapobj': '剧情人物帧带（48×64×20，正/背面两项配对，索引 0 透明）',
    'battle': '战斗地图整图（cols*48 × rows*48，不透明；不含城门）',
    'story': '剧情背景整图（640×400，不透明）',
    'minimap': '战斗缩略图（cols*6 × rows*6，不透明）',
    'gate': '城门 3×3 格图（144×144，不透明）',
    'mark': 'MARK 小图标/花纹/叠加物（索引 0 透明；8×8 花纹行均色）',
    'window': '窗口/菜单底纹瓦片（32×48，不透明）',
    'u_select': '出击选择面板/标记（0..2 透明底 50×50；3=400×296、4=400×128 面板）',
    'weather': '天气窗 4 帧纵向拼接（216×200，每帧 216×50，不透明）',
    'logo': '标题/单挑背景/GameOver 等 LOGO（不透明）',
    'meff': '策略演出帧（MEFF.E5，宽 × 高×图像数 纵向拼接，索引 0 透明）',
    'mcall': '策略演出帧（MCALL00..08.E5，宽 × 高×图像数 纵向拼接，索引 0 透明）',
}
MARK_SPRITES = {
    0x40: (8, 8, '计量条花纹 MP/HP/能力/Exp（8×8 平铺；每行均色）'),
    0x80: (8, 8, '计量条花纹'), 0xC0: (8, 8, '计量条花纹'), 0x140: (8, 8, '计量条花纹'),
    0x180: (24, 24, 'HUD 小图标 24×24'), 0x3C0: (24, 24, 'HUD 小图标 24×24'), 0x600: (24, 24, 'HUD 小图标 24×24'),
    0x1A9C0: (16, 16, '战斗小图标 16×16'), 0x1AAC0: (16, 16, '战斗小图标 16×16'),
    0x1A2C0: (16, 16, '状态图标 16×16'), 0x1A3C0: (16, 16, '状态图标 16×16'), 0x1A4C0: (16, 16, '状态图标 16×16'),
    0xCC0: (48, 48, '攻击范围边框 48×48'),
    0x197C0: (16, 16, '箭头 16×16'), 0x196C0: (16, 16, '箭头 16×16'), 0x195C0: (16, 16, '单挑对话箭头 16×16'),
    0x840: (24, 24, '说话气泡标记 24×24'), 0xA80: (24, 24, '说话气泡标记 24×24'),
    0x8BC0: (48, 48, '火 4 帧之一'), 0x94C0: (48, 48, '火 4 帧之一'), 0x9DC0: (48, 48, '火 4 帧之一'), 0xA6C0: (48, 48, '火 4 帧之一'),
    0xAFC0: (48, 48, '草堆 2 帧之一'), 0xB8C0: (48, 48, '草堆 2 帧之一'),
    0x1B5E0: (48, 48, '燃烧草堆 2 帧之一'), 0x1BEE0: (48, 48, '燃烧草堆 2 帧之一'),
    0xC1C0: (48, 48, '木船 3 方向×2 水波帧之一'), 0xCAC0: (48, 48, '木船'), 0xD3C0: (48, 48, '木船'),
    0xDCC0: (48, 48, '木船'), 0xE5C0: (48, 48, '木船'), 0xEEC0: (48, 48, '木船'),
}
LOGO_DIMS = {256000: (640, 400), 4096: (64, 64), 239616: (624, 384), 2304: (48, 48), 307200: (640, 480)}
U_SELECT_SIZES = [(50, 50), (50, 50), (50, 50), (400, 296), (400, 128)]


class Exporter:
    def __init__(self, a):
        self.data = Path(a.data)
        self.out = Path(a.out)
        self.fmt = a.format
        self.scale = max(1, int(a.scale))
        self.split_frames = not a.no_frames
        self.screen_key, self.screen_idx = self._parse_pal(a.screen_palette)
        self.story_key, self.story_idx = self._parse_pal(a.story_palette)
        self.screen_pal = self._load_pal(self.screen_key, self.screen_idx)
        self.story_pal = self._load_pal(self.story_key, self.story_idx)
        self._pal_arr = {}
        self._nearest_cache = {}
        self.assets = {}
        self.images_dir = self.out / 'images'
        self.frames_dir = self.out / 'frames'

    @staticmethod
    def _parse_pal(spec):
        name, _, idx = spec.partition(':')
        return name.strip(), int(idx or 0)

    def _pack(self, name):
        return ex.pack_entry(self.data / name, 0) if False else None

    def _load_pal(self, name, idx):
        fname = name if name.endswith('.E5') else name + '.E5'
        raw = ex.pack_entry(self.data / fname, idx)
        if raw is None:
            raise SystemExit(f'palette missing: {fname}[{idx}]')
        return ex.screen_palette(raw)

    def pal_label(self, name, idx):
        return f'{name if name.endswith(".E5") else name + ".E5"}[{idx}]'

    def pal_arr(self, pal):
        key = id(pal)
        if key not in self._pal_arr:
            self._pal_arr[key] = np.array(pal, dtype=np.uint8)
        return self._pal_arr[key]

    def nearest(self, pal, rgb):
        key = (id(pal), tuple(rgb))
        got = self._nearest_cache.get(key)
        if got is not None:
            return got
        best, bd = 10, None
        for i in range(10, 246):
            q = pal[i]
            d = (q[0] - rgb[0]) ** 2 + (q[1] - rgb[1]) ** 2 + (q[2] - rgb[2]) ** 2
            if bd is None or d < bd:
                bd, best = d, i
        self._nearest_cache[key] = best
        return best

    @staticmethod
    def indexed(px, w, h, pal, transparent0=True):
        a = np.frombuffer(px, dtype=np.uint8)[:w * h].reshape(h, w)
        pa = np.array(pal, dtype=np.uint8)
        rgba = np.empty((h, w, 4), dtype=np.uint8)
        rgba[:, :, :3] = pa[a]
        rgba[:, :, 3] = 255
        if transparent0:
            rgba[a == 0, 3] = 0
        return rgba

    def save_img(self, rgba, rel):
        path = self.out / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        im = Image.fromarray(rgba, 'RGBA')
        if self.scale > 1:
            im = im.resize((im.width * self.scale, im.height * self.scale), Image.NEAREST)
        if self.fmt == 'webp':
            im.save(path, 'WEBP', lossless=True, method=4)
        else:
            im.save(path, 'PNG', compress_level=6)
        return im.size

    def add(self, key, kind, w, h, rgba, source, palette, transparent, frames=1, fw=None, fh=None, usage=None):
        if rgba.shape[:2] != (h, w):
            raise SystemExit(f'{key}: shape {rgba.shape[:2]} != ({h},{w})')
        ext = 'webp' if self.fmt == 'webp' else 'png'
        rel = f'images/{key}.{ext}'
        iw, ih = self.save_img(rgba, rel)
        rec = {
            'key': key, 'kind': kind, 'w': w, 'h': h, 'frames': frames,
            'frame_w': fw or w, 'frame_h': fh or h,
            'file': rel, 'file_w': iw, 'file_h': ih, 'export_scale': self.scale,
            'source': source, 'palette': palette, 'transparent': transparent,
            'usage': usage or USAGE.get(kind, ''),
            'frames_dir': None,
        }
        if frames > 1 and self.split_frames:
            fdir = self.frames_dir / key
            fdir.mkdir(parents=True, exist_ok=True)
            for i in range(frames):
                cell = rgba[i * fh:(i + 1) * fh]
                self.save_img(cell, str((fdir / f'{i:02d}.{ext}').relative_to(self.out)))
            rec['frames_dir'] = f'frames/{key}'
        self.assets[key] = rec

    # ---------- 各素材类别 ----------
    @staticmethod
    def ls12(name, data):
        return ex.ls12_entries((data / name).read_bytes()) if (data / name).exists() else []

    def run(self, only):
        D = self.data
        want = lambda cat: not only or cat in only
        # 图标：复刻引擎 icons.rs 渲染规则（嵌入 RGB 调色板→当前画面调色板最近色；索引0透明；本阵按钮去底纹/去字）
        if want('icon') and (D / 'ICONS.BIN').exists():
            d = (D / 'ICONS.BIN').read_bytes(); o = 4
            for g in range(5):
                n = struct.unpack_from('<H', d, o)[0]; o += 2
                for i in range(n):
                    w, h = struct.unpack_from('<HH', d, o); o += 4
                    raw_pal = d[o:o + 768]; o += 768
                    px = d[o:o + w * h]; o += w * h
                    opaque = g == 4
                    arr = np.frombuffer(px, dtype=np.uint8).reshape(h, w).copy()
                    mapping = np.zeros(256, dtype=np.uint8)
                    for c in range(0 if opaque else 1, 256):
                        q = (raw_pal[c * 3], raw_pal[c * 3 + 1], raw_pal[c * 3 + 2])
                        mapping[c] = max(1, self.nearest(self.screen_pal, q))
                    if opaque:
                        bg = np.zeros(256, dtype=bool)
                        for c in range(256):
                            q = tuple(raw_pal[c * 3:c * 3 + 3])
                            bg[c] = q in ((217, 208, 171), (186, 176, 136))
                        mapped = mapping[arr]
                        mapped[bg[arr]] = 0
                        mapped[14:35, 4:44] = 0
                        mapped[arr == 0] = 0
                    else:
                        mapped = np.where(arr == 0, 0, mapping[arr]).astype(np.uint8)
                    rgba = np.empty((h, w, 4), dtype=np.uint8)
                    rgba[:, :, :3] = self.pal_arr(self.screen_pal)[mapped]
                    rgba[:, :, 3] = np.where(mapped == 0, 0, 255).astype(np.uint8)
                    self.add(f'icon/{g}/{i}', 'icon', w, h, rgba, f'ICONS.BIN group {g} #{i}',
                             f'embedded → {self.pal_label(self.screen_key, self.screen_idx)}',
                             '本阵按钮去底纹/去字' if opaque else '索引 0 透明')
        # 头像
        if want('face'):
            raw = (D / 'FACE.E5').read_bytes() if (D / 'FACE.E5').exists() else b''
            for i, (cs, us, off) in enumerate(self.ls12('FACE.E5', D)):
                d = ex.ls12_unpack(raw, cs, us, off)
                rgba = self.indexed(d, 64, 80, self.screen_pal, transparent0=False)
                self.add(f'face/{i}', 'face', 64, 80, rgba, f'FACE.E5[{i}]', self.pal_label(self.screen_key, self.screen_idx), '不透明')
        # 部队帧带
        for fname, kind, w, h, frames, usage in UNIT_SPECS:
            if not want(kind): continue
            raw = (D / fname).read_bytes() if (D / fname).exists() else b''
            for i, (cs, us, off) in enumerate(self.ls12(fname, D)):
                d = ex.ls12_unpack(raw, cs, us, off)
                rgba = self.indexed(d, w, h, self.screen_pal)
                self.add(f'{kind}/{i}', kind, w, h, rgba, f'{fname}[{i}]', self.pal_label(self.screen_key, self.screen_idx),
                         '索引 0 透明', frames=frames, fw=w, fh=h // frames, usage=usage)
        # 剧情人物帧带（配对正面/背面；引擎把单色空帧视为透明）
        if want('pmapobj') and (D / 'PMAPOBJ.E5').exists():
            raw = (D / 'PMAPOBJ.E5').read_bytes()
            for i, (cs, us, off) in enumerate(self.ls12('PMAPOBJ.E5', D)):
                d = bytearray(ex.ls12_unpack(raw, cs, us, off))
                for fr in range(20):
                    cell = d[fr * 3072:(fr + 1) * 3072]
                    if cell and cell[0] != 0 and all(x == cell[0] for x in cell):
                        d[fr * 3072:(fr + 1) * 3072] = bytes(3072)
                rgba = self.indexed(bytes(d), 48, 1280, self.story_pal)
                self.add(f'pmapobj/{i}', 'pmapobj', 48, 1280, rgba, f'PMAPOBJ.E5[{i}]',
                         self.pal_label(self.story_key, self.story_idx), '索引 0 透明',
                         frames=20, fw=48, fh=64)
        # 战斗地图 / 缩略图
        if want('battle') or want('minimap'):
            hexes = [ex.pack_entry(D / 'HEXZMAP.E5', i) for i in range(58)] if (D / 'HEXZMAP.E5').exists() else []
            sml = (D / 'SMLMAP.E5').read_bytes() if (D / 'SMLMAP.E5').exists() else b''
            sml_es = self.ls12('SMLMAP.E5', D)
            for i, hx in enumerate(hexes):
                if not hx: continue
                cols, rows = hx[0] * 16 // 48, hx[1] * 16 // 48
                pal = self._load_pal('SPALET', i)
                if want('battle') and (D / f'HM{i:02}.E5').exists():
                    img, cols2, rows2 = ex.battle_map(D, i)
                    rgba = np.array(img.convert('RGBA'))
                    self.add(f'battle/{i}', 'battle', cols2 * 48, rows2 * 48, rgba, f'HM{i:02}.E5 + HEXZMAP[{i}]',
                             self.pal_label('SPALET', i), '不透明')
                if want('minimap') and i < len(sml_es):
                    d = ex.ls12_unpack(sml, *sml_es[i])
                    rgba = self.indexed(d, cols * 6, rows * 6, pal, transparent0=False)
                    self.add(f'minimap/{i}', 'minimap', cols * 6, rows * 6, rgba, f'SMLMAP.E5[{i}]',
                             self.pal_label('SPALET', i), '不透明')
        # 剧情背景（0..39、114 是线性图；40..113 是瓦片图，与引擎 mode 2 一致）
        if want('story') and (D / 'MMAP.E5').exists():
            raw = (D / 'MMAP.E5').read_bytes()
            for i, (cs, us, off) in enumerate(self.ls12('MMAP.E5', D)):
                d = ex.ls12_unpack(raw, cs, us, off)
                if 40 <= i <= 113:
                    outpx = bytearray(640 * 400)
                    for t in range(4000):
                        tx, ty = t % 80, t // 80
                        for y in range(8):
                            s = t * 64 + y * 8
                            o = (ty * 8 + y) * 640 + tx * 8
                            outpx[o:o + 8] = d[s:s + 8]
                    d = bytes(outpx)
                pal = self._load_pal('PMPALET', i)
                rgba = self.indexed(d, 640, 400, pal, transparent0=False)
                self.add(f'story/{i}', 'story', 640, 400, rgba, f'MMAP.E5[{i}]', self.pal_label('PMPALET', i), '不透明')
        # 城门
        if want('gate') and (D / 'GATE.E5').exists():
            raw = (D / 'GATE.E5').read_bytes()
            for i, (cs, us, off) in enumerate(self.ls12('GATE.E5', D)):
                d = ex.ls12_unpack(raw, cs, us, off)
                rgba = self.indexed(d, 144, 144, self.screen_pal, transparent0=False)
                self.add(f'gate/{i}', 'gate', 144, 144, rgba, f'GATE.E5[{i}]', self.pal_label(self.screen_key, self.screen_idx), '不透明')
        # MARK 小图与窗口底纹
        if want('mark') and (D / 'MARK.E5').exists():
            mk = (D / 'MARK.E5').read_bytes()
            for off, (w, h, use) in MARK_SPRITES.items():
                px = mk[off:off + w * h]
                if len(px) < w * h: continue
                rgba = self.indexed(px, w, h, self.screen_pal, transparent0=True)
                self.add(f'mark/{off}', 'mark', w, h, rgba, f'MARK.E5+0x{off:X}',
                         self.pal_label(self.screen_key, self.screen_idx), '索引 0 透明', usage=use)
            if want('window'):
                px = mk[0x1AC00:0x1AC00 + 32 * 48]
                rgba = self.indexed(px, 32, 48, self.screen_pal, transparent0=False)
                self.add('window/tile', 'window', 32, 48, rgba, 'MARK.E5+0x1AC00', self.pal_label(self.screen_key, self.screen_idx), '不透明')
        # U_SELECT
        if want('u_select') and (D / 'U_SELECT.E5').exists():
            raw = (D / 'U_SELECT.E5').read_bytes()
            for i, (cs, us, off) in enumerate(self.ls12('U_SELECT.E5', D)):
                if i >= len(U_SELECT_SIZES): break
                w, h = U_SELECT_SIZES[i]
                d = ex.ls12_unpack(raw, cs, us, off)
                rgba = self.indexed(d, w, h, self.screen_pal, transparent0=i < 3)
                self.add(f'u_select/{i}', 'u_select', w, h, rgba, f'U_SELECT.E5[{i}]', self.pal_label(self.screen_key, self.screen_idx),
                         '索引 0 透明' if i < 3 else '不透明')
        # 天气 4 帧纵向
        if want('weather') and (D / 'WEATHER.E5').exists():
            raw = (D / 'WEATHER.E5').read_bytes()
            for i, (cs, us, off) in enumerate(self.ls12('WEATHER.E5', D)):
                d = ex.ls12_unpack(raw, cs, us, off)
                rgba = self.indexed(d, 216, 200, self.screen_pal, transparent0=False)
                self.add(f'weather/{i}', 'weather', 216, 200, rgba, f'WEATHER.E5[{i}]', self.pal_label(self.screen_key, self.screen_idx),
                         '不透明', frames=4, fw=216, fh=50)
        # LOGO
        if want('logo') and (D / 'LOGO.E5').exists():
            raw = (D / 'LOGO.E5').read_bytes()
            for i, (cs, us, off) in enumerate(self.ls12('LOGO.E5', D)):
                if us not in LOGO_DIMS: continue
                w, h = LOGO_DIMS[us]
                d = ex.ls12_unpack(raw, cs, us, off)
                if i == 0: pal = self._load_pal('LOGO_P', 0); plab = self.pal_label('LOGO_P', 0)
                elif i == 7: pal = self._load_pal('LOGO_P', 2); plab = self.pal_label('LOGO_P', 2)
                else: pal = self.screen_pal; plab = self.pal_label(self.screen_key, self.screen_idx)
                rgba = self.indexed(d, w, h, pal, transparent0=False)
                self.add(f'logo/{i}', 'logo', w, h, rgba, f'LOGO.E5[{i}]', plab, '不透明')
        # 策略演出（内部调色板按帧映射到画面调色板；叠加混合只取源像素色作参考）
        if want('meff') and (D / 'MEFF.E5').exists():
            raw = (D / 'MEFF.E5').read_bytes()
            for i, (cs, us, off) in enumerate(self.ls12('MEFF.E5', D)):
                d = ex.ls12_unpack(raw, cs, us, off)
                self.export_effect(f'meff/{i}', d, f'MEFF.E5[{i}]')
        if want('mcall'):
            for i in range(9):
                p = D / f'MCALL{i:02}.E5'
                if not p.exists(): continue
                self.export_effect(f'mcall/{i}', p.read_bytes(), f'MCALL{i:02}.E5')

    def export_effect(self, key, d, source):
        if len(d) < 20: return
        steps, imgs, masks, pals_n = d[0], d[1], d[2], d[3]
        w, h = struct.unpack_from('<I', d, 8)[0], struct.unpack_from('<I', d, 12)[0]
        if imgs <= 0 or w == 0 or h == 0 or w > 640 or h > 480: return
        base = 20 + steps * 20
        pal_at = base + (imgs + masks) * w * h
        sp = self.screen_pal
        internal = []
        for k in range(pals_n):
            table = []
            for c in range(256):
                o = pal_at + k * 768 + c * 3
                if o + 3 <= len(d):
                    s = d[o:o + 3]
                    v = lambda x: x if x < 16 else x >> 4
                    r, g, b = v(s[1]), v(s[2]), v(s[0])
                    table.append(self.nearest(sp, (r << 4, g << 4, b << 4)))
                else:
                    table.append(0)
            internal.append(table)
        pal_arr = self.pal_arr(sp)
        frames = []
        for f in range(imgs):
            stage = None
            for st in range(steps):
                if d[20 + st * 20] == f:
                    stage = st; break
            pal_tab = None
            if stage is not None:
                pal_no = d[20 + stage * 20 + 1]
                mode = d[20 + stage * 20 + 2]
                masked = struct.unpack_from('<i', d, 20 + stage * 20 + 4)[0] != 0
                if pal_no < 0x28 and pal_no < len(internal):
                    pal_tab = internal[pal_no]
                plain = (not masked) and mode == 0 and pal_no >= 0x28
            else:
                plain = True; pal_tab = None
            rawf = np.frombuffer(d, dtype=np.uint8)[base + f * w * h: base + (f + 1) * w * h]
            if rawf.size < w * h:
                rawf = np.zeros(w * h, dtype=np.uint8)
            if plain or pal_tab is None:
                idxs = rawf
            else:
                idxs = np.array(pal_tab, dtype=np.uint8)[rawf]
            fr = np.empty((h, w, 4), dtype=np.uint8)
            fr[:, :, :3] = pal_arr[idxs.reshape(h, w)]
            fr[:, :, 3] = np.where(rawf.reshape(h, w) == 0, 0, 255).astype(np.uint8)
            frames.append(fr)
        rgba = np.concatenate(frames, axis=0)
        self.add(key, 'meff' if key.startswith('meff/') else 'mcall', w, h * imgs, rgba, source,
                 f'内部调色板→{self.pal_label(self.screen_key, self.screen_idx)}（混合效果仅取源色）',
                 '索引 0 透明', frames=imgs, fw=w, fh=h)

    def finish(self):
        self.out.mkdir(parents=True, exist_ok=True)
        cat = {
            'version': 1,
            'tool': 'scripts/hd/export_for_ai.py',
            'format': self.fmt, 'export_scale': self.scale,
            'note': '这些是按游戏渲染规则套好调色板的参考图；不是原版文件。data/ 下导出物不要提交仓库。',
            'palette_defaults': {'screen': self.pal_label(self.screen_key, self.screen_idx), 'story_actor': self.pal_label(self.story_key, self.story_idx)},
            'assets': self.assets,
        }
        (self.out / 'catalog.json').write_text(json.dumps(cat, ensure_ascii=False, indent=1), 'utf-8')
        usage_lines = '\n'.join(f'- `{k}`：{v}' for k, v in USAGE.items())
        readme = f'''# 高清素材 AI 参考图包

由 `scripts/hd/export_for_ai.py` 从 `data/` 原版素材导出；**不要把本目录提交到仓库**（原版画面版权）。

- 键名与高清层 `manifest.json` 完全一致（如 `icon/0/1`、`face/0`、`unit_mov/0`、`battle/0`）。
- `images/<key>.png`：整张参考图（RGBA，已套调色板；透明素材索引 0 为透明）。
- `frames/<key>/NN.png`：多帧帧带拆出的单帧（如果生成时按帧出图，可逐帧返回）。
- `catalog.json`：每个键的 `w/h`（逻辑尺寸）、`frames/frame_w/frame_h`、`file`、调色板与用途。
- 导出倍率：{self.scale}x（最近邻）；返回图片有两种合法类型：
  * 高清型（hd）：保持相同宽高比、按整数倍率输出（例如 4x = 宽高×4），走高清渲染；
  * 原样型（same）：与逻辑尺寸 1:1 相同（不放大），走原版渲染、不增加渲染负担。
- 调色板：画面调色板默认 `{self.pal_label(self.screen_key, self.screen_idx)}`；剧情人物 `{self.pal_label(self.story_key, self.story_idx)}`；
  战斗地图/缩略图用各自 `SPALET.E5[地图号]`；剧情背景用各自 `PMPALET.E5[序号]`；标题/GameOver 用 `LOGO_P.E5`。
- 演出（meff/mcall）图是按帧映射的源色参考，真实播放会与地图底色做叠加/混合，颜色可能略有差异。

类别：

{usage_lines}

生成后回传：把图片按 `images/<key>.png` 同名（或 `frames/<key>/NN.png` 逐帧）放到输出目录，
先跑对比图审核（左原版 / 右重绘，按类别分页）：

```sh
python3 scripts/hd/compare_ai_hd.py --catalog <本目录>/catalog.json --in <生成图片目录> --out data/hd_review
```

人工看过修订后的对比图后，在仓库根目录运行：

```sh
python3 scripts/hd/import_ai_hd.py --catalog <本目录>/catalog.json --in <生成图片目录> --hd data/hd
```

即可自动校验/拼帧并登记到 `data/hd/manifest.json`（不会提交任何原版图）。
manifest 的 `files[].mode` 记下类型：`same`（原样型，scale=1）或 `hd`（高清型，scale>1）。
'''
        (self.out / 'README.md').write_text(readme, 'utf-8')


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--data', default='data')
    ap.add_argument('--out', default='data/hd_ai_src')
    ap.add_argument('--only', default='', help='只导出这些类别，逗号分隔：icon,face,unit_mov,unit_atk,unit_spc,pmapobj,battle,story,minimap,gate,mark,window,u_select,weather,logo,meff,mcall')
    ap.add_argument('--scale', type=int, default=1, help='导出参考图最近邻放大倍数（默认1；建议给 AI 4）')
    ap.add_argument('--format', choices=['png', 'webp'], default='png')
    ap.add_argument('--no-frames', action='store_true', help='不拆分帧带单帧（只写整张图）')
    ap.add_argument('--screen-palette', default='SPALET:0', help='画面调色板，如 SPALET:0 / PMPALET:0 / LOGO_P:0')
    ap.add_argument('--story-palette', default='PMPALET:0', help='剧情人物默认调色板，如 PMPALET:0')
    a = ap.parse_args()
    only = {x.strip() for x in a.only.split(',') if x.strip()}
    exp = Exporter(a)
    exp.run(only)
    exp.finish()
    print(f'{len(exp.assets)} assets → {exp.out}')


if __name__ == '__main__':
    main()
