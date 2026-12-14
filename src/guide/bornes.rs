//! Nombre de pas au moins pour ramasser les peaux restantes. Une attente ne coûte
//! rien, une poussée déplace Berti d'une seule case. Les peaux ne bougent pas.
//! Ouvrir toutes les portes et retirer les blocs et les monstres ne peut donc
//! qu'abréger le trajet.

use super::{CELLS, Game, NONE, Tiles, walk_field};
use crate::coords;

/// Au plus 12 × 4096 distances de deux octets par recherche.
const MAX_EXACT: usize = 12;
const MAX_MASQUE: usize = u64::BITS as usize;

pub(super) struct Bornes {
    peaux: Vec<usize>,
    bits: [u64; CELLS],
    noires: u64,
    distances: Vec<[u16; CELLS]>,
    suites: Vec<u16>,
}

fn noire(position: usize) -> bool {
    let (x, y) = coords(position);
    (x + y) & 1 != 0
}

/// Chaque pas change de couleur. Après k pas, on a pu ramasser au plus
/// k / 2 peaux de la couleur du départ, et (k + 1) / 2 de l'autre couleur.
fn damier(position: usize, noires: usize, blanches: usize) -> usize {
    let (meme, autre) = if noire(position) {
        (noires, blanches)
    } else {
        (blanches, noires)
    };
    (2 * meme).max((2 * autre).saturating_sub(1))
}

/// Held-Karp, sans retour à la case de départ. Après le premier ramassage j,
/// la suite optimale a déjà été calculée pour le masque privé de j.
/// Un trajet qui passe par une autre peau en chemin est aussi couvert, dans
/// l'ordre des premières visites. NONE reste absorbant si un mur sépare deux zones.
fn trajet(distances: &[[u16; CELLS]], suites: &[u16], position: usize, masque: usize) -> u16 {
    let mut choix = masque;
    let mut meilleur = NONE;
    while choix != 0 {
        let j = choix.trailing_zeros() as usize;
        choix &= choix - 1;
        let reste = masque ^ (1 << j);
        let suite = suites[reste * distances.len() + j];
        meilleur = meilleur.min(distances[j][position].saturating_add(suite));
    }
    meilleur
}

impl Bornes {
    pub(super) fn new(game: &Game) -> Self {
        let peaux: Vec<_> = (0..CELLS).filter(|&i| game.cells[i].tile == 4).collect();
        let n = peaux.len();
        let mut bits = [0; CELLS];
        let mut noires = 0;
        let mut distances = Vec::new();
        if n <= MAX_MASQUE {
            let murs: Tiles = std::array::from_fn(|i| if game.cells[i].tile == 3 { 3 } else { 0 });
            distances.resize(n, [NONE; CELLS]);
            for (j, &p) in peaux.iter().enumerate() {
                bits[p] = 1 << j;
                if noire(p) {
                    noires |= bits[p];
                }
                walk_field(&murs, p, &[false; CELLS], &mut distances[j]);
            }
        }

        // suites[m * n + i] part de la peau i déjà prise et visite les peaux de m.
        // La ligne du masque vide vaut zéro, les masques croissants suffisent.
        let mut suites = Vec::new();
        if n <= MAX_EXACT {
            suites.resize(n * (1 << n), 0);
            for m in 1..1 << n {
                for (i, &p) in peaux.iter().enumerate() {
                    if m & (1 << i) == 0 {
                        suites[m * n + i] = trajet(&distances, &suites, p, m);
                    }
                }
            }
        }
        Self {
            peaux,
            bits,
            noires,
            distances,
            suites,
        }
    }

    /// Un bit distinct par peau permet de suivre les ramassages sans relire le plateau.
    pub(super) fn disponible(&self) -> bool {
        self.peaux.len() <= MAX_MASQUE
    }

    /// Au-delà de 64 peaux, on conserve seulement les deux effectifs du damier,
    /// un par demi-mot. Il faut alors rappeler cette méthode à chaque ramassage.
    pub(super) fn masque(&self, game: &Game) -> u64 {
        let restantes = self
            .peaux
            .iter()
            .copied()
            .filter(|&p| game.cells[p].tile == 4);
        if self.disponible() {
            restantes.fold(0, |m, p| m | self.bits[p])
        } else {
            restantes
                .map(|p| if noire(p) { 1_u64 << 32 } else { 1 })
                .sum()
        }
    }

    /// Masque après un pas ou une attente, si un bit par peau est disponible.
    pub(super) fn apres(&self, masque: u64, position: usize) -> u64 {
        debug_assert!(self.disponible());
        masque & !self.bits[position]
    }

    /// Depuis la position actuelle, après le ramassage éventuel sur cette case.
    pub(super) fn minimum(&self, position: usize, masque: u64) -> usize {
        if masque == 0 {
            return 0;
        }
        if !self.disponible() {
            let noires = usize::try_from(masque >> 32).expect("au plus 273 peaux");
            let blanches =
                usize::try_from(masque & u64::from(u32::MAX)).expect("au plus 273 peaux");
            return damier(position, noires, blanches);
        }
        if !self.suites.is_empty() {
            let m = usize::try_from(masque).expect("au plus douze peaux");
            return usize::from(trajet(&self.distances, &self.suites, position, m));
        }

        // Il faut atteindre la plus éloignée, mais aussi faire au moins un pas
        // par peau après la première. Le damier peut donner une borne plus forte.
        let n = masque.count_ones() as usize;
        let noires = (masque & self.noires).count_ones() as usize;
        let mut proche = NONE;
        let mut loin = 0;
        let mut choix = masque;
        while choix != 0 {
            let j = choix.trailing_zeros() as usize;
            choix &= choix - 1;
            let d = self.distances[j][position];
            proche = proche.min(d);
            loin = loin.max(d);
        }
        damier(position, noires, n - noires)
            .max(usize::from(loin))
            .max(usize::from(proche) + n - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Direction, HEIGHT};

    #[test]
    fn les_compteurs_de_couleur_suivent_les_ramassages() {
        let mut t = [0; CELLS];
        t[0] = 1;
        for i in 0..65 {
            t[2 * i + 1] = 4;
        }
        t[2] = 4;
        let mut g = Game::from_tiles(1, &t);
        let b = Bornes::new(&g);
        assert_eq!(b.minimum(0, b.masque(&g)), 129);
        g.tick(Some(Direction::Down));
        assert_eq!(b.minimum(1, b.masque(&g)), 128);
    }

    #[test]
    fn seuls_les_murs_imposent_un_detour() {
        let mut t = [0; CELLS];
        t[0] = 1;
        t[2] = 4;
        for obstacle in [0, 3, 5, 6, 7, 10, 13, 19] {
            t[1] = obstacle;
            let g = Game::from_tiles(1, &t);
            let b = Bornes::new(&g);
            assert_eq!(
                b.minimum(0, b.masque(&g)),
                if obstacle == 3 { 4 } else { 2 }
            );
        }
        t[1] = 3;
        t[HEIGHT] = 3;
        t[3] = 4;
        let g = Game::from_tiles(1, &t);
        let b = Bornes::new(&g);
        assert_eq!(b.minimum(0, b.masque(&g)), usize::from(NONE));
    }

    #[test]
    fn ordre_des_visites_et_masque_apres_ramassage() {
        let mut t = [0; CELLS];
        t[2] = 1;
        for i in [0, 3, 8] {
            t[i] = 4;
        }
        let mut g = Game::from_tiles(1, &t);
        let b = Bornes::new(&g);
        let m = b.masque(&g);
        // Le plus court passe par 0 avant la peau pourtant plus proche en 3.
        assert_eq!(b.minimum(2, m), 10);
        assert_eq!(b.apres(m, 2), m);
        g.tick(Some(Direction::Down));
        let p = g.player().unwrap();
        assert_eq!(p, 3);
        assert_eq!(b.apres(m, p), b.masque(&g));
        assert_eq!(b.minimum(p, b.masque(&g)), 11);
        assert_eq!(b.minimum(8, 0), 0);
    }

    #[test]
    fn douze_peaux_sans_retour_au_depart() {
        let mut t = [0; CELLS];
        t[2] = 1;
        t[0] = 4;
        t[1] = 4;
        t[3..=12].fill(4);
        let g = Game::from_tiles(1, &t);
        let b = Bornes::new(&g);
        assert_eq!(b.minimum(2, b.masque(&g)), 14);
    }

    #[test]
    fn le_damier_couvre_aussi_les_plateaux_de_plus_de_soixante_quatre_peaux() {
        for n in [13, 64, 65] {
            let mut t = [0; CELLS];
            t[0] = 1;
            for i in 1..=n {
                t[2 * i] = 4;
            }
            let g = Game::from_tiles(1, &t);
            let b = Bornes::new(&g);
            let m = b.masque(&g);
            assert_eq!(b.disponible(), n <= 64);
            assert_eq!(b.minimum(0, m), 2 * n);
            assert_eq!(b.minimum(1, m), 2 * n - 1);
            if n == 64 {
                assert_eq!(m, u64::MAX);
                assert_eq!(b.apres(m, 128), u64::MAX >> 1);
            }
        }
    }
}
