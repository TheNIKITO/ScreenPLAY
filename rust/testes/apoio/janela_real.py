"""A janela de verdade (barra de título, maximizar, minimizar, bordas, digitação, cópia única), numa área de trabalho
escondida do Windows: ela fica "visível" lá, mas nada aparece na tela do Nikito.
uso: janela_real.py <exe> <controle> <contas> <banco> <pasta de dados> <email>"""
import ctypes as C, ctypes.wintypes as W, json, os, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from ctl import C as Ctl
exe, port, contas, banco, dados, mail = os.path.abspath(sys.argv[1]), int(sys.argv[2]), *sys.argv[3:7]
u = C.WinDLL('user32', use_last_error=True); k = C.WinDLL('kernel32', use_last_error=True)
u.SetProcessDpiAwarenessContext.argtypes = [C.c_void_p]; u.SetProcessDpiAwarenessContext(-4)
u.CreateDesktopW.restype = C.c_void_p; u.CreateDesktopW.argtypes = [W.LPCWSTR, W.LPCWSTR, C.c_void_p, W.DWORD, W.DWORD, C.c_void_p]
u.SetThreadDesktop.argtypes = [C.c_void_p]; u.CloseDesktop.argtypes = [C.c_void_p]
u.FindWindowW.restype = W.HWND
u.SendMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]; u.SendMessageW.restype = C.c_ssize_t
u.PostMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
u.GetClassLongPtrW.argtypes = [W.HWND, C.c_int]; u.GetClassLongPtrW.restype = C.c_void_p
u.MapVirtualKeyW.restype = W.UINT
class SI(C.Structure): _fields_ = [('cb', W.DWORD), ('r', W.LPWSTR), ('lpDesktop', W.LPWSTR), ('lpTitle', W.LPWSTR), ('x', W.DWORD * 7), ('dwFlags', W.DWORD), ('wShow', W.WORD), ('cb2', W.WORD), ('r2', C.c_void_p), ('i', W.HANDLE), ('o', W.HANDLE), ('e', W.HANDLE)]
class PI(C.Structure): _fields_ = [('p', W.HANDLE), ('t', W.HANDLE), ('pid', W.DWORD), ('tid', W.DWORD)]
class MI(C.Structure): _fields_ = [('cb', W.DWORD), ('mon', W.RECT), ('work', W.RECT), ('f', W.DWORD)]
k.CreateProcessW.argtypes = [W.LPCWSTR, W.LPWSTR, C.c_void_p, C.c_void_p, W.BOOL, W.DWORD, C.c_void_p, W.LPCWSTR, C.c_void_p, C.c_void_p]
nome = f'sp_teste_{os.getpid()}'
hd = u.CreateDesktopW(nome, None, None, 0, 0x10000000, None); assert hd, 'sem área de trabalho de teste'
assert u.SetThreadDesktop(hd)
bad = 0
def ok(n, x, extra=''):
    global bad
    if not x: bad += 1
    print('ok   ' if x else 'FALHA', n, extra, flush=True); return x
def abre(**env):
    e = {x: y for x, y in os.environ.items() if x not in ('TAV_HIDDEN',)}; e.update({x: str(y) for x, y in env.items()})
    bloco = C.create_unicode_buffer(''.join(f'{x}={y}\0' for x, y in e.items()) + '\0')
    si, pi = SI(), PI(); si.cb = C.sizeof(SI); si.lpDesktop = nome
    if not k.CreateProcessW(exe, None, None, None, False, 0x400 | 0x8000000, bloco, None, C.byref(si), C.byref(pi)): raise C.WinError(C.get_last_error())
    return pi
def saiu(pi, s): return k.WaitForSingleObject(pi.p, int(s * 1000)) == 0
def codigo(pi): c = W.DWORD(); k.GetExitCodeProcess(pi.p, C.byref(c)); return c.value
def cpu(pi):
    a = [W.FILETIME() for _ in range(4)]; k.GetProcessTimes(pi.p, *[C.byref(x) for x in a]); return sum((x.dwHighDateTime << 32 | x.dwLowDateTime) for x in a[2:]) / 1e4
def ate(f, s=8):
    t = time.time() + s
    while time.time() < t:
        x = f()
        if x: return x
        time.sleep(.05)
    return f()
shutil.rmtree(dados, ignore_errors=True); os.makedirs(dados)
json.dump({'som.avisos': 0, 'som.pc': False}, open(os.path.join(dados, 'ajustes.json'), 'w'))
env = dict(SP_CTRL=port, SP_FALSO=f'127.0.0.1:{contas}:{banco}', SP_DADOS=dados, SP_ENTRA=f'{mail}|segredo1')
p = abre(**env)
try:
    h = ate(lambda: u.FindWindowW('ScreenPLAYRust', None)); ok('a janela abriu', h)
    c = Ctl(port); ate(lambda: any(x[0] == 'Mudar status' for x in c(cmd='dump')))
    vis = ate(lambda: u.IsWindowVisible(h)); ok('visível (na área escondida)', vis)
    def win(): r = W.RECT(); u.GetWindowRect(h, C.byref(r)); return r
    def cli(): r, q = W.RECT(), W.POINT(0, 0); u.GetClientRect(h, C.byref(r)); u.ClientToScreen(h, C.byref(q)); return (q.x, q.y, q.x + r.right, q.y + r.bottom)
    mi = MI(); mi.cb = C.sizeof(MI); u.MonitorFromWindow.restype = C.c_void_p; u.GetMonitorInfoW.argtypes = [C.c_void_p, C.c_void_p]; u.GetMonitorInfoW(u.MonitorFromWindow(h, 2), C.byref(mi))
    work, mon = (mi.work.left, mi.work.top, mi.work.right, mi.work.bottom), (mi.mon.left, mi.mon.top, mi.mon.right, mi.mon.bottom)
    r = win(); ok('abre no meio da tela', abs((r.left + r.right) - (work[0] + work[2])) <= 2 and abs((r.top + r.bottom) - (work[1] + work[3])) <= 2, (r.left, r.top, r.right - r.left, r.bottom - r.top))
    ok('ícone na janela', u.GetClassLongPtrW(h, -14) and u.GetClassLongPtrW(h, -34))
    t = C.create_unicode_buffer(200); ate(lambda: u.GetWindowTextW(h, t, 200) and t.value); ok('título', 'ScreenPLAY' in t.value, t.value)
    def bate(x, y): return u.SendMessageW(h, 0x84, 0, (y & 0xffff) << 16 | (x & 0xffff))
    x0, y0, x1, y1 = cli()
    nomes = {n: (x, y, w, a) for n, x, y, w, a in c(cmd='dump')}
    def meio(n): x, y, w, a = nomes[n]; return (int(x0 + x + w / 2), int(y0 + y + a / 2))
    ok('barra vazia arrasta a janela', bate(x0 + 800, y0 + 23) == 2, bate(x0 + 800, y0 + 23))
    ok('aba de grupo é clicável', bate(*meio('Turma do Nikito')) == 1)
    ok('maximizar tem o menu de encaixe do Windows', bate(*meio('Maximizar')) == 9); ok('fechar é clicável', bate(*meio('Fechar')) == 1)
    r = win(); my = (r.top + r.bottom) // 2
    ok('bordas de puxar', [bate(r.left + 2, my), bate(r.right - 3, my), bate(800, r.bottom - 3), bate(r.right - 3, r.bottom - 3), bate(800, y0 + 2)] == [10, 11, 15, 17, 12], [bate(r.left + 2, my), bate(r.right - 3, my), bate(800, r.bottom - 3), bate(r.right - 3, r.bottom - 3), bate(800, y0 + 2)])
    # maximizar pelo botão, como o Windows manda
    q = meio('Maximizar'); lp = q[1] << 16 | q[0]
    for m in (0xA0, 0xA1, 0xA2): u.PostMessageW(h, m, 9, lp)
    ok('maximiza', ate(lambda: u.IsZoomed(h))); time.sleep(.3)
    ok('maximizada ocupa a área certa, sem cortar nada', cli() == work, (cli(), work))
    s = c(cmd='state'); d = {n: (x, y, w, a) for n, x, y, w, a in c(cmd='dump')}; ok('desenho acompanhou o tamanho', abs(d['Fechar'][0] + d['Fechar'][2] - (work[2] - work[0])) <= 1, d['Fechar'])
    ok('maximizada não puxa pela borda de cima', bate(800, work[1] + 1) == 2, bate(800, work[1] + 1)); ok('botão virou restaurar', bate(work[2] - 69, work[1] + 20) == 9)
    u.SendMessageW(h, 0xA3, 2, (work[1] + 20) << 16 | (work[0] + 900)); ok('clique duplo na barra restaura', ate(lambda: not u.IsZoomed(h))); time.sleep(.2); ok('volta ao tamanho de antes', cli() == (x0, y0, x1, y1), cli())
    u.SetWindowPos(h, None, 0, 0, 300, 200, 0x2 | 0x4); time.sleep(.2); a = cli(); ok('não encolhe além do mínimo', a[2] - a[0] >= 1040 and a[3] - a[1] >= 620, (a[2] - a[0], a[3] - a[1]))
    u.SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, 0x4); time.sleep(.2)
    # digitar de verdade: teclas, acento (tecla morta), maiúscula não dá (depende do Shift físico)
    c(cmd='focus'); c(cmd='click', label='Criar um grupo'); time.sleep(.2)
    lay = u.GetKeyboardLayout(k.GetWindowThreadProcessId(h, None) if False else u.GetWindowThreadProcessId(h, None)) & 0xffff
    def tecla(vk): sc = u.MapVirtualKeyW(vk, 0); u.PostMessageW(h, 0x100, vk, 1 | sc << 16); u.PostMessageW(h, 0x101, vk, 1 | sc << 16 | 3 << 30); time.sleep(.03)
    for ch in 'OI ': tecla(ord(ch))
    if lay == 0x416: tecla(0xDB); tecla(ord('A'))   # ´ + a
    time.sleep(.3); c(cmd='shot', path=dados.replace('\\', '/') + '/digitou.png')
    v = c(cmd='campo') ; ok('digitação chega no campo', (v.get('texto') or '').lower() == ('oi á' if lay == 0x416 else 'oi '), (v, hex(lay)))
    tecla(27); time.sleep(.2)
    # minimizada não gasta nada
    d = {n: (x, y, w, a) for n, x, y, w, a in c(cmd='dump')}; c(cmd='click', label='Minimizar'); ok('minimiza', ate(lambda: u.IsIconic(h))); time.sleep(.5)
    a = cpu(p); time.sleep(5); ok('minimizada, quase zero de processador', cpu(p) - a < 40, f'{cpu(p) - a:.0f} ms em 5 s')
    # segunda cópia: não abre outra, chama a primeira
    p2 = abre(**{**env, 'SP_CTRL': port + 1}); ok('segunda cópia sai sozinha', saiu(p2, 4)); ok('e a primeira aparece', ate(lambda: not u.IsIconic(h), 3)); time.sleep(.3)
    f = c(cmd='shot', path=dados.replace('\\', '/') + '/voltou.png'); ok('volta desenhada', f.get('w', 0) > 1000, f)
    u.PostMessageW(h, 0x10, 0, 0); ok('fecha no X em menos de 2 s', saiu(p, 2)); ok('fecha sem erro', codigo(p) == 0, codigo(p))
    # abre de novo já dentro da conta, sem pedir senha
    env.pop('SP_ENTRA'); t0 = time.time(); p = abre(**env); h = ate(lambda: u.FindWindowW('ScreenPLAYRust', None)); a = time.time() - t0; c = Ctl(port)
    ok('abre de novo já na conta', ate(lambda: any(x[0] == 'Mudar status' for x in c(cmd='dump'))), f'janela em {a * 1000:.0f} ms, dentro em {(time.time() - t0) * 1000:.0f} ms')
    # desligar o PC
    u.SendMessageW(h, 0x16, 1, 0); ok('fecha quando o Windows desliga', saiu(p, 3))
finally:
    if not saiu(p, 0): k.TerminateProcess(p.p, 1)
print('falhas', bad)
