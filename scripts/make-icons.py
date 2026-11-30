#!/usr/bin/env python3
"""Draws every NATIVE HUB icon from the "pixel to native" mark.

The mark is an N on a 5x5 pixel grid. From 64 px up the left column and the
diagonal are loose pixels and the right column is one solid bar (pixels that
become native code). Below 64 px every pixel is solid and snapped to whole
screen pixels, so the N stays sharp at 16, 24 and 32 px.

Usage: python3 scripts/make-icons.py   (needs Pillow)
Writes src-tauri/icons/*, public/favicon.svg, docs/assets/logo.svg and
docs/assets/discord-icon-1024.png (upload that one in the Discord Developer Portal).
"""
import io
import struct
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
BG = (17, 18, 20, 255)      # #111214
FG = (232, 233, 231, 255)   # #E8E9E7
LIME = (163, 217, 119, 255) # #A3D977

# 5x5 grid, (column, row). Row 0 is the top.
LOOSE = [(0, r) for r in range(5)] + [(1, 1), (2, 2), (3, 3)]
ACCENT = (4, 0)
BAR = (4, 1, 4)  # column, first row, last row


def geometry(size):
    """Returns the pitch, cell and offset (in px) for an icon of this size."""
    if size >= 64:
        pitch = round(size * 0.6 / 5)
        cell = pitch - max(1, round(pitch * 0.2))
    else:
        pitch = max(2, round(size * 0.62 / 5))
        cell = pitch
    span = 4 * pitch + cell
    off = (size - span) // 2
    return pitch, cell, off


def rects(size):
    pitch, cell, off = geometry(size)
    out = [(off + c * pitch, off + r * pitch, cell, cell, FG) for c, r in LOOSE]
    c, r0, r1 = BAR
    out.append((off + c * pitch, off + r0 * pitch, cell, (r1 - r0) * pitch + cell, FG))
    c, r = ACCENT
    out.append((off + c * pitch, off + r * pitch, cell, cell, LIME))
    return out


def tile(size, radius_ratio=0.09):
    """Dark rounded square, antialiased corners, pixels drawn on top unscaled."""
    k = 8
    big = Image.new('RGBA', (size * k, size * k), (0, 0, 0, 0))
    r = max(1, round(size * radius_ratio)) * k
    ImageDraw.Draw(big).rounded_rectangle((0, 0, size * k - 1, size * k - 1), radius=r, fill=BG)
    im = big.resize((size, size), Image.LANCZOS)
    d = ImageDraw.Draw(im)
    for x, y, w, h, col in rects(size):
        d.rectangle((x, y, x + w - 1, y + h - 1), fill=col)
    return im


def png_bytes(im):
    b = io.BytesIO()
    im.save(b, 'PNG')
    return b.getvalue()


def write_ico(path, sizes):
    """ICO with one PNG entry per size, each drawn at its own size."""
    entries = [(s, png_bytes(tile(s))) for s in sizes]
    head = struct.pack('<HHH', 0, 1, len(entries))
    offset = 6 + 16 * len(entries)
    dirs, data = b'', b''
    for s, blob in entries:
        dim = 0 if s >= 256 else s
        dirs += struct.pack('<BBBBHHII', dim, dim, 0, 0, 1, 32, len(blob), offset + len(data))
        data += blob
    path.write_bytes(head + dirs + data)


def write_icns(path):
    """ICNS with PNG entries (ic07..ic10, plus 16/32 retina variants)."""
    types = [('icp4', 16), ('icp5', 32), ('ic07', 128), ('ic08', 256), ('ic09', 512),
             ('ic10', 1024), ('ic11', 32), ('ic12', 64), ('ic13', 256), ('ic14', 512)]
    body = b''
    for t, s in types:
        blob = png_bytes(tile(s))
        body += t.encode() + struct.pack('>I', len(blob) + 8) + blob
    path.write_bytes(b'icns' + struct.pack('>I', len(body) + 8) + body)


def svg(size_hint, radius=None, standalone=True):
    """SVG of the large mark on its 64 grid (the same proportions as 512+ px)."""
    parts = []
    pitch, cell = 10, 8
    off = 8
    for c, r in LOOSE:
        parts.append(f'<rect x="{off + c * pitch}" y="{off + r * pitch}" width="{cell}" height="{cell}" fill="#E8E9E7"/>')
    c, r0, r1 = BAR
    parts.append(f'<rect x="{off + c * pitch}" y="{off + r0 * pitch}" width="{cell}" height="{(r1 - r0) * pitch + cell}" fill="#E8E9E7"/>')
    c, r = ACCENT
    parts.append(f'<rect x="{off + c * pitch}" y="{off + r * pitch}" width="{cell}" height="{cell}" fill="#A3D977"/>')
    rx = f' rx="{radius}"' if radius else ''
    wh = f' width="{size_hint}" height="{size_hint}"' if size_hint else ''
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"{wh} shape-rendering="crispEdges">'
            f'<rect width="64" height="64"{rx} fill="#111214"/>' + ''.join(parts) + '</svg>\n')


def main():
    icons = ROOT / 'src-tauri' / 'icons'
    pngs = {
        '32x32.png': 32, '128x128.png': 128, '128x128@2x.png': 256, 'icon.png': 512,
        'Square30x30Logo.png': 30, 'Square44x44Logo.png': 44, 'Square71x71Logo.png': 71,
        'Square89x89Logo.png': 89, 'Square107x107Logo.png': 107, 'Square142x142Logo.png': 142,
        'Square150x150Logo.png': 150, 'Square284x284Logo.png': 284, 'Square310x310Logo.png': 310,
        'StoreLogo.png': 50,
    }
    for name, s in pngs.items():
        tile(s).save(icons / name)
    write_ico(icons / 'icon.ico', [16, 24, 32, 48, 64, 256])
    write_icns(icons / 'icon.icns')
    (ROOT / 'public' / 'favicon.svg').write_text(svg(None))
    (ROOT / 'docs' / 'assets' / 'logo.svg').write_text(svg(128, radius=6))
    tile(1024).save(ROOT / 'docs' / 'assets' / 'discord-icon-1024.png')


if __name__ == '__main__':
    main()
