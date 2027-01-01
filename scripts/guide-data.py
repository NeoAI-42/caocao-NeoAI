#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""预生成游戏内攻略数据：读取本机 data/（EEX / IMSG / DATA / ICONS / UNIT_ATK / SPALET / hd 头像），
输出 web/guide-data.js（window.GUIDE + window.PROFILE）。派生数据，已 gitignore，不提交。
用法：python3 scripts/guide-data.py   （需要 data/ 资料；re/tools 的 eex/ls12 解析脚本；头像缩放用 macOS sips，无 sips 则跳过头像）
"""
import sys, os, json, struct, zlib, base64, subprocess, collections, re, glob
from pathlib import Path
ROOT = Path(__file__).resolve().parent.parent
MAIN = str(ROOT) + '/'
D = str(ROOT / 'data')
DATA = MAIN + 'data/'
RES = str(ROOT / 'design' / 'guide') + '/'
os.makedirs(RES, exist_ok=True)
OUT = RES + 'guide-data.json'
sys.path.insert(0, str(ROOT / 're' / 'tools'))
import eex, ls12

# ----- EEX 解析（extract_lib） -----

# ---------- names ----------
m = open(D+'/IMSG.E5','rb').read()
stride = 216 if len(m) % 216 == 0 else 200
def imsg(i):
    if i < 0 or i >= len(m)//stride: return ''
    r = m[i*stride:(i+1)*stride]
    e = r.find(b'\0')
    if e < 0: e = len(r)
    return r[:e].decode('gbk','replace')

dd = open(D+'/DATA.E5','rb').read()
es = ls12.entries(dd)
secs = [ls12.unpack(dd, *e) for e in es]
persons = []
for i in range(len(secs[0])//32):
    r = secs[0][i*32:(i+1)*32]
    e = r[:13].find(b'\0')
    if e < 0: e = 13
    persons.append(r[:e].decode('gbk','replace'))
items_raw = secs[1]
item_names = {}
item_treasure = {}
for i in range(len(items_raw)//25):
    r = items_raw[i*25:(i+1)*25]
    e = r[:17].find(b'\0')
    if e < 0: e = 17
    item_names[i] = r[:e].decode('gbk','replace')
    item_treasure[i] = (r[24] if len(r) > 24 else 0) != 0

def pname(i):
    return persons[i] if 0 <= i < len(persons) else f'人物{i}'
def iname(i):
    return item_names.get(i, f'物品{i}')

# ---------- EEX AST ----------
class R(eex.R):
    def arg(self, t):
        if t == 1: return self.u16()
        tag = self.u16()
        if tag != t: raise ValueError(f'tag {tag:#x}!={t:#x} @{self.p-2:#x}')
        if t == 4: return self.u32()
        if t == 5:
            e = self.d.index(b'\0', self.p); v = self.d[self.p:e]; self.p = e + 1
            return ('S', v)
        return self.u16()

def fetch(r):
    at = r.p; o = r.u16()
    sig = eex.SIG.get(o)
    if sig is None: raise ValueError(f'unknown op {o:#x} @{at:#x}')
    if sig == 'loop5':
        args = []
        for _ in range(2):
            n = r.arg(0x35); args.append(n); args += [r.arg(1) for _ in range(n)]
        return at, o, args
    if sig in ('units46','units47'):
        rec = [2,0x26,4,4,0x2b,0x3e,0x45,7,2,4,4] if sig=='units46' else [2,0x26,0x26,4,4,0x2b,0x3e,0x45,7,2,4,4]
        args = []
        while True:
            tag = struct.unpack_from('<H', r.d, r.p)[0]
            if tag != 2: break
            args.append([r.arg(t) for t in rec])
        return at, o, args
    return at, o, [r.arg(t) for t in sig]

def parse_body(r, end):
    stmts = []
    while r.p < end:
        at, o, args = fetch(r)
        if o == 0: break
        if o == 1:
            cat, co, cargs = fetch(r)
            ln = r.u16(); e = r.p + ln
            body = parse_body(r, e)
            r.p = e
            stmts.append({'k':'if','at':cat,'op':co,'args':cargs,'body':body})
        else:
            stmts.append({'k':'op','at':at,'op':o,'args':args})
    return stmts

def stage_of(fn):
    b = os.path.basename(fn)
    kind = b[0]; a = int(b[2]); c = int(b[3])
    return a*20 + c*2 + (1 if kind == 'S' else 0)

def parse_script(path):
    d = open(path,'rb').read()
    p = 6
    while True:
        t,l = struct.unpack_from('<HH', d, p); p += 4 + l
        if t == 0: break
    H = p; first = struct.unpack_from('<I', d, H)[0]; n = (first - H)//4
    secs_off = [struct.unpack_from('<I', d, H + i*4)[0] for i in range(n)] + [len(d)]
    sections = []
    for si in range(n):
        r = R(d, secs_off[si]); nb = r.u16()
        blocks = []
        for b in range(nb):
            bl = r.u16(); be = r.p + bl
            head = []
            while True:
                at, o, args = fetch(r)
                if o == 0: break
                head.append({'op':o,'args':args,'at':at})
            ln = r.u16(); e = r.p + ln
            body = parse_body(r, e)
            r.p = e
            if r.p != be: raise ValueError(f'block end {os.path.basename(path)}')
            blocks.append({'head':head,'body':body})
        sections.append(blocks)
    return sections

s = lambda a: (gbk(a) if isinstance(a,(list,tuple)) else a)
def gbk(v):
    if isinstance(v, tuple) and v and v[0] == 'S': return v[1].decode('gbk','replace')
    return v

# ---------- condition helpers ----------
def flags_of(args):
    n1 = args[0]
    on = args[1:1+n1]
    idx = 1 + n1
    n2 = args[idx]
    off = args[idx+1:idx+1+n2]
    return on, off

def cond_desc(c):
    """c: {'op','args','neg'} -> dict {type, ...}"""
    op = c['op']; a = c['args']
    d = {'op': op, 'neg': c.get('neg', False)}
    if op == 5:
        on, off = flags_of(a)
        d.update({'type':'flags','on':on,'off':off})
    elif op == 0x13:
        d.update({'type':'choice','k':a[0]})
    elif op == 0x37:
        d.update({'type':'value','kind':a[0],'v':a[1],'cmp':a[2]})
    elif op == 0x12:
        d.update({'type':'choice_prompt'})
    elif op == 2:
        d.update({'type':'always'})
    elif op == 0x42:
        d.update({'type':'victory'})
    elif op == 0x43:
        d.update({'type':'defeat'})
    elif op == 0x25:
        d.update({'type':'cell','who':a[0],'x':a[1],'y':a[2]})
    elif op == 0x26:
        d.update({'type':'rect','who':a[0],'x1':a[1],'y1':a[2],'x2':a[3],'y2':a[4]})
    elif op == 0x2e:
        d.update({'type':'adjacent','a':a[0],'b':a[1],'adj':a[2]})
    elif op == 0x36:
        d.update({'type':'unit_stat','who':a[0],'stat':a[1],'v':a[2],'cmp':a[3]})
    elif op == 0x3f:
        d.update({'type':'turn','n':a[0],'cmp':a[1]})
    elif op == 0x40:
        d.update({'type':'phase','n':a[0]})
    elif op == 0x41:
        d.update({'type':'count','kind':a[0],'n':a[1],'cmp':a[2],'area':a[3],'x1':a[4],'y1':a[5],'x2':a[6],'y2':a[7]})
    elif op == 3:
        d.update({'type':'else'})
    else:
        d.update({'type':'raw'})
    return d


# ----- 遍历/条件（extract_walk） -----

def who_name(w):
    return {0x400:'任意部队',0x401:'我军',0x402:'敌军'}.get(w, pname(w) if w < 0x200 else f'部队{w}')

def cond_short(c):
    """简短的中文条件（无法表达则 None 或不友好字符串）"""
    t = c.get('type'); neg = c.get('neg', False)
    if t == 'flags':
        parts = []
        for f in c['on']: parts.append(f'旗标{f}=开')
        for f in c['off']: parts.append(f'旗标{f}=关')
        return '且'.join(parts)
    if t == 'value':
        k = {0:'金钱', 1:'?', 2:'史实值'}.get(c['kind'], '?')
        cmp = {0:'≥', 1:'<', 2:'='}.get(c['cmp'], '?')
        return f'{k}{cmp}{c["v"]}'
    if t == 'choice': return f'选择第{c["k"]}项'
    if t == 'choice_prompt': return '选项'
    if t == 'always': return ''
    if t == 'victory': return '胜利'
    if t == 'defeat': return '失败'
    if t == 'cell': return f'{who_name(c["who"])}到达({c["x"]},{c["y"]})'
    if t == 'rect': return f'{who_name(c["who"])}进入({c["x1"]},{c["y1"]})-({c["x2"]},{c["y2"]})'
    if t == 'adjacent': return f'{who_name(c["a"])}与{who_name(c["b"])}相邻'
    if t == 'unit_stat':
        st = {7:'HP'}.get(c['stat'], f'属性{c["stat"]}')
        cmp = {0:'≥', 1:'<', 2:'='}.get(c['cmp'],'?')
        return f'{who_name(c["who"])}的{st}{cmp}{c["v"]}'
    if t == 'turn':
        cmp = {0:'≥', 1:'<', 2:'='}.get(c['cmp'],'?')
        return f'第{c["n"]}回合{cmp}当前回合'
    if t == 'phase': return {0:'曹操军回合',1:'友军回合',2:'敌军回合'}.get(c['n'], f'回合{c["n"]}')
    if t == 'count':
        camp = {0:'我军',1:'友军',2:'敌军',4:'我军+友军',5:'敌军',6:'全部部队'}.get(c['kind'], '部队')
        cmp = {0:'≥', 1:'<', 2:'='}.get(c['cmp'], '?')
        area = f'区域内' if c['area'] else ''
        return f'{area}{camp}数量{cmp}{c["n"]}'
    if t == 'else': return '其他情形'
    return None

def ctx_text(conds):
    out = []
    for c in conds:
        if c.get('type') == 'unit' or c.get('type') == 'opt': continue
        s = cond_short(c)
        if s: out.append(s)
        elif c.get('type') not in ('always',): out.append(c.get('label') or '条件')
    return ' · '.join(dict.fromkeys(out))

# ---- analysis ----
def analyze(sections, stage, st_info):
    res = {'choices':[], 'effects':[], 'meta':{}}
    def add_effect(e, conds, opt):
        e['conds'] = [dict(c) for c in conds if c.get('op') not in (0x13,)]
        if opt: e['opt'] = opt
        res['effects'].append(e)
    def op_effects(o, a, conds, opt):
        def g(i):
            try: return a[i]
            except: return None
        if o == 0x0B:
            add_effect({'type':'flag','flag':a[0],'val':a[1]}, conds, opt)
        elif o == 0x3A:
            kind, how, v = a[0], a[1], a[2]
            if kind == 2:
                d = v if how == 1 else (-v if how == 2 else ('set', v))
                add_effect({'type':'fame','how':how,'v':v}, conds, opt)
            elif kind == 0:
                add_effect({'type':'gold','how':how,'v':v}, conds, opt)
        elif o == 0x3D:
            it = a[0]
            if 0 <= it < 0x68:
                add_effect({'type':'item','src':'op3d','item':it,'name':iname(it),'lv':a[1],'show':a[2],'receiver':a[3],'treasure':item_treasure.get(it,False)}, conds, opt)
        elif o == 0x59:
            lvs = a[0]
            add_effect({'type':'reward','gold':700+100*st_info.get('kelv',0)+a[0],'money_base':a[0],
                        'items':[{'item':a[1],'name':iname(a[1]),'lv':a[2],'treasure':item_treasure.get(a[1],False)},
                                 {'item':a[3],'name':iname(a[3]),'lv':a[4],'treasure':item_treasure.get(a[3],False)},
                                 {'item':a[5],'name':iname(a[5]),'lv':a[6],'treasure':item_treasure.get(a[5],False)}],
                        'receiver':a[7]}, conds, opt)
        elif o == 0x3B:
            p, mode, adj = a[0], a[1], a[2]
            if p < 0x200:
                add_effect({'type':'leave' if mode in (0xFF,0xFFFF) else 'join','person':p,'name':pname(p),'adj':adj}, conds, opt)
        elif o == 0x3E:
            i = 0
            while i + 5 < len(a):
                p = a[i]
                vals = [a[i+1], a[i+3], a[i+5]]
                lvs = [a[i+2], a[i+4], 0]
                got = []
                for slot, val, lv in zip(['weapon','armor','acc'], vals, lvs):
                    if val in (0,0xFFFF): continue
                    if val == 1: got.append({'slot':slot,'item':None}); continue
                    it = val - 2 if slot == 'weapon' else (val + 0x24 if slot == 'armor' else val + 0x33)
                    if 0 <= it < 0x68:
                        got.append({'slot':slot,'item':it,'name':iname(it),'lv':lv,'treasure':item_treasure.get(it,False)})
                if got and p < 0x200:
                    add_effect({'type':'equip','person':p,'name':pname(p),'items':got}, conds, opt)
                i += 6
        elif o == 0x11:
            add_effect({'type':'jump','target':a[0]+1}, conds, opt)
        elif o == 0x0F:
            add_effect({'type':'ending','id':a[0]}, conds, opt)
        elif o == 0x67:
            t = gbk(a[1]) if len(a) > 1 else ''
            res['meta']['chapter_card'] = {'idx':a[0],'title':t}
        elif o == 0x18:
            t = gbk(a[0])
            if 'chapter_name' not in res['meta']: res['meta']['chapter_name'] = t
            res['meta'].setdefault('titles',[]).append(t)
        elif o == 0x17:
            res['meta'].setdefault('places',[]).append(gbk(a[0]))
        elif o == 0x45:
            res['meta']['battle'] = {'turn_limit':a[2],'level_mod':a[3],'win_target':a[5],'lose_target':a[7]}
        elif o == 0x19:
            res['meta']['victory_text'] = gbk(a[0])
        elif o == 0x1A:
            res['meta']['objective'] = gbk(a[0])
        elif o == 0x06:
            res['meta'].setdefault('camps',[]).append(a[:2])
        elif o == 0x46:
            # units list
            res['meta'].setdefault('units46',[]).extend(a)
        elif o == 0x47:
            res['meta'].setdefault('units47',[]).extend(a)

    def new_choice(at, args, conds, section, block):
        prompt = gbk(args[0])
        opts = [x.strip().strip('.').strip() for x in prompt.replace('\r','').split('\n') if x.strip()]
        rec = {'id': f'{stage}:{section}:{block}:{at}', 'stage':stage, 'section':section, 'block':block,
               'at': hex(at), 'prompt': prompt, 'options': opts, 'cond_text': ctx_text(conds),
               'branches': {str(k):[] for k in range(1, len(opts)+1)}, 'common':[]}
        res['choices'].append(rec)
        return rec

    def walk(stmts, conds, section, block, opt=None, cur=None):
        prev = None
        i = 0
        while i < len(stmts):
            st = stmts[i]
            if st['k'] == 'op':
                o = st['op']; a = st['args']
                if o == 0x12:
                    rec = new_choice(st['at'], a, conds, section, block)
                    j = i + 1
                    while j < len(stmts) and stmts[j]['k'] == 'if' and stmts[j]['op'] == 0x13:
                        br = stmts[j]; k = str(br['args'][0])
                        walk(br['body'], conds + [{'op':0x13,'args':br['args'],'neg':False}], section, block, opt=(rec['id'], int(k)), cur=rec)
                        j += 1
                    cur = rec
                    i = j; continue
                op_effects(o, a, conds, opt)
            else:
                o = st['op']; a = st['args']
                if o == 0x12:
                    rec = new_choice(st['at'], a, conds, section, block)
                    sub_conds = conds + [{'op':0x12,'args':a,'neg':False}]
                    for sb in st['body']:
                        if sb['k'] == 'if' and sb['op'] == 0x13:
                            k = str(sb['args'][0])
                            walk(sb['body'], sub_conds + [{'op':0x13,'args':sb['args'],'neg':False}], section, block, opt=(rec['id'], int(k)), cur=rec)
                        else:
                            walk([sb], sub_conds, section, block, opt=opt, cur=cur)
                    cur = rec
                elif o == 0x13:
                    walk(st['body'], conds + [cond_desc(st) | {'args':a}], section, block, opt=opt, cur=cur)
                elif o == 3:
                    # else of previous if
                    pv = prev if prev else {'op':2,'args':[],'type':'always'}
                    c = {'op':3,'args':[],'neg':True,'type':'else','prev':pv}
                    walk(st['body'], conds + [c], section, block, opt=opt, cur=cur)
                else:
                    c = cond_desc(st)
                    c['args'] = a
                    walk(st['body'], conds + [c], section, block, opt=opt, cur=cur)
                    prev = c
            i += 1

    for si, blocks in enumerate(sections):
        for bi, blk in enumerate(blocks):
            conds = []
            for hc in blk['head']:
                cd = cond_desc(hc)
                cd['args'] = hc['args']
                conds.append(cd)
            walk(blk['body'], conds, si, bi)
    # attach branches
    def attach(rec):
        cid = rec['id']
        for e in res['effects']:
            if e.get('opt') and e['opt'][0] == cid:
                k = str(e['opt'][1])
                rec['branches'].setdefault(k, []).append({kk: vv for kk, vv in e.items() if kk not in ('conds', 'opt')})
    for rec in res['choices']:
        attach(rec)
    return res


# ----- 全阶段抽取 -----

def stage_file(kind, k):
    # kind R/S, k = index
    return f'{kind}_{k//10}{k%10}.EEX'

stages = {}
for k in range(59):
    fn = f'R_{k//10}{k%10}.EEX'
    n = k*2
    secs = parse_script(D+'/'+fn)
    res = analyze(secs, n, {'kelv': 1})
    stages[n] = {'n': n, 'kind':'story', 'file':fn, 'res':res}
for k in range(58):
    fn = f'S_{k//10}{k%10}.EEX'
    n = k*2+1
    secs = parse_script(D+'/'+fn)
    res = analyze(secs, n, {'kelv': 1})
    stages[n] = {'n': n, 'kind':'battle', 'file':fn, 'res':res}

# titles
for n, s in stages.items():
    if s['kind'] == 'battle':
        s['title'] = imsg(250 + (n//2))
    else:
        meta = s['res'].get('meta', {})
        s['title'] = meta.get('chapter_name') or ('' if n else '')
    s['chapter_card'] = s['res'].get('meta', {}).get('chapter_card')


# ----- 生成攻略数据 -----

# ---------- stage titles / chapters ----------
def first_comment(sections):
    for blk in sections[0][:1]:
        for h in blk['head']:
            if h['op'] == 2:
                a = h['args'][0]
                if isinstance(a, tuple):
                    t = a[1].decode('gbk', 'replace').strip()
                    if t: return t
    return ''
_TITLE_COMMENTS = {}
for n, s in stages.items():
    if s['kind'] == 'story' and not s.get('title'):
        _TITLE_COMMENTS[n] = first_comment(parse_script(D + '/' + s['file']))
        s['title'] = _TITLE_COMMENTS.get(n) or f'（第{n}关）'

CHAPTERS = [
    {"id": "p",  "label": "序章",   "title": "",         "from": 0,   "to": 1,   "route": "shared"},
    {"id": "c1", "label": "第一章", "title": "霸王诞生", "from": 2,   "to": 29,  "route": "shared"},
    {"id": "c2", "label": "第二章", "title": "河北之争", "from": 30,  "to": 49,  "route": "shared"},
    {"id": "c3", "label": "第三章", "title": "三国鼎立", "from": 50,  "to": 69,  "route": "shared"},
    {"id": "ch", "label": "终章",   "title": "天下统一", "from": 70,  "to": 91,  "route": "history"},
    {"id": "cf", "label": "终章",   "title": "魔王复活", "from": 92,  "to": 115, "route": "fantasy"},
    {"id": "ce", "label": "最终关", "title": "迎接新时代", "from": 116, "to": 116, "route": "shared"},
]
def chapter_of(n):
    for c in CHAPTERS:
        if c['from'] <= n <= c['to']: return c
    return CHAPTERS[-1]

# ---------- flag origins (choice options only) ----------
# flag -> list of {"stage", "label", "val"}
flag_origin = collections.defaultdict(list)
for n, s in sorted(stages.items()):
    for ch in s['res']['choices']:
        opts = ch['options']
        for k, effs in ch['branches'].items():
            for e in effs:
                if e['type'] == 'flag':
                    lab = opts[int(k)-1] if 0 < int(k) <= len(opts) else f'选项{k}'
                    flag_origin[e['flag']].append({'stage': n, 'label': lab, 'val': e['val']})

# ---------- helpers for condition text ----------
def flag_label(f, need_val):
    """人类可读的旗标来源。只有 >=256 的持久旗标才可跨阶段引用；0..255 每关都会清空，含义随关卡变化，不能引用。"""
    if f < 256: return None
    lst = [o for o in flag_origin.get(f, []) if o['val'] == need_val]
    if len(lst) == 1: return '选「%s」' % lst[0]['label']
    return None

def cond_text(conds):
    parts = []
    for c in conds:
        t = c.get('type'); neg = c.get('neg', False)
        if t in ('always', 'choice_prompt'): continue
        if t == 'flags':
            if neg:
                # negate lists
                on, off = c.get('off', []), c.get('on', [])
            else:
                on, off = c.get('on', []), c.get('off', [])
            ps = []
            for f in on:
                if f == 0: ps.append('胜利'); continue
                if f == 1: ps.append('失败'); continue
                l = flag_label(f, 1)
                ps.append(l if l else ('旗标%d开' % f))
            for f in off:
                if f == 0: continue
                l = flag_label(f, 0)
                ps.append(l if l else ('旗标%d关' % f))
            if ps: parts.append('且'.join(dict.fromkeys(ps)))
        elif t == 'else':
            prev = c.get('prev')
            if prev:
                s = cond_text([dict(prev, neg=not prev.get('neg', False))])
                if s: parts.append(s)
        else:
            s = cond_short(c)
            if s: parts.append(('非(%s)' % s) if neg else s)
    return ' · '.join(dict.fromkeys(p for p in parts if p))

# ---------- effect -> UI text ----------
def ui_effect(e, stg):
    t = e['type']
    if t == 'fame':
        how, v = e['how'], e['v']
        if how == 1: return {'type': 'fame', 'delta': v, 'text': '史实值 +%d' % v, 'tone': 'up'}
        if how == 2: return {'type': 'fame', 'delta': -v, 'text': '史实值 %d' % (-v), 'tone': 'down'}
        return {'type': 'fame', 'delta': 0, 'text': '史实值 = %d' % v, 'tone': 'neutral'}
    if t == 'gold':
        how, v = e['how'], e['v']
        if how == 0: return {'type': 'gold', 'delta': None, 'text': '金钱 = %d' % v}
        d = v if how == 1 else -v
        return {'type': 'gold', 'delta': d, 'text': '金钱 %+d' % d}
    if t == 'item':
        lv = e.get('lv', 0xFFFF)
        extra = ''
        if lv not in (0, 0xFFFF): extra = ' Lv%d' % lv
        return {'type': 'item', 'item': e['item'], 'treasure': bool(e.get('treasure')),
                'text': '获得「%s」%s' % (e['name'], extra)}
    if t == 'reward':
        out = []
        out.append({'type': 'reward', 'text': '奖励金（700 + 曹操等级×100 + %d）' % e.get('money_base', 0)})
        for it in e['items']:
            if it['item'] in (0xFFFF,): continue
            lv = it.get('lv', 0xFFFF)
            extra = (' Lv%d' % lv) if lv not in (0, 0xFFFF) else ''
            out.append({'type': 'item', 'item': it['item'], 'treasure': bool(it.get('treasure')),
                        'text': '获得「%s」%s' % (it['name'], extra)})
        return out
    if t == 'join': return [{'type': 'join', 'person': e['person'], 'text': '加入：%s' % e['name']}]
    if t == 'leave': return [{'type': 'leave', 'person': e['person'], 'text': '离队：%s' % e['name']}]
    if t == 'equip':
        out = []
        for it in e['items']:
            if it.get('item') is None:
                out.append({'type': 'equip', 'text': '%s 卸下装备' % e['name']})
            else:
                out.append({'type': 'equip', 'person': e['person'], 'item': it['item'],
                            'treasure': bool(it.get('treasure')),
                            'text': '获得并装备「%s」（%s）' % (it['name'], e['name'])})
        return out
    if t == 'jump':
        tgt = e['target']
        ts = stages.get(tgt)
        nm = ts['title'] if ts else ''
        return [{'type': 'jump', 'target': tgt, 'text': '转往第 %d 关「%s」' % (tgt, nm)}]
    if t == 'ending':
        names = {0: '史实线 · 史实值 ≥ 85', 1: '史实线 · 史实值 < 85', 2: '幻想线'}
        return [{'type': 'ending', 'ending': e['id'], 'text': '结局：%s' % names.get(e['id'], '结局 %d' % e['id'])}]
    if t == 'flag':
        f, v = e['flag'], e['val']
        if f == 0 and v == 1: return {'type': 'battle_end', 'text': '本关结束（视为胜利，进入下一关）'}
        if f == 1 and v == 1: return {'type': 'battle_lose', 'text': '本关失败'}
        return None
    return None

# ---------- collect all effects for BFS ----------
effect_rows = []  # (stage, effect)
for n in sorted(stages):
    for e in stages[n]['res']['effects']:
        effect_rows.append((n, e))

MATERIAL = ('item', 'join', 'leave', 'equip', 'jump', 'ending', 'fame', 'gold', 'reward')
DERIVED_TYPES = ('item', 'join', 'leave', 'equip', 'jump', 'ending')
AVOID_TYPES = ('item', 'join', 'leave', 'equip', 'ending')

def flag_cond_sets(e):
    ons, offs = set(), set()
    for c in e.get('conds', []) or []:
        if c.get('type') == 'flags':
            ons.update(c.get('on', [])); offs.update(c.get('off', []))
    return ons, offs

def user_effect_text(e):
    u = ui_effect(e, None)
    if isinstance(u, list): return (u[0]['text'] if u else '')
    return u['text'] if u else None

def cond_text_raw(conds):
    """不给旗标套选项标签的原始条件文本（用于连锁路径）"""
    parts = []
    for c in conds:
        t = c.get('type'); neg = c.get('neg', False)
        if t in ('always', 'choice_prompt'): continue
        if t == 'flags':
            on, off = c.get('off', []), c.get('on', [])
            if not neg: on, off = c.get('on', []), c.get('off', [])
            for f in on:
                parts.append('胜利' if f == 0 else ('失败' if f == 1 else '旗标%d开' % f))
            for f in off:
                if f != 0: parts.append('旗标%d关' % f)
        elif t == 'else':
            prev = c.get('prev')
            if prev:
                x = cond_text_raw([dict(prev, neg=not prev.get('neg', False))])
                if x: parts.append(x)
        else:
            x = cond_short(c)
            if x: parts.append(x)
    return ' · '.join(dict.fromkeys(parts))

def consequences(n0, direct_effects, opt_key):
    start = [(e['flag'], e['val']) for e in direct_effects if e['type'] == 'flag']
    seen_flags = set(); seen_out = set()
    out = []
    q = [(f, v, n0, ()) for f, v in start]
    qi = 0
    while qi < len(q):
        f, v, src, path = q[qi]; qi += 1
        if (f, v) in seen_flags: continue
        seen_flags.add((f, v))
        for (m, e) in effect_rows:
            if m < src: continue
            if f < 256 and m != src: continue
            ons, offs = flag_cond_sets(e)
            hit = (v == 1 and f in ons) or (v == 0 and f in offs)
            hit_avoid = (v == 1 and f in offs) or (v == 0 and f in ons)
            if not (hit or hit_avoid): continue
            if e.get('opt') and e['opt'][0] == opt_key: continue
            step = cond_text_raw(e.get('conds', []))
            npath = path + ((m, step),) if step else path
            if e['type'] == 'flag':
                if hit: q.append((e['flag'], e['val'], m, npath))
                continue
            if e['type'] not in DERIVED_TYPES: continue
            u = ui_effect(e, stages[m])
            if not u: continue
            items = u if isinstance(u, list) else [u]
            for it in items:
                tt = it.get('type')
                if hit_avoid and tt not in AVOID_TYPES: continue
                txt = it.get('text')
                if not txt: continue
                kind = 'avoid' if hit_avoid else 'then'
                steps = []
                for (sm, sc) in npath:
                    if (sm, sc) not in steps: steps.append((sm, sc))
                cond = ' · '.join(x for x in dict.fromkeys([sc for _, sc in steps]) if x)
                key = (m, kind, txt, cond)
                if key in seen_out: continue
                seen_out.add(key)
                out.append({'stage': m, 'stage_title': stages[m]['title'], 'kind': kind, 'text': txt,
                            'type': tt, 'cond': cond,
                            'path': [{'stage': sm, 'cond': sc} for sm, sc in steps]})
    return out

# ---------- build per-stage ----------
out_stages = []
for n in sorted(stages):
    s = stages[n]
    ch = chapter_of(n)
    items = {
        'n': n, 'file': s['file'], 'kind': s['kind'], 'title': s['title'],
        'chapter': ch['id'], 'route': ch['route'],
        'choices': [], 'treasures': [], 'joins': [], 'leaves': [], 'equips': [],
        'jumps': [], 'notes': [], 'endings': [],
    }
    # battle info
    bm = s['res'].get('meta', {}).get('battle')
    if bm:
        items['battle'] = {
            'turn_limit': bm.get('turn_limit'),
            'level_mod': bm.get('level_mod'),
            'objective': s['res'].get('meta', {}).get('objective', ''),
            'conditions': s['res'].get('meta', {}).get('victory_text', ''),
        }
    # choices merged by option tuple
    groups = collections.OrderedDict()
    for c in s['res']['choices']:
        key = tuple(c['options'])
        g = groups.setdefault(key, {'prompt': c['prompt'], 'options': c['options'], 'occ': [], 'effect_sets': [[] for _ in c['options']], 'flags_sets': [{} for _ in c['options']], 'conds': []})
        g['occ'].append(c['id'])
        ct = c['cond_text']
        if ct and ct not in g['conds']: g['conds'].append(ct)
        for k, effs in c['branches'].items():
            idx = int(k) - 1
            if idx < 0 or idx >= len(g['effect_sets']): continue
            for e in effs:
                if e['type'] == 'flag' and e['flag'] >= 256:
                    prev = g['flags_sets'][idx].get(str(e['flag']))
                    if prev is None or prev == e['val']:
                        g['flags_sets'][idx][str(e['flag'])] = e['val']
                u = ui_effect(e, s)
                if not u: continue
                for it in (u if isinstance(u, list) else [u]):
                    if it not in g['effect_sets'][idx]:
                        g['effect_sets'][idx].append(it)
    choices_out = []
    for key, g in groups.items():
        c_out = {'prompt': g['prompt'], 'options': [], 'when': g['conds'], 'id': g['occ'][0]}
        for i, txt in enumerate(g['options']):
            # downstream: use union of direct flag effects for this option across occurrences
            # rebuild direct effect objects from effect_sets flags: easier: collect direct flag effects from raw
            direct = []
            for c in s['res']['choices']:
                if tuple(c['options']) != key: continue
                for e in c['branches'].get(str(i+1), []):
                    if e['type'] == 'flag': direct.append(e)
            m = choices_out and c_out or c_out
            cons = consequences(n, direct, g['occ'][0]) if direct else []
            c_out['options'].append({'text': txt, 'effects': g['effect_sets'][i], 'flags': g['flags_sets'][i], 'after': cons})
        choices_out.append(c_out)
    items['choices'] = choices_out

    # treasures / joins / leaves / equips from all effects
    seen_t = set()
    def add_treasure(item, name, how, conds):
        k = (item, name, how)
        if k in seen_t: return
        seen_t.add(k)
        items['treasures'].append({'item': item, 'name': name, 'how': how, 'cond': cond_text(conds)})
    for e in s['res']['effects']:
        conds = e.get('conds', [])
        if e['type'] == 'item' and e.get('treasure'):
            add_treasure(e['item'], e['name'], '剧情/事件获得', conds)
        elif e['type'] == 'reward':
            for it in e['items']:
                if it['item'] != 0xFFFF and it.get('treasure'):
                    add_treasure(it['item'], it['name'], '战斗奖励', conds)
        elif e['type'] == 'equip':
            for it in e['items']:
                if it.get('treasure') and it.get('item') is not None:
                    add_treasure(it['item'], it['name'], '剧情装备（加入时持有）', conds)
        elif e['type'] == 'join':
            rec = {'person': e['person'], 'name': e['name'], 'cond': cond_text(conds)}
            if rec not in items['joins']: items['joins'].append(rec)
        elif e['type'] == 'leave':
            rec = {'person': e['person'], 'name': e['name'], 'cond': cond_text(conds)}
            if rec not in items['leaves']: items['leaves'].append(rec)
        elif e['type'] == 'jump' and not e.get('opt'):
            rec = {'target': e['target'], 'target_title': stages.get(e['target'], {}).get('title', ''), 'cond': cond_text(conds)}
            if rec not in items['jumps']: items['jumps'].append(rec)
        elif e['type'] == 'ending':
            rec = {'id': e['id'], 'cond': cond_text(conds)}
            if rec not in items['endings']: items['endings'].append(rec)
    # normal next
    items['next'] = n + 1 if n < 116 else None
    if len(items['jumps']) == 1 and items['jumps'][0]['cond'] == '胜利':
        items['next'] = items['jumps'][0]['target']
        items['jumps'] = []
    out_stages.append(items)

for x in out_stages:
    if 65 <= x['n'] <= 91: x['route'] = 'history'
    elif 92 <= x['n'] <= 115: x['route'] = 'fantasy'
    else: x['route'] = 'shared'

# synthetic: 重制版在 64 阶段的路线选择（engine route_step，不在 EEX 脚本里）
for x in out_stages:
    if x['n'] == 64:
        x['choices'].append({
            'prompt': '史实·幻想分歧点（重制版便利选项）',
            'note': '引擎新增：第 64 关开始时询问；原版按史实值自动判定（<16 走幻想线）',
            'when': [],
            'id': '64:route_step',
            'options': [
                {'text': '按历史值（原作）', 'effects': [{'type': 'fame', 'tone': 'up', 'text': '按当前史实值判定：≥16 走史实线，<16 走幻想线'}], 'flags': {}, 'after': []},
                {'text': '史实路线', 'effects': [{'type': 'jump', 'target': 65, 'text': '走史实线：第 65 关「张鲁讨伐战」开始'}], 'flags': {}, 'after': []},
                {'text': '幻想路线（魔王诸葛亮）', 'effects': [{'type': 'jump', 'target': 92, 'text': '转往第 92 关「死兆星的光芒」'}], 'flags': {}, 'after': []},
            ],
        })

guide = {
    'meta': {'stages': 117, 'stage_count': 117, 'last': 116,
             'note': '由 data/ 下的 EEX/IMSG/DATA 脚本静态提取；仅本地使用，不提交派生数据'},
    'chapters': CHAPTERS,
    'stages': out_stages,
}

with open(OUT, 'w', encoding='utf-8') as f:
    json.dump(guide, f, ensure_ascii=False, indent=1)

print('stages', len(out_stages))
print('choices', sum(len(x['choices']) for x in out_stages))
print('treasure entries', sum(len(x['treasures']) for x in out_stages), 'unique items', len(set(t['item'] for x in out_stages for t in x['treasures'])))
print('joins', sum(len(x['joins']) for x in out_stages), 'leaves', sum(len(x['leaves']) for x in out_stages))
print('jumps', sum(len(x['jumps']) for x in out_stages))

# ----- 物品/人物资料 -----

# ---------- DATA.E5 ----------
dd=open(DATA+'DATA.E5','rb').read()
es=ls12.entries(dd)
secs=[ls12.unpack(dd,*e) for e in es]
persons_raw=secs[0]; items=secs[1]; jobs=secs[3]
GUIDE=json.load(open(RES+'guide-data.json',encoding='utf-8'))

def gbk(b):
    e=b.find(b'\0')
    if e<0: e=len(b)
    return b[:e].decode('gbk','replace')

# IMSG
IM=open(DATA+'IMSG.E5','rb').read()
STRIDE=216 if len(IM)%216==0 else 200
def imsg(i):
    if i<0 or i>=len(IM)//STRIDE: return ''
    r=IM[i*STRIDE:(i+1)*STRIDE]; e=r.find(b'\0')
    return r[:e if e>=0 else len(r)].decode('gbk','replace')

def pname(pid):
    r=persons_raw[pid*32:(pid+1)*32]
    return gbk(r[:13]) if len(r)>=32 else ''

def item_name(id):
    r=items[id*25:(id+1)*25]
    return gbk(r[:17]) if len(r)>=25 else ''

# ---------- item effect logic (port of equip.rs / officer.rs) ----------
TYPE_NAMES=['剑','枪','弓','棍','炮车','扇','宝剑','铠甲','衣服','辅助','道具']
EFFECT_NAMES=["每回合恢复HP","每回合恢复MP","每回合恢复状态","每回合获得Exp","每回合获得武器Exp","每回合获得防具Exp","攻击力辅助","精神力辅助","防御力辅助","爆发力辅助","士气辅助","HP辅助","MP辅助","获得Exp辅助","移动力辅助","突击移动","恶路移动","混乱移动","毒攻击","麻痹攻击","封策攻击","攻击命中辅助","反击反击","会心攻击","间接攻击","穿刺攻击","无反击攻击","骑兵攻击","引导攻击","火系策略辅助","风系策略辅助","MP节约","禁酒可能","策略模仿","策略命中辅助","攻击防御辅助","策略防御辅助","全防御辅助","间接防御","会心防御","二次防御","策略伤害减免","MP防御","间接伤害减免","自动使用豆","恢复HP","恢复MP","恢复混乱","解毒","解除麻痹","解除封策","恢复状态","武力上升","智力上升","统率力上升","敏捷性上升","运气上升","等级上升","职业上升","","攻击（火）","攻击（水）","攻击（地）","攻击（风）","攻击","吸收HP","吸收MP","能力下降","防御下降","敏捷下降","士气下降","能力上升"]
GROUP_NAMES=['君主系','步兵系','弓兵系','骑兵系','弓骑兵系','炮车系','武术家系','贼兵系','策士系','风水师系','道士系','骑马策士系','舞姬系']

def item_cat(t):
    if t<=0x0D: return 0
    if t<=0x11: return 1
    if t<=0x3E: return 2
    return 3

def item_stat(id):
    t=items[id*25+17]
    if 0<=t<=9 or t==0x18: return 0
    if 0x0A<=t<=0x0D or t==0x19: return 2
    if 0x0E<=t<=0x11 or t==0x1A: return 1
    if t==0x1B: return 3
    if t==0x1C: return 4
    if t==0x1D: return 5
    if t==0x1E: return 6
    if t==0x20: return 7
    if t==0x1F: return 8
    return None

def item_unique(id):
    t=items[id*25+17]
    return t<0x12 and (t&1)==1

def item_power(id, lv):
    base=items[id*25+21]; grow=items[id*25+23]
    if item_cat(items[id*25+17])>=2: return base
    v=base
    for _ in range(1,max(1,lv)): v=min(255,v+grow)
    return v

def special_text(id):
    t=items[id*25+17]
    if not item_unique(id) and t<0x12: return ''
    kind = items[id*25+18] if item_cat(t)<2 else t
    idx = (kind-0x12)
    name = EFFECT_NAMES[idx] if 0<=idx<len(EFFECT_NAMES) else ''
    v = items[id*25+22] if item_unique(id) else items[id*25+21]
    k = (kind-0x12) & 0xFFFFFFFF
    if 6<=k<=0xE or k in (0x2D,0x2E) or 0x34<=k<=0x38:
        s = 'ALL' if v==0xFF else ('--' if v==0 else '+%d'%v)
        val = v
    elif k==0x15 or 0x22<=k<=0x25:
        s='+%d%%'%v; val=v
    elif k in (0x29,0x2B):
        s='-%d%%'%v; val=v
    else:
        s='--'; val=0
    if val==0: return name
    if val==0xFF: return '%s (%s)'%(name,s)
    return '%s %s'%(name,s)

def effect_text(id, lv=1):
    st=item_stat(id)
    if st==0: return '攻击力 +%d'%item_power(id,lv)
    if st==1: return '防御力 +%d'%item_power(id,lv)
    if st==2: return '精神力 +%d'%item_power(id,lv)
    return special_text(id)

def extra_text(id):
    return special_text(id) if item_unique(id) else ''

def equip_groups(id):
    t=items[id*25+17]; cat=item_cat(t)
    out=[]
    for g in range(13):
        if cat in (0,1):
            if jobs[g*3*27+9+t]: out.append(GROUP_NAMES[g])
        elif cat==2:
            if items[id*25+23]==0xFF or items[id*25+23]==g: out.append(GROUP_NAMES[g])
    return out

# ---------- item bonus for person capability ----------
def item_bonus(id, lv, stat):
    b=0
    if item_stat(id)==stat: b+=item_power(id,lv)
    if item_unique(id):
        k=items[id*25+18]
        m={0x18:0,0x19:2,0x1A:1,0x1B:3,0x1C:4,0x1D:5,0x1E:6,0x1F:8,0x20:7}
        if m.get(k)==stat: b+=items[id*25+22]
    return b

# ---------- icons ----------
def png_data_url(w,h,rgba):
    raw=b''.join(b'\x00'+rgba[y*w*4:(y+1)*w*4] for y in range(h))
    def chunk(t,d):
        return struct.pack('>I',len(d))+t+d+struct.pack('>I',zlib.crc32(t+d)&0xffffffff)
    return 'data:image/png;base64,'+base64.b64encode(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',w,h,8,6,0,0,0))+chunk(b'IDAT',zlib.compress(raw,9))+chunk(b'IEND',b'')).decode()

IC=open(DATA+'ICONS.BIN','rb').read()
o=4; groups=[]
for gi in range(5):
    n=struct.unpack_from('<H',IC,o)[0]; o+=2; imgs=[]
    for k in range(n):
        w,h=struct.unpack_from('<HH',IC,o); o+=4
        pal=IC[o:o+768]; o+=768
        px=IC[o:o+w*h]; o+=w*h
        imgs.append((w,h,pal,px))
    groups.append(imgs)

def icon_of_item(id, scale=2):
    k=items[id*25+20]
    idx=k*2+1
    if idx>=len(groups[0]): return ''
    w,h,pal,px=groups[0][idx]
    W,H=w*scale,h*scale
    rgba=bytearray(W*H*4)
    for y in range(h):
        for x in range(w):
            c=px[y*w+x]
            if c==0: continue
            r,g,b=pal[c*3],pal[c*3+1],pal[c*3+2]
            for dy in range(scale):
                for dx in range(scale):
                    p=((y*scale+dy)*W+(x*scale+dx))*4
                    rgba[p]=r; rgba[p+1]=g; rgba[p+2]=b; rgba[p+3]=255
    return png_data_url(W,H,bytes(rgba))

# ---------- treasure items ----------
_ids=set(t['item'] for s in GUIDE['stages'] for t in s['treasures'])
for _i in range(len(items)//25):
    if items[_i*25+17]>=0x3F: _ids.add(_i)
treas_ids=sorted(_ids)
items_out={}
for id in treas_ids:
    t=items[id*25+17]; cat=item_cat(t)
    catname={0:'武器',1:'防具',2:'辅助',3:'道具'}[cat]
    ty_idx = (t>>1) if t<0x12 else (9 if t<0x3F else 10)
    items_out[str(id)]={
        'name':item_name(id),
        'cat':catname,
        'type':TYPE_NAMES[ty_idx],
        'price': '---' if items[id*25+19]==0xFF else items[id*25+19]*100,
        'unique': bool(item_unique(id)),
        'effect': effect_text(id, 1),
        'extra': extra_text(id),
        'desc': imsg(id),
        'equip': equip_groups(id),
        'icon': icon_of_item(id, 2),
    }
print('items', len(items_out), 'with icon', sum(1 for v in items_out.values() if v['icon']))
for id in list(treas_ids)[:6]:
    v=items_out[str(id)]; print(' ', v['name'], v['cat'], v['type'], v['price'], '|', v['effect'], '|', v['extra'], '|', v['desc'][:40], '| equip', v['equip'])

# ---------- persons ----------
pids=set()
for s in GUIDE['stages']:
    for j in s['joins']: pids.add(j['person'])
    for l in s['leaves']: pids.add(l['person'])
print('persons', sorted(pids), len(pids))

# ---------- person profiles (icon = HD face jpg via sips) ----------
import tempfile
FACE_TMP = RES + 'face_jpg'
os.makedirs(FACE_TMP, exist_ok=True)
PERSONS = {}
for pid in sorted(pids):
    r = persons_raw[pid*32:(pid+1)*32]
    b = lambda i: r[i] if i < len(r) else 0
    face_val = struct.unpack_from('<H', r, 13)[0]
    level = max(b(27), 1)
    job = b(26)
    stats = [b(18), b(19), b(20), b(21), b(22)]
    hp = min(struct.unpack_from('<H', r, 23)[0], 500)
    mp = min(b(25), 250)
    w_id, a_id, acc_id = b(29), b(30), b(31)

    def bonus(stat):
        s = 0
        if w_id != 0xFF: s += item_bonus(w_id, 1, stat)
        if a_id != 0xFF: s += item_bonus(a_id, 1, stat)
        if acc_id != 0xFF: s += item_bonus(acc_id, 1, stat)
        return s & 0xFF

    def value(stat, cap):
        return min(stats[stat] + bonus(stat), cap)

    jname = gbk(open(DATA+'JOBS.TXT','rb').read().split(b'\n')[job]) if False else ''
    tiers = []
    if job <= 38:
        fam = job // 3
        tids = [fam*3, fam*3+1, fam*3+2]
    else:
        tids = [job]
    jobs_lines = open(DATA+'JOBS.TXT', encoding='utf-8', errors='replace').read().splitlines()
    for tj in tids:
        tiers.append({'job': tj, 'name': jobs_lines[tj] if tj < len(jobs_lines) else '', 'desc': imsg(350+tj), 'current': tj == job})

    # face image (HD face webp -> jpg 128x160)
    face_id = face_val + 7
    src = MAIN + 'data/hd/ai/face/%d.webp' % face_id
    icon = ''
    if os.path.exists(src):
        dst = FACE_TMP + '/%d.jpg' % pid
        if not os.path.exists(dst):
            try:
                subprocess.run(['sips', '-s', 'format', 'jpeg', '-s', 'formatOptions', '80', '-Z', '160', src, '--out', dst], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            except OSError:
                pass  # 非 macOS 没有 sips：跳过头像缩放
        if os.path.exists(dst):
            icon = 'data:image/jpeg;base64,' + base64.b64encode(open(dst, 'rb').read()).decode()

    PERSONS[str(pid)] = {
        'pid': pid,
        'name': pname(pid),
        'icon': icon,
        'level': level,
        'job': job,
        'jobName': jobs_lines[job] if job < len(jobs_lines) else '',
        'jobDesc': imsg(350+job),
        'tiers': tiers,
        'stats': [v*2 for v in stats],            # 武力·统率·智力·敏捷·运气（游戏面板按 ×2 显示）
        'hp': hp, 'mp': mp,
        'attack': value(0, 400), 'defense': value(1, 400), 'spirit': value(2, 400),
        'burst': value(3, 300), 'morale': value(4, 300),
        'move': jobs[job*27] + bonus(7) if job*27 < len(jobs) else 0,
        'weapon': item_name(w_id) if w_id != 0xFF else '',
        'armor': item_name(a_id) if a_id != 0xFF else '',
        'acc': item_name(acc_id) if acc_id != 0xFF else '',
        'bio': imsg(450+pid),
    }

profiles = {'items': items_out, 'persons': PERSONS}
json.dump(profiles, open(RES + 'profiles.json', 'w', encoding='utf-8'), ensure_ascii=False)
print('persons', len(PERSONS), 'with icon', sum(1 for v in PERSONS.values() if v['icon']))
print('profile json bytes', os.path.getsize(RES + 'profiles.json'))
p0 = PERSONS['0']
print({k: p0[k] for k in ('name','level','jobName','stats','hp','mp','attack','defense','spirit','burst','morale','move','weapon','armor','acc')})
print('bio 0:', p0['bio'][:60])
print('tiers 0:', [(t['job'], t['name'], t['current']) for t in p0['tiers']])
p16 = PERSONS.get('16')
if p16: print('16:', p16['name'], p16['jobName'], p16['stats'], p16['attack'], p16['move'], bool(p16['icon']))


# ----- 兵种特性/立绘 -----

def sc_entry(fn, i):
    d=open(DATA+fn,'rb').read(); es=ls12.entries(d); return ls12.unpack(d,*es[i])

def palette(b):
    p=[[0,0,0] for _ in range(256)]
    SYS_LO=[[0,0,0],[128,0,0],[0,128,0],[128,128,0],[0,0,128],[128,0,128],[0,128,128],[192,192,192],[192,220,192],[166,202,240]]
    SYS_HI=[[255,251,240],[160,160,164],[128,128,128],[255,0,0],[0,255,0],[255,255,0],[0,0,255],[255,0,255],[0,255,255],[255,255,255]]
    for i in range(10): p[i]=SYS_LO[i]
    for i in range(246,256): p[i]=SYS_HI[i-246]
    for i in range(10,246):
        s=b[i*3:i*3+3]
        if len(s)<3: break
        p[i]=[(s[1]>>4)<<4,(s[2]>>4)<<4,(s[0]>>4)<<4]
    return p

def png_bytes(w,h,rgba):
    raw=b''.join(b'\x00'+bytes(rgba[y*w*4:(y+1)*w*4]) for y in range(h))
    def chunk(t,d):
        return struct.pack('>I',len(d))+t+d+struct.pack('>I',zlib.crc32(t+d)&0xffffffff)
    return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',w,h,8,6,0,0,0))+chunk(b'IDAT',zlib.compress(raw,9))+chunk(b'IEND',b'')

dd=open(DATA+'DATA.E5','rb').read(); es=ls12.entries(dd); secs=[ls12.unpack(dd,*e) for e in es]
jobs_b=secs[3]
JOBS=open(DATA+'JOBS.TXT',encoding='utf-8',errors='replace').read().splitlines()
IM=open(DATA+'IMSG.E5','rb').read(); STRIDE=216 if len(IM)%216==0 else 200
def imsg(i):
    if i<0 or i>=len(IM)//STRIDE: return ''
    r=IM[i*STRIDE:(i+1)*STRIDE]; e=r.find(b'\0')
    return r[:e if e>=0 else len(r)].decode('gbk','replace')

PAL=palette(sc_entry('SPALET.E5',0))
atk_d=open(DATA+'UNIT_ATK.E5','rb').read(); atk_es=ls12.entries(atk_d)
_sprite_cache={}
def sprite_uri(idx):
    if idx in _sprite_cache: return _sprite_cache[idx]
    if idx<0 or idx>=len(atk_es): return ''
    data=ls12.unpack(atk_d,*atk_es[idx])
    w,h,frames=64,64,4
    W,H=w*frames,h
    out=bytearray(W*H*4)
    for f in range(frames):
        for y in range(h):
            for x in range(w):
                c=data[f*64*64+y*64+x]
                if c==0: continue
                r,g,b=PAL[c]
                p=((y)*W + (f*w+x))*4
                out[p]=r; out[p+1]=g; out[p+2]=b; out[p+3]=255
    uri='data:image/png;base64,'+base64.b64encode(png_bytes(W,H,out)).decode()
    _sprite_cache[idx]=uri
    return uri

JOB_GROUP=[5,5,5,0,1,2,6,7,8,3,4,5,9,10,11,0x12,0x13,0x14,0xC,0xD,0xE,0xF,0x10,0x11,0x15,0x16,0x17,0x18,0x19,0x1A,0x1B,0x1C,0x1D,0x17,0x17,0x17,0xE,0xE,0xE,0x21,0x22,0x20,0x1F,0x1E,0x17,0x17,0x27,0x23,0x24,0x25,0x26,0x44,0x45]
def unique_group(person, job):
    k=job%3
    if person==0: return ord('(')+k
    if person==1: return ord('+')+k
    if person==2: return ord('.')+k
    if person==3: return 0x4D if k!=0 else 0x39
    if person==0xF: return ord('I')+k
    if person==0x10: return ord('F')+k
    if person==0x11: return ord('1')+k
    if person==0x13: return ord('4')+k
    if person==0x20: return 0x37 if k!=0 else 0x4C
    if person==0x21: return 0x4E if k!=0 else 0x3A
    if person==0x22: return ord(';')
    if person==0x23 or 0xAA<=person<=0xAD: return ord('8')
    if person==0x48: return ord('O')
    if person in (0x4C,99,100): return ord('<')
    if person==0x4D: return ord('?')
    if person==0x51: return ord('A')
    if person==0x65: return ord('C')
    if person==0x77: return ord('B')
    if person==0x95: return ord('D')
    if person in (0xA2,0xA9): return ord('R')
    if person==0xA3: return ord('P')
    if person==0xA4: return ord('Q')
    if person==0xA5: return ord('@')
    if 0xA6<=person<=0xA8: return ord('=')
    return None

def sprite_index(person, job):
    g=unique_group(person, job)
    if g is None: g=JOB_GROUP[job] if job<len(JOB_GROUP) else 0
    if g<0x22: return g*3
    return g+0x44

def range_offsets(kind):
    ortho=[(0,-1),(0,1),(-1,0),(1,0)]
    diag=[(1,-1),(1,1),(-1,1),(-1,-1)]
    cross2=[(-2,0),(2,0),(0,-2),(0,2)]
    def ring(r):
        v=[]
        for k in range(-1,2):
            v += [(k,-r),(k,r),(r,k),(-r,k)]
        return v
    def manhattan(d):
        return [(x,y) for y in range(-d,d+1) for x in range(-d,d+1) if abs(x)+abs(y)==d]
    o=[]
    if kind==0: o+=ortho
    elif kind==1: o+=ortho+diag
    elif kind==2: o+=diag+cross2
    elif kind in (3,0xC):
        if kind==0xC: o+=ortho
        o+=diag+ring(2)+[(-3,0),(3,0),(0,-3),(0,3)]
    elif kind in (4,0xD):
        if kind==0xD: o+=ortho
        o+=diag+ring(2)+ring(3)+[(-2,-2),(2,2),(2,-2),(-2,2)]+[(-4,0),(4,0),(0,-4),(0,4)]
    elif kind==0xE: o+=ring(3)
    elif kind==0xF:
        for k in range(-2,3): o += [(k,-3),(k,3),(3,k),(-3,k)]
    elif kind==5: o+=ortho+cross2
    elif kind==6: o+=ortho+diag+cross2
    elif kind==7: o+=manhattan(4)
    elif kind==8: o+=manhattan(4)+manhattan(5)
    elif kind==9: o+=cross2
    o=sorted(set(o))
    return [[x,y] for x,y in o]

def area_cells(kind, c=(0,0), dir=(-1,0)):
    n4=[(0,-1),(1,0),(0,1),(-1,0)]
    n8=[(0,-1),(1,0),(0,1),(-1,0),(1,-1),(1,1),(-1,1),(-1,-1)]
    v=[c]
    if kind==1: v+= [(c[0]+d[0],c[1]+d[1]) for d in n4]
    elif kind==2: v+= [(c[0]+d[0],c[1]+d[1]) for d in n8]
    elif kind==3: v+= [(c[0]+d[0],c[1]+d[1]) for d in n8] + [(2,0),(-2,0),(0,2),(0,-2)]
    elif kind==4: v.append((c[0]+dir[0],c[1]+dir[1]))
    elif kind==5: v+= [(c[0]+dir[0]*k,c[1]+dir[1]*k) for k in range(1,6)]
    elif kind==6: v+= [(c[0]+dx,c[1]+dy) for dx,dy in range_offsets(0xC)]
    return [[x,y] for x,y in v]

def base_grade(v):
    if v<=24: return 1
    if v<=34: return 2
    if v<=44: return 3
    return 4

def job_group(job):
    if job<0x27: return job//3
    if job<0x35: return job-0x1A
    return 0x1B

GRADES=['X','C','B','A','S']
KINDS=['剑','枪','弓','棍','炮车','扇','宝剑','铠甲','衣服']

def build_tier(pid, base, job):
    row=jobs_b[job*27:(job+1)*27]
    grades=[]
    for i,label in enumerate(['攻击','防御','精神','爆发','士气']):
        cg=min(row[i+2],4)
        ag=base_grade(base[i])
        actual=min((cg+ag)>>1, 4)
        g={'k':label,'v':GRADES[cg],'changed':False}
        if actual!=cg:
            g['changed']=True; g['arrow']='↓' if actual<cg else '↑'; g['alt']=GRADES[actual]
        grades.append(g)
    grades.append({'k':'移动','v':str(row[0]),'changed':False})
    splash=1 if job in (0x10,0x11) else (4 if job==0x2B else 0)
    kinds=KINDS
    def allowed(start,end):
        out=[]
        for i in range(start,end):
            off=9+i*2
            if off+1<27 and (row[off]!=0 or row[off+1]!=0): out.append(kinds[i])
        return out
    w=allowed(0,7); a=allowed(7,9)
    grp=job_group(job)
    counter={1:'被骑兵克 · 克弓兵、弓骑兵',2:'被步兵克 · 克骑兵',4:'被步兵克 · 克骑兵',5:'克骑兵'}.get(grp,'')
    desc=imsg(350+job).replace('１','1').replace('２','2').replace('３','3')
    lvl = ('%d/3'%(job%3+1)) if job<0x27 else '1/1'
    return {
        'job':job, 'name': JOBS[job] if job<len(JOBS) else '', 'desc':desc,
        'level': lvl, 'grades': grades,
        'range': range_offsets(row[1]), 'area': area_cells(splash),
        'weapon': '、'.join(w), 'armor': '、'.join(a), 'counter': counter,
        'sprite': sprite_uri(sprite_index(pid, job)),
    }

prof=json.load(open(RES+'profiles.json',encoding='utf-8'))
GUIDE=json.load(open(RES+'guide-data.json',encoding='utf-8'))
pids=set()
for s in GUIDE['stages']:
    for j in s['joins']: pids.add(j['person'])
    for l in s['leaves']: pids.add(l['person'])
for pid in sorted(pids):
    p=prof['persons'][str(pid)]
    base=[v//2 for v in p['stats']]
    cur=p['job']
    tids=[cur//3*3, cur//3*3+1, cur//3*3+2] if cur<=38 else [cur]
    out_t=[]
    for tj in tids:
        t=build_tier(pid, base, tj); t['current']= (tj==cur); out_t.append(t)
    p['tiers']=out_t

json.dump(prof, open(RES+'profiles.json','w',encoding='utf-8'), ensure_ascii=False)
print('persons', len(pids), 'sprites cached', len(_sprite_cache))
print('json bytes', os.path.getsize(RES+'profiles.json'))
p0=prof['persons']['0']
for t in p0['tiers']:
    print(t['job'], t['name'], t['level'], [g['k']+g['v']+(g.get('alt','') or '') for g in t['grades']], 'range', len(t['range']), 'area', t['area'], 'w', t['weapon'], '| a', t['armor'], '|', t['counter'], '| sprite', bool(t['sprite']))
print('desc', p0['tiers'][0]['desc'][:50])


# ----- 汇总成长数据并输出 guide-data.js -----

def base_grade(v):
    return 1 if v<=24 else (2 if v<=34 else (3 if v<=44 else 4))

dd=open(DATA+'DATA.E5','rb').read(); es=ls12.entries(dd); secs=[ls12.unpack(dd,*e) for e in es]
jobs=secs[3]; jobsraw=jobs
JOBS=open(DATA+'JOBS.TXT',encoding='utf-8',errors='replace').read().splitlines()
GROUP_NAMES=['君主系','步兵系','弓兵系','骑兵系','弓骑兵系','炮车系','武术家系','贼兵系','策士系','风水师系','道士系','骑马策士系','舞姬系']
prof=json.load(open(RES+'profiles.json',encoding='utf-8'))

jobsOut=[]
for ji in range(len(jobs)//27):
    row=jobs[ji*27:(ji+1)*27]
    jobsOut.append({'job':ji,'name':JOBS[ji] if ji<len(JOBS) else '','group':GROUP_NAMES[ji//3] if ji<39 else '特殊兵种',
                    'grades':[row[2+i] for i in range(5)],'move':row[0],'hp':row[7],'mp':row[8]})
prof['jobs']=jobsOut

STN=['武力','统率','智力','敏捷','运气']; ATN=['攻击力','防御力','精神力','爆发力','士气']
for pid,p in prof['persons'].items():
    job=p['job']; row=jobs[job*27:(job+1)*27]
    base=[v//2 for v in p['stats']]   # stats 是显示值的 ×2
    growth=[]
    for gi in range(5):
        cg=row[2+gi]; ab=base_grade(base[gi]); gg=(cg+ab)>>1
        tgt=3 if cg==1 else (4 if cg==2 else 0)
        needDisp = 70 if tgt==3 else (90 if tgt==4 else 0)
        disp=base[gi]*2
        fruits = max(0,-(-(needDisp-disp)//2)) if (tgt and ab<tgt) else -1
        growth.append({'k':STN[gi],'a':ATN[gi],'v':disp,'ag':ab,'cg':cg,'g':gg,'tgt':tgt,'fruits':fruits})
    p['growth']=growth

json.dump(prof, open(RES+'profiles.json','w',encoding='utf-8'), ensure_ascii=False)
G=json.load(open(RES+'guide-data.json',encoding='utf-8'))
outjs='window.GUIDE = '+json.dumps(G,ensure_ascii=False,separators=(',',':')).replace('</','<\\/')+';\nwindow.PROFILE = '+json.dumps(prof,ensure_ascii=False,separators=(',',':')).replace('</','<\\/')+';\n'
open(RES+'guide-data.js','w',encoding='utf-8').write(outjs)
open(os.path.join(str(ROOT),'web','guide-data.js'),'w',encoding='utf-8').write(outjs)
print('guide-data.js bytes', len(outjs))
print('items', len(prof['items']), 'jobs', len(prof['jobs']), 'persons', len(prof['persons']), 'tiers', sum(len(p['tiers']) for p in prof['persons'].values()))
