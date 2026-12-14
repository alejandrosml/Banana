//! Grilles en texte : treize lignes de vingt et un caractères, une case par caractère, telles
//! que les écrivent l’éditeur d’étages et les rejeux d’étages personnels. Un éditeur de
//! texte suffit à les lire ou à les retoucher.
use crate::{CELLS, HEIGHT, LEVELS, WIDTH};

/// Caractère de chaque sorte de case. Une clé chiffrée ouvre la porte de même rang :
/// la clé 1 ouvre la porte A, la clé 6 la porte F.
pub const SYMBOLES: [(u8, char); 20] = [
    (0, '.'),
    (3, '#'),
    (1, '@'),
    (4, '*'),
    (5, 'o'),
    (6, 'O'),
    (7, 'm'),
    (10, 'M'),
    (13, '1'),
    (14, '2'),
    (15, '3'),
    (16, '4'),
    (17, '5'),
    (18, '6'),
    (19, 'A'),
    (20, 'B'),
    (21, 'C'),
    (22, 'D'),
    (23, 'E'),
    (24, 'F'),
];

/// Caractère d’une case, si elle peut figurer dans une grille.
pub fn symbole(case: u8) -> Option<char> {
    SYMBOLES.iter().find(|&&(c, _)| c == case).map(|&(_, s)| s)
}

/// Case d’un caractère de grille.
pub fn case(symbole: char) -> Option<u8> {
    SYMBOLES.iter().find(|&&(_, s)| s == symbole).map(|&(c, _)| c)
}

/// Les treize lignes de la grille, chacune suivie d’un saut de ligne. Une case qui n’a pas
/// sa place dans une grille, comme la trace d’un monstre en marche, s’écrit vide.
pub fn ecrire(cases: &[u8; CELLS]) -> String {
    let mut texte = String::with_capacity(HEIGHT * (WIDTH + 1));
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            texte.push(symbole(cases[x * HEIGHT + y]).unwrap_or('.'));
        }
        texte.push('\n');
    }
    texte
}

/// Relit les treize lignes d’une grille. Les espaces en fin de ligne sont ignorés.
pub fn lire<'a>(lignes: impl IntoIterator<Item = &'a str>) -> Result<[u8; CELLS], String> {
    let mut cases = [0; CELLS];
    let mut lues = 0;
    for (y, ligne) in lignes.into_iter().enumerate() {
        if y >= HEIGHT {
            return Err(format!("plus de {HEIGHT} lignes dans la grille"));
        }
        let ligne = ligne.trim_end();
        if ligne.chars().count() != WIDTH {
            return Err(format!("ligne {} : {WIDTH} cases attendues", y + 1));
        }
        for (x, c) in ligne.chars().enumerate() {
            cases[x * HEIGHT + y] = case(c).ok_or_else(|| format!("ligne {} : caractère « {c} » inconnu", y + 1))?;
        }
        lues += 1;
    }
    if lues != HEIGHT {
        return Err(format!("{HEIGHT} lignes attendues, {lues} lues"));
    }
    Ok(cases)
}

/// Ce qui empêche de jouer une grille.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Defaut {
    /// Ni Berti ni personne à faire jouer.
    SansBerti,
    /// Plusieurs Berti : le moteur n’en suit qu’un.
    PlusieursBerti,
    /// Aucune peau : l’étage serait gagné avant le premier pas.
    SansPeau,
}

/// Une grille se joue si elle a un seul Berti et au moins une peau.
pub fn defaut(cases: &[u8; CELLS]) -> Option<Defaut> {
    match cases.iter().filter(|&&c| c == 1).count() {
        0 => Some(Defaut::SansBerti),
        1 if !cases.contains(&4) => Some(Defaut::SansPeau),
        1 => None,
        _ => Some(Defaut::PlusieursBerti),
    }
}

/// Grille d’un étage du jeu, de 1 à 50.
pub fn etage(numero: u8) -> Option<[u8; CELLS]> {
    if !(1..=crate::LAST_LEVEL).contains(&numero) {
        return None;
    }
    let debut = usize::from(numero) * CELLS;
    LEVELS[debut..debut + CELLS].try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_cinquante_etages_s_ecrivent_et_se_relisent_a_l_identique() {
        for numero in 1..=crate::LAST_LEVEL {
            let cases = etage(numero).unwrap();
            let texte = ecrire(&cases);
            assert_eq!(texte.lines().count(), HEIGHT);
            assert_eq!(lire(texte.lines()).unwrap(), cases, "étage {numero}");
            assert_eq!(defaut(&cases), None, "étage {numero}");
        }
        // Au premier étage, Berti part de la septième ligne, la peau au bout.
        assert_eq!(ecrire(&etage(1).unwrap()).lines().nth(6), Some(".@.#.....#.....#...*."));
        assert!(etage(0).is_none() && etage(51).is_none());
    }

    #[test]
    fn une_grille_mal_formee_est_refusee_proprement() {
        let bonne = ecrire(&etage(3).unwrap());
        let lignes: Vec<&str> = bonne.lines().collect();
        assert!(lire(lignes[..12].iter().copied()).unwrap_err().contains("13 lignes"));
        let mut trop = lignes.clone();
        trop.push("#####################");
        assert!(lire(trop).unwrap_err().contains("plus de 13"));
        let mut courte = lignes.clone();
        courte[4] = "####";
        assert!(lire(courte).unwrap_err().starts_with("ligne 5"));
        let mut inconnue = lignes.clone();
        let fausse = lignes[2].replacen('.', "z", 1);
        inconnue[2] = &fausse;
        assert!(lire(inconnue).unwrap_err().contains("« z »"));
        // Espaces et retour chariot en fin de ligne : acceptés.
        let windows = bonne.replace('\n', " \r\n");
        assert_eq!(lire(windows.lines()).unwrap(), etage(3).unwrap());
    }

    #[test]
    fn une_grille_jouable_a_un_seul_berti_et_une_peau() {
        let mut cases = [0; CELLS];
        assert_eq!(defaut(&cases), Some(Defaut::SansBerti));
        cases[20] = 1;
        assert_eq!(defaut(&cases), Some(Defaut::SansPeau));
        cases[40] = 4;
        assert_eq!(defaut(&cases), None);
        cases[60] = 1;
        assert_eq!(defaut(&cases), Some(Defaut::PlusieursBerti));
        // Chaque symbole désigne une seule case, et chaque case un seul symbole.
        for &(c, s) in &SYMBOLES {
            assert_eq!((case(s), symbole(c)), (Some(c), Some(s)));
        }
        assert_eq!(symbole(2), None);
        assert_eq!(symbole(25), None);
    }
}
