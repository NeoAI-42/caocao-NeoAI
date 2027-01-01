#!/usr/bin/env python3
"""从原版 CD 映像(CloneCD .ccd/.img)中提取音乐轨道并保存为 data/BGMnn.m4a。
从数据轨道(ISO9660)中把安装版没有的资料(MCALL09.. 等 .E5)放入 data/，视频 .AVI(Cinepak)用 ffmpeg 转为 .mp4。
用法: python3 -I scripts/extract-cd.py <映像.ccd> <data 文件夹>
轨道编号 = 原版 op24 参数 + 2（通过 KOEICDA.DLL 播放 CD 轨道）。用 macOS afconvert 或 ffmpeg 转为 AAC。"""
import os, re, shutil, struct, subprocess, sys, tempfile

ccd, out = sys.argv[1], sys.argv[2]
img = os.path.splitext(ccd)[0] + ".img"
text = open(ccd, encoding="latin-1").read()
tracks = {}
for m in re.finditer(r"\[Entry \d+\][^\[]*", text):
    e = dict(l.split("=", 1) for l in m.group(0).splitlines()[1:] if "=" in l)
    p = int(e["Point"], 16)
    if p <= 0x63:
        tracks[p] = (int(e["PLBA"]), int(e["Control"], 16))
    elif p == 0xA2:
        lead_out = int(e["PLBA"])
nums = sorted(tracks)
SECTOR = 2352
with open(img, "rb") as f:
    for i, n in enumerate(nums):
        lba, ctl = tracks[n]
        if ctl & 4:  # 数据轨道
            continue
        end = tracks[nums[i + 1]][0] if i + 1 < len(nums) else lead_out
        f.seek(lba * SECTOR)
        pcm = f.read((end - lba) * SECTOR)
        with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as w:
            w.write(b"RIFF" + struct.pack("<I", 36 + len(pcm)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 2, 44100, 176400, 4, 16) + b"data" + struct.pack("<I", len(pcm)))
            w.write(pcm)
            tmp = w.name
        dst = os.path.join(out, f"BGM{n:02}.m4a")
        if shutil.which("afconvert"):
            subprocess.run(["afconvert", "-f", "m4af", "-d", "aac", "-b", "128000", tmp, dst], check=True)
        else:
            subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", tmp, "-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart", dst], check=True)
        os.unlink(tmp)
        print(dst, f"{len(pcm) / 176400:.0f}秒")

# ---------- 数据轨道 ----------
def sec(f, n):
    f.seek(n * SECTOR)
    r = f.read(SECTOR)
    return r[16:16 + 2048] if r[15] == 1 else r[24:24 + 2048]

with open(img, "rb") as f:
    pvd = sec(f, 16)
    root = pvd[156:190]
    lba, ln = struct.unpack_from("<I", root, 2)[0], struct.unpack_from("<I", root, 10)[0]
    d = b"".join(sec(f, lba + i) for i in range((ln + 2047) // 2048))
    o = 0
    while o < len(d):
        l = d[o]
        if l == 0:
            o = (o // 2048 + 1) * 2048
            continue
        e = d[o:o + l]
        o += l
        el, sz = struct.unpack_from("<I", e, 2)[0], struct.unpack_from("<I", e, 10)[0]
        name = e[33:33 + e[32]].decode("latin-1").split(";")[0]
        if e[25] & 2 or name in ("\0", "\1"):
            continue
        ext = os.path.splitext(name)[1].upper()
        if ext not in (".E5", ".AVI") or name.startswith("PM"):  # PMnn = 与 HMnn 相同的文件
            continue
        data = b"".join(sec(f, el + i) for i in range((sz + 2047) // 2048))[:sz]
        if ext == ".E5":
            dst = os.path.join(out, name)
            if not os.path.exists(dst):
                open(dst, "wb").write(data)
                print(dst)
        else:
            with tempfile.NamedTemporaryFile(suffix=".avi", delete=False) as t:
                t.write(data)
                tmp = t.name
            dst = os.path.join(out, os.path.splitext(name)[0] + ".mp4")
            subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", tmp, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "20", "-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart", dst], check=True)
            os.unlink(tmp)
            print(dst)
