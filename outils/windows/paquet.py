#!/usr/bin/env python3
"""Assemble, archive, puis vérifie la copie extraite du paquet portable Windows x64 ou ARM64.
L’architecture se lit dans l’exécutable : la DLL de SDL doit être de la même."""
import argparse
import hashlib
from pathlib import Path
import shutil
import struct
import tempfile
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

from rubriques import ecrire_rubriques

ROOT = Path(__file__).resolve().parents[2]
LICENCES = ('lz4_flex-MIT.txt', 'Open-Sans.txt', 'Noto-Sans-CJK-OFL.txt', 'Inter-OFL.txt', 'SDL3.txt', 'sdl3-rust-MIT.txt',
            'sdl3-sys-Zlib.txt', 'bitflags-2-LICENSE-MIT.txt', 'libc-0.2.191-LICENSE-MIT.txt',
            'windows-sys-0.61.2-LICENSE-MIT.txt', 'windows-link-0.2.1-LICENSE-MIT.txt')
GUIDES = ('manuel-francais.html', 'manual-english.html', 'manual-es.html', 'manuel-allemand.html', 'manual-it.html', 'manual-nl.html', 'manual-pt-BR.html', 'manual-pt-PT.html', 'manual-ru.html', 'manual-ja.html', 'manual-ko.html', 'manual-zh-Hans.html', 'manual-zh-Hant.html')


def sha(path):
    digest = hashlib.sha256()
    with path.open('rb') as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b''):
            digest.update(chunk)
    return digest.hexdigest()


MACHINES = {0x8664: 'x64', 0xAA64: 'arm64'}
NOMS = {'x64': 'x64', 'arm64': 'ARM64'}


def architecture(path):
    """« x64 » ou « arm64 » d’après l’en-tête PE, None pour un autre fichier."""
    with path.open('rb') as stream:
        header = stream.read(64)
        if len(header) < 64 or header[:2] != b'MZ':
            return None
        stream.seek(struct.unpack_from('<I', header, 60)[0])
        signature = stream.read(6)
        if signature[:4] != b'PE\0\0':
            return None
        return MACHINES.get(struct.unpack_from('<H', signature, 4)[0])


def importations(path):
    """Noms des DLL qu’importe un exécutable PE."""
    data = path.read_bytes()
    pe = struct.unpack_from('<I', data, 60)[0]
    sections = struct.unpack_from('<H', data, pe + 6)[0]
    optional = pe + 24
    repertoires = optional + (112 if struct.unpack_from('<H', data, optional)[0] == 0x20b else 96)
    table = struct.unpack_from('<I', data, repertoires + 8)[0]
    debut = optional + struct.unpack_from('<H', data, pe + 20)[0]
    blocs = [struct.unpack_from('<IIII', data, debut + 40 * k + 8) for k in range(sections)]

    def position(rva):
        for taille, adresse, brute, depart in blocs:
            if adresse <= rva < adresse + max(taille, brute):
                return rva - adresse + depart
        raise ValueError('Table d’importation hors des sections')

    noms, entree = [], position(table)
    while (nom := struct.unpack_from('<I', data, entree + 12)[0]):
        debut_nom = position(nom)
        noms.append(data[debut_nom:data.index(b'\0', debut_nom)].decode('ascii'))
        entree += 20
    return noms


def assemble(exe, sdl, out, version):
    cible = architecture(exe)
    if cible is None or architecture(sdl) != cible:
        raise ValueError('Banana et SDL doivent être au même format PE, x64 ou ARM64.')
    # Hors SDL, l’exécutable ne doit dépendre que de Windows : une DLL d’exécution de la
    # chaîne de compilation (libunwind, libc++…) manquerait sur les PC des joueurs.
    etrangeres = [nom for nom in importations(exe)
                  if nom.lower().startswith(('lib', 'vcruntime', 'msvcp'))]
    if etrangeres:
        raise ValueError('Banana dépend de DLL absentes de Windows : ' + ', '.join(etrangeres))
    out.mkdir(parents=True, exist_ok=False)
    shutil.copyfile(exe, out / 'Banana.exe')
    shutil.copyfile(sdl, out / 'SDL3.dll')
    licences = out / 'licences'
    licences.mkdir()
    shutil.copyfile(ROOT / 'LICENSE', licences / 'Banana-MIT.txt')
    for name in LICENCES:
        shutil.copyfile(ROOT / 'licences' / name, licences / name)
    for edition in (Path(''), Path('classique')):
        dest = out / 'documentation' / edition
        dest.mkdir(parents=True)
        for name in GUIDES:
            shutil.copyfile(ROOT / 'documentation' / edition / name, dest / name)
            ecrire_rubriques(dest / name)
    shutil.copytree(ROOT / 'documentation/images', out / 'documentation/images',
                    ignore=shutil.ignore_patterns('.DS_Store', '._*'))
    shutil.copyfile(ROOT / 'documentation/Windows.txt', out / 'documentation/Windows.txt')
    message = f'''Banana {version} — Windows {NOMS[cible]}

Extrayez tout le dossier Banana du ZIP, puis ouvrez Banana.exe. Laissez SDL3.dll et le dossier documentation à côté de l’exécutable.

Les flèches déplacent Berti. Vous pouvez aussi cliquer à gauche, à droite, au-dessus ou au-dessous de lui. En mode pas à pas, chaque clic le déplace d’une case. En continu, cliquez sur Berti pour l’arrêter. Son portrait en haut de la fenêtre recommence l’étage. F1 ouvre l’aide, F4 ouvre les options et G change le mode graphique. En mode facile avec souris, cliquez sur la case à atteindre. En jeu, S montre une solution si le solveur en trouve une. Échap vous rend la main. V rejoue le dernier essai et E ouvre l’éditeur d’étages. La barre de menus donne accès aux commandes dans la langue du jeu. Retrouvez les raccourcis et les emplacements des préférences dans documentation/Windows.txt.

F4 permet de choisir la langue. F6 ouvre la notice correspondante parmi les treize versions du dossier documentation. Les licences se trouvent dans le dossier licences.
'''
    (out / 'Lisez-moi.txt').write_bytes(message.replace('\n', '\r\n').encode('utf-8-sig'))


def paquet(exe, sdl, destination, version):
    destination.mkdir(parents=True, exist_ok=True)
    target = destination / f'Banana-{version}-Windows-{architecture(exe)}.zip'
    restored = destination / 'extrait'
    if target.exists() or restored.exists():
        raise FileExistsError('Archive ou extraction déjà présente dans ce dossier.')
    with tempfile.TemporaryDirectory(dir=destination) as folder:
        staging = Path(folder)
        source = staging / 'Banana'
        assemble(exe, sdl, source, version)
        archive = staging / target.name
        with ZipFile(archive, 'w') as output:
            for path in sorted(source.rglob('*')):
                if path.is_file():
                    header = ZipInfo(path.relative_to(staging).as_posix())
                    header.compress_type = ZIP_DEFLATED
                    header.external_attr = (0o100755 if path.suffix == '.exe' else 0o100644) << 16
                    output.writestr(header, path.read_bytes(), compresslevel=9)
        extracted = staging / 'extrait'
        with ZipFile(archive) as check:
            bad_entry = check.testzip()
            if bad_entry:
                raise ValueError(f'CRC incorrect pour {bad_entry}')
            check.extractall(extracted)
        for path in source.rglob('*'):
            if path.is_file() and sha(path) != sha(extracted / path.relative_to(staging)):
                raise ValueError(f'Extraction incorrecte pour {path.name}')
        extracted.rename(restored)
        archive.rename(target)
    digest = sha(target)
    (destination / 'SHA256.txt').write_text(f'{digest}  {target.name}\n')
    print(target, digest)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('exe', type=Path)
    parser.add_argument('dll', type=Path)
    parser.add_argument('destination', type=Path)
    parser.add_argument('--version', required=True)
    parser.add_argument('--dossier-seul', action='store_true')
    args = parser.parse_args()
    operation = assemble if args.dossier_seul else paquet
    operation(args.exe, args.dll, args.destination, args.version)
