#!/usr/bin/env python3
# 把游戏内攻略数据（guide-data.json + profiles.json，由原版脚本静态提取）导出为一份
# 纯文字攻略文档：流程攻略 + 宝物/道具说明 + 人物资料 + 兵种介绍。
# 用法：python3 scripts/ai-player/guide-to-markdown.py [guide-data.json] [输出.md]
# 默认读 design/guide/guide-data.json，写 design/guide/walkthrough.md。
import json
import re
import sys
from pathlib import Path


def gbk_imsg(data_path, index):
    """按原版 IMSG 行号读取一条兵种说明；原版资料不存在时返回空串。"""
    try:
        im = (data_path / 'IMSG.E5').read_bytes()
    except OSError:
        return ''
    stride = 216 if len(im) % 216 == 0 else 200
    if index < 0 or index >= len(im) // stride:
        return ''
    row = im[index * stride:(index + 1) * stride]
    end = row.find(b'\0')
    return row[:end if end >= 0 else len(row)].decode('gbk', 'replace')


def job_descriptions(profiles, data_path):
    desc = {}
    for p in profiles.get('persons', {}).values():
        for tier in p.get('tiers', []) or []:
            if tier.get('desc'):
                desc[tier.get('job')] = tier['desc']
    for j in profiles.get('jobs', []):
        job = j.get('job')
        if j.get('desc'):
            desc[job] = j['desc']
        elif job is not None and job not in desc:
            text = gbk_imsg(data_path, 350 + job)
            if text:
                desc[job] = text
    return desc


def append_profiles(out, profiles, stages, data_path):
    """追加宝物/道具、人物、兵种介绍，所有资料仍在同一份文档中。"""
    items = profiles.get('items', {})
    persons = profiles.get('persons', {})
    jobs = profiles.get('jobs', [])

    treasure_places = {}
    for st in stages:
        for t in st.get('treasures', []) or []:
            if t.get('item') is None:
                continue
            extra = []
            if t.get('how'):
                extra.append(str(t['how']))
            if t.get('cond'):
                extra.append(str(t['cond']))
            place = '阶段 %s「%s」' % (st.get('n'), st.get('title', ''))
            if extra:
                place += '（' + '；'.join(extra) + '）'
            treasure_places.setdefault(int(t['item']), []).append(place)

    out.append('')
    out.append('---')
    out.append('')
    out.append('# 附录一：宝物与道具说明')
    out.append('')
    out.append('按物品编号列出全部道具资料；带「宝物」标记的是关卡可获得宝物，并列出可获得它的阶段。')
    out.append('')
    for sid, info in sorted(items.items(), key=lambda kv: int(kv[0])):
        if not isinstance(info, dict):
            continue
        iid = int(sid)
        name = info.get('name') or ('物品%s' % sid)
        cat = info.get('cat') or ''
        typ = info.get('type') or ''
        tags = []
        if cat:
            tags.append(cat + (('/' + typ) if typ else ''))
        if info.get('unique'):
            tags.append('独特')
        if iid in treasure_places:
            tags.append('宝物')
        head = '- **%s**' % name
        if tags:
            head += '（' + '，'.join(tags) + '）'
        parts = []
        if info.get('effect'):
            parts.append('效果：' + str(info['effect']))
        if info.get('extra'):
            parts.append('附加：' + str(info['extra']))
        if info.get('desc'):
            parts.append('说明：' + str(info['desc']))
        if info.get('equip'):
            parts.append('可装备：' + '、'.join(info['equip']))
        out.append(head + ('：' + '；'.join(parts) if parts else ''))
        if iid in treasure_places:
            out.append('  - 可获得：' + '；'.join(treasure_places[iid]))
    out.append('')
    out.append('# 附录二：人物资料')
    out.append('')
    for p in sorted(persons.values(), key=lambda x: x.get('pid', 0)):
        name = p.get('name') or ('人物%s' % p.get('pid', ''))
        out.append('## %s（%s，Lv%s）' % (name, p.get('jobName', ''), p.get('level', '?')))
        out.append('')


        if p.get('bio'):
            out.append('- 列传：' + str(p['bio']))
        stats = p.get('stats') or []
        sn = ['武力', '统率', '智力', '敏捷', '运气']
        if len(stats) >= 5:
            out.append('- 基础能力：' + '，'.join('%s %s' % (sn[i], stats[i]) for i in range(5)))
        out.append('- 战斗能力：HP %s，MP %s，攻击 %s，防御 %s，精神 %s，爆发 %s，士气 %s，移动 %s' % (
            p.get('hp', ''), p.get('mp', ''), p.get('attack', ''), p.get('defense', ''),
            p.get('spirit', ''), p.get('burst', ''), p.get('morale', ''), p.get('move', '')))
        growth = p.get('growth') or []
        if growth:
            out.append('- 成长：' + '；'.join(
                '%s→%s（成长档 %s，当前 %s，目标 %s）' % (
                    g.get('k', ''), g.get('a', ''), g.get('g', ''), g.get('v', ''), g.get('tgt', ''))
                for g in growth if isinstance(g, dict)))
        tiers = p.get('tiers') or []
        if tiers:
            out.append('- 兵种路线：' + ' → '.join('%s（%s）' % (t.get('name', ''), t.get('level', '')) for t in tiers))
        equip = []
        if p.get('weapon'):
            equip.append('武器：' + str(p['weapon']))
        if p.get('armor'):
            equip.append('防具：' + str(p['armor']))
        if p.get('acc'):
            equip.append('辅助：' + str(p['acc']))
        if equip:
            out.append('- 初始装备：' + '；'.join(equip))
        out.append('')

    out.append('# 附录三：兵种介绍')
    out.append('')
    desc = job_descriptions(profiles, data_path)
    grades = ['攻击', '防御', '精神', '爆发', '士气']
    gl = {1: 'C', 2: 'B', 3: 'A', 4: 'S'}
    groups = ['君主系', '步兵系', '弓兵系', '骑兵系', '弓骑兵系', '炮车系', '武术家系',
              '贼兵系', '策士系', '风水师系', '道士系', '骑马策士系', '舞姬系', '特殊兵种']
    for group in groups:
        group_jobs = [j for j in jobs if (j.get('group') or '') == group]
        if not group_jobs:
            continue
        out.append('## ' + group)
        out.append('')
        for j in group_jobs:
            gs = j.get('grades') or []
            glist = '，'.join('%s %s' % (grades[i], gl.get(gs[i], gs[i])) for i in range(min(5, len(gs))))
            out.append('- **%s**：%s；移动 %s；HP成长 %s；MP成长 %s。%s' % (
                j.get('name', ''), glist, j.get('move', ''), j.get('hp', ''), j.get('mp', ''),
                ('介绍：' + str(desc[j['job']])) if desc.get(j.get('job')) else '介绍：暂无'))
        out.append('')


def build_sections(text):
    """把完整 Markdown 切成可独立查询的小段，供 /api/guide 按需取用。"""
    lines = text.splitlines()
    sections = []
    app = None
    group = ''
    item_no = person_no = job_no = 0

    def add(key, kind, title, body):
        body = '\n'.join(body).strip()
        if body:
            sections.append({'key': key, 'kind': kind, 'title': title, 'text': body})

    i = 0
    while i < len(lines):
        line = lines[i]
        if line.startswith('# 附录一'):
            app = 1; i += 1; continue
        if line.startswith('# 附录二'):
            app = 2; group = ''; i += 1; continue
        if line.startswith('# 附录三'):
            app = 3; group = ''; i += 1; continue
        if app is None:
            m = re.match(r'^### 阶段 (\d+)[ 　]+(.+)$', line)
            if m:
                j = i + 1
                while j < len(lines) and not re.match(r'^#{1,3} ', lines[j]):
                    j += 1
                add('stage-' + m.group(1), 'stage', line[4:].strip(), lines[i:j])
                i = j
                continue
            i += 1
            continue
        if app == 1:
            if line.startswith('- **'):
                m = re.match(r'^- \*\*(.+?)\*\*', line)
                item_no += 1
                j = i + 1
                while j < len(lines) and not lines[j].startswith('- **') and not lines[j].startswith('#'):
                    j += 1
                add('item-%d' % item_no, 'item', m.group(1) if m else line[4:], lines[i:j])
                i = j
                continue
            i += 1
            continue
        if app == 2:
            if line.startswith('## '):
                person_no += 1
                j = i + 1
                while j < len(lines) and not lines[j].startswith('## ') and not lines[j].startswith('# '):
                    j += 1
                add('person-%d' % person_no, 'person', line[3:].strip(), lines[i:j])
                i = j
                continue
            if line.startswith('# '):
                app = None
            i += 1
            continue
        if app == 3:
            if line.startswith('## '):
                group = line[3:].strip()
                i += 1
                continue
            if line.startswith('- **'):
                m = re.match(r'^- \*\*(.+?)\*\*', line)
                job_no += 1
                j = i + 1
                while j < len(lines) and not lines[j].startswith('- **') and not lines[j].startswith('## ') and not lines[j].startswith('# '):
                    j += 1
                name = m.group(1) if m else line[4:]
                title = (group + ' / ' if group else '') + name
                body = (['## ' + group, ''] if group else []) + lines[i:j]
                add('job-%d' % job_no, 'job', title, body)
                i = j
                continue
            if line.startswith('# '):
                app = None
            i += 1
            continue
        i += 1
    return {'version': 1, 'title': '《曹操传》攻略（分段）', 'sections': sections}

def main():
    root = Path(__file__).resolve().parents[2]
    src = Path(sys.argv[1]) if len(sys.argv) > 1 else root / 'design/guide/guide-data.json'
    dst = Path(sys.argv[2]) if len(sys.argv) > 2 else root / 'design/guide/walkthrough.md'
    d = json.loads(src.read_text(encoding='utf-8'))
    chapters = {c['id']: c for c in d.get('chapters', [])}
    stages = sorted(d.get('stages', []), key=lambda s: s['n'])
    out = []
    out.append('# 《曹操传》流程攻略（文字版）')
    out.append('')
    out.append('按游戏推进顺序，一关一段。每关写清：战胜利/失败条件、选择与后果、可拿宝物、人物加入/离队、分支。')
    out.append('由游戏内攻略数据（原版脚本静态提取）导出；阶段号 = 游戏内部顺序，用于对照当前进度。')
    out.append('文末附录包含全部宝物/道具说明、人物资料和兵种介绍。')
    out.append('')
    last_ch = None
    for st in stages:
        ch = chapters.get(st.get('chapter'), {'label': st.get('chapter', ''), 'title': ''})
        if st.get('chapter') != last_ch:
            last_ch = st.get('chapter')
            label = (ch.get('label') or '').strip()
            title = (ch.get('title') or '').strip()
            out.append('')
            out.append('## ' + (label + (' ' + title if title else '')) + '')
            out.append('')
        kind = '战斗' if st.get('kind') == 'battle' else '剧情'
        out.append('### 阶段 %d　%s（%s）' % (st['n'], st.get('title', ''), kind))
        b = st.get('battle')
        if b:
            cond = (b.get('conditions') or '').strip()
            lines = [l.strip() for l in cond.split('\n') if l.strip()]
            if lines:
                out.append('- 条件：' + '；'.join(lines))
                out.append('- 回合上限：%s（超过判负）' % b.get('turn_limit') if b.get('turn_limit') else '')
        for c in st.get('choices', []):
            prompt = (c.get('prompt') or '').replace('\n', ' / ')
            when = '；'.join(c.get('when') or [])
            out.append('- 选择「%s」%s' % (prompt, ('（出现条件：' + when + '）') if when else ''))
            for o in c.get('options', []):
                parts = []
                for e in o.get('effects') or []:
                    t = (e.get('text') or e.get('type') or '').strip()
                    if t:
                        parts.append(t)
                for a in o.get('after') or []:
                    t = (a.get('text') or '').strip()
                    stage_t = a.get('stage_title') or ''
                    cond_a = a.get('cond') or ''
                    seg = ('→ 阶段 %s「%s」' % (a.get('stage'), stage_t)) if a.get('stage') is not None and stage_t else ''
                    parts.append(' '.join(x for x in [seg, t, ('（' + cond_a + '）') if cond_a else ''] if x))
                out.append('  - 选「%s」：%s' % (o.get('text', ''), '；'.join(parts) if parts else '无直接影响'))
        for t in st.get('treasures', []):
            how = t.get('how') or ''
            cond = t.get('cond') or ''
            extra = '，'.join(x for x in [how, cond] if x)
            out.append('- 宝物：%s%s' % (t.get('name', ''), ('（' + extra + '）') if extra else ''))
        for e in st.get('equips', []) or []:
            if isinstance(e, dict):
                out.append('- 装备：%s%s' % (e.get('name', ''), ('（' + '，'.join(str(x) for x in [e.get('how', ''), e.get('cond', '')] if x) + '）') if (e.get('how') or e.get('cond')) else ''))
            else:
                out.append('- 装备：%s' % e)
        joins = st.get('joins', []) or []
        leaves = st.get('leaves', []) or []
        if joins or leaves:
            seg = []
            if joins: seg.append('加入：' + '；'.join((j.get('name', '') + (('（' + j.get('cond', '') + '）') if j.get('cond') else '')) for j in joins))
            if leaves: seg.append('离队：' + '；'.join((j.get('name', '') + (('（' + j.get('cond', '') + '）') if j.get('cond') else '')) for j in leaves))
            out.append('- 人物：' + '；'.join(seg))
        for j in st.get('jumps', []) or []:
            out.append('- 分支：%s → 阶段 %s「%s」' % (j.get('cond', ''), j.get('target'), j.get('target_title', '')))
        for e in st.get('endings', []) or []:
            out.append('- 结局：id %s（%s）' % (e.get('id'), e.get('cond', '')))
        nxt = st.get('next')
        if nxt is not None and nxt != st['n'] + 1:
            out.append('- 下一关：阶段 %s' % nxt)
        for note in st.get('notes', []) or []:
            out.append('- 备注：%s' % note)
        out.append('')
    profiles_path = src.with_name('profiles.json')
    if profiles_path.exists():
        profiles = json.loads(profiles_path.read_text(encoding='utf-8'))
        append_profiles(out, profiles, stages, root / 'data')
    text = '\n'.join(out).rstrip() + '\n'
    dst.write_text(text, encoding='utf-8')
    dst.with_name(dst.stem + '.sections.json').write_text(
        json.dumps(build_sections(text), ensure_ascii=False, separators=(',', ':')), encoding='utf-8')
    print('wrote %s (%d stages, %d bytes)' % (dst, len(stages), dst.stat().st_size))

if __name__ == '__main__':
    main()
