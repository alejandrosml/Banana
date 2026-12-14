#!/usr/bin/env python3
"""Cuit les glyphes supplémentaires de l’interface à trois densités.

NOTO_CJK=/chemin/NotoSansCJK-Regular.ttc python3 outils/police_unicode.py
Référence : Noto Sans CJK 2.004 (Sans/OTC chez notofonts/noto-cjk), SIL OFL 1.1,
© 2014-2021 Adobe, licences/Noto-Sans-CJK-OFL.txt. SHA-256 du fichier de référence
d15e66af2b765e1d3e0861f22408dedb3cfec157d1f8b912a348eb8c45fbe4cc.
Les PNG et tables sont livrés. Aucune police système n’est requise par le jeu.
"""
from pathlib import Path
import os
import re
import struct
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'ressources/interface'
LANG = ROOT / 'src/langues'
DENSITIES = (1, 2, 4)
REGIONS = ('ja', 'ko', 'zh-Hans', 'zh-Hant')
CELL_W, CELL_H, COLS = 16, 17, 32
BASE_X, BASE_Y = 1, 13


def font_set(face):
    file = OUT / 'OpenSans-Semibold.ttf' if face is None else os.environ.get('NOTO_CJK', 'NotoSansCJK-Regular.ttc')
    fonts = [ImageFont.truetype(str(file), 12 * k, index=face or 0, layout_engine=ImageFont.Layout.BASIC)
             for k in DENSITIES]
    if face is not None:
        family = 'Noto Sans CJK ' + ('JP', 'KR', 'SC', 'TC')[face]
        if fonts[0].getname() != (family, 'Regular'):
            raise ValueError(f'Police attendue pour la face {face} : {family} Regular.')
    return fonts


def raster(ch, fonts):
    width = round(fonts[0].getlength(ch))
    masks = []
    left, top, right, bottom = CELL_W, CELL_H, 0, 0
    for k, font in zip(DENSITIES, fonts):
        if bytes(font.getmask(ch)) == bytes(font.getmask('\U0010ffff')):
            raise ValueError(f'Glyphe absent pour {ch!r} dans {font.getname()}.')
        x, y = BASE_X*k, BASE_Y*k
        a, b, c, d = font.getbbox(ch, anchor='ls')
        if a+x < 0 or b+y < 0 or c+x > CELL_W*k or d+y > CELL_H*k:
            raise ValueError(f'Glyphe hors cellule pour {ch!r} à ×{k}.')
        mask = Image.new('L', (CELL_W*k, CELL_H*k))
        ImageDraw.Draw(mask).text((x, y), ch, font=font, fill=255, anchor='ls')
        box = mask.getbbox()
        if box:
            left, top = min(left, box[0]//k), min(top, box[1]//k)
            right, bottom = max(right, (box[2]+k-1)//k), max(bottom, (box[3]+k-1)//k)
        elif not ch.isspace():
            raise ValueError(f'Glyphe vide pour {ch!r} à ×{k}.')
        masks.append(mask)
    return bytes([width, left, top, right, bottom]), masks


def bake():
    texts = {p.stem: set(p.read_text(encoding='utf-8')) for p in LANG.glob('*.txt')}
    # Les noms du sélecteur sont aussi visibles depuis une autre langue.
    source = (ROOT / 'src/langues.rs').read_text(encoding='utf-8')
    names = source.split('pub fn nom(self)', 1)[1].split('}', 1)[0]
    labels = dict(re.findall(r'Self::(\w+) => "([^"]+)"', names))
    for code, variant in zip(REGIONS, ('Japonais', 'Coreen', 'ChinoisSimplifie', 'ChinoisTraditionnel')):
        texts[code].update(labels[variant])
    chars = set(''.join(labels.values())).union(*texts.values())
    chars.difference_update((OUT / 'supplement.txt').read_text(encoding='utf-8'))
    # Couvrir les deux casses de tout l’alphabet russe, même hors catalogue.
    chars.update(chr(i) for i in range(0x410, 0x450))
    chars.update('Ёё')
    europe = font_set(None)
    faces = [font_set(i) for i in range(4)]
    entries, slots, pages = bytearray(), bytearray(), []
    for ch in sorted(c for c in chars if ord(c) > 255):
        indices = [None] * 4
        variants = {}
        regions = [i for i, lang in enumerate(REGIONS) if ch in texts[lang]] if ord(ch) >= 0x2e80 else []
        for region in regions or [0]:
            fonts = faces[region] if ord(ch) >= 0x2e80 else europe
            metrics, masks = raster(ch, fonts)
            key = metrics, tuple(m.tobytes() for m in masks)
            if key not in variants:
                if variants and slots[5*next(iter(variants.values()))] != metrics[0]:
                    raise ValueError(f'Avance différente selon la langue pour {ch!r}.')
                variants[key] = len(pages)
                slots.extend(metrics)
                pages.append(masks)
            indices[region] = variants[key]
        first = next(iter(variants.values()))
        entries.extend(struct.pack('<I4H', ord(ch), *(first if i is None else i for i in indices)))
    rows = (len(pages) + COLS - 1) // COLS
    if max(rows*CELL_H, COLS*CELL_W)*4 > 2048:
        raise ValueError('Texture Unicode trop grande pour une définition ×4 de 2048 pixels.')
    for j, k in enumerate(DENSITIES):
        image = Image.new('LA', (COLS*CELL_W*k, rows*CELL_H*k), (255, 0))
        alpha = Image.new('L', image.size)
        for i, masks in enumerate(pages):
            alpha.paste(masks[j], ((i % COLS)*CELL_W*k, (i // COLS)*CELL_H*k))
        image.putalpha(alpha)
        image.save(OUT / f'unicode-{k}.png', optimize=True)
    (OUT / 'unicode-index.bin').write_bytes(entries)
    (OUT / 'unicode-metriques.bin').write_bytes(slots)
    print(f'{len(entries)//12} caractères supplémentaires, {len(pages)} glyphes avec variantes régionales.')


if __name__ == '__main__':
    bake()
