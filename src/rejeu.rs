//! Rejeux : l’étage, la graine du tirage et les gestes d’un essai suffisent à le rejouer à
//! l’identique, puisque le moteur ne dépend de rien d’autre. Le fichier est un petit texte
//! qu’on peut s’envoyer :
//!
//! ```text
//! BANANA-REJEU 1
//! version 1.5.8
//! etage 7
//! graine 1a2b3c4d
//! clignement 0
//! gestes
//! R5 .3 U2 L D12
//! fin reussi 124 9f8e7d6c
//! ```
//!
//! Chaque geste est l’entrée d’un tour : une direction (`U`, `D`, `L`, `R`) ou aucune (`.`),
//! suivie du nombre de tours où elle se répète. `=1a2b3c4d:1` redonne la graine et le
//! clignement du bouton avant le tour suivant, quand une fenêtre réduite ou la boîte
//! À propos ont tiré au sort entre deux tours, comme dans le jeu de 1992. Un étage personnel
//! s’écrit `etage perso`, suivi de sa grille après la ligne `plateau`.
use banana_fr::{grille, Direction, Game, CELLS, LAST_LEVEL};

pub const ENTETE: &str = "BANANA-REJEU 1";
/// Au-delà, le fichier est refusé : un essai de cent mille tours dure déjà trois heures.
const MAX_GESTES: usize = 1_000_000;
/// Taille au-delà de laquelle un fichier n’est pas lu.
pub const MAX_OCTETS: u64 = 8 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Geste {
    /// Entrée d’un tour : une direction, ou aucune.
    Tour(Option<Direction>),
    /// Graine et clignement du bouton juste avant le tour suivant.
    Recale { graine: u32, clignement: bool },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Issue {
    Reussi,
    Pris,
    /// Étage quitté en cours de route.
    Abandon,
}

impl Issue {
    fn mot(self) -> &'static str {
        match self {
            Self::Reussi => "reussi",
            Self::Pris => "pris",
            Self::Abandon => "abandon",
        }
    }
    /// Issue d’une partie juste après un tour.
    pub fn de(game: &Game) -> Self {
        match game.status {
            banana_fr::Status::Cleared => Self::Reussi,
            banana_fr::Status::Caught => Self::Pris,
            banana_fr::Status::Playing => Self::Abandon,
        }
    }
}

/// État de la partie juste après le dernier tour : de quoi vérifier qu’un rejeu retombe
/// exactement au même endroit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fin {
    pub issue: Issue,
    pub pas: u32,
    pub graine: u32,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Rejeu {
    /// Étage du jeu, de 1 à 50, ou 0 pour un étage personnel décrit par `plateau`.
    pub etage: u8,
    pub plateau: Option<Box<[u8; CELLS]>>,
    pub graine: u32,
    pub clignement: bool,
    pub gestes: Vec<Geste>,
    pub fin: Option<Fin>,
}

fn lettre(d: Option<Direction>) -> char {
    match d {
        None => '.',
        Some(Direction::Up) => 'U',
        Some(Direction::Down) => 'D',
        Some(Direction::Left) => 'L',
        Some(Direction::Right) => 'R',
    }
}

fn direction(c: char) -> Option<Option<Direction>> {
    Some(match c {
        '.' => None,
        'U' => Some(Direction::Up),
        'D' => Some(Direction::Down),
        'L' => Some(Direction::Left),
        'R' => Some(Direction::Right),
        _ => return None,
    })
}

impl Rejeu {
    /// Essai qui commence : la partie telle qu’elle se présente avant son premier tour.
    pub fn nouveau(game: &Game, plateau: Option<&[u8; CELLS]>, clignement: bool) -> Self {
        Self {
            etage: if plateau.is_some() { 0 } else { game.level },
            plateau: plateau.map(|p| Box::new(*p)),
            graine: game.seed(),
            clignement,
            gestes: Vec::new(),
            fin: None,
        }
    }
    /// Nombre de tours joués.
    pub fn tours(&self) -> usize {
        self.gestes.iter().filter(|g| matches!(g, Geste::Tour(_))).count()
    }
    /// La partie au départ de l’essai.
    pub fn partie(&self) -> Game {
        let mut game = match &self.plateau {
            Some(plateau) => Game::from_tiles(0, plateau),
            None => Game::new(self.etage).expect("étage vérifié à la lecture"),
        };
        game.set_seed(self.graine);
        game
    }

    pub fn ecrire(&self) -> String {
        let mut texte = format!("{ENTETE}\nversion {}\n", env!("CARGO_PKG_VERSION"));
        match &self.plateau {
            Some(_) => texte.push_str("etage perso\n"),
            None => texte.push_str(&format!("etage {}\n", self.etage)),
        }
        texte.push_str(&format!("graine {:08x}\nclignement {}\n", self.graine, u8::from(self.clignement)));
        if let Some(plateau) = &self.plateau {
            texte.push_str("plateau\n");
            texte.push_str(&grille::ecrire(plateau));
        }
        texte.push_str("gestes\n");
        let mut ligne = String::new();
        let mut pousser = |jeton: String, ligne: &mut String| {
            if !ligne.is_empty() && ligne.len() + 1 + jeton.len() > 72 {
                texte.push_str(ligne);
                texte.push('\n');
                ligne.clear();
            }
            if !ligne.is_empty() {
                ligne.push(' ');
            }
            ligne.push_str(&jeton);
        };
        let mut i = 0;
        while i < self.gestes.len() {
            match self.gestes[i] {
                Geste::Recale { graine, clignement } => {
                    pousser(format!("={graine:08x}:{}", u8::from(clignement)), &mut ligne);
                    i += 1;
                }
                Geste::Tour(d) => {
                    let n = self.gestes[i..].iter().take_while(|g| **g == Geste::Tour(d)).count();
                    pousser(if n == 1 { lettre(d).to_string() } else { format!("{}{n}", lettre(d)) }, &mut ligne);
                    i += n;
                }
            }
        }
        if !ligne.is_empty() {
            texte.push_str(&ligne);
            texte.push('\n');
        }
        if let Some(fin) = self.fin {
            texte.push_str(&format!("fin {} {} {:08x}\n", fin.issue.mot(), fin.pas, fin.graine));
        }
        texte
    }

    pub fn lire(texte: &str) -> Result<Self, String> {
        let mut lignes = texte.trim_start_matches('\u{feff}').lines().map(str::trim_end).filter(|l| !l.trim().is_empty());
        if lignes.next().map(str::trim) != Some(ENTETE) {
            return Err(format!("première ligne « {ENTETE} » attendue"));
        }
        let (mut etage, mut perso, mut graine, mut clignement) = (None, false, None, false);
        let mut plateau = None;
        let mut gestes = Vec::new();
        let mut fin = None;
        let nombre = |mot: &str, quoi: &str| u32::from_str_radix(mot, 16).map_err(|_| format!("{quoi} illisible : « {mot} »"));
        while let Some(ligne) = lignes.next() {
            let mut mots = ligne.split_whitespace();
            match mots.next().unwrap_or_default() {
                "etage" => match mots.next() {
                    Some("perso") => perso = true,
                    Some(n) => etage = Some(n.parse::<u8>().ok().filter(|n| (1..=LAST_LEVEL).contains(n))
                        .ok_or_else(|| format!("étage « {n} » hors du jeu"))?),
                    None => return Err("étage manquant".into()),
                },
                "graine" => graine = Some(nombre(mots.next().unwrap_or_default(), "graine")?),
                "clignement" => clignement = mots.next() == Some("1"),
                "plateau" => {
                    let cases = grille::lire(lignes.by_ref().take(banana_fr::HEIGHT))?;
                    if let Some(defaut) = grille::defaut(&cases) {
                        return Err(format!("plateau injouable : {defaut:?}"));
                    }
                    plateau = Some(Box::new(cases));
                }
                "gestes" => {
                    for ligne in lignes.by_ref() {
                        if ligne.starts_with("fin") {
                            fin = Some(Self::lire_fin(ligne)?);
                            break;
                        }
                        for jeton in ligne.split_whitespace() {
                            Self::lire_jeton(jeton, &mut gestes)?;
                        }
                    }
                }
                // Mots d’une version plus récente : ignorés.
                _ => {}
            }
        }
        let graine = graine.ok_or("graine manquante")?;
        let etage = match (etage, perso, &plateau) {
            (Some(n), false, None) => n,
            (None, true, Some(_)) => 0,
            (_, true, None) => return Err("plateau de l’étage personnel manquant".into()),
            _ => return Err("étage manquant ou contradictoire".into()),
        };
        if !gestes.iter().any(|g| matches!(g, Geste::Tour(_))) {
            return Err("aucun geste".into());
        }
        Ok(Self { etage, plateau, graine, clignement, gestes, fin })
    }

    fn lire_jeton(jeton: &str, gestes: &mut Vec<Geste>) -> Result<(), String> {
        let illisible = || format!("geste illisible : « {jeton} »");
        if let Some(reste) = jeton.strip_prefix('=') {
            let (graine, clignement) = reste.split_once(':').ok_or_else(illisible)?;
            let graine = u32::from_str_radix(graine, 16).map_err(|_| illisible())?;
            let clignement = match clignement {
                "0" => false,
                "1" => true,
                _ => return Err(illisible()),
            };
            gestes.push(Geste::Recale { graine, clignement });
        } else {
            let mut lettres = jeton.chars();
            let d = lettres.next().and_then(direction).ok_or_else(illisible)?;
            let reste = lettres.as_str();
            let n: usize = if reste.is_empty() { 1 } else { reste.parse().ok().filter(|&n| n > 0).ok_or_else(illisible)? };
            if gestes.len() + n > MAX_GESTES {
                return Err(format!("plus de {MAX_GESTES} gestes"));
            }
            gestes.extend(std::iter::repeat_n(Geste::Tour(d), n));
        }
        if gestes.len() > MAX_GESTES {
            return Err(format!("plus de {MAX_GESTES} gestes"));
        }
        Ok(())
    }

    fn lire_fin(ligne: &str) -> Result<Fin, String> {
        let mots: Vec<&str> = ligne.split_whitespace().collect();
        let illisible = || format!("fin illisible : « {ligne} »");
        let [_, issue, pas, graine] = mots[..] else { return Err(illisible()) };
        let issue = match issue {
            "reussi" => Issue::Reussi,
            "pris" => Issue::Pris,
            "abandon" => Issue::Abandon,
            _ => return Err(illisible()),
        };
        Ok(Fin {
            issue,
            pas: pas.parse().map_err(|_| illisible())?,
            graine: u32::from_str_radix(graine, 16).map_err(|_| illisible())?,
        })
    }
}

/// Le fichier commence-t-il comme un rejeu ? Seuls ses premiers octets sont lus.
pub fn est_un_rejeu(chemin: &std::path::Path) -> bool {
    commence_par(chemin, ENTETE)
}

/// Le fichier commence-t-il par `entete`, marque d’ordre UTF-8 éventuelle mise à part ?
pub fn commence_par(chemin: &std::path::Path, entete: &str) -> bool {
    use std::io::Read;
    let mut debut = [0u8; 32];
    let lus = std::fs::File::open(chemin).and_then(|mut f| f.read(&mut debut)).unwrap_or(0);
    let debut = &debut[..lus];
    let debut = debut.strip_prefix(b"\xef\xbb\xbf".as_slice()).unwrap_or(debut);
    debut.starts_with(entete.as_bytes())
}

/// Lit un fichier de rejeu, en refusant les fichiers démesurés.
pub fn lire_fichier(chemin: &std::path::Path) -> Result<Rejeu, String> {
    let taille = std::fs::metadata(chemin).map_err(|e| e.to_string())?.len();
    if taille > MAX_OCTETS {
        return Err(format!("fichier de {taille} octets, trop grand pour un rejeu"));
    }
    let texte = std::fs::read_to_string(chemin).map_err(|e| e.to_string())?;
    Rejeu::lire(&texte)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exemple() -> Rejeu {
        let mut gestes = vec![Geste::Tour(Some(Direction::Right)); 5];
        gestes.extend([Geste::Tour(None); 3]);
        gestes.push(Geste::Recale { graine: 0x1a2b_3c4d, clignement: true });
        gestes.extend([Geste::Tour(Some(Direction::Up)), Geste::Tour(Some(Direction::Left))]);
        gestes.extend(std::iter::repeat_n(Geste::Tour(Some(Direction::Down)), 200));
        Rejeu {
            etage: 7,
            plateau: None,
            graine: 0xdead_beef,
            clignement: false,
            gestes,
            fin: Some(Fin { issue: Issue::Pris, pas: 37, graine: 0x0012_3456 }),
        }
    }

    #[test]
    fn un_rejeu_s_ecrit_et_se_relit_a_l_identique() {
        let rejeu = exemple();
        let texte = rejeu.ecrire();
        assert!(texte.starts_with("BANANA-REJEU 1\nversion "), "{texte}");
        assert!(texte.contains("\netage 7\ngraine deadbeef\nclignement 0\ngestes\nR5 .3 =1a2b3c4d:1 U L D200\n"), "{texte}");
        assert!(texte.ends_with("fin pris 37 00123456\n"), "{texte}");
        assert_eq!(Rejeu::lire(&texte).unwrap(), rejeu);
        assert_eq!(rejeu.tours(), 210);
        // Marque d’ordre et fins de ligne Windows, comme après un passage dans un éditeur.
        assert_eq!(Rejeu::lire(&format!("\u{feff}{}", texte.replace('\n', "\r\n"))).unwrap(), rejeu);
        // Étage personnel : sa grille voyage avec lui.
        let mut perso = rejeu.clone();
        perso.etage = 0;
        perso.plateau = Some(Box::new(grille::etage(12).unwrap()));
        let texte = perso.ecrire();
        assert!(texte.contains("etage perso\n") && texte.contains("plateau\n"));
        assert_eq!(Rejeu::lire(&texte).unwrap(), perso);
        assert_eq!(perso.partie().cells, Game::new(12).unwrap().cells);
        assert_eq!(perso.partie().seed(), 0xdead_beef);
        // Un long essai se range en lignes courtes.
        let mut long = rejeu.clone();
        long.gestes = (0..2000).map(|i| Geste::Tour(Some(banana_fr::DIRECTIONS[i % 4]))).collect();
        let texte = long.ecrire();
        assert!(texte.lines().all(|l| l.len() <= 72));
        assert_eq!(Rejeu::lire(&texte).unwrap(), long);
    }

    #[test]
    fn un_rejeu_abime_est_refuse_proprement() {
        let bon = exemple().ecrire();
        let cas = [
            (bon.replace("BANANA-REJEU 1", "BANANA-REJEU"), "première ligne"),
            (bon.replace("etage 7", "etage 51"), "hors du jeu"),
            (bon.replace("etage 7", "etage 0"), "hors du jeu"),
            (bon.replace("etage 7\n", ""), "étage manquant"),
            (bon.replace("etage 7", "etage perso"), "plateau"),
            (bon.replace("graine deadbeef\n", ""), "graine manquante"),
            (bon.replace("graine deadbeef", "graine zz"), "graine illisible"),
            (bon.replace("R5", "R0"), "geste illisible"),
            (bon.replace("R5", "X5"), "geste illisible"),
            (bon.replace("=1a2b3c4d:1", "=1a2b3c4d:2"), "geste illisible"),
            (bon.replace("D200", "D99999999999999999999"), "geste illisible"),
            (bon.replace("D200", "D1000001"), "plus de"),
            (bon.replace("fin pris 37 00123456", "fin perdu 37 00123456"), "fin illisible"),
            (bon.replace("R5 .3 =1a2b3c4d:1 U L D200\n", ""), "aucun geste"),
        ];
        for (texte, attendu) in cas {
            let erreur = Rejeu::lire(&texte).unwrap_err();
            assert!(erreur.contains(attendu), "{erreur} au lieu de {attendu}");
        }
        // Un étage personnel sans Berti ne se rejoue pas.
        let mut perso = exemple();
        perso.etage = 0;
        let mut vide = grille::etage(3).unwrap();
        vide.iter_mut().filter(|c| **c == 1).for_each(|c| *c = 0);
        perso.plateau = Some(Box::new(vide));
        assert!(Rejeu::lire(&perso.ecrire()).unwrap_err().contains("injouable"));
    }
}
