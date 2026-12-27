# Imagens de teste + o resultado esperado de cada uma (aberto pelo PIL): <arquivo>.ref = w,h,quadros,tolerância,(ms,bgra premultiplicado)...
import sys, struct, zlib, io, random
import numpy as np
from PIL import Image, ImageDraw, ImageOps, ImageSequence, ImageCms, ImageFont
D = sys.argv[1] + '/'
def pre(im):
    a = np.asarray(im.convert('RGBA')).astype(np.float64)
    al = a[..., 3:4]
    rgb = np.round(a[..., :3] * al / 255)
    return np.concatenate([rgb[..., ::-1], al], -1).astype(np.uint8)
def ref(name, frames, tol, ms=None, mx=0):
    f0 = pre(frames[0]); h, w = f0.shape[:2]
    with open(D + name + '.ref', 'wb') as f:
        f.write(struct.pack('<IIIfI', w, h, len(frames), tol, mx))
        for i, fr in enumerate(frames): f.write(struct.pack('<I', ms[i] if ms else 0)); f.write(pre(fr).tobytes())
def scene(w, h):
    y, x = np.mgrid[0:h, 0:w]
    a = np.stack([(x * 255 / max(1, w - 1)), (y * 255 / max(1, h - 1)), ((x + y) * 255 / max(1, w + h - 2))], -1).astype(np.uint8)
    im = Image.fromarray(a, 'RGB'); d = ImageDraw.Draw(im)
    d.rectangle([w * .1, h * .1, w * .3, h * .35], fill=(255, 0, 0)); d.ellipse([w * .55, h * .5, w * .9, h * .9], fill=(20, 200, 60)); d.line([0, h - 1, w * .5, 0], fill=(255, 255, 255), width=max(1, w // 60))
    d.text((w * .4, h * .1), 'ScreenPLAY', fill=(0, 0, 0), font=ImageFont.truetype('arial.ttf', max(8, h // 10)))
    return im
s = scene(300, 200)
rgba = s.convert('RGBA'); al = Image.linear_gradient('L').resize((300, 200)); rgba.putalpha(al)
rgba.save(D + 'alfa.png'); ref('alfa.png', [rgba], 1.0)
s.save(D + 'comum.png'); ref('comum.png', [s], .01)
p = s.quantize(64); p.save(D + 'paleta.png'); ref('paleta.png', [p.convert('RGB')], .01)
p.save(D + 'paleta_furada.png', transparency=p.getpixel((0, 0))); ref('paleta_furada.png', [Image.open(D + 'paleta_furada.png').convert('RGBA')], .01)
g16 = np.linspace(0, 65535, 300 * 200).reshape(200, 300).astype(np.uint16)
Image.fromarray(g16).save(D + 'cinza16.png'); g8 = Image.fromarray((g16 / 257).round().astype(np.uint8)); ref('cinza16.png', [g8.convert('RGB')], .5)
a16 = (np.asarray(s).astype(np.uint16) * 257)
raw = b''.join(b'\0' + a16[y].astype('>u2').tobytes() for y in range(200))
ch = lambda t, d: struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d))
open(D + 'cor16.png', 'wb').write(b'\x89PNG\r\n\x1a\n' + ch(b'IHDR', struct.pack('>IIBBBBB', 300, 200, 16, 2, 0, 0, 0)) + ch(b'IDAT', zlib.compress(raw)) + ch(b'IEND', b'')); ref('cor16.png', [s], 1.0)
s.convert('L').save(D + 'cinza.jpg', quality=92); ref('cinza.jpg', [Image.open(D + 'cinza.jpg').convert('RGB')], 2.0)
s.save(D + 'progressiva.jpg', quality=90, progressive=True); ref('progressiva.jpg', [Image.open(D + 'progressiva.jpg')], 2.5)
sm = scene(96, 64)
for o in range(1, 9):
    ex = Image.Exif(); ex[0x112] = o
    sm.save(D + f'gira{o}.jpg', quality=95, exif=ex, subsampling=0); ref(f'gira{o}.jpg', [ImageOps.exif_transpose(Image.open(D + f'gira{o}.jpg'))], 2.5)
sm.save(D + 'gira6.webp', quality=95, exif=(lambda e: (e.__setitem__(0x112, 6), e)[1])(Image.Exif())); ref('gira6.webp', [ImageOps.exif_transpose(Image.open(D + 'gira6.webp'))], 3.0)
s.save(D + 'comum.webp', quality=90); ref('comum.webp', [Image.open(D + 'comum.webp').convert('RGB')], 3.0)
s.save(D + 'sem_perda.webp', lossless=True); ref('sem_perda.webp', [s], .01)
rgba.save(D + 'alfa.webp', quality=90, exact=True); ref('alfa.webp', [Image.open(D + 'alfa.webp').convert('RGBA')], 3.0)
s.save(D + 'comum.bmp'); ref('comum.bmp', [s], .01); p.save(D + 'paleta.bmp'); ref('paleta.bmp', [p.convert('RGB')], .01)
# CMYK: tinta pura e papel branco
c = Image.new('CMYK', (120, 60)); d = ImageDraw.Draw(c)
for i, k in enumerate([(0, 0, 0, 0), (255, 0, 0, 0), (0, 255, 0, 0), (0, 0, 255, 0), (0, 0, 0, 255), (0, 255, 255, 0)]): d.rectangle([i * 20, 0, i * 20 + 19, 59], fill=k)
c.save(D + 'cmyk.jpg', quality=95)
# Perfil Display P3 feito na mão (as cores de fotos do iPhone)
def tag(b): return b + b'\0' * (-len(b) % 4)
def xyz(v): return b'XYZ \0\0\0\0' + b''.join(struct.pack('>i', round(x * 65536)) for x in v)
items = [(b'desc', b'desc\0\0\0\0' + struct.pack('>I', 11) + b'Display P3\0' + b'\0' * 78), (b'cprt', b'text\0\0\0\0livre\0'), (b'wtpt', xyz((.9642, 1, .8249))), (b'rXYZ', xyz((.51512, .2412, -.00105))), (b'gXYZ', xyz((.29198, .69225, .04189))), (b'bXYZ', xyz((.1571, .06657, .78407)))] + [(t, b'curv\0\0\0\0' + struct.pack('>IH', 1, 0x233)) for t in (b'rTRC', b'gTRC', b'bTRC')]
off = 128 + 4 + 12 * len(items); tab = struct.pack('>I', len(items)); body = b''
for t, b in items: tab += t + struct.pack('>II', off + len(body), len(b)); body += tag(b)
hd = bytearray(128); hd[0:4] = struct.pack('>I', off + len(body)); hd[8:12] = b'\x02\x10\0\0'; hd[12:24] = b'mntrRGB XYZ '; hd[36:40] = b'acsp'; hd[68:80] = struct.pack('>iii', round(.9642 * 65536), 65536, round(.8249 * 65536))
p3 = bytes(hd) + tab + body
s.save(D + 'p3.jpg', quality=95, icc_profile=p3, subsampling=0)
im = Image.open(D + 'p3.jpg'); srgb = ImageCms.createProfile('sRGB')
ref('p3.jpg', [ImageCms.profileToProfile(im, ImageCms.ImageCmsProfile(io.BytesIO(p3)), srgb, renderingIntent=1)], 1.5)
# Reduzir com qualidade
big = scene(3000, 2000); big.save(D + 'grande.png'); ref('grande.png', [big.resize((480, 320), Image.LANCZOS)], 2.0, mx=480)
big.save(D + 'grande.jpg', quality=90); ref('grande.jpg', [Image.open(D + 'grande.jpg').resize((480, 320), Image.LANCZOS)], 2.5, mx=480)
ba = big.convert('RGBA'); ba.putalpha(Image.radial_gradient('L').resize((3000, 2000))); ba.save(D + 'grande_alfa.png')
pm = Image.fromarray(np.asarray(ba)); h = pm.resize((480, 320), Image.LANCZOS); ref('grande_alfa.png', [h], 2.5, mx=480)
# Gif: remendos, transparência e os três jeitos de limpar
def gif(name, disp, trans=True):
    fr = []; base = Image.new('P', (80, 60), 1); base.putpalette([255, 0, 255, 30, 60, 200, 250, 220, 40, 20, 200, 80, 255, 255, 255] + [0] * 753)
    ds = []
    for i in range(6):
        f = base.copy() if i == 0 else Image.new('P', (80, 60), 0); f.putpalette(base.getpalette()); d = ImageDraw.Draw(f)
        d.rectangle([5 + i * 10, 10 + i * 3, 20 + i * 10, 30 + i * 3], fill=2 + i % 3); fr.append(f); ds.append([40, 100, 0, 250, 20, 70][i])
    # Escrito na mão, para controlar o remendo de cada quadro
    from PIL import GifImagePlugin
    b = io.BytesIO(); pal = bytes((base.getpalette() + [0] * 768)[:24])
    b.write(b'GIF89a' + struct.pack('<HHBBB', 80, 60, 0xF2, 0, 0) + pal + b'!\xff\x0bNETSCAPE2.0\x03\x01\0\0\0')
    for i, f in enumerate(fr):
        box = (0, 0, 80, 60) if i == 0 else (5 + i * 10 - 3, 10 + i * 3 - 2, min(80, 5 + i * 10 + 20), min(60, 10 + i * 3 + 25))
        c = f.crop(box); w, h = c.size
        b.write(b'!\xf9\x04' + struct.pack('<BHB', disp << 2 | (1 if trans else 0), ds[i] // 10, 0) + b'\0')
        b.write(b',' + struct.pack('<HHHHB', box[0], box[1], w, h, 0) + b'\x03')
        # LZW sem compressão: um "limpar" a cada 6 códigos
        bits = 0; n = 0; out = bytearray(); sz = 4; clear = 8; k = 0
        def put(v):
            nonlocal_[0] |= v << nonlocal_[1]; nonlocal_[1] += sz
            while nonlocal_[1] >= 8: out.append(nonlocal_[0] & 255); nonlocal_[0] >>= 8; nonlocal_[1] -= 8
        nonlocal_ = [0, 0]
        for j, v in enumerate(c.tobytes()):
            if j % 6 == 0: put(clear)
            put(v)
        put(9)
        if nonlocal_[1]: out.append(nonlocal_[0] & 255)
        for a in range(0, len(out), 255): b.write(bytes([len(out[a:a + 255])]) + out[a:a + 255])
        b.write(b'\0')
    b.write(b';'); open(D + name, 'wb').write(b.getvalue())
    im = Image.open(D + name)
    ref(name, [f.convert('RGBA') for f in ImageSequence.Iterator(im)], .01, [100 if d <= 10 else d for d in ds])
for d in (0, 1, 2, 3): gif(f'anima{d}.gif', d)
# Só para os tamanhos do que vai na conversa
rnd = np.random.default_rng(1); n = rnd.integers(0, 255, (1200, 1600, 3), dtype=np.uint8); Image.fromarray(n).filter(__import__('PIL.ImageFilter', fromlist=['x']).GaussianBlur(3)).save(D + 'so_foto.jpg', quality=95)
noisy = Image.fromarray(n).resize((1600, 1200)).convert('RGBA'); noisy.putalpha(Image.radial_gradient('L').resize((1600, 1200))); noisy.save(D + 'so_recorte.png')
shot = Image.new('RGB', (1920, 1080), (32, 34, 40)); d = ImageDraw.Draw(shot); f = ImageFont.truetype('arial.ttf', 18)
for y in range(40): d.text((40, 20 + y * 26), f'linha {y}: o rápido raposo marrom pula sobre o cão preguiçoso 0123456789 ' * 2, fill=(210, 212, 220) if y % 5 else (90, 170, 255), font=f)
shot.save(D + 'so_print.png')
ex = Image.Exif(); ex[0x112] = 6; ex.get_ifd(0x8825)[1] = 'S'; ex.get_ifd(0x8825)[2] = (23.0, 33.0, 1.0); scene(4000, 3000).save(D + 'so_celular.jpg', quality=92, exif=ex)
print('ok')
