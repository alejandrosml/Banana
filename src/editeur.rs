//! Éditeur d’étages : la palette des vingt sortes de cases remplace le bandeau au-dessus du
//! plateau, le solveur vérifie qu’un étage peut se terminer, et chaque étage se garde dans un
//! petit fichier texte qu’on peut s’échanger :
//!
//! ```text
//! BANANA-ETAGE 1
//! version 1.5.8
//! plateau
//! #####################
//! #@..........o......*#
//! …                       (treize lignes de vingt et une cases)
//! ```
//!
//! Les caractères sont ceux de [`grille::SYMBOLES`] : `#` mur, `@` Berti, `*` peau, `o` et `O`
//! caisses claire et sombre, `m` et `M` monstres violet et vert, `1` à `6` clés, `A` à `F`
//! portes, `.` sol.
use banana_fr::solveur::{Solver, Verdict};
use banana_fr::{grille, Game, CELLS, HEIGHT, WIDTH};

pub const ENTETE: &str = "BANANA-ETAGE 1";
/// Pièces de la palette, dans l’ordre de [`grille::SYMBOLES`].
pub const PALETTE: [u8; 20] = {
    let mut pieces = [0; 20];
    let mut i = 0;
    while i < 20 {
        pieces[i] = grille::SYMBOLES[i].0;
        i += 1;
    }
    pieces
};
/// Bord gauche de la palette, son haut et l’écart entre deux pièces, dans le bandeau.
pub const PAL_X: i32 = 10;
pub const PAL_Y: i32 = 13;
pub const PAL_PAS: i32 = 26;
/// Annulations gardées au plus.
const HISTORIQUE: usize = 200;
/// États explorés au plus par chaque stratégie du solveur : quelques secondes au pire.
const BUDGET: usize = 300_000;
const FAISCEAU: usize = 300;

/// Résultat de la vérification d’un étage.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Avis {
    /// Le solveur termine l’étage en ce nombre de poussées, monstres mis à part.
    Soluble(usize),
    /// Aucune suite de poussées ne ramasse toutes les peaux.
    Insoluble,
    /// La recherche a épuisé son budget sans conclure.
    Indecis,
}

pub struct Editeur {
    pub cases: [u8; CELLS],
    /// Rang de la pièce choisie dans la palette.
    pub choix: usize,
    /// Case du curseur des flèches et de la manette.
    pub curseur: usize,
    /// Pièce posée en glissant la souris, bouton enfoncé.
    pub trace: Option<u8>,
    /// L’étage est en train d’être essayé.
    pub essai: bool,
    /// Étage du jeu à reprendre en quittant l’éditeur, 0 pour l’accueil.
    pub retour: u8,
    historique: Vec<[u8; CELLS]>,
    verification: Option<(std::thread::JoinHandle<Avis>, [u8; CELLS])>,
}

impl Editeur {
    pub fn nouveau(cases: [u8; CELLS], retour: u8) -> Self {
        let curseur = cases.iter().position(|&c| c == 1).unwrap_or(HEIGHT + 1);
        Self {
            cases,
            choix: 1,
            curseur,
            trace: None,
            essai: false,
            retour,
            historique: Vec::new(),
            verification: None,
        }
    }
    /// Étage de départ : un mur tout autour, Berti en haut à gauche, une peau en bas à droite.
    pub fn vierge() -> [u8; CELLS] {
        let mut cases = [0; CELLS];
        for x in 0..WIDTH {
            for y in 0..HEIGHT {
                if x == 0 || y == 0 || x == WIDTH - 1 || y == HEIGHT - 1 {
                    cases[x * HEIGHT + y] = 3;
                }
            }
        }
        cases[HEIGHT + 1] = 1;
        cases[(WIDTH - 2) * HEIGHT + HEIGHT - 2] = 4;
        cases
    }
    pub fn piece(&self) -> u8 {
        PALETTE[self.choix]
    }
    /// Garde l’étage tel qu’il est, avant une modification qu’on voudra peut-être annuler.
    pub fn memoriser(&mut self) {
        if self.historique.last() != Some(&self.cases) {
            if self.historique.len() == HISTORIQUE {
                self.historique.remove(0);
            }
            self.historique.push(self.cases);
        }
    }
    /// Revient à l’étage d’avant la dernière modification.
    pub fn annuler(&mut self) -> bool {
        match self.historique.pop() {
            Some(cases) => {
                self.cases = cases;
                true
            }
            None => false,
        }
    }
    /// Pose `piece` en `i`. Un nouveau Berti remplace l’ancien : le moteur n’en suit qu’un.
    pub fn poser(&mut self, i: usize, piece: u8) -> bool {
        if i >= CELLS || self.cases[i] == piece {
            return false;
        }
        if piece == 1 {
            for c in self.cases.iter_mut().filter(|c| **c == 1) {
                *c = 0;
            }
        }
        self.cases[i] = piece;
        true
    }
    /// Contenu du fichier de l’étage.
    pub fn texte(&self) -> String {
        format!("{ENTETE}\nversion {}\nplateau\n{}", env!("CARGO_PKG_VERSION"), grille::ecrire(&self.cases))
    }
    /// Lance le solveur sur son propre fil. Une vérification déjà en cours est abandonnée.
    pub fn lancer_verification(&mut self) {
        let cases = self.cases;
        self.verification = std::thread::Builder::new()
            .name("Banana-solveur".into())
            .spawn(move || verifier(&cases))
            .ok()
            .map(|fil| (fil, cases));
    }
    pub fn verifie(&self) -> bool {
        self.verification.is_some()
    }
    /// Avis du solveur, s’il vient d’arriver et porte encore sur l’étage affiché.
    pub fn avis(&mut self) -> Option<Avis> {
        if !self.verification.as_ref()?.0.is_finished() {
            return None;
        }
        let (fil, cases) = self.verification.take()?;
        fil.join().ok().filter(|_| cases == self.cases)
    }
}

/// Relit un fichier d’étage.
pub fn lire(texte: &str) -> Result<[u8; CELLS], String> {
    let mut lignes = texte.trim_start_matches('\u{feff}').lines().map(str::trim_end).filter(|l| !l.trim().is_empty());
    if lignes.next().map(str::trim) != Some(ENTETE) {
        return Err(format!("première ligne « {ENTETE} » attendue"));
    }
    for ligne in lignes.by_ref() {
        if ligne.trim() == "plateau" {
            return grille::lire(lignes.take(HEIGHT));
        }
    }
    Err("ligne « plateau » manquante".into())
}

/// Le fichier commence-t-il comme un étage ?
pub fn est_un_etage(chemin: &std::path::Path) -> bool {
    crate::rejeu::commence_par(chemin, ENTETE)
}

/// Lit un fichier d’étage, en refusant les fichiers démesurés.
pub fn lire_fichier(chemin: &std::path::Path) -> Result<[u8; CELLS], String> {
    let taille = std::fs::metadata(chemin).map_err(|e| e.to_string())?.len();
    if taille > 64 << 10 {
        return Err(format!("fichier de {taille} octets, trop grand pour un étage"));
    }
    lire(&std::fs::read_to_string(chemin).map_err(|e| e.to_string())?)
}

/// L’étage peut-il se terminer ? Le solveur cherche une suite de poussées qui ramasse toutes
/// les peaux, comme pour le mode facile : les monstres violets n’y comptent pas, les verts
/// emmurés pour toujours y comptent comme des murs.
pub fn verifier(cases: &[u8; CELLS]) -> Avis {
    let Some(berti) = cases.iter().position(|&c| c == 1) else { return Avis::Insoluble };
    let tiles = banana_fr::guide::board_of(&Game::from_tiles(0, cases));
    let mut solveur = Solver::new();
    match solveur.check(&tiles, berti, BUDGET) {
        Verdict::Solvable => Avis::Soluble(solveur.solution().len()),
        Verdict::Unsolvable => Avis::Insoluble,
        // Le faisceau trouve les longues solutions, mais ne prouve rien d’autre.
        Verdict::Unknown => match solveur.beam(&tiles, berti, FAISCEAU, BUDGET) {
            Verdict::Solvable => Avis::Soluble(solveur.solution().len()),
            _ => Avis::Indecis,
        },
    }
}

/// Rang de la pièce de la palette sous le point `(x, y)` du bandeau.
pub fn piece_sous(x: i32, y: i32) -> Option<usize> {
    if !(PAL_Y - 1..PAL_Y + 26).contains(&y) || x < PAL_X - 1 {
        return None;
    }
    let rang = usize::try_from((x - PAL_X + 1) / PAL_PAS).ok()?;
    (rang < PALETTE.len()).then_some(rang)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_palette_suit_les_symboles_et_se_vise_a_la_souris() {
        assert_eq!(PALETTE[..4], [0, 3, 1, 4]);
        assert_eq!(PALETTE[19], 24);
        assert_eq!(piece_sous(PAL_X + 3, PAL_Y + 10), Some(0));
        assert_eq!(piece_sous(PAL_X + 2 * PAL_PAS + 12, PAL_Y + 3), Some(2));
        assert_eq!(piece_sous(PAL_X + 19 * PAL_PAS + 20, PAL_Y + 20), Some(19));
        assert_eq!(piece_sous(PAL_X + 20 * PAL_PAS + 2, PAL_Y + 20), None);
        assert_eq!(piece_sous(PAL_X + 3, PAL_Y + 40), None);
        assert_eq!(piece_sous(0, PAL_Y + 3), None);
    }

    #[test]
    fn un_seul_berti_et_l_annulation_revient_en_arriere() {
        let mut e = Editeur::nouveau(Editeur::vierge(), 0);
        assert_eq!(grille::defaut(&e.cases), None);
        assert_eq!(e.curseur, HEIGHT + 1);
        e.memoriser();
        assert!(e.poser(5 * HEIGHT + 5, 1));
        assert_eq!(e.cases.iter().filter(|&&c| c == 1).count(), 1);
        assert_eq!(e.cases[HEIGHT + 1], 0);
        assert!(!e.poser(5 * HEIGHT + 5, 1), "rien ne change");
        e.memoriser();
        assert!(e.poser(6 * HEIGHT + 5, 7));
        assert!(e.annuler() && e.cases[6 * HEIGHT + 5] == 0);
        assert!(e.annuler() && e.cases[HEIGHT + 1] == 1);
        assert!(!e.annuler());
        assert!(!e.poser(CELLS, 3));
    }

    #[test]
    fn un_etage_s_ecrit_et_se_relit() {
        let mut e = Editeur::nouveau(grille::etage(17).unwrap(), 0);
        e.poser(40, 22);
        let texte = e.texte();
        assert!(texte.starts_with("BANANA-ETAGE 1\nversion ") && texte.contains("\nplateau\n"));
        assert_eq!(lire(&texte).unwrap(), e.cases);
        assert_eq!(lire(&texte.replace('\n', "\r\n")).unwrap(), e.cases);
        assert!(lire("BANANA-REJEU 1\n").unwrap_err().contains("première ligne"));
        assert!(lire("BANANA-ETAGE 1\nversion 9\n").unwrap_err().contains("plateau"));
        assert!(lire(&texte.replacen('#', "?", 1)).unwrap_err().contains("« ? »"));
    }

    #[test]
    fn l_etage_d_exemple_se_lit_et_se_termine() {
        let chemin = crate::tests::dossier_analyse().join("etages/exemple-six-salles.txt");
        assert!(est_un_etage(&chemin));
        let cases = lire_fichier(&chemin).unwrap();
        assert_eq!(grille::defaut(&cases), None);
        assert_eq!(verifier(&cases), Avis::Soluble(4));
    }

    #[test]
    fn le_solveur_dit_si_un_etage_peut_se_terminer() {
        assert!(matches!(verifier(&Editeur::vierge()), Avis::Soluble(0)));
        // Une caisse barre le couloir de la peau : il faut la pousser dans la niche du dessous.
        let mut e = Editeur::nouveau([3; CELLS], 0);
        for (x, y) in [(1, 6), (2, 6), (4, 6), (2, 5), (3, 5), (3, 7)] {
            e.poser(x * HEIGHT + y, 0);
        }
        e.poser(HEIGHT + 6, 1);
        e.poser(3 * HEIGHT + 6, 5);
        e.poser(5 * HEIGHT + 6, 4);
        assert_eq!(verifier(&e.cases), Avis::Soluble(1));
        // Niche murée : poussée vers la peau, la caisse bouche le couloir pour toujours.
        e.poser(3 * HEIGHT + 7, 3);
        assert_eq!(verifier(&e.cases), Avis::Insoluble);
        // Sur son fil, l’avis arrive pour l’étage affiché, et pas pour un étage changé depuis.
        let mut e = Editeur::nouveau(Editeur::vierge(), 0);
        e.lancer_verification();
        assert!(e.verifie());
        while e.verifie() && e.avis().is_none() {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(!e.verifie());
        e.lancer_verification();
        e.poser(50, 3);
        while e.verifie() {
            assert_eq!(e.avis(), None);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}
