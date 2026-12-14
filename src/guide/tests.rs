use super::*;

fn letter(d: Direction) -> char {
    match d {
        Direction::Left => 'L',
        Direction::Right => 'R',
        Direction::Up => 'U',
        Direction::Down => 'D',
    }
}
/// Plateau de murs où seules les cases données sont ouvertes.
fn carve(cells: &[(i32, i32, u8)]) -> Game {
    let mut tiles = [3; CELLS];
    for &(x, y, tile) in cells {
        tiles[crate::position(x, y).unwrap()] = tile;
    }
    Game::from_tiles(1, &tiles)
}
fn at(x: i32, y: i32) -> usize {
    crate::position(x, y).unwrap()
}
/// Joue les conseils comme l’interface, impulsions comprises, jusqu’à l’arrivée, la fin
/// de la partie, un refus ou `limit` tours. Renvoie les pas joués et le dernier conseil.
fn walk(game: &mut Game, guide: &mut Guide, target: usize, limit: usize) -> (String, Advice) {
    let mut steps = String::new();
    let mut button = false;
    let mut advice = Advice::Wait;
    for _ in 0..limit {
        advice = guide.advise(game, button, target);
        let input = match advice {
            Advice::Step(d) => {
                steps.push(letter(d));
                Some(d)
            }
            Advice::Wait => None,
            _ => return (steps, advice),
        };
        play(game, &mut button, input);
        if game.status != Status::Playing {
            break;
        }
    }
    (steps, advice)
}
/// Planificateur sans limite de temps : les tests ne dépendent pas de la machine.
fn patient() -> Guide {
    let mut guide = Guide::new();
    guide.set_unhurried(true);
    guide
}
fn first_peel(game: &Game) -> usize {
    game.cells.iter().position(|c| c.tile == 4).unwrap()
}

#[test]
fn les_destinations_en_double_conservent_le_budget_et_les_choix() {
    // Dans un carré de quatre cases, chaque position offre deux pas et l’attente.
    // Il y a 1, 3 et 4 départs aux trois premiers tours. La peau est hors du carré.
    let game = carve(&[(1, 1, 1), (2, 1, 0), (1, 2, 0), (2, 2, 0), (4, 4, 4)]);
    let start = at(1, 1);
    let mut guide = patient();
    let work = (1 + 3 + 4) * 3 * PLAY_WORK;
    let (end, reach) = guide.explore(&game, false, start, None, 3, false);
    assert_eq!(end.depth, 3);
    assert_eq!(reach.unwrap().cell, start);
    assert_eq!(guide.solver.clock.work, work);
    let best = guide.course_to(&game, false, end, CELLS, false).unwrap();
    // À distance égale, la recherche principale préfère le moins de pas.
    assert_eq!(best.inputs, [None; 3]);
    let before = guide.solver.clock.work;
    let first = guide.endure(&game, false, start, CELLS, false, 3).unwrap();
    // La recherche de survie garde le premier chemin viable, pas avant attente.
    assert_eq!(first.inputs, [Some(Direction::Right), Some(Direction::Left), None]);
    assert_eq!(guide.solver.clock.work - before, work + 3 * PLAY_WORK);
}

#[test]
fn la_derniere_peau_termine_la_marche_meme_hors_du_chemin() {
    // Le clic demande la case de droite, à un pas et sans marge. La case de
    // gauche gagne immédiatement et doit être examinée avant le filtre de distance.
    let game = carve(&[(1, 1, 4), (2, 1, 1), (3, 1, 0)]);
    let (start, target) = (at(2, 1), at(3, 1));
    let mut guide = patient();
    assert!(guide.reachable(&game, target));
    guide.prepare_legs();
    let (end, _) = guide.explore(&game, false, start, Some(target), 0, true);
    let course = guide.course_to(&game, false, end, target, true).unwrap();
    assert!(course.complete);
    assert_eq!(course.inputs, [Some(Direction::Left)]);
}

#[test]
fn le_premier_etage_se_termine_d_un_seul_clic_sur_la_peau() {
    let mut game = Game::new(1).unwrap();
    let peel = first_peel(&game);
    let (steps, _) = walk(&mut game, &mut patient(), peel, 200);
    assert_eq!(game.remaining, 0, "{steps}");
    game.tick(None);
    assert_eq!(game.status, Status::Cleared);
    // Le parcours de référence du moteur compte 54 pas.
    assert!(game.steps <= 60, "{} pas : {steps}", game.steps);
}

#[test]
fn une_poussee_qui_condamnerait_une_peau_est_refusee() {
    // Couloir sans issue : le bloc poussé viendrait buter contre la peau et la murer.
    let game = carve(&[(1, 1, 1), (2, 1, 5), (3, 1, 0), (4, 1, 4)]);
    let mut guide = patient();
    assert!(!guide.reachable(&game, at(4, 1)));
    assert_eq!(guide.advise(&game, false, at(3, 1)), Advice::Unreachable);
    // La case voisine reste accessible sans rien pousser.
    let open = carve(&[(1, 1, 1), (1, 2, 0), (2, 1, 5), (3, 1, 0), (4, 1, 4)]);
    assert_eq!(guide.advise(&open, false, at(1, 2)), Advice::Step(Direction::Down));
}

#[test]
fn berti_pousse_un_bloc_quand_l_etage_reste_soluble() {
    // Le bloc doit avancer de deux cases pour dégager la niche de la peau.
    let mut game = carve(&[(1, 1, 1), (2, 1, 5), (3, 1, 0), (4, 1, 0), (3, 2, 4)]);
    let (steps, _) = walk(&mut game, &mut patient(), at(3, 2), 20);
    assert_eq!(steps, "RRD");
    assert_eq!(game.remaining, 0);
    // Un bloc lourd derrière un autre bloc ne se pousse pas : pas de chemin.
    let stuck = carve(&[(1, 1, 1), (2, 1, 6), (3, 1, 5), (4, 1, 0), (5, 1, 4)]);
    assert!(!patient().reachable(&stuck, at(5, 1)));
}

/// Berti en (2, 4) sous un bloc (2, 3) qui coiffe une niche (2, 2)-(2, 1). Le chemin le
/// plus court vers (4, 3) pousse le bloc au fond de la niche, d’où il ne ressortira plus.
/// Le détour par le bas compte neuf pas.
fn niche(peel_in_niche: bool) -> Game {
    let mut cells = vec![(2, 1, if peel_in_niche { 4 } else { 0 }), (2, 2, 0), (2, 3, 5), (2, 4, 1), (6, 4, 0)];
    cells.extend((3..=6).map(|x| (x, 3, 0)));
    cells.extend((1..=6).map(|x| (x, 5, if x == 1 { 4 } else { 0 })));
    carve(&cells)
}

#[test]
fn une_poussee_definitive_n_est_permise_que_si_l_etage_reste_soluble() {
    // Une peau au fond de la niche : la pousser y condamnerait la peau. Berti fait le tour.
    let mut game = niche(true);
    let (steps, _) = walk(&mut game, &mut patient(), at(4, 3), 30);
    assert_eq!(steps, "DRRRRUULL");
    assert_eq!(game.cells[at(2, 3)].tile, 5, "le bloc n’a pas bougé");
    // Niche vide : la poussée ne se défait pas, mais l’étage reste soluble. Elle passe.
    let mut game = niche(false);
    let (steps, _) = walk(&mut game, &mut patient(), at(4, 3), 30);
    assert_eq!(steps, "URR");
    assert_eq!(game.cells[at(2, 2)].tile, 5);
}

#[test]
fn un_bloc_deplace_par_un_monstre_fait_verifier_le_plan_sans_tout_recalculer() {
    // Le couloir du haut demande deux poussées. Dans une poche à part, un monstre violet
    // pourrait déplacer une autre caisse.
    let game = carve(&[(1, 1, 1), (2, 1, 5), (3, 1, 0), (4, 1, 0), (3, 2, 4), (1, 3, 0), (2, 3, 5), (3, 3, 0)]);
    let mut guide = patient();
    let (start, peel) = (at(1, 1), at(3, 2));
    assert!(guide.reachable(&game, peel));
    let pushes = |guide: &Guide| guide.plan.as_ref().map(|p| p.steps.iter().filter(|s| s.changes).count());
    assert_eq!(pushes(&guide), Some(2));
    // Caisse déplacée loin du chemin : les deux poussées se vérifient sur le plateau réel.
    let mut moved = board_of(&game);
    (moved[at(2, 3)], moved[at(3, 3)]) = (0, 5);
    assert!(guide.follow(&moved, start, peel, CLICK_WORK));
    assert_eq!(pushes(&guide), Some(2));
    // Caisse posée là où la première doit aller : le plan ne tient plus.
    let mut blocked = board_of(&game);
    blocked[at(4, 1)] = 5;
    assert!(!guide.follow(&blocked, start, peel, CLICK_WORK));
    assert!(guide.plan.is_none());
}

#[test]
fn berti_contourne_un_bloc_quand_le_detour_est_court() {
    // Deux chemins vers la peau : tout droit en poussant le bloc, ou par la rangée du dessous.
    let mut game = carve(&[
        (1, 1, 1), (2, 1, 5), (3, 1, 0), (4, 1, 0), (5, 1, 4),
        (1, 2, 0), (2, 2, 0), (3, 2, 0), (4, 2, 0), (5, 2, 0),
    ]);
    let (steps, _) = walk(&mut game, &mut patient(), at(5, 1), 20);
    assert_eq!(steps.len(), 6, "{steps}");
    assert_eq!(game.cells[at(2, 1)].tile, 5, "le bloc n’a pas bougé : {steps}");
}

#[test]
fn berti_va_chercher_la_cle_avant_de_franchir_la_porte() {
    let mut game = carve(&[(1, 1, 1), (1, 2, 0), (1, 3, 13), (2, 1, 0), (3, 1, 19), (4, 1, 0), (5, 1, 4)]);
    let (steps, _) = walk(&mut game, &mut patient(), at(5, 1), 40);
    assert_eq!(steps, "DDUURRRR");
    assert_eq!(game.remaining, 0);
    // Sans la clé, la porte ferme le passage pour de bon.
    let locked = carve(&[(1, 1, 1), (2, 1, 0), (3, 1, 19), (4, 1, 0), (5, 1, 4)]);
    assert!(!patient().reachable(&locked, at(5, 1)));
}

#[test]
fn berti_ne_ramasse_pas_une_cle_qui_libererait_un_monstre() {
    // La clé a, sur le chemin direct, ouvrirait la porte (2, 3) derrière laquelle attend un
    // monstre vert : Berti fait le tour par la rangée 2 et la laisse en place.
    let mut game = carve(&[(1, 1, 1), (2, 1, 13), (3, 1, 0), (4, 1, 4), (1, 2, 0), (2, 2, 0), (3, 2, 0), (2, 3, 19), (2, 4, 10), (2, 5, 0)]);
    let (steps, _) = walk(&mut game, &mut patient(), at(4, 1), 20);
    assert_eq!(steps, "DRRUR");
    assert_eq!(game.cells[at(2, 1)].tile, 13);
    // Sans autre chemin, la clé reste indispensable : Berti la ramasse.
    let mut narrow = carve(&[(1, 1, 1), (2, 1, 13), (3, 1, 0), (4, 1, 4), (2, 2, 0), (2, 3, 19), (2, 4, 10), (2, 5, 0)]);
    let (steps, _) = walk(&mut narrow, &mut patient(), at(4, 1), 20);
    assert_eq!(steps, "RRR");
}

#[test]
fn a_l_etage_7_berti_laisse_fermees_les_salles_des_monstres() {
    // Les clés b et d ouvrent les salles des deux monstres violets : aucun chemin vers une
    // peau ne les ramasse.
    let game = Game::new(7).unwrap();
    // Sans optimisation, une seule peau : le solveur y est lent.
    let peels: &[usize] = if cfg!(debug_assertions) { &[at(10, 0)] } else { &[at(10, 0), at(10, 12)] };
    for &peel in peels {
        let mut guide = patient();
        assert!(guide.reachable(&game, peel));
        let plan = guide.plan.as_ref().unwrap();
        for s in plan.steps.iter().filter(|s| s.changes) {
            let to = step(usize::from(s.from), usize::from(s.dir)).unwrap();
            assert!(to != at(7, 3) && to != at(7, 9), "clé ramassée en {:?}", coords(to));
        }
    }
}

#[test]
fn une_solution_connue_se_suit_en_ramassant_les_peaux_qu_elle_suppose() {
    // Étage 11 : la peau (7, 3) ne s’atteint qu’en suivant presque toute la solution
    // embarquée, qui ramasse en chemin des peaux que ses poussées muront ensuite.
    let game = Game::new(11).unwrap();
    let mut guide = patient();
    assert!(guide.reachable(&game, at(7, 3)));
}

#[test]
#[cfg_attr(debug_assertions, ignore = "long sans optimisation")]
fn une_solution_connue_se_suit_en_ramassant_les_peaux_qu_elle_va_murer() {
    // Étage 29 : soixante peaux. La dernière salle ne s’atteint qu’au bout de la solution
    // embarquée, qui ramasse chaque peau à portée avant de la murer ou d’y pousser un bloc.
    // Berti fait le tour de ces peaux avant la poussée, au lieu d’essayer chaque façon de
    // les ramasser : la recherche reste loin de ses limites.
    let game = Game::new(29).unwrap();
    let mut guide = patient();
    assert!(guide.reachable(&game, at(16, 10)));
    assert!(guide.used < MAX_BOARDS / 2 && guide.nodes.len() < MAX_NODES / 2, "{} plateaux, {} nœuds", guide.used, guide.nodes.len());
}

#[test]
#[cfg_attr(debug_assertions, ignore = "long sans optimisation")]
fn une_peau_ramassee_en_passant_avant_son_tour_ne_retient_pas_berti() {
    // Étage 29, sans monstre : le plan d’un long trajet prévoit de ramasser une peau que
    // Berti a déjà ramassée en passant. L’étape est franchie, il ne revient pas la chercher.
    assert_eq!(harness(29, 0, 2500), Status::Cleared);
}

/// Couloir (1..=8, 6), Berti en (2, 6). Un monstre vert est enfermé en (4, 5), au-dessus
/// de la peau (4, 6) : quiconque ramasse cette peau est pris. Avec `detour`, une boucle
/// par la rangée 8 relie (2, 6) à (8, 6) sans passer devant le monstre.
fn guarded_corridor(detour: bool) -> Game {
    let mut cells = vec![(2, 6, 1), (4, 5, 10), (4, 6, 4), (8, 6, 4)];
    cells.extend([1, 3, 5, 6, 7].map(|x| (x, 6, 0)));
    if detour {
        cells.extend([(2, 7, 0), (8, 7, 0)]);
        cells.extend((2..=8).map(|x| (x, 8, 0)));
    }
    carve(&cells)
}

#[test]
fn berti_fait_le_tour_d_un_passage_garde() {
    let mut game = guarded_corridor(true);
    let mut guide = patient();
    let (steps, advice) = walk(&mut game, &mut guide, at(8, 6), 60);
    assert_eq!(game.status, Status::Playing, "{steps}");
    assert_eq!(game.player(), Some(at(8, 6)), "{steps} {advice:?}");
    assert_eq!(steps, "DDRRRRRRUU");
    assert_eq!(game.cells[at(4, 6)].tile, 4, "la peau gardée reste en place");
}

#[test]
fn berti_renonce_a_un_passage_garde_sans_detour() {
    let mut game = guarded_corridor(false);
    let mut guide = patient();
    let (steps, advice) = walk(&mut game, &mut guide, at(8, 6), 200);
    // Berti s’arrête devant la peau gardée, n’est jamais pris, puis renonce en le signalant.
    assert_eq!(advice, Advice::Guarded, "{steps}");
    assert_eq!(game.status, Status::Playing);
    assert_eq!(game.player(), Some(at(3, 6)));
    assert!(steps.starts_with('R'));
}

#[test]
fn berti_attend_le_bon_moment_pour_croiser_un_monstre() {
    // Couloir horizontal (1..=11, 6) croisé en (6, 6) par un couloir vertical (6, 1..=11)
    // où circule un monstre vert. Berti doit passer le carrefour entre deux passages.
    let mut arrived = 0;
    for seed in 0..12u32 {
        let mut cells = vec![(1, 6, 1), (11, 6, 4), (6, 1, 10)];
        cells.extend((2..=10).map(|x| (x, 6, 0)));
        cells.extend((2..=11).filter(|&y| y != 6).map(|y| (6, y, 0)));
        let mut game = carve(&cells);
        game.set_seed(seed.wrapping_mul(0x9e37_79b9));
        let (steps, advice) = walk(&mut game, &mut patient(), at(11, 6), 300);
        assert_ne!(game.status, Status::Caught, "graine {seed} : {steps} {advice:?}");
        arrived += usize::from(game.status == Status::Cleared || game.remaining == 0);
    }
    assert!(arrived >= 11, "{arrived} arrivées sur 12");
}

#[test]
fn berti_a_l_arret_s_ecarte_d_un_monstre_qui_approche() {
    // Boucle de 4 × 3 cases ; un monstre violet en fait le tour, Berti l’attend sur son trajet.
    let mut cells = Vec::new();
    for x in 2..=6 {
        for y in 2..=5 {
            if x == 2 || x == 6 || y == 2 || y == 5 {
                cells.push((x, y, 0));
            }
        }
    }
    cells.retain(|&(x, y, _)| (x, y) != (6, 4) && (x, y) != (2, 3));
    cells.extend([(6, 4, 1), (2, 3, 7), (9, 9, 4)]);
    let mut game = carve(&cells);
    let mut guide = patient();
    let mut button = false;
    let mut moved = 0;
    for _ in 0..80 {
        let input = guide.guard(&game, button);
        moved += usize::from(input.is_some());
        play(&mut game, &mut button, input);
        assert_eq!(game.status, Status::Playing);
    }
    assert!(moved > 0, "le monstre n’a jamais menacé Berti");
}

#[test]
fn berti_n_est_jamais_pris_en_suivant_ses_conseils() {
    // Un joueur sommaire vise toujours la peau la plus proche, sur les étages à monstres.
    let (mut advices, mut captures, mut cleared) = (0, 0, 0);
    // Sans optimisation, le solveur est trop lent pour les étages chargés de blocs.
    let levels: &[u8] = if cfg!(debug_assertions) { &[2, 17, 22, 41] } else { &[2, 8, 17, 20, 27, 30, 41, 48] };
    for &level in levels {
        let mut game = Game::new(level).unwrap();
        game.set_seed(u32::from(level) * 31 + 7);
        let mut guide = patient();
        let mut button = false;
        let mut refused = [0usize; CELLS];
        for turn in 0..400 {
            let player = game.player().unwrap();
            let goal = (0..CELLS)
                .filter(|&i| game.cells[i].tile == 4 && refused[i] <= turn)
                .min_by_key(|&i| manhattan(player, i));
            let advice = goal.map_or(Advice::Wait, |goal| guide.advise(&game, button, goal));
            advices += 1;
            // Comme dans l’interface : sans case demandée, la garde veille.
            let input = match advice {
                Advice::Step(d) => Some(d),
                Advice::Unreachable | Advice::Guarded => {
                    refused[goal.unwrap()] = turn + 60;
                    guide.guard(&game, button)
                }
                _ if goal.is_none() => guide.guard(&game, button),
                _ => None,
            };
            play(&mut game, &mut button, input);
            if game.status == Status::Caught {
                captures += 1;
            }
            if game.status == Status::Cleared {
                cleared += 1;
            }
            if game.status != Status::Playing {
                break;
            }
        }
    }
    assert!(advices > 60, "{advices} conseils");
    assert_eq!(captures, 0, "{captures} captures, {cleared} étages finis");
    assert!(cleared * 4 >= levels.len() * 3, "{cleared} étages finis sur {}", levels.len());
}



/// Joue `turns` tours comme le joueur de la mesure : la peau ou la clé la plus proche,
/// d’abord vérifiée comme un clic, la garde quand aucune case n’est demandée.
fn harness(level: u8, seed: u32, turns: usize) -> Status {
    let mut game = Game::new(level).unwrap();
    game.set_seed(seed.wrapping_mul(0x9e37_79b9).wrapping_add(u32::from(level)));
    let mut guide = patient();
    let mut button = false;
    let mut target: Option<usize> = None;
    let mut refused = [0usize; CELLS];
    for turn in 0..turns {
        if game.status != Status::Playing {
            break;
        }
        let player = game.player().unwrap();
        if target.is_some_and(|t| !matches!(game.cells[t].tile, 4 | 13..=18)) {
            target = None;
        }
        let mut input = None;
        let mut decided = false;
        for _ in 0..6 {
            if target.is_none() {
                target = (0..CELLS).filter(|&i| matches!(game.cells[i].tile, 4 | 13..=18) && refused[i] <= turn).min_by_key(|&i| manhattan(player, i));
                if let Some(goal) = target.filter(|&goal| !guide.reachable(&game, goal)) {
                    refused[goal] = turn + 40;
                    target = None;
                    continue;
                }
            }
            let Some(goal) = target else { break };
            match guide.advise(&game, button, goal) {
                Advice::Step(d) => {
                    input = Some(d);
                    decided = true;
                    break;
                }
                Advice::Wait => {
                    decided = true;
                    break;
                }
                Advice::Arrived => target = None,
                Advice::Unreachable | Advice::Guarded => {
                    refused[goal] = turn + 40;
                    target = None;
                }
            }
        }
        if !decided {
            input = guide.guard(&game, button);
        }
        play(&mut game, &mut button, input);
    }
    game.status
}

/// Étage 28 : arrivé dans une colonne étroite, Berti y attendait la peau suivante et des
/// monstres venaient l’y prendre. La vérification de l’arrivée avait pourtant trouvé de
/// quoi tenir, en allant et venant : c’est cette marche que Berti suit désormais.
#[test]
fn berti_tient_la_survie_promise_a_son_arrivee() {
    assert_ne!(harness(28, 4, 400), Status::Caught);
}

/// Étude : coût d’un clic sur une case, sans limite de temps. `ETAGE`, `X`, `Y`.
#[test]
#[ignore]
fn etude_clic() {
    let level: u8 = std::env::var("ETAGE").ok().and_then(|v| v.parse().ok()).unwrap_or(7);
    let x: i32 = std::env::var("X").ok().and_then(|v| v.parse().ok()).unwrap_or(10);
    let y: i32 = std::env::var("Y").ok().and_then(|v| v.parse().ok()).unwrap_or(12);
    let game = Game::new(level).unwrap();
    let mut guide = patient();
    let clock = std::time::Instant::now();
    let ok = guide.reachable(&game, at(x, y));
    println!("atteignable {ok} en {:?} : plateaux {} nœuds {} verdicts {} (refus {}) certificat {} difficiles {} solveur {}", clock.elapsed(), guide.used, guide.nodes.len(), guide.verdicts.len(), guide.verdicts.values().filter(|v| v.is_none()).count(), guide.certificate.len(), guide.hard.len(), guide.solve_spent);
    println!("temps {:?}", guide.spent);
    if let Some(plan) = &guide.plan {
        let changes: Vec<_> = plan.steps.iter().filter(|s| s.changes).map(|s| (coords(usize::from(s.from)), s.dir)).collect();
        println!("plan : {} pas, changements {changes:?}", plan.steps.len());
    }
    let certificate: Vec<_> = guide.certificate.iter().map(|p| (coords(usize::from(p.from)), p.dir)).collect();
    println!("certificat : {certificate:?}");
}

/// Étude : solution de départ d’un étage, en évitant les clés dangereuses ou non. `ETAGE`, `BUDGET`.
#[test]
#[ignore]
fn etude_solution_de_depart() {
    let level: u8 = std::env::var("ETAGE").ok().and_then(|v| v.parse().ok()).unwrap_or(7);
    let budget: usize = std::env::var("BUDGET").ok().and_then(|v| v.parse().ok()).unwrap_or(12_000);
    let game = Game::new(level).unwrap();
    let mut guide = patient();
    guide.assess(&game);
    let tiles = board_of(&game);
    let start = game.player().unwrap();
    let danger: Vec<_> = (0..CELLS).filter(|&i| guide.danger[i]).map(coords).collect();
    println!("clés dangereuses {danger:?}");
    for avoid in [true, false] {
        let mut solver = Solver::new();
        if avoid {
            solver.set_avoid(&guide.danger);
        }
        for (name, dig) in [("largeur", false), ("creuser", true)] {
            let clock = std::time::Instant::now();
            let verdict = solver.search_with(&tiles, start, budget, dig);
            println!("éviter {avoid} {name} : {verdict:?} en {} poussées, {} états, {:?}", solver.solution().len(), solver.explored, clock.elapsed());
        }
        let clock = std::time::Instant::now();
        let verdict = solver.check(&tiles, start, budget);
        println!("éviter {avoid} portefeuille : {verdict:?} en {} poussées, {} états, {:?}", solver.solution().len(), solver.explored, clock.elapsed());
    }
}

/// Étude : une partie du joueur de la mesure, tour par tour. `ETAGE`, `GRAINE`, `TOURS`.
#[test]
#[ignore]
fn etude_partie() {
    let level: u8 = std::env::var("ETAGE").ok().and_then(|v| v.parse().ok()).unwrap_or(16);
    let seed: u32 = std::env::var("GRAINE").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let turns: usize = std::env::var("TOURS").ok().and_then(|v| v.parse().ok()).unwrap_or(100);
    let mut game = Game::new(level).unwrap();
    game.set_seed(seed.wrapping_mul(0x9e37_79b9).wrapping_add(u32::from(level)));
    let mut guide = if std::env::var("PRESSE").is_ok() { Guide::new() } else { patient() };
    let mut button = false;
    let mut target: Option<usize> = None;
    let mut refused = [0usize; CELLS];
    for turn in 0..turns {
        if game.status != Status::Playing {
            println!("fin : {:?}", game.status);
            break;
        }
        let player = game.player().unwrap();
        if target.is_some_and(|t| game.cells[t].tile != 4) {
            target = None;
        }
        let mut input = None;
        let mut said = String::new();
        for _ in 0..6 {
            if target.is_none() {
                target = (0..CELLS).filter(|&i| game.cells[i].tile == 4 && refused[i] <= turn).min_by_key(|&i| manhattan(player, i));
                if let Some(goal) = target.filter(|&goal| !guide.reachable(&game, goal)) {
                    said.push_str(&format!(" refus {:?}", coords(goal)));
                    refused[goal] = turn + 40;
                    target = None;
                    continue;
                }
                if let (Some(_), Some(plan)) = (target, &guide.plan) {
                    let changes: Vec<_> = plan.steps.iter().filter(|s| s.changes).map(|s| (coords(usize::from(s.from)), s.dir)).collect();
                    said.push_str(&format!(" plan {} pas {changes:?}", plan.steps.len()));
                }
            }
            let Some(goal) = target else { break };
            let advice = guide.advise(&game, button, goal);
            said.push_str(&format!(" {advice:?}"));
            match advice {
                Advice::Step(d) => {
                    input = Some(d);
                    break;
                }
                Advice::Wait => break,
                Advice::Arrived => target = None,
                _ => {
                    refused[goal] = turn + 40;
                    target = None;
                }
            }
        }
        let course = guide.course.as_ref().map(|c| (c.complete, c.inputs.len(), c.next));
        println!("tour {turn} : Berti {:?} cible {:?}{said} marche {course:?} échecs {}", coords(player), target.map(coords), guide.failures);
        if std::env::var("SONDER").ok().and_then(|v| v.parse::<usize>().ok()) == Some(turn) {
            let nearest = (0..CELLS).filter(|&i| game.cells[i].tile == 4).min_by_key(|&i| manhattan(player, i));
            if let Some(goal) = target.or(nearest) {
                let mut probe = patient();
                let ok = probe.reachable(&game, goal);
                let changes: Vec<_> = probe.plan.as_ref().map(|p| p.steps.iter().filter(|s| s.changes).map(|s| (coords(usize::from(s.from)), s.dir)).collect()).unwrap_or_default();
                let advice = probe.advise(&game, button, goal);
                let course = probe.course.as_ref().map(|c| (c.complete, c.inputs.len()));
                println!("  sonde patiente : atteignable {ok}, plan {changes:?}, conseil {advice:?}, marche {course:?}");
                println!("  certificat {} difficiles {} attente {} plateaux {} nœuds {} épuisée {} indécis {}", probe.certificate.len(), probe.hard.len(), probe.root_wait, probe.used, probe.nodes.len(), probe.exhausted, probe.undecided);
                for width in [300, 3000, 20000] {
                    let mut solver = Solver::new();
                    solver.max_states = 20_000_000;
                    let clock = std::time::Instant::now();
                    let verdict = solver.beam(&board_of(&game), player, width, 50_000_000);
                    println!("  faisceau {width} : {verdict:?}, {} poussées, {} états, {:?}", solver.solution().len(), solver.explored, clock.elapsed());
                }
                for y in 0..13 {
                    let line: String = (0..21).map(|x| match game.cells[x * 13 + y].tile {
                        0 => '.', 1 => '@', 3 => '#', 4 => 'p', 5 => 'o', 6 => 'O', 7 => 'V', 10 => 'G', 25 | 26 => ',', _ => '?',
                    }).collect();
                    println!("    {line}");
                }
            }
        }
        play(&mut game, &mut button, input);
    }
}

#[test]
fn un_monstre_vert_emmure_pour_toujours_compte_comme_un_mur() {
    // Étage 34 : chaque monstre vert est enfermé par quatre blocs que des murs empêchent de
    // glisser de côté. Aucun ne peut s’écarter, aucun ne peut entrer à la place du monstre.
    let game = Game::new(34).unwrap();
    let board = board_of(&game);
    let monsters: Vec<usize> = (0..CELLS).filter(|&i| game.cells[i].tile == 10).collect();
    assert_eq!(monsters.len(), 4);
    assert!(monsters.iter().all(|&i| board[i] == 3));
    // Au fond d’un couloir, un monstre derrière une file de deux blocs : poussée vers lui,
    // la file bute ; pour la tirer, il faudrait se tenir à sa place.
    let at = |x, y| crate::position(x, y).unwrap();
    let mut tiles = [3u8; CELLS];
    for x in 1..=8 {
        tiles[at(x, 6)] = 0;
    }
    (tiles[at(1, 6)], tiles[at(2, 6)], tiles[at(3, 6)], tiles[at(6, 6)]) = (10, 5, 5, 1);
    assert_eq!(board_of(&Game::from_tiles(1, &tiles))[at(1, 6)], 3);
    // Le second bloc libre de glisser de côté n’y change rien : le premier reste en place.
    (tiles[at(3, 5)], tiles[at(3, 7)]) = (0, 0);
    assert_eq!(board_of(&Game::from_tiles(1, &tiles))[at(1, 6)], 3);
    // Si le bloc voisin du monstre peut glisser de côté, le monstre sortira peut-être.
    (tiles[at(2, 5)], tiles[at(2, 7)]) = (0, 0);
    assert_eq!(board_of(&Game::from_tiles(1, &tiles))[at(1, 6)], 0);
}

#[test]
fn un_monstre_emmure_en_cours_de_partie_fait_oublier_les_solutions_d_avant() {
    // Le guide a retenu une solution qui passe par la case d’un monstre vert. Berti pousse
    // ensuite un bloc qui emmure ce monstre : la solution, trouvée sans lui, ne vaut plus.
    let at = |x, y| crate::position(x, y).unwrap();
    let mut tiles = [3u8; CELLS];
    for x in 1..=8 {
        tiles[at(x, 6)] = 0;
    }
    (tiles[at(1, 6)], tiles[at(3, 6)], tiles[at(5, 6)], tiles[at(8, 6)]) = (10, 5, 1, 4);
    let mut guide = Guide::new();
    let game = Game::from_tiles(1, &tiles);
    guide.sync_level(&game);
    assert!(guide.sealed.is_empty());
    let board = board_of(&game);
    let start = at(5, 6);
    guide.solver.learn(&board, start, &[]);
    assert!(guide.solver.knows_level());
    // Le bloc poussé contre le monstre l’emmure.
    (tiles[at(3, 6)], tiles[at(2, 6)], tiles[at(5, 6)], tiles[at(4, 6)]) = (0, 5, 0, 1);
    let game = Game::from_tiles(1, &tiles);
    guide.sync_level(&game);
    assert_eq!(guide.sealed, vec![at(1, 6) as u16]);
    assert!(!guide.solver.knows_level());
}

#[test]
#[ignore = "étude"]
fn etude_memoire() {
    use std::mem::size_of;
    let levels: Vec<u8> = std::env::var("ETAGES").ok().map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or(vec![33]);
    println!("Cell {} o, Game {} o, Probe {} o, Board {} o, Node {} o", size_of::<crate::Cell>(), size_of::<Game>(), size_of::<Probe>(), size_of::<Board>(), size_of::<Node>());
    for level in levels {
        let mut game = Game::new(level).unwrap();
        game.set_seed(level.into());
        let mut guide = Guide::new();
        let mut button = false;
        let mut target: Option<usize> = None;
        let mut refused = [0usize; CELLS];
        for turn in 0..2500 {
            if game.status != Status::Playing {
                break;
            }
            let player = game.player().unwrap();
            if target.is_some_and(|t| game.cells[t].tile != 4) {
                target = None;
            }
            let mut input = None;
            let mut decided = false;
            for _ in 0..6 {
                if target.is_none() {
                    target = (0..CELLS).filter(|&i| game.cells[i].tile == 4 && refused[i] <= turn).min_by_key(|&i| manhattan(player, i));
                    if let Some(goal) = target.filter(|&goal| !guide.reachable(&game, goal)) {
                        refused[goal] = turn + 40;
                        target = None;
                        continue;
                    }
                }
                let Some(goal) = target else { break };
                match guide.advise(&game, button, goal) {
                    Advice::Step(d) => {
                        input = Some(d);
                        decided = true;
                        break;
                    }
                    Advice::Wait => {
                        decided = true;
                        break;
                    }
                    Advice::Arrived => target = None,
                    _ => {
                        refused[goal] = turn + 40;
                        target = None;
                    }
                }
            }
            if !decided {
                input = guide.guard(&game, button);
            }
            play(&mut game, &mut button, input);
        }
        let probes: usize = guide.layers.iter().map(|l| l.capacity()).sum();
        let mut parts: Vec<(&str, usize)> = vec![
            ("plateaux", guide.boards.capacity() * size_of::<Board>() + guide.transitions.capacity() * 9),
            ("nœuds", guide.nodes.capacity() * size_of::<Node>()),
            ("parties (couches)", probes * size_of::<Probe>()),
            ("liens", guide.links.iter().map(|l| l.capacity() * size_of::<Link>()).sum()),
            ("cases", guide.slots.capacity() * 4),
            ("survie", guide.spare.iter().map(|v| v.capacity() * size_of::<Game>()).sum::<usize>() + guide.spare_links.iter().map(|l| l.capacity() * size_of::<Link>()).sum::<usize>()),
            ("champs", guide.fields.iter().flatten().count() * CELLS * 2),
            ("verdicts", guide.verdicts.capacity() * 24),
            ("étapes", guide.legs.capacity() * size_of::<Leg>()),
        ];
        parts.extend(guide.solver.memory());
        let total: usize = parts.iter().map(|p| p.1).sum();
        println!("étage {level} : {:?}, total {} Ko", game.status, total / 1024);
        for (name, bytes) in parts {
            if bytes > 64 * 1024 {
                println!("  {name:<18} {:>7} Ko", bytes / 1024);
            }
        }
    }
}

/// Plateaux tirés au hasard, comme pourrait en dessiner un éditeur d’étages : le moteur, le
/// guide et le solveur les jouent sans jamais planter, même sans Berti, avec deux Berti,
/// sans peau ou avec des clés sans porte.
#[test]
fn aucun_plateau_tire_au_hasard_ne_fait_planter() {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % bound.max(1) as u64) as usize
    };
    let directions = [None, Some(Direction::Left), Some(Direction::Right), Some(Direction::Up), Some(Direction::Down)];
    // `PLATEAUX=3000` en tire davantage ; par défaut, la suite de tests reste rapide.
    let boards = std::env::var("PLATEAUX").ok().and_then(|v| v.parse().ok()).unwrap_or(if cfg!(debug_assertions) { 6 } else { 40 });
    for _ in 0..boards {
        let mut tiles = [0u8; CELLS];
        for tile in tiles.iter_mut() {
            *tile = match next(12) {
                0..=4 => 0,
                5 | 6 => 3,
                7 => 4,
                8 => [5, 6][next(2)],
                9 => [2, 7, 10][next(3)],
                _ => 13 + next(12) as u8,
            };
        }
        for _ in 0..next(3) {
            tiles[next(CELLS)] = 1;
        }
        let mut game = Game::from_tiles(1 + next(50) as u8, &tiles);
        game.set_seed(next(1 << 31) as u32);
        let mut guide = Guide::new();
        let mut button = false;
        let target = next(CELLS);
        let _ = guide.reachable(&game, target);
        for _ in 0..120 {
            let input = if next(3) == 0 {
                match guide.advise(&game, button, target) {
                    Advice::Step(d) => Some(d),
                    _ => guide.guard(&game, button),
                }
            } else {
                directions[next(directions.len())]
            };
            play(&mut game, &mut button, input);
            if game.status != Status::Playing {
                break;
            }
        }
        if let Some(berti) = tiles.iter().position(|&t| t == 1) {
            let start = Game::from_tiles(1, &tiles);
            let _ = crate::solveur::Solver::new().check(&board_of(&start), berti, 400);
        }
    }
}
