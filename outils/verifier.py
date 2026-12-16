#!/usr/bin/env python3
"""Vérifie Banana d’un bout à l’autre : tests, analyse de Clippy, traces étendues et contrôles
sans fenêtre, avec les empreintes attendues. Sert sur n’importe quelle machine et dans la
vérification automatique (.github/workflows/verification.yml).

Options :
  --complet      ajoute les tests sans optimisation, 30 000 fichiers de joueurs abîmés et
                 1 500 plateaux tirés au hasard, et la compilation avec Rust 1.89 ;
  --mesure       fait jouer 300 parties au mode facile et compare le bilan attendu ;
  --sdl-source   compile SDL depuis ses sources, pour une machine où SDL n’est pas installée ;
  --hors-ligne   compile sans réseau, avec les dépendances déjà présentes.
"""
import argparse
import json
import os
import subprocess
import sys
import tempfile
import time
import zipfile
from pathlib import Path

RACINE = Path(__file__).resolve().parent.parent
# Empreinte des 51 plateaux rendus, par mode graphique.
PLATEAUX = {'': '10dc1ad642b4ab56', '--classique': 'bdf26907cf5b5334'}
DEMONSTRATION = '3240 images, trois Berti suivis'
# Rejeux notés par la 1.5.8 : chacun doit retomber exactement sur sa fin.
REJEUX = {'etage-01-mode-facile.txt': 'réussi en 54 pas', 'etage-09-au-hasard.txt': 'Berti pris en 111 pas'}
# Étage d’exemple de l’éditeur : le solveur doit le terminer.
ETAGE = ('exemple-six-salles.txt', 'termine en 4 poussées')
# Le guide compte son travail au lieu du temps : ce bilan ne dépend pas de la machine.
MESURE = 'parties=300 finies=291 prises=0 (dont 0 sans case demandée) en_cours=9 renoncements=5 refus=766 tours=50387'
MODES = ('', '--classique')


class Echec(Exception):
    pass


def etape(titre):
    print(f'\n== {titre}', flush=True)


def lancer(commande, env=None, sortie=False):
    """Lance une commande ; renvoie sa sortie si `sortie`, sinon l’affiche au fil de l’eau."""
    debut = time.monotonic()
    resultat = subprocess.run(commande, cwd=RACINE, env=env, text=True,
                              capture_output=sortie, encoding='utf-8', errors='replace')
    duree = time.monotonic() - debut
    if resultat.returncode != 0:
        if sortie:
            print(resultat.stdout[-4000:] + resultat.stderr[-4000:])
        raise Echec(f'{" ".join(map(str, commande))} : code {resultat.returncode}')
    print(f'   ok en {duree:.1f} s', flush=True)
    return resultat.stdout if sortie else ''


def main():
    analyse = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    analyse.add_argument('--complet', action='store_true')
    analyse.add_argument('--mesure', action='store_true')
    analyse.add_argument('--sdl-source', action='store_true')
    analyse.add_argument('--hors-ligne', action='store_true')
    options = analyse.parse_args()

    cargo = ['cargo']
    drapeaux = ['--offline'] if options.hors_ligne else []
    if options.sdl_source:
        # Les sources de SDL n’entrent pas dans Cargo.lock : la résolution les ajoute.
        drapeaux += ['--features', 'sdl3/build-from-source-static']
    else:
        drapeaux += ['--locked']
    # Les contrôles tournent sans écran ni son : pilotes factices de SDL et rendu logiciel.
    env = dict(os.environ, SDL_VIDEO_DRIVER='dummy', SDL_AUDIO_DRIVER='dummy', SDL_RENDER_DRIVER='software')

    if sys.platform == 'darwin':
        # CMake, Clang et rustc doivent cibler la même version du système.
        env.setdefault('MACOSX_DEPLOYMENT_TARGET', '11.0')

    etape('Chaîne Rust utilisée pour les tests et le jeu')
    lancer(['rustc', '-Vv'], env)
    lancer(cargo + ['-V'], env)
    etape('Tests')
    lancer(cargo + ['test', '--release'] + drapeaux, env)
    if options.complet:
        etape('Tests sans optimisation')
        lancer(cargo + ['test'] + drapeaux, env)

        etape('Fichiers abîmés et plateaux tirés au hasard, en grand')
        lancer(cargo + ['test', '--release'] + drapeaux + ['aucun_'],
               dict(env, FICHIERS='30000', PLATEAUX='1500'))

    etape('Clippy, avertissements refusés')
    lancer(cargo + ['clippy', '--release', '--all-targets', '--workspace'] + drapeaux + ['--', '-D', 'warnings'], env)

    with tempfile.TemporaryDirectory(prefix='banana-verification-') as dossier:
        dossier = Path(dossier)
        etape('Traces étendues')
        with zipfile.ZipFile(RACINE / 'analyse' / 'traces-etendues.zip') as archive:
            archive.extractall(dossier / 'traces')
        lancer(cargo + ['test', '--release', '--lib', 'verifier_un_parcours_externe'] + drapeaux
               + ['--', '--ignored'], dict(env, BANANA_TRACE=str(dossier / 'traces' / 'etendu')))

        etape('Compilation du jeu')
        lancer(cargo + ['build', '--release'] + drapeaux, env)
        cible = json.loads(subprocess.run(cargo + ['metadata', '--format-version', '1', '--no-deps'],
                                          cwd=RACINE, capture_output=True, text=True, check=True).stdout)['target_directory']
        jeu = Path(cible) / 'release' / ('banana-fr.exe' if os.name == 'nt' else 'banana-fr')

        # Le jeu se lance avec un dossier personnel neuf : aucun réglage du joueur ne s’en mêle.
        maison = dossier / 'maison'
        maison.mkdir()
        # Le binaire de test hors paquet utilise les notices du dépôt, comme cargo run.
        env_jeu = dict(env, HOME=str(maison), APPDATA=str(maison), XDG_DATA_HOME=str(maison),
                       CARGO_MANIFEST_DIR=str(RACINE))
        etape('Solution courte et lecture par le jeu')
        solution = dossier / 'solution-21.txt'
        lancer([jeu, '--resoudre', '21', '3', solution], env_jeu)
        bilan = lancer([jeu, '--verifier-rejeu', solution], env_jeu, sortie=True)
        if 'étage 21, réussi en 47 pas' not in bilan:
            raise Echec(f'Trajet de référence de l’étage 21 différent, {bilan.strip()}')

        for mode in MODES:
            nom = mode or '--ameliore'
            prefixe = [str(jeu)] + ([mode] if mode else [])
            etape(f'Contrôles sans fenêtre {nom}')
            for controle in (['--verifier'],
                             ['--verifier-interface', str(dossier / f'interface{nom}')],
                             ['--verifier-acteurs'],
                             ['--verifier-fenetre', str(dossier / f'fenetres{nom}')],
                             ['--verifier-mode-facile', str(dossier / f'mode-facile{nom}')],
                             ['--verifier-manette'],
                             ['--capturer-jonctions-svg', str(dossier / f'jonctions{nom}')],
                             ['--mesurer-bascule']):
                print(f'   {" ".join(controle[:1])}', flush=True)
                # Laisser le détail des clics et des tailles de fenêtre dans les journaux CI.
                lancer(prefixe + controle, env_jeu, sortie=controle[0] != '--verifier-fenetre')
            plateaux = lancer(prefixe + ['--verifier-plateaux'], env_jeu, sortie=True)
            if PLATEAUX[mode] not in plateaux:
                raise Echec(f'Plateaux {nom} : empreinte {PLATEAUX[mode]} attendue, reçu {plateaux.strip()[-80:]}')
            for nom, attendu in REJEUX.items():
                bilan = lancer(prefixe + ['--verifier-rejeu', str(RACINE / 'analyse' / 'rejeux' / nom)], env_jeu, sortie=True)
                if attendu not in bilan:
                    raise Echec(f'Rejeu {nom} : « {attendu} » attendu, reçu {bilan.strip()[-120:]}')
            bilan = lancer(prefixe + ['--verifier-etage', str(RACINE / 'analyse' / 'etages' / ETAGE[0])], env_jeu, sortie=True)
            if ETAGE[1] not in bilan:
                raise Echec(f'Étage {ETAGE[0]} : « {ETAGE[1]} » attendu, reçu {bilan.strip()[-120:]}')
            demonstration = lancer(prefixe + ['--capturer-demo'], env_jeu, sortie=True)
            if DEMONSTRATION not in demonstration:
                raise Echec(f'Démonstration {nom} : « {DEMONSTRATION} » attendu, reçu {demonstration.strip()[-120:]}')

    if options.complet:
        etape('Compilation avec Rust 1.89')
        lancer(cargo + ['+1.89.0', 'check', '--release', '--all-targets'] + drapeaux, env)

    if options.mesure:
        etape('Mesure du mode facile, 300 parties')
        bilan = lancer(cargo + ['run', '--release', '--example', 'mesurer_guide'] + drapeaux
                       + ['--', '--prudent', '--graines', '6'], env, sortie=True)
        print('   ' + bilan.strip())
        if MESURE not in bilan:
            raise Echec(f'Bilan du mode facile différent de « {MESURE} »')

    print('\nVérification terminée : tout est conforme.')


if __name__ == '__main__':
    try:
        main()
    except Echec as echec:
        print(f'\nÉchec : {echec}', file=sys.stderr)
        sys.exit(1)
