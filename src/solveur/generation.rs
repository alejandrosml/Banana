//! Uniquement dans les tests de bibliothèque. Générer hors ligne à la racine
//! avec `BANANA_GENERER_SOLVEUR=1 cargo test --offline --locked --release --lib
//! regenerer_le_catalogue -- --ignored --nocapture`. Le jeu ne lit aucune
//! variable d’environnement et ne contient pas le générateur.

use super::*;
use crate::guide::{Advice, Guide, play};
use crate::{Game, LAST_LEVEL, Status, coords};
use std::cell::RefCell;

#[derive(Default)]
struct Capture {
    arcs: Vec<(Position, Vec<Push>)>,
    results: Vec<(Request, Answer)>,
}

// Les autres tests restent indépendants, même quand ils jouent en parallèle.
thread_local! {
    static CAPTURE: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

pub(super) fn active() -> bool {
    CAPTURE.with_borrow(Option::is_some)
}

pub(super) fn learn(pos: Position, pushes: &[Push]) -> Option<u16> {
    CAPTURE.with_borrow_mut(|capture| {
        let arcs = &mut capture.as_mut()?.arcs;
        let id = arcs
            .iter()
            .position(|(p, path)| *p == pos && path == pushes)
            .unwrap_or_else(|| {
                arcs.push((pos, pushes.to_vec()));
                arcs.len() - 1
            });
        Some(u16::try_from(id + 1).unwrap())
    })
}

pub(super) fn record(key: Request, solver: &Solver, verdict: Verdict, work: u64) {
    if work < MIN_WORK {
        return;
    }
    let answer = Answer {
        work,
        explored: u32::try_from(solver.explored).unwrap(),
        timed_out: solver.timed_out,
        dig: solver.dig,
        verdict,
        solution: solver.solution.clone(),
    };
    CAPTURE.with_borrow_mut(|capture| {
        let results = &mut capture.as_mut().unwrap().results;
        if let Some((_, other)) = results.iter().find(|(k, _)| *k == key) {
            assert_eq!(other, &answer);
        } else {
            results.push((key, answer));
        }
    });
}

fn write_position(out: &mut Vec<u8>, pos: Position, ids: &[u16]) {
    out.extend(ids[usize::from(pos.prefix)].to_le_bytes());
    out.extend(pos.berti.to_le_bytes());
    for w in pos.avoid.0 {
        out.extend(w.to_le_bytes());
    }
    out.extend(pos.tiles);
}

fn write_pushes(out: &mut Vec<u8>, path: &[Push]) {
    out.extend(u16::try_from(path.len()).unwrap().to_le_bytes());
    for p in path {
        out.extend(p.from.to_le_bytes());
        out.push(p.dir);
    }
}

impl Capture {
    fn encode(self) -> Vec<u8> {
        // Ne conserver que les préfixes conduisant à une réponse coûteuse,
        // dans leur ordre d’apparition. Aucun ordre de table de hachage.
        let mut ids = vec![0u16; self.arcs.len() + 1];
        for (request, _) in &self.results {
            let mut k = usize::from(request.pos.prefix);
            while k != 0 && ids[k] == 0 {
                ids[k] = 1;
                k = usize::from(self.arcs[k - 1].0.prefix);
            }
        }
        let mut count = 0u16;
        for id in ids.iter_mut().filter(|id| **id != 0) {
            count += 1;
            *id = count;
        }
        let mut out = count.to_le_bytes().to_vec();
        out.extend(u16::try_from(self.results.len()).unwrap().to_le_bytes());
        for (i, (pos, pushes)) in self.arcs.iter().enumerate() {
            if ids[i + 1] != 0 {
                write_position(&mut out, *pos, &ids);
                write_pushes(&mut out, pushes);
            }
        }
        for (key, result) in self.results {
            write_position(&mut out, key.pos, &ids);
            out.extend(key.budget.to_le_bytes());
            out.extend(key.remaining.to_le_bytes());
            out.extend(result.work.to_le_bytes());
            out.extend(result.explored.to_le_bytes());
            out.push(u8::from(result.timed_out) | (u8::from(result.dig) << 1));
            out.push(match result.verdict {
                Verdict::Unsolvable => 0,
                Verdict::Solvable => 1,
                Verdict::Unknown => 2,
            });
            write_pushes(&mut out, &result.solution);
        }
        let mut file = MAGIC.to_vec();
        file.extend(RULES.to_le_bytes());
        file.extend(checksum(OFFSET, &out, false).to_le_bytes());
        file.extend(out);
        file
    }
}

// Scénario de mesurer_guide --prudent --graines 1, sans chronométrage,
// options d’environnement ni entrées externes. Indice zéro sur chaque étage.
fn play_level(level: u8) {
    let mut game = Game::new(level).unwrap();
    game.set_seed(u32::from(level));
    let mut guide = Guide::new();
    guide.set_cautious(true);
    let mut button = false;
    let mut target: Option<usize> = None;
    let mut refused = [0; CELLS];
    for turn in 0..2500 {
        if game.status != Status::Playing {
            break;
        }
        let (x, y) = coords(game.player().unwrap());
        target = target.filter(|&t| game.cells[t].tile == 4);
        let mut decision = None;
        for _ in 0..6 {
            if target.is_none() {
                target = (0..CELLS)
                    .filter(|&i| game.cells[i].tile == 4 && refused[i] <= turn)
                    .min_by_key(|&i| {
                        let (a, b) = coords(i);
                        (a - x).abs() + (b - y).abs()
                    });
                if let Some(goal) = target.filter(|&g| !guide.reachable(&game, g)) {
                    refused[goal] = turn + 40;
                    target = None;
                    continue;
                }
            }
            let Some(goal) = target else { break };
            match guide.advise(&game, button, goal) {
                Advice::Step(d) => {
                    decision = Some(Some(d));
                    break;
                }
                Advice::Wait => {
                    decision = Some(None);
                    break;
                }
                Advice::Arrived => target = None,
                Advice::Unreachable | Advice::Guarded => {
                    refused[goal] = turn + 40;
                    target = None;
                }
            }
        }
        let input = decision.unwrap_or_else(|| guide.guard(&game, button));
        play(&mut game, &mut button, input);
    }
}

#[test]
#[ignore = "génération hors ligne du catalogue du solveur"]
fn regenerer_le_catalogue() {
    CAPTURE.set(Some(Capture::default()));
    for level in 1..=LAST_LEVEL {
        play_level(level);
    }
    let generated = CAPTURE.take().unwrap().encode();
    let table = Catalogue::decode(&generated).expect("catalogue produit invalide");
    assert_eq!(table.results.len(), 230);
    if std::env::var("BANANA_GENERER_SOLVEUR").as_deref() == Ok("1") {
        let path = std::path::Path::new("src/solveur/catalogue.bin");
        let temp = path.with_extension("bin.tmp");
        let mut file = std::fs::File::create_new(&temp).unwrap();
        std::io::Write::write_all(&mut file, &generated).unwrap();
        drop(file);
        std::fs::rename(temp, path).unwrap();
        println!("{} recherches, {} octets", table.results.len(), generated.len());
    } else {
        assert!(generated == DATA, "le catalogue doit être régénéré");
    }
}

// Les cas négatifs recalculent aussi la somme de contrôle, afin d’exercer
// les vérifications de structure indépendamment de celle de l’intégrité.
#[test]
fn rejeter_les_donnees_anciennes_incompletes_ou_invalides() {
    fn repair(bytes: &mut [u8]) {
        let sum = checksum(OFFSET, &bytes[24..], false);
        bytes[16..24].copy_from_slice(&sum.to_le_bytes());
    }
    for i in [0, 7, 8, 15, 16, 23, 24, 27, DATA.len() - 1] {
        assert!(Catalogue::decode(&DATA[..i]).is_none());
    }
    for i in [7, 8, 16, DATA.len() - 1] {
        let mut bytes = DATA.to_vec();
        bytes[i] ^= 1;
        assert!(Catalogue::decode(&bytes).is_none());
    }
    let mut extra = DATA.to_vec();
    extra.push(0);
    repair(&mut extra);
    assert!(Catalogue::decode(&extra).is_none());

    let mut cycle = DATA.to_vec();
    cycle[28] = 1; // le premier arc serait son propre parent
    repair(&mut cycle);
    assert!(Catalogue::decode(&cycle).is_none());

    for bytes in [&[1, 0, 0, 0, 4][..], &[1, 0, 255, 255, 0], &[1, 0, 0, 0]] {
        assert!(Reader(bytes).pushes().is_none());
    }
}

#[test]
fn la_cle_tient_compte_de_tout_le_contexte() {
    let table = catalogue().expect("régénérer le catalogue du solveur");
    let key = *table.results.keys().find(|k| k.pos.prefix == 0).unwrap();
    let mut solver = Solver::new();
    solver.avoid = key.pos.avoid;
    let tiles = &key.pos.tiles;
    let berti = usize::from(key.pos.berti);
    let budget = key.budget as usize;
    let matches = |s: &Solver| s.request(tiles, berti, budget) == Some(key);
    assert!(!matches(&solver)); // pas de limite
    solver.clock.limit = Some(key.remaining);
    assert!(matches(&solver));
    solver.clock.spend(1);
    assert!(!matches(&solver));
    solver.clock.limit = Some(key.remaining + 1);
    assert!(matches(&solver)); // seule la marge compte
    solver.max_states -= 1;
    assert!(!matches(&solver));
    solver.max_states += 1;
    solver.fifo = true;
    assert!(!matches(&solver));
    solver.fifo = false;
    assert!(solver.request(tiles, berti, budget + 1) != Some(key));
    assert!(solver.request(tiles, (berti + 1) % CELLS, budget) != Some(key));
    let mut other = *tiles;
    other[0] ^= 1;
    assert!(solver.request(&other, berti, budget) != Some(key));
    solver.avoid.0[0] ^= 1;
    assert!(!matches(&solver));
    solver.avoid = key.pos.avoid;
    solver.learn(&[0; CELLS], 0, &[]);
    solver.clock.limit = Some(solver.clock.work + key.remaining);
    assert!(solver.prefix.is_none());
    assert!(!matches(&solver));
    solver.forget();
    assert!(matches(&solver));
}

// Reconstruire les ancres dans l’ordre avant de comparer au solveur normal.
// Cette vérification couvre aussi les verdicts « inconnu » et « insoluble »,
// qui n’ont pas de certificat de poussées.
#[test]
#[cfg_attr(debug_assertions, ignore = "230 recherches complètes, exécutées en release")]
fn comparer_les_230_reponses_et_le_travail_au_calcul_complet() {
    let table = catalogue().expect("régénérer le catalogue du solveur");
    let n_arcs: usize = table.arcs.values().map(Vec::len).sum();
    let mut arcs = vec![None; n_arcs + 1];
    for (pos, paths) in &table.arcs {
        for (path, id) in paths {
            arcs[usize::from(*id)] = Some((pos, path));
        }
    }
    let mut counts = [0; 3];
    for key in table.results.keys() {
        let mut history = Vec::new();
        let mut prefix = key.pos.prefix;
        while prefix != 0 {
            let (pos, path) = arcs[usize::from(prefix)].unwrap();
            history.push((pos, path));
            prefix = pos.prefix;
        }
        let mut solver = Solver::new();
        for (pos, path) in history.into_iter().rev() {
            solver.avoid = pos.avoid;
            solver.learn(&pos.tiles, usize::from(pos.berti), path);
        }
        assert_eq!(solver.prefix, Some(key.pos.prefix));
        solver.avoid = key.pos.avoid;
        let tiles = &key.pos.tiles;
        let berti = usize::from(key.pos.berti);
        let budget = key.budget as usize;
        let before = solver.clock.work;
        solver.clock.limit = Some(before + key.remaining);
        let snapshot = |s: &Solver, verdict| {
            (
                verdict,
                s.solution.clone(),
                s.clock.work,
                s.explored,
                s.timed_out,
                s.dig,
            )
        };
        let verdict = solver.check(tiles, berti, budget);
        assert!(solver.states.is_empty(), "le catalogue n’a pas été consulté");
        let actual = snapshot(&solver, verdict);
        solver.clock.work = before;
        let reference = solver.check_full(tiles, berti, budget);
        assert_eq!(actual, snapshot(&solver, reference));
        counts[match verdict {
            Verdict::Solvable => 0,
            Verdict::Unsolvable => 1,
            Verdict::Unknown => 2,
        }] += 1;
    }
    assert_eq!(counts, [146, 18, 66]);
}
