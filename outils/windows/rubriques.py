"""Ajoute les six entrées du menu d’aide natif aux éditions disposant du menu complet."""
from pathlib import Path

RUBRIQUES = ('s17', 's1', 's2', 's4', 's3', 'using-help')


def ecrire_rubriques(guide: Path) -> None:
    if guide.name == 'manuel-francais.html':
        return  # Le menu Info de l'édition française contient uniquement À propos.
    contenu = guide.read_text(encoding='utf-8')
    for sujet in RUBRIQUES:
        if contenu.count(f'id="{sujet}"') != 1 or contenu.count('</main>') != 1:
            raise ValueError(f'Rubrique {sujet} absente de {guide}')
        # Aucune navigation entre fichiers. Le navigateur a déjà chargé le document
        # complet ainsi que ses images, aux mêmes chemins relatifs que dans l'original.
        position = f'<script>if (!location.hash) location.replace("#{sujet}");</script>'
        destination = guide.with_name(f'{guide.stem}-{sujet}.html')
        destination.write_text(contenu.replace('</main>', position + '</main>'), encoding='utf-8')
