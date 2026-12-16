# Banana

**Sources 1.6.1 (compilation 28)** · [Alejandro San Martin Lamas](https://github.com/alejandrosml)

Banana est un portage en Rust de *Banania*, le jeu de réflexion de 1992 créé par Rüdiger Appel et illustré par Markuß Golschinski. Guidez Berti dans les 50 étages de l’entrepôt. Ramassez toutes les peaux de banane, poussez les caisses et ouvrez les portes avec les clés correspondantes. Gardez une issue pour échapper aux monstres.

Dans l’éditeur, si vous ouvrez l’aide ou les options pendant un tracé, la souris ne dessine plus et n’efface plus de cases derrière le panneau. Le brouillon conserve le tracé effectué avant l’ouverture du panneau.

## Télécharger la version publiée 1.6.1

[Site en 13 langues](https://alejandrosml.github.io/Banana/) · [Mac Apple Silicon et Intel](https://alejandrosml.github.io/Banana/telechargements/Banana-1.6.1-macOS-universal.zip) · [Windows x64](https://alejandrosml.github.io/Banana/telechargements/Banana-1.6.1-Windows-x64.zip) · [Windows ARM64](https://alejandrosml.github.io/Banana/telechargements/Banana-1.6.1-Windows-arm64.zip) · [Empreintes SHA-256](https://alejandrosml.github.io/Banana/telechargements/SHA256.txt)

Sur Mac, décompressez l’archive et ouvrez **Banana.app**. Sous Windows, extrayez le dossier entier et ouvrez **Banana.exe** en laissant les autres fichiers à côté.

## Jouer

Appuyez sur **Entrée** pour démarrer. Les flèches déplacent Berti et la barre d’espace l’arrête. Vous pouvez aussi cliquer autour de Berti pour choisir une direction, puis sur lui pour vous arrêter. Une manette reconnue par SDL convient également.

| Touche | Action |
|---|---|
| F1 | Afficher les commandes |
| F4 | Choisir la langue, les graphismes et le mode facile à la souris |
| F5 | Alterner entre les déplacements continus et le pas à pas |
| F6 | Ouvrir la notice dans la langue et le mode graphique choisis |
| P / R | Mettre en pause ou recommencer l’étage |
| S | Chercher et montrer une solution depuis la position actuelle |
| Échap | Interrompre la recherche ou la démonstration et reprendre la partie |
| V / E | Revoir la dernière tentative ou ouvrir l’éditeur d’étages |

En mode facile, cliquez sur la case à atteindre. Le guide cherche un chemin et peut patienter ou faire un détour pour éviter un monstre. La démonstration lancée par **S** cherche à terminer l’étage en peu de pas. Les attentes ne coûtent aucun pas. Le jeu indique le minimum seulement quand il peut le prouver. Une recherche infructueuse ne prouve pas qu’un étage est impossible.

L’interface et les notices existent en **13 langues**. Vous pouvez choisir le français, l’anglais, l’espagnol, l’allemand, l’italien, le néerlandais, le portugais du Brésil ou du Portugal, le russe, le japonais, le coréen et le chinois simplifié ou traditionnel. Les notices [améliorée](documentation/manuel-francais.html) et [classique](documentation/classique/manuel-francais.html) se consultent hors ligne.

## Compiler et lancer

Installez la dernière version stable de Rust avec rustup, un compilateur C et C++ et les outils de développement de votre système. Avant de compiler, lancez `rustup update stable --no-self-update`. Le dépôt sélectionne le canal stable. Sur macOS, installez les outils en ligne de commande de Xcode et lancez `export MACOSX_DEPLOYMENT_TARGET=11.0` avant la compilation pour donner la même cible à SDL et à Rust. Sous Windows, utilisez les outils de compilation Visual Studio avec le SDK Windows. Sous Linux, les bibliothèques nécessaires au son et à l’affichage sont indiquées dans le [workflow de vérification](.github/workflows/verification.yml).

Depuis la racine du dépôt, avec SDL 3 et ses fichiers de développement installés, lancez le jeu avec la commande suivante.

```sh
cargo run --release --locked --bin banana-fr
```

Vous pouvez aussi laisser Cargo compiler et lier SDL 3 depuis ses sources. Cette variante demande CMake et un accès au réseau au premier lancement. Cargo peut alors compléter le fichier de verrouillage.

```sh
cargo run --release --features sdl3/build-from-source-static --bin banana-fr
```

Le binaire se trouve dans `target/release` avec les réglages Cargo par défaut. Les niveaux, les graphismes, les polices et les sons sont intégrés. Pour déplacer le jeu, conservez le dossier `documentation` avec ses sous-dossiers à côté de l’exécutable, ou dans `Contents/Resources` sur macOS. Si le jeu utilise une bibliothèque SDL 3 dynamique, celle-ci doit rester accessible.

## Vérifier

Les tests et Clippy utilisent Rust stable. Le contrôle complet utilise aussi Python 3.12 et vérifie séparément la compatibilité avec Rust 1.89.0, le minimum déclaré.

```sh
cargo test --release --locked
rustup component add clippy
rustup toolchain install 1.89.0 --profile minimal
python3 outils/verifier.py --sdl-source --complet --mesure
python3 outils/notices_jeu.py --verifier
```

Le script de vérification utilise les pilotes factices de SDL. Il compare notamment les traces du moteur, les rejeux, le rendu des plateaux, une solution de l’étage 21 et les résultats de 300 parties du mode facile. Les fichiers de référence nécessaires se trouvent dans [analyse](analyse).

Les scripts [macOS](outils/paquet_mac.py) et [Windows](outils/windows/paquet.py) assemblent un paquet à partir d’un exécutable lié à SDL 3 et de la bibliothèque dynamique correspondante. Utilisez `--help` pour connaître les arguments. Pour un essai local sur Mac, `--identite -` demande une signature ad hoc.

Les planches de caractères sont déjà fournies. Leur régénération nécessite Pillow, la police Open Sans incluse et la collection Noto Sans CJK Regular 2.004. Le [générateur Unicode](outils/police_unicode.py) indique son empreinte et la variable `NOTO_CJK`.

## Auteurs et licence

Jeu original © 1992 Rüdiger Appel, dessins de Markuß Golschinski. Portage Rust © 2026 [Alejandro San Martin Lamas](https://github.com/alejandrosml).

Banana est distribué sous [licence MIT](LICENSE). Les bibliothèques, polices et autres composants tiers conservent leurs [licences respectives](licences).
