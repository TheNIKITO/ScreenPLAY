"""Raio-x de um processo de teste travado: a pilha de cada thread, com arquivo e linha. uso: python pilha.py <pid>"""
import ctypes as C, sys
from ctypes import wintypes as W
k, d = C.WinDLL('kernel32', use_last_error=True), C.WinDLL('dbghelp', use_last_error=True)
pid = int(sys.argv[1]); H = C.c_void_p
class TE(C.Structure): _fields_ = [('dwSize', W.DWORD), ('u', W.DWORD), ('tid', W.DWORD), ('pid', W.DWORD), ('b', C.c_long), ('c', C.c_long), ('f', W.DWORD)]
class ADDR(C.Structure): _fields_ = [('Offset', C.c_uint64), ('Segment', W.WORD), ('Mode', C.c_int)]
class FRAME(C.Structure): _fields_ = [('PC', ADDR), ('Ret', ADDR), ('Frame', ADDR), ('Stack', ADDR), ('BStore', ADDR), ('Func', C.c_void_p), ('Params', C.c_uint64 * 4), ('Far', W.BOOL), ('Virtual', W.BOOL), ('Res', C.c_uint64 * 3), ('Kd', C.c_byte * 256)]
class SYM(C.Structure): _fields_ = [('Size', C.c_ulong), ('Type', C.c_ulong), ('R', C.c_uint64 * 2), ('Index', C.c_ulong), ('S', C.c_ulong), ('Mod', C.c_uint64), ('Flags', C.c_ulong), ('Value', C.c_uint64), ('Address', C.c_uint64), ('Reg', C.c_ulong), ('Scope', C.c_ulong), ('Tag', C.c_ulong), ('NameLen', C.c_ulong), ('Max', C.c_ulong), ('Name', C.c_char * 600)]
class LINE(C.Structure): _fields_ = [('Size', W.DWORD), ('Key', C.c_void_p), ('Num', W.DWORD), ('File', C.c_char_p), ('Addr', C.c_uint64)]
for f in ('OpenProcess', 'OpenThread', 'CreateToolhelp32Snapshot'): getattr(k, f).restype = H
for f in (d.SymFunctionTableAccess64, d.SymGetModuleBase64): f.restype = C.c_uint64
p = H(k.OpenProcess(0x1FFFFF, False, pid)); assert p
d.SymSetOptions(0x10 | 0x4 | 0x2); d.SymInitialize(p, None, True)
s = H(k.CreateToolhelp32Snapshot(4, 0)); te = TE(dwSize=C.sizeof(TE)); tids = []; ok = k.Thread32First(s, C.byref(te))
while ok:
    if te.pid == pid: tids.append(te.tid)
    ok = k.Thread32Next(s, C.byref(te))
for i, tid in enumerate(tids):
    h = H(k.OpenThread(0x1FFFFF, False, tid)); raw = C.create_string_buffer(1232 + 16); at = (C.addressof(raw) + 15) & ~15
    C.c_uint32.from_address(at + 0x30).value = 0x10000B; k.SuspendThread(h)
    if k.GetThreadContext(h, C.c_void_p(at)):
        reg = lambda o: C.c_uint64.from_address(at + o).value
        f = FRAME(); f.PC.Offset, f.Stack.Offset, f.Frame.Offset = reg(0xF8), reg(0x98), reg(0xA0); f.PC.Mode = f.Stack.Mode = f.Frame.Mode = 3; out = []
        for _ in range(60):
            if not d.StackWalk64(0x8664, p, h, C.byref(f), C.c_void_p(at), None, d.SymFunctionTableAccess64, d.SymGetModuleBase64, None) or not f.PC.Offset: break
            y = SYM(Size=88, Max=599); dp = C.c_uint64(); l = LINE(Size=C.sizeof(LINE)); dl = W.DWORD()
            n = y.Name.decode('utf8', 'replace') if d.SymFromAddr(p, C.c_uint64(f.PC.Offset), C.byref(dp), C.byref(y)) else hex(f.PC.Offset)
            w = f"  {l.File.decode('utf8', 'replace').split(chr(92) + 'ScreenPLAY' + chr(92))[-1]}:{l.Num}" if d.SymGetLineFromAddr64(p, C.c_uint64(f.PC.Offset), C.byref(dl), C.byref(l)) else ''
            out.append(n[:110] + (w if 'rust' in w and '.cargo' not in w else ''))
        if i == 0 or any('src\\' in x for x in out): print(f'--- thread {i} ({tid})'); print('\n'.join('   ' + x for x in out if i == 0 or 'src\\' in x or x == out[0]))
    k.ResumeThread(h); k.CloseHandle(h)
