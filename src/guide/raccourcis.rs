//! Réduit une marche gagnante en rejouant le moteur, impulsions du bouton comprises.
//! Les pas priment, puis les tours. Une amélioration n’allonge jamais la marche.

use super::{DIRECTIONS, Game, STAY, Status, coords, play, small, step};
use std::cmp::Reverse;

/// Berti et un poursuivant vont dans le même sens, à deux cases de distance.
/// Le marqueur intermédiaire s’efface avant le pas. Seule la simulation dira si le
/// monstre recule, bifurque ou reste au contact, et si Berti peut ensuite s’échapper.
pub(super) fn demi_tour(game: &Game) -> Option<u8> {
    if game.status != Status::Playing || game.remaining == 0 {
        return None;
    }
    let p = game.player()?;
    let cap = game.cells[p].facing?;
    let retour = cap.opposite().index();
    let libre = step(p, retour)?;
    let monstre = game.cells[step(libre, retour)?];
    (matches!(game.cells[libre].tile, 0 | 25 | 26) && matches!(monstre.tile, 7 | 10) && monstre.facing == Some(cap)).then_some(small(retour))
}

/// État avant le geste du même rang, y compris avant le tour qui constate la victoire.
struct Point {
    partie: Game,
    bouton: bool,
    case: usize,
    pas: u32,
    peaux: u16,
    retour: Option<u8>,
}

/// Le budget comprend la lecture initiale et tous les essais, y compris les échecs.
/// Dès la dernière peau, imposer le tour neutre qui teste la capture avant la victoire.
fn rejouer(game: &Game, mut button: bool, gestes: &[u8], budget: &mut usize, mut trace: Option<&mut Vec<Point>>) -> Option<(u32, usize)> {
    let mut partie = game.clone();
    if let Some(points) = &mut trace {
        points.clear();
    }
    for (i, &geste) in gestes.iter().enumerate() {
        if *budget == 0 || partie.status != Status::Playing || geste > STAY {
            return None;
        }
        if let Some(points) = &mut trace {
            points.push(Point {
                partie: partie.clone(),
                bouton: button,
                case: partie.player()?,
                pas: partie.steps.checked_sub(game.steps)?,
                peaux: partie.remaining,
                retour: demi_tour(&partie),
            });
        }
        let geste = if partie.remaining == 0 { STAY } else { geste };
        let direction = DIRECTIONS.get(usize::from(geste)).copied();
        *budget -= 1;
        play(&mut partie, &mut button, direction);
        match partie.status {
            Status::Cleared => return Some((partie.steps.checked_sub(game.steps)?, i + 1)),
            Status::Caught => return None,
            Status::Playing if partie.threatened() => return None,
            Status::Playing => {}
        }
    }
    None
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Essai {
    gain: Reverse<u32>,
    largeur: usize,
    debut: usize,
    trajet: Vec<u8>,
}

/// Raccorder deux points par un trajet horizontal puis vertical, ou l’inverse.
/// Une boucle se réduit à un trajet vide. En poursuite, commencer par le demi-tour
/// et chercher une jonction proche de la nouvelle case, même plus loin dans le temps.
fn raccourcis(game: &Game, gestes: &[u8], trace: &[Point], poursuite: bool) -> Vec<Essai> {
    let mut essais = Vec::new();
    for (i, a) in trace.iter().enumerate() {
        let (origine, retour, limite) = if poursuite {
            let Some(d) = a.retour.filter(|&d| d != gestes[i]) else { continue };
            (step(a.case, usize::from(d)).unwrap(), Some(d), 49)
        } else {
            (a.case, None, 30)
        };
        let (x, y) = coords(origine);
        for (j, b) in trace.iter().enumerate().skip(i + 1).take(limite) {
            let (u, v) = coords(b.case);
            let dx = x.abs_diff(u) as usize;
            let dy = y.abs_diff(v) as usize;
            let distance = dx + dy;
            let longueur = distance + usize::from(poursuite);
            let pas = (b.pas - a.pas) as usize;
            if longueur >= j - i || (pas <= longueur && longueur != 0) || (poursuite && distance > 6) {
                continue;
            }
            let horizontal = u8::from(x < u);
            let vertical = 2 + u8::from(y < v);
            for d_abord_x in [true, false] {
                if !d_abord_x && (dx == 0 || dy == 0) {
                    continue;
                }
                let mut trajet = Vec::with_capacity(longueur);
                trajet.extend(retour);
                let mut case = origine;
                let mut peaux = a.peaux - b.peaux;
                for k in 0..distance {
                    let axe_x = if d_abord_x { k < dx } else { k >= dy };
                    let d = if axe_x { horizontal } else { vertical };
                    case = step(case, usize::from(d)).unwrap();
                    if game.cells[case].tile == 3 {
                        break;
                    }
                    if !poursuite && peaux > 0 && trace[i..=j].windows(2).any(|p| p[0].peaux > p[1].peaux && p[1].case == case) {
                        peaux -= 1;
                    }
                    trajet.push(d);
                }
                if trajet.len() != longueur || (!poursuite && peaux > 0) {
                    continue;
                }
                // Éviter de proposer la même suppression depuis plusieurs fenêtres.
                let (mut debut, mut fin) = (i, j);
                if !poursuite {
                    while trajet.last() == Some(&gestes[fin - 1]) {
                        fin -= 1;
                        trajet.pop();
                    }
                    let commun = trajet.iter().zip(&gestes[debut..]).take_while(|(a, b)| a == b).count();
                    trajet.drain(..commun);
                    debut += commun;
                }
                let gain = (trace[fin].pas - trace[debut].pas).saturating_sub(trajet.len() as u32);
                essais.push(Essai { gain: Reverse(gain), largeur: fin - debut, debut, trajet });
            }
        }
    }
    essais.sort_unstable();
    essais.dedup();
    essais
}

/// Deux tiers du budget au plus pour les demi-tours. Les boucles, attentes et détours
/// ordinaires reçoivent le solde. Reprendre au premier geste modifié conserve exactement
/// les tirages, les portes et les monstres du préfixe commun. À chaque amélioration,
/// refaire la trace complète avant d'essayer les raccourcis du trajet suivant.
pub(super) fn ameliorer(game: &Game, button: bool, victoire: &mut Vec<u8>, mut budget: usize) {
    if budget <= victoire.len() || victoire.last() != Some(&STAY) || victoire.iter().any(|&g| g > STAY) {
        return;
    }
    let mut trace = Vec::with_capacity(victoire.len());
    let Some(mut score) = rejouer(game, button, victoire, &mut budget, Some(&mut trace)) else { return };
    if score.1 != victoire.len() {
        return;
    }
    let mut variante = Vec::with_capacity(victoire.len());
    for poursuite in [true, false] {
        let mut reserve = if poursuite { budget / 3 } else { 0 };
        let mut reste = budget - reserve;
        while reste > 0 {
            let mut mieux = None;
            'essais: for essai in raccourcis(game, victoire, &trace, poursuite) {
                let i = essai.debut;
                let j = i + essai.largeur;
                let marge = essai.largeur - essai.trajet.len();
                let attentes: &[(usize, usize)] =
                    if poursuite { &[(0, 0), (1, 0), (2, 0), (3, 0)] } else { &[(0, 0), (marge, 0), (1, 0), (0, marge), (2, 0), (0, 1)] };
                for (k, &(avant, apres)) in attentes.iter().enumerate() {
                    if avant + apres > marge
                        || (avant + apres == marge && essai.gain.0 == 0)
                        || (apres > 0 && essai.trajet.is_empty())
                        || attentes[..k].contains(&(avant, apres))
                    {
                        continue;
                    }
                    // En poursuite, laisser passer le monstre après le pas en sens inverse.
                    let coupe = usize::from(poursuite);
                    variante.clear();
                    variante.extend_from_slice(&essai.trajet[..coupe]);
                    variante.resize(variante.len() + avant, STAY);
                    variante.extend_from_slice(&essai.trajet[coupe..]);
                    variante.resize(variante.len() + apres, STAY);
                    variante.extend_from_slice(&victoire[j..]);
                    if variante == victoire[i..] {
                        continue;
                    }
                    let point = &trace[i];
                    if let Some((pas, tours)) = rejouer(&point.partie, point.bouton, &variante, &mut reste, None)
                        && (point.pas + pas, i + tours) < score
                    {
                        let mut trajet = victoire[..i].to_vec();
                        trajet.extend_from_slice(&variante[..tours - 1]);
                        trajet.push(STAY);
                        score = (point.pas + pas, i + tours);
                        mieux = Some(trajet);
                        if !poursuite {
                            break 'essais;
                        }
                    }
                    if reste == 0 {
                        break 'essais;
                    }
                }
            }
            let Some(gestes) = mieux else { break };
            reste += reserve;
            reserve = 0;
            // Le suffixe a déjà été validé. S'il ne reste pas de quoi refaire la
            // trace, conserver la victoire et arrêter les essais.
            if reste < gestes.len() {
                *victoire = gestes;
                return;
            }
            if rejouer(game, button, &gestes, &mut reste, Some(&mut trace)) != Some(score) {
                return;
            }
            *victoire = gestes;
            if poursuite {
                break;
            }
        }
        budget = reserve + reste;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CELLS, Direction, position};

    fn terrain(cases: &[(i32, i32, u8)]) -> Game {
        let mut plateau = [3; CELLS];
        for &(x, y, tuile) in cases {
            plateau[position(x, y).unwrap()] = tuile;
        }
        Game::from_tiles(1, &plateau)
    }

    #[test]
    fn le_demi_tour_est_un_candidat_meme_si_la_fuite_est_impossible() {
        for tuile in [7, 10] {
            let mut partie = terrain(&[(1, 1, tuile), (2, 1, 26), (3, 1, 1), (4, 1, 4)]);
            let p = partie.player().unwrap();
            let m = position(1, 1).unwrap();
            partie.cells[p].facing = Some(Direction::Right);
            partie.cells[m].facing = Some(Direction::Left);
            assert_eq!(demi_tour(&partie), None);
            partie.cells[m].facing = Some(Direction::Right);
            assert_eq!(demi_tour(&partie), Some(0));
            let mut budget = 3;
            assert_eq!(rejouer(&partie, false, &[0, 1, STAY], &mut budget, None), None);
            assert_eq!(budget, 2);
        }
    }

    #[test]
    fn meme_la_derniere_peau_ne_sauve_pas_berti_au_contact() {
        let partie = terrain(&[(1, 1, 1), (2, 1, 4), (3, 1, 10)]);
        let mut budget = 2;
        assert_eq!(rejouer(&partie, true, &[1, STAY], &mut budget, None), None);
    }

    #[test]
    fn le_budget_inclut_la_validation_de_la_victoire() {
        let partie = terrain(&[(1, 1, 1), (2, 1, 4), (1, 2, 0), (2, 2, 0)]);
        let mut trajet = vec![3, 1, 2, STAY];
        ameliorer(&partie, true, &mut trajet, 5);
        assert_eq!(trajet, [3, 1, 2, STAY]);
        ameliorer(&partie, true, &mut trajet, 6);
        assert_eq!(trajet, [1, STAY]);
    }

    #[test]
    fn les_pas_d_une_partie_commencee_ne_sont_pas_comptes_deux_fois() {
        let mut partie = terrain(&[(0, 1, 1), (1, 1, 0), (2, 1, 4), (1, 2, 0), (2, 2, 0)]);
        let mut bouton = true;
        play(&mut partie, &mut bouton, Some(Direction::Right));
        assert_eq!(partie.steps, 1);
        let mut trajet = vec![3, 1, 2, STAY];
        let mut budget = 20;
        assert_eq!(rejouer(&partie, bouton, &trajet, &mut budget, None), Some((3, 4)));
        ameliorer(&partie, bouton, &mut trajet, 30);
        assert_eq!(rejouer(&partie, bouton, &trajet, &mut budget, None), Some((1, 2)));
        assert_eq!(partie.steps, 1);
    }

    #[test]
    fn aucun_raccourci_sur_un_parcours_invalide_ou_incomplet() {
        let partie = terrain(&[(1, 1, 1), (2, 1, 4)]);
        for original in [vec![5, 1, STAY], vec![1], vec![1, STAY, STAY], vec![STAY]] {
            let mut trajet = original.clone();
            ameliorer(&partie, false, &mut trajet, 30);
            assert_eq!(trajet, original);
        }
    }

    #[test]
    fn le_demi_tour_de_l_etage_21_permet_de_raccourcir_la_victoire() {
        // Étage 21, graine d’indice 3 du protocole de mesure. Le violet poursuit Berti.
        let mut partie = Game::new(21).unwrap();
        partie.set_seed(0xdaa6_6d40);
        let original =
            b"RUUUULLLLRRRRRRRRRL..RD..R.R.............LLULLLLLLL.LLDDDD.UUUURRRRDDDDLLDDLLLLLLUUUUUURRDDDDUUUULLDDDDDDRRRRRRUURRUUUURRRRRR.";
        let mut trajet: Vec<_> = original.iter().map(|g| small(b"LRUD.".iter().position(|d| d == g).unwrap())).collect();
        let mut budget = 300;
        let mut trace = Vec::new();
        assert_eq!(rejouer(&partie, false, &trajet, &mut budget, Some(&mut trace)), Some((105, 126)));
        assert_eq!(trace[17].retour, Some(0));
        ameliorer(&partie, false, &mut trajet, 32_000);
        assert_eq!(trajet.last(), Some(&STAY));
        let (pas, tours) = rejouer(&partie, false, &trajet, &mut budget, None).unwrap();
        assert!(pas <= 47 && tours <= 126, "{pas} pas, {tours} tours");
        assert_eq!(tours, trajet.len());
    }
}
