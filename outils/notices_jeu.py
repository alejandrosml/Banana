#!/usr/bin/env python3
"""Construit les notices F6 traduites et vérifie les liens des deux jeux d’illustrations.

Les notices française, anglaise et allemande conservent leurs textes historiques.
Les autres sont produites depuis les fichiers UTF-8 d’outils/notices.
Une ligne contient la clé, une espace et le texte. Les accents graves délimitent
les touches. Pour une pièce, le libellé et sa description sont séparés par |.
"""
import argparse
from html import escape
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
DOC = ROOT / 'documentation'
SOURCES = ROOT / 'outils/notices'
LANGUES = ('es', 'it', 'nl', 'pt-BR', 'pt-PT', 'ru', 'ja', 'ko', 'zh-Hans', 'zh-Hant')
HISTORIQUES = ('manuel-francais.html', 'manual-english.html', 'manuel-allemand.html')
RACCOURCIS = {
    'move': '← ↑ ↓ → / Space',
    'new': 'F2 / ⌘N / Ctrl+N',
    'pause': 'F3 / P',
    'opts': 'F4',
    'mode': 'F5 / Tab',
    'floors': 'F7 / PgUp / PgDn',
    'mark': 'F8 / F9',
    'menus': 'F10 / F11 / F12',
    'docs': 'F1 / F6',
    'media': 'M / G',
    'retry': 'R',
    'solution': 'S',
    'replay': 'V',
    'editor': 'E',
    'load': '⌘O / Ctrl+O',
    'save': '⌘S / Ctrl+S',
    'full': 'Alt+Enter',
    'quit': '⌘Q / Ctrl+Q / Alt+F4',
}
# s1 à s18 et using-help sont les cibles des rubriques de l’aide native.
INDEX = ('s3', 's17', 's2', 'input', 'solve', 'watch', 'edit', 's4', 's5', 's6', 'using-help', 'archive')
STYLE = """
:root{--ink:#172a2c;--green:#145b55;--line:#c5d5ce;--tint:#eef4f0;color-scheme:light}
*{box-sizing:border-box}body{margin:0;background:#f2f4ef;color:var(--ink);font:17px/1.6 system-ui,sans-serif}
main{max-width:54rem;margin:auto;padding:2.6rem 3.4rem 4rem;background:#fffefa;overflow-wrap:anywhere}
header{border-top:5px solid var(--green);padding-top:1rem}header b{color:var(--green)}
h1,h2,h3{line-height:1.24;text-wrap:balance}h1,h2{font-family:Georgia,serif}
h1{font-size:clamp(2rem,7vw,3.4rem);margin:.2em 0}h2{font-size:1.8rem;margin:0 0 .7em}
h3{font-size:1.2rem;margin:1.25em 0 .4em}p{margin:.65em 0}a{color:var(--green);text-underline-offset:.18em}
section,footer{border-top:1px solid var(--line);margin-top:1.8rem;padding-top:1.5rem}
nav{background:var(--tint);padding:1.1rem 1.3rem;border-left:4px solid var(--green);margin:1.3rem 0}
nav ul,.gallery{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:.3em 1em}
nav ul{margin:0;padding:0;list-style:none}nav a{display:block;padding:.12em 0}
kbd{font: .88em ui-monospace,Menlo,Consolas,monospace;padding:.1em .3em;border:1px solid #bec9c5;border-radius:.2em;background:#fafbf8;white-space:nowrap;line-height:2}
table{width:100%;border-collapse:collapse}th,td{text-align:start;padding:.36em .55em;border-bottom:1px solid var(--line)}
th{width:36%;background:var(--tint);font-weight:400}.piece{display:grid;grid-template-columns:2rem 1fr;gap:.45rem}
.piece img{margin-top:.15rem}figure{margin:.7rem 0}figure img{max-width:100%;height:auto;border:1px solid var(--line)}
figcaption,footer{font-size:.91em;color:#43575b}footer a{float:right}a:focus-visible{outline:3px solid #a34a10}
@media(max-width:600px){main{padding:1rem 1.1rem 2rem}nav ul,.gallery{grid-template-columns:1fr}h2{font-size:1.5rem}th,td{padding:.35rem}}
@media print{body,main{background:white}main{max-width:none;padding:0;font:10.5pt/1.44 Georgia,serif}h1{font-size:26pt}h2{font-size:17pt}a{color:inherit}h2,h3{break-after:avoid}figure,tr,.piece{break-inside:avoid}figure img{max-height:68mm}}
"""


def lire(langue):
    fichier = SOURCES / f'{langue}.txt'
    libelles = {}
    for ligne, texte in enumerate(fichier.read_text(encoding='utf-8').splitlines(), 1):
        cle, _, valeur = texte.partition(' ')
        if not cle or not valeur.strip() or cle in libelles or valeur.count("`") % 2:
            raise ValueError(f'{fichier}:{ligne} — entrée invalide ou dupliquée')
        libelles[cle] = valeur
    for cle, requis in (('search', 'S'), ('proof', 'S Esc'), ('return', 'V'), ('test', 'T R E V'),
                        ('files', 'S O E Esc'), ('keys', 'PgUp PgDn Tab Enter Del Backspace Z N')):
        touches = set(re.findall(r'`([^`]+)`', libelles[cle]))
        if not touches.issuperset(requis.split()):
            raise ValueError(f'{fichier} — raccourci absent de {cle}')
    return libelles


def composer(langue, classique):
    textes = lire(langue)

    def texte(cle):
        valeur = escape(textes[cle])
        return re.sub(r'`([^`]+)`', r'<kbd>\1</kbd>', valeur)

    def image(nom, numero):
        extension = ('jpg' if nom == 'livret' else 'png') if classique else 'svg'
        chemin = '../images' if classique else 'images'
        return f'{chemin}/{nom}-{numero:02}.{extension}'

    titre = texte('title')
    lignes = [
        '<!doctype html>',
        f'<html lang="{langue}"><head><meta charset="utf-8">',
        '<meta name="viewport" content="width=device-width, initial-scale=1">',
        f'<title>Banana · {titre}</title><style>{STYLE}</style></head>',
        f'<body><main><header><b>Banana</b><h1>{titre}</h1><p>{texte("intro")}</p></header>',
    ]

    def section(cle, *paragraphes):
        lignes.append(f'<section id="{cle}"><h2>{texte(cle)}</h2>')
        lignes.extend(f'<p>{texte(p)}</p>' for p in paragraphes)

    def rubrique(cle, paragraphe):
        lignes.append(f'<h3 id="{cle}">{texte(cle)}</h3><p>{texte(paragraphe)}</p>')

    section('s3', 'start')
    lignes += ['</section>', f'<nav id="s1" aria-labelledby="index"><h2 id="index">{texte("s1")}</h2><ul>']
    lignes.extend(f'<li><a href="#{cle}">{texte(cle)}</a></li>' for cle in INDEX)
    lignes.append('</ul></nav>')
    section('s17')
    for n in range(1, 10):
        nom, description = texte(f'piece{n}').split('|')
        lignes.append(f'<p class="piece"><img alt="" src="{image("aide", n)}" width="28" height="28">'
                      f'<span><strong>{nom}</strong> · {description}</span></p>')
    lignes.append('</section>')
    section('s2')
    lignes.append(f'<table aria-label="{texte("s2")}">')
    for cle, touches in RACCOURCIS.items():
        commandes = ' / '.join(f'<kbd>{escape(t)}</kbd>' for t in touches.split(' / '))
        lignes.append(f'<tr><th scope="row">{commandes}</th><td>{texte(cle)}</td></tr>')
    lignes.append('</table></section>')
    section('input')
    rubrique('s10', 'mouse')
    lignes += [f'<p>{texte("easy")}</p>', f'<p>{texte("pad")}</p>', '</section>']
    for cle, paragraphes in (
        ('solve', ('search', 'proof')), ('watch', ('return', 'film')),
        ('edit', ('paint', 'keys', 'test', 'files', 'editpad')),
    ):
        section(cle, *paragraphes)
        lignes.append('</section>')
    section('s4', 'menu')
    lignes.append('</section>')
    section('s5')
    for cle, paragraphe in [('s12', 'begin'), ('s13', 'stop'), ('s15', 'profile'), ('s14', 'restore'), ('s7', 'leave')]:
        rubrique(cle, paragraphe)
        if cle == 's15':
            lignes.append(f'<p>{texte("limits")}</p>')
    lignes.append('</section>')
    section('s6', 'settings')
    for cle, paragraphe in [('s16', 'sound'), ('s8', 'bookmark'), ('s11', 'password'), ('s9', 'scores')]:
        rubrique(cle, paragraphe)
    lignes.append('</section>')
    section('using-help', 'help')
    lignes.append(f'<p id="s18">{texte("scroll")}</p>')
    lignes.append('</section>')
    section('archive')
    lignes.append('<div class="gallery">')
    for n in range(1, 5):
        lignes.append(f'<figure><img alt="" src="{image("livret", n)}">'
                      f'<figcaption>{texte(f"fig{n}")}</figcaption></figure>')
    lignes += [
        '</div></section>',
        f'<footer><a href="#s1">↑ {texte("s1")}</a>Banana · Alejandro San Martin Lamas<br>'
        'Banania · Rüdiger Appel &amp; Markuß Golschinski · Data Becker, 1992</footer>',
        '</main></body></html>',
    ]
    return '\n'.join(lignes) + '\n'


def verifier(fichier, contenu):
    identifiants = re.findall(r' id="([^"]+)"', contenu)
    requis = {'using-help', *(f's{n}' for n in range(1, 19))}
    requis.update(re.findall(r'href="#([^"]+)"', contenu))
    if len(identifiants) != len(set(identifiants)) or not requis.issubset(identifiants):
        raise ValueError(f'{fichier} — rubrique absente ou répétée')
    if 'Windows-1252' not in contenu or '24' not in contenu:
        raise ValueError(f'{fichier} — limites du profil absentes')
    images = re.findall(r'src="([^"]+)"', contenu)
    nombre = 9 if fichier.name == 'manuel-allemand.html' else 13
    variantes = {'.png', '.jpg'} if fichier.parent.name == 'classique' else {'.svg'}
    if len(set(images)) != nombre or any(Path(i).suffix not in variantes or not (fichier.parent/i).is_file() for i in images):
        raise ValueError(f'{fichier} — illustrations manquantes ou incorrectes')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--verifier', action='store_true', help='vérifier sans écrire les notices')
    args = parser.parse_args()
    modele = lire(LANGUES[0])
    for langue in LANGUES:
        if lire(langue).keys() != modele.keys():
            raise ValueError(f'{langue} — rubriques différentes du modèle')
    for classique in (False, True):
        dossier = DOC / 'classique' if classique else DOC
        for nom in HISTORIQUES:
            verifier(dossier / nom, (dossier / nom).read_text(encoding='utf-8'))
        for langue in LANGUES:
            fichier = dossier / f'manual-{langue}.html'
            contenu = composer(langue, classique)
            verifier(fichier, contenu)
            if args.verifier:
                if fichier.read_text(encoding='utf-8') != contenu:
                    raise ValueError(f'{fichier} — notice à régénérer')
            else:
                fichier.write_text(contenu, encoding='utf-8')


if __name__ == '__main__':
    main()
