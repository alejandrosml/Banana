#!/usr/bin/env python3
"""Cuit Open Sans SemiBold à trois densités. Aucun moteur de polices au lancement."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "ressources/interface"
# Les textes et les pseudonymes couvrent Windows-1252, plus la coche du menu.
chars = ''.join(chr(i) for i in range(32, 127)) + ''.join(chr(i) for i in range(160, 256))
extra = ''.join(c for c in bytes(range(128, 160)).decode('cp1252', 'ignore') if c not in chars) + '✓'
chars += extra
cell_w, cell_h, cols = 18, 19, 16
bounds = [[cell_w,cell_h,0,0] for _ in chars]
for k in (1, 2, 4):
    font = ImageFont.truetype(str(OUT / 'OpenSans-Semibold.ttf'), 12 * k)
    mask = Image.new('L', (cols * cell_w * k, ((len(chars) + cols - 1) // cols) * cell_h * k))
    draw = ImageDraw.Draw(mask)
    for i, ch in enumerate(chars):
        x, y = (i % cols * cell_w + 2) * k, (i // cols * cell_h + 14) * k
        if ch == '✓':
            draw.line([(x, y-4*k), (x+3*k, y-k), (x+8*k, y-8*k)], fill=255, width=max(1, k+k//2))
        else:
            draw.text((x, y), ch, font=font, fill=255, anchor='ls', stroke_width=0)
    for i, box in enumerate(bounds):
        left = i % cols * cell_w * k
        top = i // cols * cell_h * k
        ink = mask.crop((left, top, left+cell_w*k, top+cell_h*k)).getbbox()
        if ink:
            box[0] = min(box[0], ink[0]//k)
            box[1] = min(box[1], ink[1]//k)
            box[2] = max(box[2], (ink[2]+k-1)//k)
            box[3] = max(box[3], (ink[3]+k-1)//k)
    # Blanc même dans la marge transparente pour ne pas assombrir les contours filtrés.
    image = Image.new('LA', mask.size, (255, 0))
    image.putalpha(mask)
    image.save(OUT / f'lettres-{k}.png', optimize=True)
base = ImageFont.truetype(str(OUT / 'OpenSans-Semibold.ttf'), 12)
(OUT / 'avances.bin').write_bytes(bytes(10 if c == '✓' else round(base.getlength(c)) for c in chars))
(OUT / 'supplement.txt').write_text(extra, encoding='utf-8')

(OUT / 'bornes.bin').write_bytes(bytes(v for b in bounds for v in (b if b[2] else [0]*4)))
