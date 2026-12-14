#!/usr/bin/env python3
"""Assemble une application locale macOS à partir du binaire Cargo et des bibliothèques SDL."""
import argparse
from pathlib import Path
import plistlib
import re
import tempfile
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def version_publique():
    # Cargo génère ces déclarations à partir du manifeste. La commande de
    # construction vérifie le verrou avec --locked avant d’assembler le paquet.
    verrou = (ROOT / "Cargo.lock").read_text(encoding="utf-8")
    paquet = re.search(r'^name = "banana-fr"\nversion = "([^"]+)"$', verrou, re.M)
    if not paquet:
        raise ValueError("Version de banana-fr introuvable dans Cargo.lock")
    version = paquet.group(1)
    return version


def installer_icone(ressources):
    master = ROOT / "ressources/icone/lanceur.svg"
    shutil.copyfile(master, ressources / "Berti.svg")
    shutil.copyfile(master.with_name("lanceur-cligne.svg"), ressources / "Berti-cligne.svg")
    shutil.copyfile(master.parent/'plateformes/macos/Banana.icns', ressources/'Banana.icns')


def identite(preference, obligatoire=False):
    if preference == "-" and not obligatoire:
        return "-"
    listing = subprocess.check_output(["security","find-identity","-v","-p","codesigning"], text=True)
    identities = re.findall(r'\b([0-9A-Fa-f]{40})\s+"(Developer ID Application:[^"]+)"', listing)
    if preference:
        matches = [sha for sha,name in identities if preference in (sha, name)]
        if len(matches) == 1:
            return matches[0]
        raise SystemExit("Identité Developer ID Application introuvable ou ambiguë dans le trousseau.")
    if len(identities) == 1:
        return identities[0][0]
    if identities:
        raise SystemExit("Plusieurs identités Developer ID. Choisir le certificat voulu avec --identite.")
    if obligatoire:
        raise SystemExit("Aucun Developer ID Application avec clé privée accessible dans le trousseau.")
    return "-"


def signer(app, identity, horodater=True):
    exe_dir = app/"Contents/MacOS"
    framework_dir = app/"Contents/Frameworks"
    if not (exe_dir/"banana-fr").is_file() or not (framework_dir/"libSDL3.dylib").is_file():
        raise SystemExit("Le paquet Banana est incomplet.")
    args = ["codesign","--force","--sign",identity]
    if identity != "-":
        args += ["--options","runtime","--timestamp" if horodater else "--timestamp=none"]
    for file in sorted(framework_dir.glob("*.dylib")):
        if identity == "-" and subprocess.run(
            ["codesign", "--verify", "--strict", "-R=anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists", str(file)],
            capture_output=True,
        ).returncode == 0:
            continue
        subprocess.run([*args,str(file)],check=True)
    subprocess.run([*args,str(app)],check=True)
    subprocess.run(["codesign","--verify","--deep","--strict",str(app)],check=True)
    print("Signature locale ad hoc." if identity=="-" else "Signature Developer ID Application vérifiée.")


def installer_ressources(assets):
    installer_icone(assets)
    shutil.copyfile(ROOT/"LICENSE", assets/"Banana-MIT.txt")
    manuels = assets/"documentation"
    (manuels/"classique").mkdir(parents=True,exist_ok=True)
    for name in ('manuel-francais.html', 'manual-english.html', 'manual-es.html', 'manuel-allemand.html', 'manual-it.html', 'manual-nl.html', 'manual-pt-BR.html', 'manual-pt-PT.html', 'manual-ru.html', 'manual-ja.html', 'manual-ko.html', 'manual-zh-Hans.html', 'manual-zh-Hant.html'):
        for variant in (Path("."),Path("classique")):
            shutil.copyfile(ROOT/"documentation"/variant/name,manuels/variant/name)
    shutil.copytree(ROOT/"documentation/images", manuels/"images", dirs_exist_ok=True)
    licences = ["Noto-Sans-CJK-OFL.txt","Open-Sans.txt","Inter-OFL.txt","SDL3.txt","sdl3-rust-MIT.txt","sdl3-sys-Zlib.txt","bitflags-2-LICENSE-MIT.txt","libc-0.2.191-LICENSE-MIT.txt","lz4_flex-MIT.txt"]
    for name in licences:
        shutil.copyfile(ROOT/"licences"/name,assets/name)


def assembler(executable, sdl, app):
    contents = app/"Contents"
    exe = contents/"MacOS/banana-fr"
    framework = contents/"Frameworks"
    assets = contents/"Resources"
    for folder in (exe.parent,framework,assets):
        folder.mkdir(parents=True,exist_ok=True)
    shutil.copyfile(executable,exe)
    exe.chmod(0o755)
    runtime = framework/"libSDL3.dylib"
    shutil.copyfile(sdl,runtime)
    runtime.chmod(0o755)
    deps = subprocess.check_output(["otool","-L",str(exe)],text=True).splitlines()[1:]
    # Un binaire universel liste ses dépendances une fois par architecture.
    linked = sorted({line.strip().split(" (")[0] for line in deps if "libSDL3" in line})
    if len(linked)!=1 or any("libSDL2" in line for line in deps):
        raise SystemExit("Le binaire doit utiliser directement SDL3.")
    load_commands = subprocess.check_output(["otool", "-l", str(exe)], text=True)
    edits = ["-change", linked[0], "@executable_path/../Frameworks/"+runtime.name]
    for path in sorted(set(re.findall(r"cmd LC_RPATH\s+cmdsize \d+\s+path (.*?) \(offset", load_commands))):
        if path in ("@loader_path/../sdl-tests", "@loader_path/../../sdl-tests"):
            edits.extend(["-delete_rpath", path])
    subprocess.run(["install_name_tool", *edits, str(exe)], check=True)
    install_id = subprocess.check_output(["otool", "-D", str(runtime)], text=True).splitlines()[1]
    if install_id != "@rpath/"+runtime.name:
        subprocess.run(["install_name_tool","-id","@rpath/"+runtime.name,str(runtime)],check=True)
    installer_ressources(assets)
    minimum = []
    for item in [exe,*framework.glob("*.dylib")]:
        descriptor = subprocess.check_output(["vtool","-show-build",str(item)],text=True)
        for version in re.findall(r"^\s*minos (\d+(?:\.\d+)*)",descriptor,re.M):
            minimum.append(tuple(map(int,version.split("."))))
    info = dict(CFBundleName="Banana",CFBundleDisplayName="Banana",CFBundleExecutable="banana-fr",
                CFBundleIdentifier="org.banana.preservation.jeu",CFBundleIconFile="Banana.icns",
                NSHumanReadableCopyright="Banania © 1992 Rüdiger Appel, dessins de Markuß Golschinski. Port Rust © 2026 Alejandro San Martin Lamas. https://github.com/alejandrosml",
                CFBundlePackageType="APPL",CFBundleVersion=(ROOT/"ressources/compilation.txt").read_text().strip(),
                CFBundleShortVersionString=version_publique(),
                NSHighResolutionCapable=True,CFBundleDevelopmentRegion="en",CFBundleLocalizations=['fr', 'en', 'es', 'de', 'it', 'nl', 'pt-BR', 'pt-PT', 'ru', 'ja', 'ko', 'zh-Hans', 'zh-Hant'],
                LSMinimumSystemVersion=".".join(map(str,max(minimum))),
                LSApplicationCategoryType="public.app-category.puzzle-games")
    with (contents/"Info.plist").open("wb") as stream:
        plistlib.dump(info,stream)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binaire",type=Path,nargs="?")
    parser.add_argument("sdl",type=Path,nargs="?")
    parser.add_argument("app",type=Path,nargs="?")
    parser.add_argument("--identite",help="Nom complet ou empreinte SHA-1 du certificat Developer ID Application")
    parser.add_argument("--sans-horodatage", action="store_true", help="Copie locale Developer ID sans horodatage sécurisé")
    parser.add_argument("--signer-app",type=Path,help="Signer une copie de Banana.app déjà assemblée avec Developer ID")
    args = parser.parse_args()
    if args.signer_app and any((args.binaire,args.sdl,args.app)):
        parser.error("--signer-app attend uniquement le paquet à signer et éventuellement --identite")
    if not args.signer_app and not all((args.binaire,args.sdl,args.app)):
        parser.error("Indiquer le binaire Rust, la bibliothèque SDL3 et le paquet de sortie")
    destination = (args.signer_app or args.app).resolve()
    identity = identite(args.identite,obligatoire=bool(args.signer_app))
    destination.parent.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as temp:
        staging = Path(temp)/destination.name
        backup = Path(temp)/"precedent"
        if args.signer_app:
            shutil.copytree(destination,staging,symlinks=True)
        else:
            assembler(args.binaire,args.sdl,staging)
        signer(staging,identity,horodater=not args.sans_horodatage)
        if destination.exists():
            destination.rename(backup)
        try:
            staging.rename(destination)
        except OSError:
            if backup.exists():
                backup.rename(destination)
            raise

if __name__ == "__main__":
    main()
