"""直接从原版可执行文件读取反编译代码所指向的虚拟地址(VA)处的字符串、指针表与字节 (EUC-KR)。
用法: python3 -I re/tools/pe_strings.py <EKD5.EXE> s <地址>...        字符串
      python3 -I re/tools/pe_strings.py <EKD5.EXE> p <地址> <数量>    指针表 → 字符串列表
      python3 -I re/tools/pe_strings.py <EKD5.EXE> b <地址> <数量>    字节
例: 在 Ghidra 中看到 (&PTR_DAT_00495f78)[n] 时，执行  p 0x495f78 11"""
import struct,sys
d=open(sys.argv[1],'rb').read()
pe=struct.unpack_from('<I',d,0x3c)[0]; ns=struct.unpack_from('<H',d,pe+6)[0]; osz=struct.unpack_from('<H',d,pe+20)[0]
ib=struct.unpack_from('<I',d,pe+24+28)[0]
secs=[struct.unpack_from('<IIII',d,pe+24+osz+40*i+8) for i in range(ns)]
def off(va):
    r=va-ib
    for vs,vaa,rs,ra in secs:
        if vaa<=r<vaa+max(vs,rs): return r-vaa+ra
def cstr(va):
    o=off(va); e=d.index(b'\0',o); return d[o:e].decode('euc-kr','replace')
def u32(va): return struct.unpack_from('<I',d,off(va))[0]
cmd=sys.argv[2]
if cmd=='s':
    for a in sys.argv[3:]: print(a, repr(cstr(int(a,16))))
elif cmd=='p':
    a=int(sys.argv[3],16); n=int(sys.argv[4])
    for i in range(n): p=u32(a+4*i); print(i, hex(p), repr(cstr(p)) if p else None)
elif cmd=='b':
    a=int(sys.argv[3],16); n=int(sys.argv[4]); print(list(d[off(a):off(a)+n]))
