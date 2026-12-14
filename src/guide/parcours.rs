//! Recherche d'une victoire courte depuis le prochain tour de Berti.
//! Le guide du clic garde sa destination. Seule une demande explicite de
//! solution autorise cette recherche à modifier l'ordre des ramassages.
use super::{
    Advice, CELLS, DIRECTIONS, Direction, FxMap, Game, Guide, STAY, Status, bornes::Bornes,
    manhattan, play, raccourcis, small, step,
};

/// Les pas et leur borne se comptent depuis la position donnée au solveur.
/// L'égalité des deux établit le minimum. Sinon, un trajet plus court reste possible.
#[derive(Debug, PartialEq, Eq)]
pub struct Parcours {
    pub gestes: Vec<Option<Direction>>,
    pub pas: u32,
    pub minimum: usize,
}

fn direction(geste: u8) -> Option<Direction> {
    DIRECTIONS.get(usize::from(geste)).copied()
}

/// Rejouer avant d'annoncer une victoire. Le contrôle de capture précède
/// toujours celui de la dernière peau. Le tour final doit donc être inclus.
fn verifier(depart: &Game, mut bouton: bool, gestes: &[u8]) -> Option<usize> {
    let mut jeu = depart.clone();
    for &geste in gestes {
        if geste > STAY || jeu.status != Status::Playing {
            return None;
        }
        play(&mut jeu, &mut bouton, direction(geste));
    }
    (jeu.status == Status::Cleared && jeu.remaining == 0)
        .then(|| (jeu.steps - depart.steps) as usize)
}

/// Parcours de secours du joueur simulé de mesurer_guide. Il n'y a pas de
/// liste de solutions indexée par étage ou graine. Les limites s'expriment
/// en tours et en travail, jamais en temps processeur.
fn reference(depart: &Game, mut bouton: bool, annule: &impl Fn() -> bool) -> Option<Vec<u8>> {
    let mut jeu = depart.clone();
    let mut guide = Guide::new();
    let mut refus = [0; CELLS];
    let mut cible = None;
    let mut route = Vec::new();
    for tour in 0..640 {
        if annule() || guide.work() >= 24_000_000 || jeu.threatened() {
            return None;
        }
        if jeu.remaining == 0 {
            route.push(STAY);
            return Some(route);
        }
        let p = jeu.player()?;
        cible = cible.filter(|&i: &usize| jeu.cells[i].tile == 4);
        let mut conseil = None;
        for _ in 0..6 {
            if cible.is_none() {
                cible = (0..CELLS)
                    .filter(|&i| jeu.cells[i].tile == 4 && refus[i] <= tour)
                    .min_by_key(|&i| manhattan(p, i));
                if let Some(i) = cible
                    && !guide.reachable(&jeu, i)
                {
                    refus[i] = tour + 40;
                    cible = None;
                    continue;
                }
            }
            let Some(i) = cible else { break };
            match guide.advise(&jeu, bouton, i) {
                Advice::Step(d) => {
                    conseil = Some(Some(d));
                    break;
                }
                Advice::Wait => {
                    conseil = Some(None);
                    break;
                }
                Advice::Arrived => cible = None,
                Advice::Guarded | Advice::Unreachable => {
                    refus[i] = tour + 40;
                    cible = None;
                }
            }
        }
        let geste = conseil.unwrap_or_else(|| guide.guard(&jeu, bouton));
        route.push(geste.map_or(STAY, |d| small(d.index())));
        play(&mut jeu, &mut bouton, geste);
        if jeu.status != Status::Playing {
            return None;
        }
    }
    None
}

struct Etat {
    jeu: Game,
    bouton: bool,
    masque: u64,
    cles: usize,
    lien: usize,
}
type Groupe = (usize, u64, usize);
struct Choix {
    rang: (usize, usize, usize, bool),
    groupe: Groupe,
    parent: usize,
    geste: u8,
    precedent: Option<usize>,
}

struct Recherche<'a, F> {
    depart: &'a Game,
    bouton: bool,
    annule: F,
    bornes: Bornes,
    minimum: usize,
    pas: usize,
    victoire: Vec<u8>,
}

impl<F: Fn() -> bool> Recherche<'_, F> {
    /// Le tri heuristique ne sert qu'à choisir les états à conserver dans
    /// le faisceau. Seule la borne inférieure permet d'exclure une amélioration.
    /// Les variantes avec clés privilégient aussi les zones peu explorées.
    fn explorer(
        &mut self,
        largeur: usize,
        diversite: usize,
        poids_cles: Option<usize>,
        attente: usize,
    ) {
        let limite = if self.victoire.is_empty() {
            220
        } else {
            self.victoire.len().min(220)
        };
        if self.pas == self.minimum || limite <= self.minimum || (self.annule)() {
            return;
        }
        let mut jeu = self.depart.clone();
        let mut bouton = self.bouton;
        let mut liens = Vec::new();
        for i in 0..attente {
            play(&mut jeu, &mut bouton, None);
            if jeu.status != Status::Playing || jeu.threatened() {
                return;
            }
            liens.push((i, STAY));
        }
        let mut couche = vec![Etat {
            masque: self.bornes.masque(&jeu),
            cles: jeu
                .cells
                .iter()
                .filter(|c| matches!(c.tile, 13..=18))
                .count(),
            jeu,
            bouton,
            lien: attente,
        }];
        let mut visites: FxMap<Groupe, usize> = FxMap::default();
        let mut comptes: FxMap<Groupe, usize> = FxMap::default();
        let mut vus = FxMap::default();
        let mut choix: Vec<Choix> = Vec::with_capacity(largeur * 5);
        let mut essais: Vec<Etat> = Vec::with_capacity(largeur * 5);
        let mut ordre = Vec::with_capacity(largeur * 5);
        for tour in attente + 1..limite {
            if couche.is_empty() || (self.annule)() {
                return;
            }
            vus.clear();
            choix.clear();
            for etat in &couche {
                let Some(p) = etat.jeu.player() else { continue };
                let retour = raccourcis::demi_tour(&etat.jeu);
                'geste: for geste in 0..=STAY {
                    let mut cles = etat.cles;
                    if geste != STAY {
                        let Some(n) = step(p, usize::from(geste)) else {
                            continue;
                        };
                        match etat.jeu.cells[n].tile {
                            3 | 7 | 10 | 19..=24 => continue,
                            13..=18 => cles -= 1,
                            _ => (),
                        }
                    }
                    // Ne copier la partie qu'une fois par candidat, et réutiliser les
                    // vecteurs d'acteurs et de mouvements d'une couche à l'autre.
                    let i = choix.len();
                    if i == essais.len() {
                        essais.push(Etat {
                            jeu: etat.jeu.clone(),
                            bouton: etat.bouton,
                            masque: 0,
                            cles,
                            lien: 0,
                        });
                    } else {
                        essais[i].jeu.copy_from(&etat.jeu);
                    }
                    let e = &mut essais[i];
                    e.bouton = etat.bouton;
                    e.cles = cles;
                    play(&mut e.jeu, &mut e.bouton, direction(geste));
                    if e.jeu.status != Status::Playing || e.jeu.threatened() {
                        continue;
                    }
                    let Some(pos) = e.jeu.player() else { continue };
                    if geste != STAY && pos == p {
                        continue;
                    }
                    let pas = (e.jeu.steps - self.depart.steps) as usize;
                    e.masque = self.bornes.apres(etat.masque, pos);
                    let h = self.bornes.minimum(pos, e.masque);
                    let plafond = if self.victoire.is_empty() {
                        limite
                    } else {
                        self.victoire.len()
                    };
                    if pas + h > self.pas
                        || tour + h + 1 > plafond
                        || (pas + h == self.pas && tour + h + 1 == plafond)
                    {
                        continue;
                    }
                    if e.jeu.remaining == 0 {
                        play(&mut e.jeu, &mut e.bouton, None);
                        if e.jeu.status != Status::Cleared {
                            continue;
                        }
                        let mut route = vec![STAY, geste];
                        let mut lien = etat.lien;
                        while lien != 0 {
                            let (parent, action) = liens[lien - 1];
                            route.push(action);
                            lien = parent;
                        }
                        route.reverse();
                        self.victoire = route;
                        self.pas = pas;
                        if pas == self.minimum {
                            return;
                        }
                        continue;
                    }
                    // La clé légère ne sert qu'à trouver les candidats à comparer.
                    // Une graine identique peut masquer une autre disposition des blocs,
                    // une autre cible d'un monstre ou une autre phase de porte.
                    let cle = (pos, e.masque, e.jeu.seed(), pas, e.bouton);
                    let precedent: Option<usize> = vus.get(&cle).copied();
                    let mut voisin = precedent;
                    while let Some(j) = voisin {
                        if essais[j].jeu == essais[i].jeu {
                            continue 'geste;
                        }
                        voisin = choix[j].precedent;
                    }
                    vus.insert(cle, i);
                    let e = &essais[i];
                    let reste = usize::from(e.jeu.remaining);
                    let groupe = (pos, e.masque, if poids_cles.is_some() { cles } else { 0 });
                    let rang = match poids_cles {
                        Some(k) => {
                            let visites = visites.get(&groupe).copied().unwrap_or(0);
                            (
                                pas + h + 7 * reste + k * cles + 4 * visites + (tour - pas) / 3,
                                h,
                                0,
                                false,
                            )
                        }
                        None => (pas + h, reste, h, retour != Some(geste)),
                    };
                    choix.push(Choix {
                        rang,
                        groupe,
                        precedent,
                        parent: etat.lien,
                        geste,
                    });
                }
            }
            ordre.clear();
            ordre.extend(0..choix.len());
            ordre.sort_unstable_by_key(|&i| (choix[i].rang, i));
            comptes.clear();
            let mut taille = 0;
            for &i in &ordre {
                let c = &choix[i];
                let nombre = comptes.entry(c.groupe).or_default();
                if *nombre == diversite {
                    continue;
                }
                *nombre += 1;
                if poids_cles.is_some() {
                    *visites.entry(c.groupe).or_default() += 1;
                }
                liens.push((c.parent, c.geste));
                essais[i].lien = liens.len();
                if taille == couche.len() {
                    couche.push(Etat {
                        jeu: self.depart.clone(),
                        bouton: false,
                        masque: 0,
                        cles: 0,
                        lien: 0,
                    });
                }
                std::mem::swap(&mut couche[taille], &mut essais[i]);
                taille += 1;
                if taille == largeur {
                    break;
                }
            }
            couche.truncate(taille);
        }
    }
}

/// Depuis la position exacte du prochain geste, bouton déjà tiré. Les attentes
/// changent la position des monstres et le tirage. Elles ne coûtent aucun pas.
/// None signifie recherche interrompue ou sans résultat, jamais impossibilité.
pub fn chercher(depart: &Game, bouton: bool, annule: impl Fn() -> bool) -> Option<Parcours> {
    if annule() || depart.status != Status::Playing || depart.threatened() {
        return None;
    }
    let position = depart.player()?;
    let bornes = Bornes::new(depart);
    let minimum = bornes.minimum(position, bornes.masque(depart));
    if minimum >= 640 {
        return None;
    }
    let mut victoire = reference(depart, bouton, &annule).unwrap_or_default();
    if annule() {
        return None;
    }
    if !victoire.is_empty() && verifier(depart, bouton, &victoire)? > minimum {
        raccourcis::ameliorer(depart, bouton, &mut victoire, 32_000);
    }
    let pas = if victoire.is_empty() {
        usize::MAX
    } else {
        verifier(depart, bouton, &victoire)?
    };
    let mut r = Recherche {
        depart,
        bouton,
        annule,
        bornes,
        minimum,
        pas,
        victoire,
    };
    if r.bornes.disponible() && (depart.remaining <= 12 || r.victoire.is_empty()) {
        r.explorer(48, 3, None, 0);
        if r.victoire.is_empty() || r.pas > minimum {
            r.explorer(88, 2, Some(0), 0);
        }
        if r.victoire.is_empty() || r.pas >= minimum + 10 {
            r.explorer(88, 2, Some(5), 0);
        }
        if r.victoire.is_empty() {
            r.explorer(88, 2, Some(15), 0);
            if r.victoire.is_empty() {
                r.explorer(160, 4, Some(2), 0);
            }
            // Un tour d'attente change les tirages et peut décaler le départ
            // d'un monstre. Diversifier la première phase seulement en dernier recours.
            for attente in [3, 1, 2, 4, 5, 6] {
                if !r.victoire.is_empty() || (r.annule)() {
                    break;
                }
                r.explorer(88, 2, Some(0), attente);
            }
        }
    }
    if (r.annule)() || r.victoire.is_empty() {
        return None;
    }
    if r.pas < pas && r.pas > minimum {
        raccourcis::ameliorer(depart, bouton, &mut r.victoire, 12_000);
    }
    let pas = verifier(depart, bouton, &r.victoire)?;
    if pas < minimum || (r.annule)() {
        return None;
    }
    Some(Parcours {
        gestes: r.victoire.into_iter().map(direction).collect(),
        pas: u32::try_from(pas).ok()?,
        minimum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::position;

    #[test]
    fn une_solution_compte_les_pas_restants_sans_modifier_la_partie() {
        let mut plateau = [3; CELLS];
        for (x, t) in [1, 0, 4, 0, 4].into_iter().enumerate() {
            plateau[position(x as i32, 1).unwrap()] = t;
        }
        let mut jeu = Game::from_tiles(0, &plateau);
        let mut bouton = true;
        play(&mut jeu, &mut bouton, Some(Direction::Right));
        let original = jeu.clone();
        let solution = chercher(&jeu, bouton, || false).unwrap();
        assert!(jeu == original);
        assert_eq!((solution.pas, solution.minimum), (3, 3));
        assert_eq!(
            solution.gestes,
            [
                Some(Direction::Right),
                Some(Direction::Right),
                Some(Direction::Right),
                None
            ]
        );
        for geste in solution.gestes {
            play(&mut jeu, &mut bouton, geste);
        }
        assert_eq!((jeu.status, jeu.steps), (Status::Cleared, 4));
        assert!(chercher(&jeu, bouton, || false).is_none());
    }

    #[test]
    fn pas_de_solution_annoncee_en_cas_de_capture_ou_annulation() {
        let mut plateau = [3; CELLS];
        plateau[..3].copy_from_slice(&[1, 10, 4]);
        let jeu = Game::from_tiles(0, &plateau);
        assert!(chercher(&jeu, false, || false).is_none());
        let jeu = Game::new(1).unwrap();
        assert!(chercher(&jeu, false, || true).is_none());
        assert_eq!(verifier(&jeu, false, &[STAY]), None);
    }

    #[test]
    fn la_derniere_peau_demande_encore_un_tour() {
        let mut plateau = [3; CELLS];
        plateau[..2].copy_from_slice(&[1, 4]);
        let mut jeu = Game::from_tiles(0, &plateau);
        assert_eq!(verifier(&jeu, false, &[3]), None);
        jeu.tick(Some(Direction::Down));
        let solution = chercher(&jeu, false, || false).unwrap();
        assert_eq!((solution.pas, solution.minimum), (0, 0));
        assert_eq!(solution.gestes, [None]);
    }
}

#[cfg(all(test, not(debug_assertions)))]
#[test]
fn le_demi_tour_et_les_attentes_debloquent_les_deux_poursuites() {
    for (etage, indice, limite) in [(21, 3_u32, 47), (48, 101, 93)] {
        let mut jeu = Game::new(etage).unwrap();
        jeu.set_seed(
            indice
                .wrapping_mul(0x9e37_79b9)
                .wrapping_add(u32::from(etage)),
        );
        let solution = chercher(&jeu, false, || false).unwrap();
        assert!(
            solution.pas <= limite,
            "étage {etage}, {} pas",
            solution.pas
        );
        let mut bouton = false;
        for geste in solution.gestes {
            play(&mut jeu, &mut bouton, geste);
            assert!(!jeu.threatened());
        }
        assert_eq!((jeu.status, jeu.steps), (Status::Cleared, solution.pas));
    }
}
