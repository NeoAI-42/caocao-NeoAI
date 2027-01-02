/* 曹操传 · 攻略（游戏内浮层；数据由 scripts/guide-data.py 预先生成到 guide-data.js，页面不解析资料、不读存档） */
(function () {
  "use strict";
  var G = window.GUIDE || null, P = window.PROFILE || null;
  var byN = {}, itemById = {}, people = {}, peopleOrder = [], personIdToName = {}, personNameToId = {};
  var state = { tab: "now", stage: 0, fame: null, growth: "fruit" };
  var hostEl = null, sh = null, gPage = null, gView = null, gTop = null, gTabs = null, gFoot = null, gMask = null, jMask = null, jWho = null, jTiers = null, jBody = null;
  var isOpen = false, closeCb = null, tablesBuilt = false;
  var jm = { open: false, pid: null, tier: 0 };
  var CSS = "\n:host { --paper:#f4ead3; --ink:#2f2015; --muted:#86705a; --line:#d8c6a4; --accent:#9c3a26; --gold:#8f5f18; --hist:#a13d2a; --fant:#3e5f78; --green:#3f6b45; }\n* { box-sizing: border-box; }\n.top { position: sticky; top:0; z-index: 20; background:#1f130c; color:#ecd9b4; box-shadow: 0 3px 10px rgba(0,0,0,.35); }\n.toprow { display:flex; align-items:center; gap:8px; padding:7px 14px 2px; }\n.toprow .brand { font-weight:700; letter-spacing:2px; font-size:14px; white-space:nowrap; color:#f0ddb9; }\n.toprow .topstage { flex:1; text-align:right; font-size:12px; color:#d9c39b; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }\n.toprow select { flex:none; max-width:150px; font:inherit; font-size:11.5px; color:#e6d2ab; background:#33200f; border:1px solid #6b4a2e; border-radius:3px; padding:2px 4px; }\n.tabs { display:flex; }\n.tabs button { flex:1; border:0; background:none; color:#c8ad84; font:inherit; font-size:15.5px; letter-spacing:2px; padding:6px 0 8px; border-bottom:3px solid transparent; cursor:pointer; font-family:inherit; }\n.tabs button.on { color:#fff2d6; border-bottom-color:#c0442b; font-weight:700; }\nmain { padding: 0 18px; }\n.kicker { margin: 18px 0 2px; font-size:12.5px; letter-spacing:3px; color:var(--accent); }\nh1.pt { margin: 0 0 2px; font-size: 24px; letter-spacing: 3px; }\n.sub { margin: 2px 0 0; font-size: 12.5px; color: var(--muted); line-height: 1.7; }\n.nowcard { margin: 14px 0 4px; padding: 12px 14px; background:#ebdab8; border-left: 4px solid var(--accent); }\n.nowcard .where1 { font-size: 11.5px; letter-spacing: 2px; color: var(--accent); }\n.nowcard h2 { margin: 2px 0 2px; font-size: 22px; letter-spacing: 1px; line-height: 1.4; }\n.nowcard .meta { font-size: 12.5px; color: var(--muted); }\n.progress { height: 5px; background:#d8c39c; margin-top: 8px; }\n.progress i { display:block; height:100%; background:var(--accent); }\n.sec-title { margin: 26px 0 4px; padding-bottom: 3px; border-bottom: 2px solid var(--ink); font-size: 18px; letter-spacing: 2px; display:flex; align-items:baseline; gap:8px; }\n.sec-title .cnt { margin-left:auto; font-size: 12px; font-weight: normal; color: var(--muted); letter-spacing: 0; }\n.stg { padding: 12px 0 9px; border-bottom: 1px solid var(--line); }\n.stg h3 { display:flex; align-items:baseline; gap:7px; flex-wrap:wrap; margin:0 0 2px; font-size:16.5px; line-height:1.5; }\n.stg h3 .no { font-size:12px; color:var(--muted); font-weight:normal; min-width:22px; font-variant-numeric:tabular-nums; }\n.stg h3 .kind { font-size:10.5px; font-weight:normal; color:#7a5b34; border:1px solid #c4a87c; border-radius:2px; padding:0 4px; }\n.stg h3 .you { font-size:11px; color:#fff2d8; background:var(--accent); padding:0 6px; border-radius:8px; letter-spacing:1px; }\n.stg.now { background:#fbf3df; margin:0 -10px; padding:12px 10px 9px; border-left:4px solid var(--accent); border-bottom-color:transparent; }\n.stg.future h3 .nm { color:#5d4c39; }\n.stg p { margin:3px 0; font-size:14px; }\n.stg p b { color:#4a2c18; }\n.bc { color:#4f3c28; font-size:13px !important; }\n.bc b { color:var(--accent); font-weight:700; margin-right:4px; }\n.cond { color:var(--muted); font-size:12.5px; font-weight:normal; }\n.choice { margin:6px 0 4px; }\n.choice .q { margin:0; }\n.choice ul { list-style:none; margin:2px 0 0; padding:0; }\n.choice li { font-size:14px; margin:2px 0; padding-left:10px; border-left:2px solid #d9c39c; }\n.choice li b { color:#4a2c18; }\n.branch { color:#5e4370; }\n.endings { color:#7b3a24; }\n.chapter-h { display:flex; align-items:baseline; gap:8px; margin:30px 0 4px; padding-bottom:4px; border-bottom:2px solid var(--ink); font-size:20px; letter-spacing:2px; }\n.chapter-h .r { font-size:10.5px; font-weight:normal; border:1px solid; border-radius:8px; padding:0 6px; letter-spacing:1px; }\n.r.history { color:var(--hist); border-color:#c98f7e; background:#f6e4da; }\n.r.fantasy { color:var(--fant); border-color:#9ab2c2; background:#e6eef3; }\n.chapter-h .range { margin-left:auto; font-size:11.5px; font-weight:normal; color:var(--muted); letter-spacing:0; }\n.toc { margin:10px 0 2px; display:flex; flex-wrap:wrap; gap:2px 12px; font-size:13px; }\n.toc a { color:#5a3a20; text-decoration:none; border-bottom:1px dotted #b69a70; }\n.readme { margin:8px 0 0; font-size:12px; color:var(--muted); line-height:1.7; }\n.gobtn { display:inline-block; margin:8px 0 0; font:inherit; font-size:13px; padding:4px 12px; background:var(--accent); color:#fff2d8; border:0; border-radius:3px; }\n.filters { display:flex; gap:6px; flex-wrap:wrap; margin:10px 0 4px; }\n.filters button { font:inherit; font-size:12.5px; padding:3px 11px; border:1px solid #bfa57c; border-radius:12px; background:#efe0c0; color:#5a3a20; cursor:pointer; }\n.filters button.on { background:var(--accent); border-color:var(--accent); color:#fff2d8; font-weight:700; }\n.ap-list { list-style:none; margin:0; padding:0; }\n.ap-list li { padding:6px 0; border-bottom:1px dotted var(--line); font-size:13.5px; }\n.ap-list li b { color:#5b3b13; margin-right:6px; }\n.ap-list li .loc { display:block; color:#6b5740; font-size:12.5px; line-height:1.65; margin-top:1px; }\n.st { display:inline-block; font-size:11px; padding:0 7px; border-radius:9px; border:1px solid; white-space:nowrap; letter-spacing:1px; line-height:1.6; margin-right:4px; }\n.st.got { color:var(--green); border-color:#9bbb98; background:#e7f0e2; }\n.st.todo { color:var(--gold); border-color:#d3b06f; background:#f9efd2; }\n.st.missed { color:#8e7d6a; border-color:#d0c2ab; background:#efe6d3; }\n.st.here { color:#fff2d8; border-color:var(--accent); background:var(--accent); }\n.st.ing { color:var(--green); border-color:#9bbb98; background:#e7f0e2; }\n.st.left { color:#93362a; border-color:#cf9d8f; background:#f6e2dc; }\n.st.new { color:var(--gold); border-color:#d3b06f; background:#f9efd2; }\n.nowbody { margin-top: 6px; }\n.att { margin: 8px 0; padding: 7px 10px; background:#f7eedb; border:1px solid #d3ba8e; border-left:3px solid #b98a52; border-radius:3px; font-size:13.5px; }\n.att .no { display:inline-block; min-width:24px; color:var(--muted); font-size:12px; }\n.att b.nm { color:#4a2c18; }\n.att .txt { display:block; margin-top:1px; color:#4f3c28; }\n.att .why { display:block; font-size:12px; color:var(--muted); }\n.foot { padding: 18px 18px 26px; font-size:11.5px; color:#8a7458; }\n@media (max-width: 520px) {\n  main { padding: 0 12px; }\n  .toprow { padding: 6px 10px 2px; }\n  .toprow .brand { font-size: 13px; letter-spacing: 1px; }\n  .toprow select { max-width: 128px; }\n  .stg p, .choice li { font-size: 13.6px; }\n  .tabs button { font-size: 15px; }\n  h1.pt { font-size: 21px; }\n}\n\n.titem { padding: 11px 0 10px; border-bottom: 1px dotted var(--line); }\n.titem.missed .ticon { opacity: .55; filter: grayscale(.7); }\n.titem-head { display:flex; align-items:center; gap:10px; }\n.ticon { width:48px; height:48px; image-rendering:pixelated; flex:none; background:#e7d4ad; border:1px solid #c9ae7a; border-radius:4px; padding:2px; }\n.ttitle { font-size:14.5px; line-height:1.85; }\n.ttype { font-size:11px; color:#8a6a44; border:1px solid #c4a87c; border-radius:3px; padding:0 5px; margin-left:4px; }\n.teff { font-size:12.8px; color:#4a2c18; margin-top:5px; }\n.teff b { color: var(--accent); font-weight:normal; margin-right:2px; }\n.tdesc { font-size:12.8px; color:#5d4c39; margin-top:2px; line-height:1.65; }\n.tequip { font-size:11.8px; color:var(--muted); margin-top:2px; }\n.tloc { font-size:12px; color:var(--muted); margin-top:4px; line-height:1.6; }\n.tlab, .lbl { display:inline-block; font-size:10.5px; font-weight:normal; color:var(--accent); border:1px solid #c99a86; padding:0 4px; border-radius:2px; margin-right:5px; letter-spacing:1px; line-height:1.6; vertical-align:1px; }\n.pitem { padding: 12px 0 11px; border-bottom: 1px dotted var(--line); }\n.pitem.missed { opacity: .82; }\n.pitem-head { display:flex; gap:10px; align-items:flex-start; }\n.pface { width:64px; height:80px; object-fit:cover; flex:none; border:1px solid #b99a66; border-radius:3px; background:#e7d4ad; }\n.pinfo { flex:1; min-width:0; }\n.pname { font-size:16.5px; line-height:1.5; }\n.pname b { letter-spacing:1px; }\n.psub { font-size:12.5px; color:var(--muted); }\n.stats { font-size:12.8px; color:#4a2c18; margin-top:2px; }\n.stats span { display:inline-block; margin-right:10px; white-space:nowrap; }\n.stats .k { color:var(--muted); margin-right:2px; }\n.stats2 { font-size:11.8px; color:#6b5740; margin-top:1px; line-height:1.6; }\n.pbio, .pjob { font-size:12.8px; color:#4f3c28; margin-top:6px; line-height:1.65; }\n.tier { font-size:12px; color:#75624a; margin-top:1px; line-height:1.6; }\n.tier b { color:#4a2c18; }\n.tier.cur { color:#4a2c18; }\n.tier.cur b { color:var(--accent); }\n.plife { font-size:12.8px; color:#4f3c28; margin-top:6px; line-height:1.65; }\n.ticonmini { width:18px; height:18px; image-rendering:pixelated; vertical-align:-3px; margin-right:2px; background:#e7d4ad; border:1px solid #c9ae7a; border-radius:2px; }\n\n:host { all: initial; }\n.mask { position:absolute; inset:0; background:rgba(16,10,7,.78); }\n.page { position:absolute; left:50%; top:0; transform:translateX(-50%); width:100%; max-width:780px; height:100%; margin:0; background:var(--paper); color:var(--ink); font-family:\"Songti SC\",\"STSong\",\"Noto Serif SC\",\"Noto Serif CJK SC\",\"PingFang SC\",\"Microsoft YaHei\",serif; font-size:15px; line-height:1.75; overflow-y:auto; -webkit-overflow-scrolling:touch; overscroll-behavior:contain; box-shadow:0 0 30px rgba(0,0,0,.5); padding-bottom:40px; }\n.loading { padding:30px 4px; color:#86705a; font-size:14px; }\n.closebtn { flex:none; border:1px solid #6b4a2e; background:#33200f; color:#ecd9b4; font-family:inherit; font-size:12px; border-radius:3px; padding:2px 9px; cursor:pointer; }\n.jobbtn { display:inline; background:#efe0c0; border:1px solid #bfa57c; border-radius:4px; color:#5a3a20; font:inherit; font-size:12.8px; padding:2px 8px; cursor:pointer; text-align:left; line-height:1.7; }\n.jobbtn b { color:#9c3a26; }\n.jobbtn .jlv { color:#86705a; font-size:11.5px; margin-left:4px; }\n.jobbtn .jchain { color:#6b5740; font-size:11.5px; margin-left:6px; }\n.jobbtn .jopen { color:#9c3a26; font-size:11.5px; margin-left:8px; white-space:nowrap; }\n.jmask { position:absolute; inset:0; background:rgba(8,5,3,.72); display:none; align-items:center; justify-content:center; padding:8px; z-index:5; }\n.jmask.on { display:flex; }\n.jpanel { width:100%; max-width:440px; max-height:100%; overflow-y:auto; background:#f4ead3; color:#2f2015; border:2px solid #2a1a0e; box-shadow:0 0 26px rgba(0,0,0,.65); font-size:13px; }\n.jhead { background:#1b2a4a; color:#fff2d8; padding:6px 10px; font-size:14px; letter-spacing:2px; display:flex; align-items:center; }\n.jhead .jx { margin-left:auto; background:none; border:1px solid #8aa0c0; color:#fff2d8; font-family:inherit; font-size:12px; border-radius:3px; padding:1px 9px; cursor:pointer; }\n.jtiers { display:flex; flex-wrap:wrap; gap:5px; padding:8px 10px 0; }\n.jtbtn { font:inherit; font-size:12.5px; border:1px solid #bfa57c; background:#efe0c0; color:#5a3a20; border-radius:3px; padding:2px 8px; cursor:pointer; }\n.jtbtn.on { background:#9c3a26; border-color:#9c3a26; color:#fff2d8; font-weight:700; }\n.jtop { display:flex; gap:10px; padding:8px 12px 4px; align-items:flex-start; }\n.junit { width:104px; flex:none; text-align:center; }\n.jsprite { width:96px; height:96px; background-repeat:no-repeat; background-size:384px 96px; image-rendering:pixelated; animation:ekspr .64s steps(4) infinite; }\n@keyframes ekspr { from { background-position-x:0; } to { background-position-x:-384px; } }\n.jnname { font-size:16px; font-weight:700; letter-spacing:1px; line-height:1.4; }\n.jlvl { font-size:12px; color:#7a5b34; }\n.jgrades { flex:1; min-width:0; display:grid; grid-template-columns:1fr 1fr; gap:3px 12px; padding-top:6px; }\n.jgrade { display:flex; align-items:baseline; font-size:12.5px; }\n.jgrade .gk { color:#7a5b34; margin-right:6px; }\n.jgrade .gv { font-weight:700; }\n.jgrade .gchg { color:#c0392b; font-weight:700; margin-left:1px; }\n.jgrids { display:flex; gap:14px; justify-content:center; padding:8px 10px 2px; flex-wrap:wrap; }\n.jgrid .glabel { text-align:center; font-size:12px; color:#5a3a20; letter-spacing:1px; margin-bottom:2px; }\n.g7 { display:grid; grid-template-columns:repeat(7, 1fr); gap:2px; width:140px; padding:3px 3px 4px; background:#b4b4b4; }\n.g7 i { display:block; width:100%; aspect-ratio:1/1; background:#3c3c44; }\n.g7 i.c { background:#2f6fb0; }\n.g7 i.r { background:#c0392b; }\n.jinfo { padding:6px 12px 10px; font-size:12.5px; line-height:1.65; }\n.jinfo .ji { margin-top:1px; }\n.jinfo .jn { color:#7a5b34; margin-right:6px; }\n.jinfo .jsep { border-top:1px solid #cdbb99; margin:5px 0; }\n.jdesc { margin-top:2px; color:#3f2d1c; }\n/* ---- growth tab ---- */\n.gtext { margin:6px 0; font-size:13.5px; color:#3f2d1c; line-height:1.75; }\n.gnote { margin:6px 0 0; font-size:12.2px; color:#7a6449; line-height:1.7; }\n.gtab { width:100%; border-collapse:collapse; margin:8px 0 4px; font-size:12.5px; }\n.gtab th, .gtab td { border:1px solid #d2bd98; padding:3px 5px; text-align:center; line-height:1.5; }\n.gtab th { background:#e9d9b8; color:#5a3a20; font-weight:700; font-size:12px; }\n.gtab td { background:#f7efdd; color:#3f2d1c; }\n.gtab td:first-child { color:#5a3a20; }\n.gtab .up { color:#b02a1a; font-weight:700; }\n.gtab .down { color:#2f6a47; font-weight:700; }\n.gmatrix td:first-child, .gtab th:first-child { text-align:center; }\n.jobtab th, .jobtab td { padding:2px 3px; font-size:12px; }\n.jobtab td:nth-child(2) { color:#86705a; font-size:11px; white-space:nowrap; }\n.fruits { margin:6px 0 2px; }\n.fruit { display:flex; gap:8px; align-items:flex-start; padding:6px 0; border-bottom:1px dotted var(--line); }\n.fruit .ticon { width:40px; height:40px; }\n.finfo { flex:1; min-width:0; }\n.finfo b { color:#5a3a20; }\n.finfo .tdesc { margin-top:1px; }\n.growlist li { font-size:12.8px; line-height:1.8; }\n.growlist b { font-size:13.5px; }\n.gjob { color:#86705a; font-size:12px; }\n.chip { display:inline-block; margin:2px 5px 0 0; padding:0 6px; border:1px solid #d2bd98; border-radius:9px; background:#f7efdd; font-size:11.8px; white-space:nowrap; line-height:1.7; }\n.chip i { font-style:normal; color:#7a6449; margin-right:3px; }\n.chip em { font-style:normal; color:#b02a1a; font-weight:700; margin-left:4px; }\n@media (max-width: 520px) { .page { font-size:15px; } .jpanel { font-size:12.8px; } .g7 { width:128px; } .gtab { font-size:12px; } }\n\n/* ---- 响应式适配（新） ---- */\n.page { -webkit-text-size-adjust: 100%; text-size-adjust: 100%; font-size: 15px; max-width: 820px; padding-left: env(safe-area-inset-left, 0px); padding-right: env(safe-area-inset-right, 0px); }\n/* 手机横屏 / 矮屏：紧凑排版（.compact 由 JS 按视口/旋转状态切换） */\n.page.compact { max-width: 100%; font-size: 12.8px; line-height: 1.55; padding-bottom: 18px; }\n.page.compact .toprow { padding: 2px 10px 0; gap: 6px; }\n.page.compact .toprow .brand { font-size: 11.5px; letter-spacing: 1px; }\n.page.compact .toprow .topstage { font-size: 11px; }\n.page.compact .closebtn { font-size: 11px; padding: 1px 8px; }\n.page.compact .tabs button { font-size: 12.5px; letter-spacing: 1px; padding: 2px 0 4px; border-bottom-width: 2px; }\n.page.compact main { padding: 0 14px; }\n.page.compact .kicker { margin: 7px 0 0; font-size: 10.5px; letter-spacing: 2px; }\n.page.compact h1.pt { font-size: 17px; letter-spacing: 1px; margin: 0 0 2px; line-height: 1.3; }\n.page.compact .sub { font-size: 11.5px; line-height: 1.55; margin: 2px 0 0; }\n.page.compact .readme { font-size: 11px; line-height: 1.55; margin: 4px 0 0; }\n.page.compact .nowcard { margin: 6px 0 2px; padding: 6px 10px 7px; }\n.page.compact .nowcard .where1 { font-size: 10.5px; letter-spacing: 1.5px; }\n.page.compact .nowcard h2 { font-size: 15.5px; margin: 1px 0; line-height: 1.35; }\n.page.compact .nowcard .meta { font-size: 11px; }\n.page.compact .progress { height: 3px; margin-top: 4px; }\n.page.compact .sec-title { margin: 11px 0 2px; padding-bottom: 2px; font-size: 14px; border-bottom-width: 1px; }\n.page.compact .stg { padding: 6px 0 5px; }\n.page.compact .stg h3 { font-size: 14px; gap: 6px; margin: 0 0 1px; }\n.page.compact .stg p { font-size: 12.5px; margin: 1px 0; }\n.page.compact .choice { margin: 3px 0 2px; }\n.page.compact .choice li { font-size: 12.5px; margin: 1px 0; padding-left: 8px; }\n.page.compact .chapter-h { margin: 13px 0 2px; font-size: 15px; padding-bottom: 2px; border-bottom-width: 1px; letter-spacing: 1px; }\n.page.compact .chapter-h .range { font-size: 10.5px; }\n.page.compact .toc { font-size: 11.5px; margin: 4px 0 0; gap: 1px 10px; }\n.page.compact .att { margin: 4px 0; padding: 4px 8px; font-size: 12px; }\n.page.compact .ap-list li { padding: 4px 0; font-size: 12.5px; }\n.page.compact .titem { padding: 6px 0 5px; }\n.page.compact .ticon { width: 36px; height: 36px; }\n.page.compact .ttitle { font-size: 13px; }\n.page.compact .teff, .page.compact .tdesc { font-size: 11.8px; }\n.page.compact .tequip, .page.compact .tloc { font-size: 11px; }\n.page.compact .pitem { padding: 7px 0 6px; }\n.page.compact .pface { width: 48px; height: 60px; }\n.page.compact .pname { font-size: 14px; }\n.page.compact .psub { font-size: 11.5px; }\n.page.compact .stats { font-size: 11.8px; }\n.page.compact .stats2 { font-size: 11px; }\n.page.compact .pbio, .page.compact .pjob, .page.compact .plife { font-size: 11.8px; margin-top: 3px; line-height: 1.55; }\n.page.compact .jobbtn { font-size: 11.8px; padding: 1px 7px; }\n.page.compact .gtext { font-size: 12px; margin: 3px 0; }\n.page.compact .gnote { font-size: 11px; margin: 3px 0 0; line-height: 1.55; }\n.page.compact .gtab { font-size: 11px; margin: 4px 0 2px; }\n.page.compact .gtab th, .page.compact .gtab td { padding: 1px 4px; line-height: 1.4; }\n.page.compact .jobtab th, .page.compact .jobtab td { font-size: 10.5px; padding: 1px 2px; }\n.page.compact .fruit { padding: 4px 0; }\n.page.compact .finfo .tdesc { font-size: 11px; }\n.page.compact .growlist li { font-size: 11.5px; line-height: 1.6; }\n.page.compact .chip { font-size: 10.5px; margin: 1px 3px 0 0; padding: 0 5px; }\n.page.compact .foot { padding: 10px 14px 14px; font-size: 10.5px; }\n/* 兵种浮层：横屏/矮屏紧凑 */\n.page.compact ~ .jmask .jpanel { max-width: 640px; font-size: 12px; }\n.page.compact ~ .jmask .jhead { padding: 3px 8px; font-size: 12.5px; }\n.page.compact ~ .jmask .jhead .jx { font-size: 11px; padding: 0 7px; }\n.page.compact ~ .jmask .jtiers { padding: 4px 8px 0; gap: 4px; }\n.page.compact ~ .jmask .jtbtn { font-size: 11px; padding: 1px 7px; }\n.page.compact ~ .jmask .jtop { padding: 4px 8px 2px; gap: 8px; }\n.page.compact ~ .jmask .junit { width: 96px; }\n.page.compact ~ .jmask .jsprite { width: 88px; height: 88px; background-size: 352px 88px; animation-name: ekspr2; }\n@keyframes ekspr2 { from { background-position-x: 0; } to { background-position-x: -352px; } }\n.page.compact ~ .jmask .jnname { font-size: 14px; }\n.page.compact ~ .jmask .jlvl { font-size: 11px; }\n.page.compact ~ .jmask .jgrades { gap: 1px 8px; padding-top: 2px; }\n.page.compact ~ .jmask .jgrade { font-size: 11.5px; }\n.page.compact ~ .jmask .jgrids { gap: 10px; padding: 4px 8px 0; }\n.page.compact ~ .jmask .jgrid .glabel { font-size: 11px; margin-bottom: 1px; }\n.page.compact ~ .jmask .g7 { width: 118px; gap: 1px; padding: 2px 2px 3px; }\n.page.compact ~ .jmask .jinfo { font-size: 11.5px; padding: 3px 8px 6px; }\n/* 小屏手机（窄竖屏）：略收一点 */\n@media (max-width: 360px) { .page { font-size: 14px; } .page h1.pt { font-size: 20px; } .page main { padding: 0 12px; } }\n\n/* ---- iOS 全屏安全区 & 右下角关闭按钮 ---- */\n.top { padding-top: calc(var(--gs-top, env(safe-area-inset-top, 0px)));\n  padding-left: var(--gs-left, env(safe-area-inset-left, 0px)); padding-right: var(--gs-right, env(safe-area-inset-right, 0px)); }\n.page { padding-top: 0; padding-left: 0; padding-right: 0; padding-bottom: calc(28px + var(--gs-bottom, env(safe-area-inset-bottom, 0px))); }\nmain { padding-left: calc(18px + var(--gs-left, env(safe-area-inset-left, 0px))); padding-right: calc(18px + var(--gs-right, env(safe-area-inset-right, 0px))); }\n.page.compact main { padding-left: calc(14px + var(--gs-left, env(safe-area-inset-left, 0px))); padding-right: calc(14px + var(--gs-right, env(safe-area-inset-right, 0px))); }\n.page .toprow { padding-left: 14px; padding-right: 14px; }\n.page.compact .toprow { padding-left: 10px; padding-right: 10px; }\n.page .tabs { padding-left: 4px; padding-right: 4px; }\n.closefab { position: absolute; z-index: 7; right: calc(14px + var(--gs-right, env(safe-area-inset-right, 0px)));\n  bottom: calc(14px + var(--gs-bottom, env(safe-area-inset-bottom, 0px))); display: flex; align-items: center; gap: 5px;\n  font: inherit; font-size: 13px; line-height: 1.2; padding: 8px 14px 8px 12px; border-radius: 22px; border: 1px solid #a34c31;\n  background: #8c3927; color: #fff1d4; box-shadow: 0 3px 10px rgba(0,0,0,.45); cursor: pointer; opacity: .95; letter-spacing: 1px;\n  font-family: \"Songti SC\",\"STSong\",\"Noto Serif SC\",\"PingFang SC\",\"Microsoft YaHei\",serif; touch-action: manipulation; -webkit-tap-highlight-color: transparent; }\n.closefab:active { transform: translateY(1px); background: #702415; }\n.closefab .x { font-size: 14px; font-weight: 700; line-height: 1; }\n.jmask.on ~ .closefab { display: none; }\n.subtabs { display:flex; gap:8px; margin:10px 0 2px; }\n.subtabs button { flex:1; border:1px solid #b89b70; background:#ead8b8; color:#5a3d25; font:inherit; font-size:15px; padding:7px 8px; border-radius:3px; cursor:pointer; letter-spacing:1px; }\n.subtabs button.on { background:#9c3a26; border-color:#7f2d1d; color:#fff2d6; font-weight:700; }\ndetails.more { margin:14px 0; padding:8px 0 0; border-top:1px solid var(--line); }\ndetails.more summary { cursor:pointer; color:var(--accent); font-size:15px; font-weight:700; padding:4px 0; }\n";

  function $(id) { return sh.getElementById(id); }
  function esc(s) {
    return String(s == null ? "" : s).replace(/[&<>"']/g, function (c) {
      return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c];
    });
  }
  function humanCond(t) {
    if (!t) return "";
    var out = [];
    String(t).split(" · ").forEach(function (p) {
      var q = p.replace(/旗标\d+=?[开关]/g, "").replace(/且+/g, "且").replace(/^且|且$/g, "").trim();
      q = q.replace(/第(\d+)回合≥当前回合/g, "第$1回合起").replace(/第(\d+)回合=当前回合/g, "第$1回合").replace(/第(\d+)回合<当前回合/g, "第$1回合后")
        .replace(/([\u4e00-\u9fffA-Za-z0-9]+)的HP=0/g, "$1阵亡").replace(/([\u4e00-\u9fffA-Za-z0-9]+)的HP≥1/g, "$1存活");
      if (q && q !== "且") out.push(q);
    });
    return out.join("、");
  }
  function chapterOf(n) { for (var i = 0; i < G.chapters.length; i++) if (n >= G.chapters[i].from && n <= G.chapters[i].to) return G.chapters[i]; return G.chapters[G.chapters.length - 1]; }
  function chapterName(c) { return c.label + (c.title ? " " + c.title : ""); }
  function conflictText(c) {
    if (c === "history") return '<span class="r history">史实线</span>';
    if (c === "fantasy") return '<span class="r fantasy">幻想线</span>';
    return "";
  }
  function parseSaveProgress(raw) {
    if (!raw) return null; raw = raw.trim();
    if (raw.charAt(0) === "{") {
      var o = null; try { o = JSON.parse(raw); } catch (e) { return null; }
      if (!o || typeof o.stage !== "number") return null;
      return { stage: o.stage, fame: o.fame != null ? o.fame : null };
    }
    var f = raw.split(";");
    if (f.length < 4 || ["1", "2", "3"].indexOf(f[0]) < 0) return null;
    var st = parseInt(f[1], 10); if (isNaN(st)) return null;
    return { stage: st, fame: f[7] != null && f[7] !== "" ? parseInt(f[7], 10) : null };
  }
  function loadProgress() {
    var st = null;
    try { st = parseSaveProgress(localStorage.getItem("ekd5-save")); } catch (e) { st = null; }
    if (st && byN[st.stage]) { state.stage = st.stage; state.fame = st.fame; }
    else { state.stage = 0; state.fame = null; }
  }
  function nowView() {
    var s = byN[state.stage], c = chapterOf(state.stage);
    var h = '<div class="kicker">当前</div><h1 class="pt">你在这里</h1>';
    h += '<div class="nowcard"><div class="where1">当前进度</div>';
    h += '<h2>第 ' + state.stage + ' 关 · ' + esc(s ? s.title : "") + (s ? ' <span class="kind" style="font-size:11px;border:1px solid #c4a87c;border-radius:2px;padding:0 4px;font-weight:normal;color:#7a5b34;">' + (s.kind === "battle" ? "战斗" : "剧情") + "</span>" : "") + "</h2>";
    h += '<div class="meta">' + esc(chapterName(c)) + ' · ' + (state.stage + 1) + ' / ' + (G.meta.stage_count || 117) + '（按编号）' + (state.fame != null ? ' · 当前史实值 ' + state.fame : '') + "</div>";
    h += '<div class="progress"><i style="width:' + Math.round((state.stage + 1) / (G.meta.stage_count || 117) * 100) + '%"></i></div></div>';
    if (s) h += '<section class="nowbody">' + stageBody(s) + "</section>";
    h += attentionHtml();
    h += '<p style="margin-top:18px;"><button type="button" class="gobtn" data-goto="stages">看完整关卡流程</button></p>';
    return h;
  }
  function attentionHtml() {
    var cur = state.stage, groups = [];
    for (var n = cur + 1; n <= 116 && groups.length < 6; n++) {
      var s = byN[n]; if (!s) continue;
      var lines = [];
      (s.choices || []).forEach(function (c) {
        var any = c.options.some(function (o) { return (o.effects && o.effects.length) || keepAfter(o.after).length; });
        if (any) lines.push("选择：" + c.options.map(function (o) { return o.text; }).join(" / "));
      });
      if (s.leaves && s.leaves.length) lines.push("离队：" + mergePeople(s.leaves));
      else if (s.joins && s.joins.length) lines.push("加入：" + mergePeople(s.joins));
      if (s.jumps && s.jumps.length) lines.push("分支：" + s.jumps.map(function (j) { return (humanCond(j.cond) || j.cond || "条件满足") + " → 第 " + j.target + " 关"; }).join("；"));
      if (!lines.length && s.treasures && s.treasures.length) lines.push("宝物：" + s.treasures.map(function (t) { return t.name; }).join("、"));
      if (lines.length) groups.push({ s: s, lines: lines });
    }
    var h = '<h2 class="sec-title">接下来要注意</h2>';
    if (!groups.length) { h += '<p class="sub">后面没有需要特别留意的选择、宝物或人物了。</p>'; return h; }
    groups.forEach(function (g) {
      h += '<div class="att"><span class="no">' + g.s.n + '</span><b class="nm">' + esc(g.s.title) + "</b>";
      g.lines.forEach(function (ln) { h += '<span class="txt">' + esc(ln) + "</span>"; });
      h += "</div>";
    });
    return h;
  }
  function buildTables() {
    byN = {}; itemById = {}; people = {}; peopleOrder = []; personIdToName = {}; personNameToId = {};
    G.stages.forEach(function (s) {
      byN[s.n] = s;
      (s.treasures || []).forEach(function (t) {
        if (!itemById[t.item]) itemById[t.item] = { id: t.item, name: t.name, src: [] };
        itemById[t.item].src.push({ stage: s.n, title: s.title, cond: humanCond(t.cond), how: t.how });
      });
      (s.joins || []).forEach(function (j) {
        if (j.person != null) { personIdToName[j.person] = j.name; personNameToId[j.name] = j.person; }
        if (!people[j.name]) { people[j.name] = { name: j.name, joins: [], leaves: [] }; peopleOrder.push(j.name); }
        people[j.name].joins.push({ stage: s.n, title: s.title, cond: humanCond(j.cond) });
      });
      (s.leaves || []).forEach(function (l) {
        if (l.person != null) { personIdToName[l.person] = l.name; personNameToId[l.name] = l.person; }
        if (!people[l.name]) { people[l.name] = { name: l.name, joins: [], leaves: [] }; peopleOrder.push(l.name); }
        people[l.name].leaves.push({ stage: s.n, title: s.title, cond: humanCond(l.cond) });
      });
    });
    function joinStage(p) { var m = 999; p.joins.forEach(function (j) { if (j.stage < m) m = j.stage; }); return m; }
    peopleOrder.sort(function (a, b) { return joinStage(people[a]) - joinStage(people[b]); });
    tablesBuilt = true;
  }
  // ----- stage text builders -----
  function cleanBattle(b) {
    var win = [], lose = [], cur = null;
    String((b && b.conditions) || "").split(/\r?\n/).forEach(function (ln) {
      ln = ln.trim(); if (!ln) return;
      if (/^胜利条件/.test(ln)) { cur = win; ln = ln.replace(/^胜利条件[:：]?/, "").trim(); if (ln) cur.push(ln); return; }
      if (/^失败条件/.test(ln)) { cur = lose; ln = ln.replace(/^失败条件[:：]?/, "").trim(); if (ln) cur.push(ln); return; }
      if (cur) cur.push(ln);
    });
    function norm(arr) { return arr.map(function (x) { return x.replace(/^[一二三四五六七八九十]+、\s*/, ""); }).join(" "); }
    return { win: norm(win), lose: norm(lose) };
  }
  function battleHtml(s) {
    if (s.kind !== "battle" || !s.battle) return "";
    var c = cleanBattle(s.battle), h = "";
    if (c.win) h += '<p class="bc"><b>胜利</b>' + esc(c.win) + "</p>";
    if (c.lose) h += '<p class="bc"><b>失败</b>' + esc(c.lose) + "</p>";
    return h;
  }
  function afterText(a) {
    var c = humanCond(a.cond), t = a.text;
    if (a.kind === "avoid") t = "不会" + t;
    return "第 " + a.stage + ' 关「' + a.stage_title + "」" + t + (c ? "（" + c + "）" : "");
  }
  function keepAfter(list) {
    if (!list || !list.length || list.length > 2) return [];
    return list.filter(function (a) { return humanCond(a.cond).length <= 24; });
  }
  function choiceHtml(c) {
    var h = '<div class="choice"><p class="q"><b>选择</b>　' + esc(c.options.map(function (o) { return o.text; }).join(" / "));
    var w = humanCond((c.when || []).join(" · "));
    if (w && w.length <= 30 && w.split("、").length <= 2) h += ' <span class="cond">（' + esc(w) + " 时出现）</span>";
    if (c.note) h += '<br><span class="cond">' + esc(c.note) + "</span>";
    h += "</p><ul>";
    c.options.forEach(function (o) {
      var parts = [];
      (o.effects || []).forEach(function (e) { parts.push(e.text); });
      keepAfter(o.after).forEach(function (a) { parts.push(afterText(a)); });
      var txt = parts.length ? parts.join("；") : "无直接影响";
      h += "<li><b>选「" + esc(o.text) + "」</b>：" + esc(txt) + "</li>";
    });
    h += "</ul></div>";
    return h;
  }
  function howText(how) {
    how = String(how || "");
    if (how.indexOf("剧情装备") >= 0) return "加入时自带";
    if (how.indexOf("剧情/事件") >= 0) return "剧情获得";
    if (how.indexOf("战斗奖励") >= 0) return "战斗胜利奖励";
    return how;
  }
  function pItem(id) { return P && P.items ? (P.items[String(id)] || null) : null; }
  function pPerson(name) { if (!P) return null; var id = personNameToId[name]; return id == null ? null : (P.persons[String(id)] || null); }
  function treasureHtml(s) {
    if (!s.treasures || !s.treasures.length) return "";
    var parts = s.treasures.map(function (t) {
      var c = humanCond(t.cond);
      return '<img class="ticonmini" data-ico="' + t.item + '" alt="">' + esc(t.name + "（" + (c || howText(t.how)) + "）");
    });
    return "<p><b>宝物</b>　" + parts.join("；") + "</p>";
  }
  function fillIcons() {
    if (!P) return;
    var im = sh.querySelectorAll("img[data-ico]");
    for (var i = 0; i < im.length; i++) {
      var el = im[i], pr = pItem(el.getAttribute("data-ico"));
      if (pr && pr.icon) el.src = pr.icon; else el.style.display = "none";
    }
  }
  function mergePeople(list) {
    var order = [], map = {};
    (list || []).forEach(function (x) {
      var c = humanCond(x.cond);
      if (!map[x.name]) { map[x.name] = { name: x.name, conds: [] }; order.push(x.name); }
      if (c && map[x.name].conds.indexOf(c) < 0) map[x.name].conds.push(c);
    });
    return order.map(function (k) { var v = map[k]; return v.name + (v.conds.length ? "（" + v.conds.join(" / ") + "）" : ""); }).join("、");
  }
  function peopleHtml(s) {
    var parts = [];
    if (s.joins && s.joins.length) parts.push("加入 " + mergePeople(s.joins));
    if (s.leaves && s.leaves.length) parts.push("离队 " + mergePeople(s.leaves));
    return parts.length ? "<p><b>人物</b>　" + esc(parts.join("；")) + "</p>" : "";
  }
  function jumpsHtml(s) {
    if (!s.jumps || !s.jumps.length) return "";
    return s.jumps.map(function (j) {
      var c = humanCond(j.cond) || j.cond || "条件满足";
      return '<p class="branch"><b>分支</b>　' + esc(c + " → 第 " + j.target + ' 关「' + j.target_title + "」") + "</p>";
    }).join("");
  }
  function endingsHtml(s) {
    if (!s.endings || !s.endings.length) return "";
    var nm = { 0: "结局 0（史实线 · 高史实值）", 1: "结局 1（史实线 · 低史实值）", 2: "结局 2（幻想线）" };
    var out = s.endings.map(function (e) {
      var c = humanCond(e.cond);
      return "<li>" + esc(nm[e.id] || ("结局 " + e.id)) + (c ? '：<span class="cond">' + esc(c) + "</span>" : "") + "</li>";
    });
    return '<div class="endings"><p><b>结局</b></p><ul class="ap-list">' + out.join("") + "</ul></div>";
  }
  function nextHtml(s) {
    if (s.next == null) return "";
    if (s.next === s.n + 1) return "";
    var nx = byN[s.next];
    return "<p><b>下一关</b>　第 " + s.next + ' 关「' + esc(nx ? nx.title : "") + "」</p>";
  }
  function stageBody(s) {
    var h = "";
    h += battleHtml(s);
    (s.choices || []).forEach(function (c) { h += choiceHtml(c); });
    h += treasureHtml(s);
    h += peopleHtml(s);
    h += jumpsHtml(s);
    h += endingsHtml(s);
    h += nextHtml(s);
    return h;
  }
  function stageHtml(s) {
    var h = '<article class="stg" id="s' + s.n + '"><h3><span class="no">' + s.n + '</span><span class="nm">' + esc(s.title) + '</span><span class="kind">' + (s.kind === "battle" ? "战斗" : "剧情") + "</span>" + (s.n === state.stage ? '<span class="you">你在这一关</span>' : "") + "</h3>" + stageBody(s) + "</article>";
    return h;
  }
  function stagesView() {
    var h = '<div class="kicker">关卡</div><h1 class="pt">流程攻略</h1>';
    h += '<p class="sub">按游戏推进顺序，一关一段；加粗“选择”下面每一行就是选了之后会发生什么，“不会…”表示选了它后不会发生的事。当前进度：第 ' + state.stage + ' 关「' + esc(byN[state.stage] ? byN[state.stage].title : "") + '」。</p>';
    h += '<div class="toc" id="toc">';
    G.chapters.forEach(function (c) { h += '<a href="#' + c.id + '" data-ch="' + c.id + '">' + esc(chapterName(c)) + "</a>"; });
    h += "</div>";
    h += '<p class="readme">正常推进不写“下一关”；有跳关的会写“下一关：第 N 关”。没有列出的内容就是这一关没有特别事件。</p>';
    G.chapters.forEach(function (c) {
      h += '<section class="chapter" id="' + c.id + '"><h2 class="chapter-h">' + esc(chapterName(c)) + conflictText(c.route) + '<span class="range">第 ' + c.from + "–" + c.to + " 关 · " + (c.to - c.from + 1) + " 关</span></h2>";
      G.stages.forEach(function (s) { if (s.n >= c.from && s.n <= c.to) h += stageHtml(s); });
      h += "</section>";
    });
    return h;
  }
  function itemsView() {
    var ids = Object.keys(itemById).map(function (k) { return itemById[k]; });
    ids.sort(function (a, b) { return Math.min.apply(null, a.src.map(function (x) { return x.stage; })) - Math.min.apply(null, b.src.map(function (x) { return x.stage; })) || a.id - b.id; });
    var h = '<div class="kicker">宝物</div><h1 class="pt">宝物一览</h1>';
    h += '<p class="sub">共 ' + ids.length + " 件 · 按首次出现的关卡排序。效果、说明来自游戏资料。</p>";
    h += '<ul class="ap-list">';
    ids.forEach(function (it) {
      var pr = pItem(it.id);
      h += '<li class="titem">';
      h += '<div class="titem-head">';
      if (pr && pr.icon) h += '<img class="ticon" src="' + pr.icon + '" alt="">';
      h += "<div class=\"ttitle\"><b>" + esc(it.name) + "</b>";
      if (pr) { var tp = pr.type && pr.type !== pr.cat ? (pr.cat + " · " + pr.type) : (pr.cat || ""); if (tp) h += '<span class="ttype">' + esc(tp) + "</span>"; }
      h += "</div></div>";
      if (pr) {
        var eff = [];
        if (pr.effect) eff.push(esc(pr.effect));
        if (pr.extra && pr.extra !== pr.effect) eff.push("追加 " + esc(pr.extra));
        if (eff.length) h += '<div class="teff"><b>效果</b>' + eff.join("　｜　") + (pr.price && pr.price !== "---" ? '<span class="tequip">　价格 ' + pr.price + "</span>" : "") + "</div>";
        if (pr.desc) h += '<div class="tdesc">' + esc(pr.desc) + "</div>";
        if (pr.equip && pr.equip.length) h += '<div class="tequip">可装备：' + esc(pr.equip.join("、")) + "</div>";
      }
      var loc = it.src.map(function (e) { return "第 " + e.stage + " 关「" + esc(e.title) + "」" + (e.cond ? "（" + esc(e.cond) + "）" : e.how ? "（" + esc(howText(e.how)) + "）" : ""); }).join("；");
      h += '<div class="tloc"><span class="tlab">获取</span>' + loc + "</div>";
      h += "</li>";
    });
    h += "</ul>";
    h += '<p class="readme">共 50 件宝物：宝物图鉴、入手关卡与条件以本页为准；玩家实际是否拿到、是否能拿到，以游戏内存档为准。</p>';
    return h;
  }
  function peopleView() {
    var h = '<div class="kicker">人物</div><h1 class="pt">人物与兵种</h1>';
    h += '<p class="sub">共 ' + peopleOrder.length + " 人 · 按首次加入的关卡排序。</p>";
    h += '<ul class="ap-list">';
    peopleOrder.forEach(function (n) {
      var p = people[n], pr = pPerson(n);
      h += '<li class="pitem">';
      h += '<div class="pitem-head">';
      if (pr && pr.icon) h += '<img class="pface" src="' + pr.icon + '" alt="">';
      h += '<div class="pinfo"><div class="pname"><b>' + esc(n) + "</b></div>";
      if (pr) {
        h += '<div class="psub">' + esc(pr.jobName) + " · 初始 Lv" + pr.level + "</div>";
        h += '<div class="stats">' + [["武力", pr.stats[0]], ["统率", pr.stats[1]], ["智力", pr.stats[2]], ["敏捷", pr.stats[3]], ["运气", pr.stats[4]]].map(function (x) { return '<span><i class="k" style="font-style:normal">' + x[0] + "</i>" + x[1] + "</span>"; }).join("") + "</div>";
        h += '<div class="stats2">攻击力 ' + pr.attack + " · 防御力 " + pr.defense + " · 精神力 " + pr.spirit + " · 爆发力 " + pr.burst + " · 士气 " + pr.morale + " · 移动力 " + pr.move + " · HP " + pr.hp + " · MP " + pr.mp + "</div>";
        var eq = [pr.weapon, pr.armor, pr.acc].filter(function (x) { return !!x; });
        if (eq.length) h += '<div class="stats2">初始装备：' + esc(eq.join("、")) + "</div>";
      }
      h += "</div></div>";
      if (pr && pr.bio) h += '<div class="pbio"><span class="lbl">列传</span>' + esc(pr.bio) + "</div>";
      if (pr && pr.tiers && pr.tiers.length) {
        var tnames = pr.tiers.map(function (t) { return t.name; }).join(" → ");
        var curT = pr.tiers.filter(function (t) { return t.current; })[0] || pr.tiers[0];
        h += '<div class="pjob"><span class="lbl">兵种</span><button type="button" class="jobbtn" data-pid="' + pr.pid + '"><b>' + esc(pr.jobName) + '</b> <span class="jlv">兵种等级 ' + esc(curT ? curT.level : "1/1") + '</span> <span class="jchain">' + esc(tnames) + '</span><span class="jopen">查看兵种详情 ›</span></button></div>';
      }
      var rows = [], seen = {};
      function addRow(kind, list) {
        list.forEach(function (e) {
          var k = kind + ":" + e.stage;
          if (seen[k]) { if (e.cond && seen[k].cond !== e.cond) seen[k].cond = ""; return; }
          seen[k] = { k: k, stage: e.stage, title: e.title, cond: e.cond, kind: kind }; rows.push(seen[k]);
        });
      }
      addRow("加入", p.joins); addRow("离队", p.leaves);
      rows.sort(function (a, b) { return a.stage - b.stage || (a.kind === "加入" ? -1 : 1); });
      h += '<div class="plife">' + rows.map(function (r) { return r.kind + "：第 " + r.stage + " 关「" + esc(r.title) + "」" + (r.cond ? "（" + esc(r.cond) + "）" : ""); }).join("；") + "</div>";
      h += "</li>";
    });
    h += "</ul>";
    h += '<p class="readme">属性为人物资料的初始值（五维 ×2 显示，与游戏武将情报面板一致）。点“兵种”看攻击范围与兵种资料。</p>';
    return h;
  }

  // ----- 成长 tab -----
  var GRADES6 = [null, "C", "B", "A", "S"];
  var FRUIT_FROM = [[103, "剑"], [98, "枪"], [98, "炮车"], [102, "弓"], [102, "棍"], [99, "扇"], [99, "宝剑"], [100, "铠甲"], [101, "衣服"]];
  function gL(v) { return GRADES6[v] || "?"; }
  function growthItemRow(id, attr, plus) {
    var it = P && P.items ? P.items[String(id)] : null;
    if (!it) return "";
    return '<div class="fruit">' + (it.icon ? '<img class="ticon" src="' + it.icon + '" alt="">' : "") + '<div class="finfo"><b>' + esc(it.name) + '</b> <span class="ttype">' + esc(attr) + " +" + plus + '</span><div class="tdesc">' + esc(it.desc || "") + "</div></div></div>";
  }
  function growthView() {
    var sub = state.growth === "merit" ? "merit" : "fruit";
    var h = '<div class="subtabs" role="tablist" aria-label="成长模式">' +
      '<button type="button" data-growth-tab="fruit" class="' + (sub === "fruit" ? "on" : "") + '">炼果模式</button>' +
      '<button type="button" data-growth-tab="merit" class="' + (sub === "merit" ? "on" : "") + '">功勋模式</button></div>';
    h += sub === "merit" ? meritView() : fruitView();
    return h;
  }

  function fruitView() {
    var h = '<div class="kicker">炼果模式</div><h1 class="pt">炼果与能力成长</h1>';
    h += '<p class="sub">这是原版的吃果 / 练果成长规则：升级时五维能涨多少，不看当前数值，而是看「兵种成长档」和「五维能力档」的平均值。吃果子把能力值吃过 50 / 70 / 90 的线，能力档升高，成长档才会升。想了解本项目新增的「功勋模式」，点顶部「功勋模式」子页签。</p>';
    h += '<h2 class="sec-title">① 五维与能力档</h2>';
    h += '<table class="gtab"><tr><th>五维</th><th>对应能力</th><th>能力档 C</th><th>B</th><th>A</th><th>S</th></tr>';
    [["武力", "攻击力"], ["统率", "防御力"], ["智力", "精神力"], ["敏捷", "爆发力"], ["运气", "士气"]].forEach(function (x) {
      h += "<tr><td>" + x[0] + "</td><td>" + x[1] + "</td><td>&lt;50</td><td>50–69</td><td>70–89</td><td>90–100</td></tr>";
    });
    h += '</table><p class="gnote">数值就是游戏里显示的数值（武将情报面板的五维，内值按 ×2 显示）；上限 100（内值 50），吃果加到这个数为止。</p>';
    h += '<h2 class="sec-title">② 每级成长怎么算</h2>';
    h += '<p class="gtext">升级时每项能力增加 = <b>（兵种成长值 + 能力档值）÷ 2</b>，向下取整。<br>档位值：S=4、A=3、B=2、C=1。</p>';
    h += '<table class="gtab gmatrix"><tr><th>兵种档 ＼ 能力档</th><th>S</th><th>A</th><th>B</th><th>C</th></tr>';
    [4, 3, 2, 1].forEach(function (c) {
      h += '<tr><th>' + gL(c) + "（" + c + "）</th>";
      [4, 3, 2, 1].forEach(function (a) {
        var g = (c + a) >> 1, cls = g > c ? "up" : (g < c ? "down" : "");
        h += '<td class="' + cls + '">' + gL(g) + (g > c ? " ↑" : g < c ? " ↓" : "") + "</td>";
      });
      h += "</tr>";
    });
    h += "</table>";
    h += '<p class="gnote"><b>提档条件（关键）</b>：兵种 C 需要能力 A（70 以上）；兵种 B 需要能力 S（90 以上）；兵种 A、S 已经是上限，吃果提不了成长；但能力档太低会被拉低（比如 兵种 A + 能力 C → 实际成长 B）。</p>';
    h += '<p class="gnote">① 已经升过的等级不会重算，提档只影响之后的升级（所以要提早就吃）；② HP/MP 成长是兵种固定值（见下方兵种表），不参与平均；③ 移动力是兵种基础值（装备可加）。</p>';
    h += '<h2 class="sec-title">③ 果子怎么来：卖满级装备</h2>';
    h += '<p class="gtext">把商店买的普通武器、防具（不是宝物）练到 <b>Lv3 满级</b>，在「卖出」的武器一览里卖掉：除了钱，商人再送一颗对应的果子（所以叫“练果”）。</p>';
    h += '<table class="gtab"><tr><th>卖掉的 Lv3 装备</th><th>给的果子</th></tr>';
    var byFruit = {};
    FRUIT_FROM.forEach(function (f) { (byFruit[f[0]] = byFruit[f[0]] || []).push(f[1]); });
    [103, 98, 102, 99, 100, 101].forEach(function (fid) {
      var it = P.items[String(fid)];
      if (it) h += "<tr><td>" + esc((byFruit[fid] || []).join("、")) + "</td><td>" + esc(it.name) + "</td></tr>";
    });
    h += "</table>";
    h += '<p class="gnote">只有普通装备（非宝物、非固有）且 Lv3 才给果子；卖掉的钱另算（Lv3 卖出价约是买价的 1.5 倍）；「道具一览」里卖消耗品不给果子；商店不卖果子。</p>';
    h += '<h2 class="sec-title">④ 果子效果（战场里用「道具」吃）</h2>';
    h += '<div class="fruits">' + growthItemRow(98, "武力", 2) + growthItemRow(100, "统率", 2) + growthItemRow(99, "智力", 2) + growthItemRow(101, "敏捷", 2) + growthItemRow(102, "运气", 2) + growthItemRow(103, "经验", 100) + "</div>";
    h += '<p class="gnote">每颗五维果：对应五维显示值 +2（内值 +1），上限 100；同时当回合该能力临时提升。本阵道具栏只能看，吃果要在战场上用「道具」指令给部队吃。经验果：经验 +100（满了升一级）并回满 HP/MP，不加五维。</p>';
    h += '<h2 class="sec-title">⑤ 这 26 人吃果能提哪一项</h2>';
    h += '<p class="gnote">按每位人物的初始兵种算：五维当前值（能力档）→ 实际成长；红字 = 再吃几颗果子可提档。没有红字的那项，吃果只能加当前数值，提不了成长。</p><ul class="ap-list growlist">';
    peopleOrder.forEach(function (nm) {
      var pr = pPerson(nm); if (!pr || !pr.growth) return;
      var chips = pr.growth.map(function (g) {
        var arrow = g.g > g.cg ? "↑" : (g.g < g.cg ? "↓" : "");
        var t = '<span class="chip"><i>' + esc(g.k) + "</i>" + g.v + " " + gL(g.ag) + " → 成长" + gL(g.g) + arrow;
        if (g.fruits > 0) t += "<em>吃" + g.fruits + "颗→" + gL(g.tgt) + "，成长" + gL((g.cg + g.tgt) >> 1) + "↑</em>";
        return t + "</span>";
      }).join("");
      h += '<li><b>' + esc(nm) + '</b> <span class="gjob">' + esc(pr.jobName) + "</span><br>" + chips + "</li>";
    });
    h += "</ul>";
    h += '<h2 class="sec-title">⑥ 兵种成长表（53 种）</h2>';
    h += '<p class="gnote">攻/防/精/爆/士 是每级成长档（S=4 A=3 B=2 C=1）；HP、MP 是每级固定成长；移 是基础移动。同系 3 个兵种是晋升阶段（兵种等级 1/3→3/3）；用印绶在战场晋升：一级→二级要 Lv15 以上，二级→三级要 Lv30 以上，晋升后成长档/HP/MP 换成下一级兵种（见兵种表）。</p>';
    h += '<table class="gtab jobtab"><tr><th>兵种</th><th>系</th><th>攻</th><th>防</th><th>精</th><th>爆</th><th>士</th><th>移</th><th>HP</th><th>MP</th></tr>';
    (P.jobs || []).forEach(function (j) {
      h += "<tr><td>" + esc(j.name) + "</td><td>" + esc(j.group) + "</td>" + j.grades.map(function (g) { return "<td>" + gL(g) + "</td>"; }).join("") + "<td>" + j.move + "</td><td>" + j.hp + "</td><td>" + j.mp + "</td></tr>";
    });
    h += "</table>";
    h += '<p class="readme">规则来自游戏代码：level_up（成长 = (兵种成长 + 能力档)>>1，HP/MP 用兵种值）、base_grade（能力档 25/35/45 内值 = 显示 50/70/90）、道具使用（五维果 +1 内值，上限 50）、商店卖出（Lv3 普通装备送果）。</p>';
    return h;
  }

  function meritView() {
    var h = '<div class="kicker">功勋模式</div><h1 class="pt">功勋模式</h1>';
    h += '<p class="sub"><b>先说清楚：功勋模式不是原版能力，是本项目新增的可选养成方式。</b>原版没有功勋和功勋分配；不开这个模式时，游戏完全按原版「炼果模式」运行，旧存档不受影响。</p>';
    h += '<h2 class="sec-title">① 新手先看：怎么开、怎么加、在哪用</h2>';
    h += '<p class="gtext"><b>怎么开：</b>点右上角「设置」→ 顶部切到「操作」→ 找到「功勋模式（新游戏）」→ 点「开」。只对之后新开的游戏生效；当前存档和之前的新游戏不会变成功勋模式。</p>';
    h += '<p class="gtext"><b>在哪用：</b>进入本阵（战斗之间的营地 / 作战会议）后，按 Esc（手机点右侧「菜单」按钮）打开本阵菜单，选「功勋分配」。</p>';
    h += '<p class="gtext"><b>怎么加：</b>在「功勋分配」里选武将 → 选能力（武力 / 统率 / 智力 / 敏捷 / 运气）→ 用「+1 / +5 / 下一档 / 最大可用」加点 → 点「确定」提交。点「返回」不提交、不扣功勋；「重置本武将」会返还已投入的功勋。</p>';
    h += '<p class="gnote">开了功勋模式后，战斗胜利会获得共享功勋；没打赢就没有。详细规则在下面，不想研究可以先只看这三步。</p>';
    h += '<details class="more"><summary>详细规则（想研究再看）</summary>';
    h += '<h2 class="sec-title">② 功勋从哪来</h2>';
    h += '<p class="gtext">每次战斗<b>胜利后结算一次</b>，进入全队共享池：<b>100 + 存活出阵武将 × 50 + 敌方编成单位 × 5 + 敌将 × 10</b>。失败、主动撤退或超时不算，同一场战斗只发一次。</p>';
    h += '<h2 class="sec-title">③ 加点费用与上限</h2>';
    h += '<p class="gtext">每次加点花的是共享功勋，<b>1 个内部能力点 = 面板 +2</b>，基础值上限 50（面板 100）。费用按当前内部基础值 x 逐点计算：</p>';
    h += '<table class="gtab"><tr><th>当前基础值（内部）</th><th>面板显示</th><th>升 1 点所需功勋</th></tr>';
    h += '<tr><td>0–39</td><td>0–78</td><td>100</td></tr>';
    h += '<tr><td>40–49</td><td>80–98</td><td>(x+1−40)×40+100（140、180…500）</td></tr>';
    h += '<tr><td>50</td><td>100</td><td>已达上限，不能继续分配</td></tr></table>';
    h += '<p class="gnote">例如 40→41 需 140、45→46 需 340、49→50 需 500；40→50 累计 3,200，0→50 累计 7,200。加点后按当前基础值、等级、当前兵种完全重算五维和 HP/MP（可升可降），升级、晋升、经验果也会按新状态重算。</p>';
    h += '<h2 class="sec-title">④ 和炼果、经验果、旧存档的关系</h2>';
    h += '<p class="gtext">功勋模式下能力果（武力果、统率力果、智力果、敏捷果、好运果）不再提供永久成长，只能当普通道具在本阵卖掉；经验果和印绶保持原效果。</p>';
    h += '<p class="gnote">「重置本武将」按该武将实际投入的功勋全额返还；武将离队也返还已投入功勋。功勋点不是道具，未分配的共享池和已领取阶段不会带进下一周目。</p>';
    h += '<p class="gnote">旧存档和没有开启功勋模式的新游戏仍按原版炼果规则；开启后只影响之后新开的游戏。</p>';
    h += '</details>';
    h += '<p class="readme">规则来自游戏代码：功勋模式（胜利发奖、逐点费用与完全重算）。</p>';
    return h;
  }

  // ----- 金手指 tab -----
  function trainerView() {
    var h = '<div class="kicker">金手指</div><h1 class="pt">金手指使用说明</h1>';
    h += '<p class="sub">金手指是给喜欢自己改数据、做实验，或想直接调人物/道具的玩家准备的可选修改器，不是正常通关必需。它会严重影响游戏体验；默认状态下游戏完全按原版规则运行，不使用金手指的存档不会写入任何金手指数据。</p>';
    h += '<h2 class="sec-title">① 怎么打开：入口在哪</h2>';
    h += '<p class="gtext"><b>先到本阵：</b>设置里的开关只负责显示入口；人还在标题画面、剧情或战斗中是看不到的。先开局/读档，回到战斗之间的本阵（营地/作战会议）画面。</p>';
    h += '<p class="gtext"><b>打开设置：</b>点右上角「设置」→ 顶部切到「操作」→ 找到「金手指入口（仅修改存档，未修改不生效）」→ 点「开」。开启后会弹说明框，可直接点「查看攻略」回到这一页。</p>';
    h += '<p class="gtext"><b>打开本阵菜单：</b>回到本阵后按 Esc（手机/鼠标点右侧的「菜单」按钮）打开「本阵」菜单，列表里会多出「金手指」一项（通常在「漏掉的宝物」「出击」之后），点它。</p>';
    h += '<p class="gtext"><b>确认警告：</b>第一次点「金手指」会先弹确认警告，默认停在「取消」。确实要用就选「确认打开」；现在退出则什么都不改。</p>';
    h += '<p class="gtext"><b>进入修改器：</b>窗口顶部有五个页签：武将 / 道具 / 兵种 / 地形 / 加入。按要改的内容选页签，改完按 Esc 或点「返回」关闭。</p>';
    h += '<p class="gnote">找不到入口时依次检查：① 设置里的金手指入口是否为「开」；② 当前是否在本阵（不在标题/战斗/对话中）；③ 本阵菜单是否往下翻到了「金手指」；④ 金手指只能在重新整备的本阵打开，不能在战斗中直接打开。</p>';
    h += '<h2 class="sec-title">② 能改什么、改了什么效果</h2>';
    h += '<table class="gtab"><tr><th>页签</th><th>能改什么</th><th>改了之后的效果</th></tr>';
    h += '<tr><td>武将</td><td>五维（武力/统率/智力/敏捷/运气）的基础值和有效值、等级、兵种、最大 HP/MP</td><td>基础值影响有效值、能力档和成长；HP/MP 上限随修改变化。改完重新出击进入下一场战斗时生效。</td></tr>';
    h += '<tr><td>道具</td><td>任意道具/宝物增删；库存道具等级；金钱</td><td>仓库立刻增减，可直接装备/使用/出售；金钱立刻改变。</td></tr>';
    h += '<tr><td>兵种</td><td>五维成长档、HP/MP 成长、移动力</td><td>该兵种以后升级（及需要重算的武将）按新成长计算；移动力改变战场上的可移动步数。</td></tr>';
    h += '<tr><td>地形</td><td>地形效果（适性百分比）、移动消耗、是否可通行</td><td>战场里该地形的命中/伤害/消耗改变，可通行状态随之改变。</td></tr>';
    h += '<tr><td>加入</td><td>把原本不能加入的人物（人物编号 0..511）加入队伍</td><td>加入后可正常出击、战斗、获得经验并升级。</td></tr>';
    h += '</table>';
    h += '<p class="gnote">修改后要重新出击进入下一场战斗，人物属性、兵种成长、地形适性等改动才会在新战斗中体现；正在进行的战斗不会中途套用。</p>';
    h += '<h2 class="sec-title">③ 怎么操作：搜索与按键</h2>';
    h += '<p class="gtext"><b>搜索：</b>点页签右侧的「搜索」，或按 /、Ctrl+F（Mac 用 ⌘F）。输入中文名称的一部分或完整编号。武将按人物编号查找，道具查左侧道具库，地形查右侧地形列表。上下键选结果，PgUp/PgDn 每次移动十项。输入法确认后再按 Enter，或点结果定位到原列表。清空恢复全部结果，返回或 Esc 退出搜索。切页后重新搜索，搜索和选中都不会修改数据。</p>';
    h += '<p class="gtext"><b>操作：</b>鼠标/触摸直接点击页签、条目、数值行和按钮；键盘用 Tab 切换页签，武将和兵种页用上下键选字段、PgUp/PgDn 换人或兵种，左右键调整。道具页上下选道具、左右调等级、Enter 添加、E 删除选中库存、PgUp/PgDn 调金钱。地形页上下选类型、PgUp/PgDn 选地形、Enter 切换效果或消耗、左右调整。加入页上下选人、PgUp/PgDn 移动十人、Enter 加入。Esc 或「返回」关闭窗口。</p>';
    h += '<h2 class="sec-title">④ 警告、锁定与备份</h2>';
    h += '<p class="gtext"><b>入口与开关：</b>设置里的「金手指入口（仅修改存档，未修改不生效）」默认关闭；打开后，未修改的存档在本阵菜单会多出「金手指」一项。第一次点击会先弹出确认警告，默认停在「取消」。确认打开后，如果还没有实际改动数据，窗口顶部显示「已打开（未修改）」，按返回/Esc 关闭窗口就直接回到原版状态；只有第一次实际修改数据时，才会自动标记成「已修改（开，锁定）」，之后不能关闭，即使关闭宿主偏好，读取这个存档时入口仍会保留。</p>';
    h += '<p class="gtext"><b>存档与备份：</b>打开金手指会严重影响游戏体验，请谨慎打开。实际修改数据后，金手指会永久锁定为开，无法关闭；修改后的存档使用新版格式，旧版本游戏无法读取（不兼容）。第一次实际修改时，会自动把打开前的当前存档备份一份；想恢复时在「读取存档」里选择「金手指开启前备份」，即可回到开启金手指之前的状态。最近一次备份显示在最前，之前的备份列为「金手指历史备份」。</p>';
    h += '<p class="gnote">未修改的原版存档仍使用旧格式（原版/功勋模式不变）；旧存档（v1..v4）读取后保持原版状态，不会被金手指自动打开。修改后的存档需要较新的游戏版本才能读取。</p>';
    h += '<p class="readme">规则来自游戏代码：金手指（确认打开、未修改可关闭、修改自动开并锁定、首次修改前备份、v5 快照）。</p>';
    return h;
  }

  // ----- 兵种浮层（部队特性） -----
  function gridHtml(cells) {
    var set = {};
    (cells || []).forEach(function (c) { set[c[0] + "," + c[1]] = 1; });
    var h = '<div class="g7">';
    for (var dy = -3; dy <= 3; dy++) for (var dx = -3; dx <= 3; dx++) {
      var cls = (dx === 0 && dy === 0) ? "c" : (set[dx + "," + dy] ? "r" : "");
      h += cls ? '<i class="' + cls + '"></i>' : "<i></i>";
    }
    return h + "</div>";
  }
  function renderJob() {
    var pr = P && P.persons ? P.persons[String(jm.pid)] : null;
    if (!pr) return;
    jWho.textContent = pr.name;
    var t = pr.tiers[jm.tier] || pr.tiers[0];
    jTiers.innerHTML = pr.tiers.map(function (x, i) {
      return '<button type="button" class="jtbtn' + (i === jm.tier ? " on" : "") + '" data-t="' + i + '">' + esc(x.name) + "</button>";
    }).join("");
    var h = '<div class="jtop"><div class="junit">';
    h += '<div class="jsprite"' + (t.sprite ? ' style="background-image:url(' + t.sprite + ')"' : "") + "></div>";
    h += '<div class="jnname">' + esc(t.name) + '</div><div class="jlvl">兵种等级 ' + esc(t.level) + "</div></div>";
    h += '<div class="jgrades">' + t.grades.map(function (g) {
      return '<div class="jgrade"><span class="gk">' + esc(g.k) + "</span>" + (g.changed ? '<span class="gv">' + esc(g.v) + '</span><span class="gchg">' + esc(g.arrow) + esc(g.alt) + "</span>" : '<span class="gv">' + esc(g.v) + "</span>") + "</div>";
    }).join("") + "</div></div>";
    h += '<div class="jgrids"><div class="jgrid"><div class="glabel">攻击范围</div>' + gridHtml(t.range) + '</div><div class="jgrid"><div class="glabel">影响范围</div>' + gridHtml(t.area) + "</div></div>";
    h += '<div class="jinfo">';
    h += '<div class="ji"><span class="jn">武器</span>' + esc(t.weapon || "无") + "</div>";
    h += '<div class="ji"><span class="jn">护具</span>' + esc(t.armor || "无") + "</div>";
    if (t.counter) h += '<div class="ji"><span class="jn">相克</span>' + esc(t.counter) + "</div>";
    h += "</div>";
    jBody.innerHTML = h;
    jMask.classList.add("on");
    jm.open = true;
  }
  function openJob(pid, tier) {
    jm.pid = pid;
    if (tier == null) { var pr = P.persons[String(pid)]; tier = 0; if (pr) for (var i = 0; i < pr.tiers.length; i++) if (pr.tiers[i].current) tier = i; }
    jm.tier = tier;
    renderJob();
  }
  function closeJob() { jm.open = false; jMask.classList.remove("on"); }

  function render() {
    if (!gView) return;
    if (!G || !P) { gView.innerHTML = '<p class="loading">攻略数据未生成（缺少 web/guide-data.js，请运行 scripts/guide-data.py）。</p>'; return; }
    if (!tablesBuilt) buildTables();
    if (state.tab === "now") gView.innerHTML = nowView();
    else if (state.tab === "stages") gView.innerHTML = stagesView();
    else if (state.tab === "items") gView.innerHTML = itemsView();
    else if (state.tab === "people") gView.innerHTML = peopleView();
    else if (state.tab === "growth") gView.innerHTML = growthView();
    else gView.innerHTML = trainerView();
    fillIcons();
    var curS = byN[state.stage];
    gTop.textContent = "第 " + state.stage + " 关 · " + (curS ? curS.title : "");
    var btns = gTabs.querySelectorAll("button[data-tab]");
    for (var i = 0; i < btns.length; i++) btns[i].className = btns[i].getAttribute("data-tab") === state.tab ? "on" : "";
    gFoot.textContent = "攻略数据由 scripts/guide-data.py 预先生成；当前进度取本机存档（ekd5-save），只读。";
  }
  function setTab(name) {
    state.tab = name; render(); gPage.scrollTop = 0;
  }
  function buildDom() {
    if (hostEl) return;
    hostEl = document.createElement("div");
    hostEl.id = "ekd5GuideRoot";
    hostEl.style.cssText = "position:fixed;inset:0;z-index:200;display:none;";
    document.body.appendChild(hostEl);
    sh = hostEl.attachShadow({ mode: "open" });
    var st = document.createElement("style"); st.textContent = CSS; sh.appendChild(st);
    var wrap = document.createElement("div");
    wrap.innerHTML = '<div class="mask" id="gMask"></div>' +
      '<div class="page" id="gPage">' +
      '<header class="top"><div class="toprow"><span class="brand">曹操传 · 攻略</span><span class="topstage" id="topStage"></span><button type="button" class="closebtn" id="gClose">关闭</button></div>' +
      '<nav class="tabs" id="tabs"><button type="button" data-tab="now" class="on">当前</button><button type="button" data-tab="stages">关卡</button><button type="button" data-tab="items">宝物</button><button type="button" data-tab="people">人物</button><button type="button" data-tab="growth">成长</button><button type="button" data-tab="trainer">金手指</button></nav></header>' +
      '<main id="view"></main><div class="foot" id="foot"></div></div>' +
      '<div class="jmask" id="jMask"><div class="jpanel"><div class="jhead">兵种详情 · <span id="jWho"></span><button type="button" class="jx" id="jClose">关闭</button></div><div class="jtiers" id="jTiers"></div><div id="jBody"></div></div></div>' +
      '<button type="button" class="closefab" id="gCloseFab"><span class="x">✕</span>关闭</button>';
    while (wrap.firstChild) sh.appendChild(wrap.firstChild);
    gPage = $("gPage"); gView = $("view"); gTop = $("topStage"); gTabs = $("tabs"); gFoot = $("foot"); gMask = $("gMask");
    jMask = $("jMask"); jWho = $("jWho"); jTiers = $("jTiers"); jBody = $("jBody");
    sh.addEventListener("click", function (ev) {
      var t = ev.target;
      if (t === gMask) { closeGuide(); return; }
      if (t.closest && t.closest("#gClose")) { closeGuide(); return; }
      if (t.closest && t.closest("#gCloseFab")) { closeGuide(); return; }
      if (t.closest && t.closest("#jClose")) { closeJob(); return; }
      if (t === jMask) { closeJob(); return; }
      var tabb = t.closest && t.closest("#tabs button[data-tab]"); if (tabb) { setTab(tabb.getAttribute("data-tab")); return; }
      var gsub = t.closest && t.closest("button[data-growth-tab]"); if (gsub) { state.growth = gsub.getAttribute("data-growth-tab"); render(); gPage.scrollTop = 0; return; }
      var jb = t.closest && t.closest(".jobbtn"); if (jb) { openJob(parseInt(jb.getAttribute("data-pid"), 10), null); return; }
      var jt = t.closest && t.closest(".jtbtn"); if (jt) { jm.tier = parseInt(jt.getAttribute("data-t"), 10); renderJob(); return; }
      var g2 = t.closest && t.closest("button[data-goto]"); if (g2) { setTab(g2.getAttribute("data-goto")); return; }
    });
    sh.addEventListener("click", function (ev) {
      var a = ev.target.closest && ev.target.closest(".toc a[data-ch]"); if (!a) return;
      ev.preventDefault(); var sec = sh.getElementById(a.getAttribute("data-ch")); if (!sec) return;
      var hdr = gPage.querySelector(".top");
      gPage.scrollTo({ top: sec.getBoundingClientRect().top - gPage.getBoundingClientRect().top + gPage.scrollTop - (hdr ? hdr.offsetHeight : 0) - 6, behavior: "smooth" });
    });
    if (G && P) buildTables();
  }
  var layoutBound = false;
  function updateLayout() {
    // 关闭后 resize/orientationchange 仍会触发，不能把 display 改回 block（否则旋转屏幕攻略又弹出来）
    if (!hostEl || !isOpen) return;
    var body = document.body.className || "";
    var rot = /(^|\s)rotcw(\s|$)/.test(body) ? 90 : (/(^|\s)rotccw(\s|$)/.test(body) ? -90 : 0);
    var vw = window.innerWidth, vh = window.innerHeight;
    var compact = rot ? true : (vh < 560 || (vw > vh && vh < 620));
    if (rot === 90) {
      hostEl.style.cssText = "position:fixed;z-index:200;display:block;transform-origin:top left;left:" + vw + "px;top:0;width:" + vh + "px;height:" + vw + "px;transform:rotate(90deg);";
    } else if (rot === -90) {
      hostEl.style.cssText = "position:fixed;z-index:200;display:block;transform-origin:top left;left:0;top:" + vh + "px;width:" + vh + "px;height:" + vw + "px;transform:rotate(-90deg);";
    } else {
      hostEl.style.cssText = "position:fixed;inset:0;z-index:200;display:block;";
    }
    var bcs = null; try { bcs = getComputedStyle(document.body); } catch (e) { bcs = null; }
    if (bcs) {
      ["top", "right", "bottom", "left"].forEach(function (side) {
        var v = bcs.getPropertyValue("--safe-" + side).trim();
        if (v) hostEl.style.setProperty("--gs-" + side, v);
      });
    }
    if (gPage) gPage.classList.toggle("compact", compact);
    if (!layoutBound) {
      layoutBound = true;
      window.addEventListener("resize", function () { updateLayout(); setTimeout(updateLayout, 140); });
      window.addEventListener("orientationchange", function () { setTimeout(updateLayout, 250); });
      window.addEventListener("ekd5-safearea", updateLayout);
    }
  }

  var dataLoading = false, dataFailed = false;
  function loadGuideData(cb) {
    if (window.GUIDE && window.PROFILE) { G = window.GUIDE; P = window.PROFILE; cb(); return; }
    if (dataLoading) return;
    dataLoading = true;
    var s = document.createElement("script");
    s.src = "guide-data.js";
    s.onload = function () { dataLoading = false; G = window.GUIDE || null; P = window.PROFILE || null; cb(); };
    s.onerror = function () { dataLoading = false; dataFailed = true; cb(); };
    document.head.appendChild(s);
  }
  function openGuide() {
    buildDom();
    hostEl.style.display = "block";
    isOpen = true;
    updateLayout();
    if (G && P) { loadProgress(); render(); return; }
    if (dataFailed) { render(); return; }
    gView.innerHTML = '<p class="loading">正在读取攻略…</p>';
    loadGuideData(function () { if (!isOpen) return; if (G && P) { buildTables(); loadProgress(); } render(); });
  }
  function closeGuide() {
    if (!hostEl) return;
    closeJob();
    hostEl.style.display = "none";
    isOpen = false;
    if (closeCb) { var cb = closeCb; closeCb = null; try { cb(); } catch (e) {} }
  }
  window.addEventListener("keydown", function (e) {
    if (!isOpen) return;
    if (e.key === "Escape" || e.key === "Esc") {
      e.preventDefault(); e.stopPropagation();
      if (jm.open) closeJob(); else closeGuide();
    } else if (["Tab", "Enter", " ", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Backspace"].indexOf(e.key) < 0) {
      e.stopPropagation();
    }
  }, true);
  window.Ekd5Guide = {
    open: function (host, onClose) { closeCb = onClose || null; openGuide(); return Promise.resolve(true); },
    openAt: function (host, tab, onClose, growth) { closeCb = onClose || null; state.tab = tab || "now"; if (growth) state.growth = growth; openGuide(); return Promise.resolve(true); },
    close: closeGuide,
    isOpen: function () { return isOpen; },
    element: function () { return hostEl; }
  };
// 安卓硬件返回键：先关兵种浮层，再关攻略；没有打开攻略时交还原生
  window.__ekd5HandleBack = function () {
    if (!isOpen) return false;
    if (jm.open) { closeJob(); return true; }
    closeGuide();
    return true;
  };
})();
