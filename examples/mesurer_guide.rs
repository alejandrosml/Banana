//! Fait jouer le mode facile tout seul, sans SDL ni affichage, et chronomètre ses conseils.
//!
//! Un « joueur » très simple clique toujours la peau la plus proche, sans jamais réfléchir
//! à l’étage : Berti va chercher seul les clés dont il a besoin. La mesure porte sur sa
//! conduite, pas sur la résolution des énigmes par le joueur. Le bilan compare le planificateur prudent au simple plus court chemin, sur
//! les mêmes graines. Les tours se jouent comme dans l’interface, impulsions comprises.
//!
//! Options : `--graines N` (12), `--tours N` (2500), `--etages 2,7,8`, `--prudent`
//! (sans la comparaison), `--detail` (une ligne par étage), `--cles` (le joueur clique aussi
//! les clés, au risque d’ouvrir une porte aux monstres).
//!
//! Variables d’environnement : `EXPLIQUER` dessine le plateau avant chaque capture,
//! `LENTS` détaille les conseils de plus de 30 ms, `REFUS` note les clics refusés,
//! `PERTES` signale chaque tour où l’étage devient perdu (une peau hors d’atteinte) et
//! vérifie que la poussée de Berti n’y est pour rien, `DETAIL_TEMPS` répartit le temps
//! de chaque partie.
use banana_fr::guide::{board_of, play, Advice, Guide};
use banana_fr::solveur::Solver;
use banana_fr::{coords, Direction, Game, Status, CELLS, LAST_LEVEL};
use std::time::{Duration, Instant};

#[derive(Default, Clone, Copy)]
struct Tally {
    cleared: u32,
    caught: u32,
    /// Captures survenues alors qu’aucune case n’était demandée : Berti attendait un clic.
    idle: u32,
    stalled: u32,
    /// Renoncements devant un passage gardé, et clics refusés.
    guarded: u32,
    refused: u32,
    /// Étages perdus pendant la partie : par les monstres, puis par une poussée de Berti.
    lost: [u32; 2],
    turns: u64,
    advices: u64,
    time: Duration,
    worst: Duration,
    /// Conseils et gardes de plus de 50 ms, puis de plus de 100 ms.
    slow: [u32; 2],
    planning: Duration,
    charting: Duration,
}
impl Tally {
    fn add(&mut self, other: &Tally) {
        self.cleared += other.cleared;
        self.caught += other.caught;
        self.idle += other.idle;
        self.stalled += other.stalled;
        self.guarded += other.guarded;
        self.refused += other.refused;
        self.lost[0] += other.lost[0];
        self.lost[1] += other.lost[1];
        self.turns += other.turns;
        self.advices += other.advices;
        self.time += other.time;
        self.worst = self.worst.max(other.worst);
        self.slow[0] += other.slow[0];
        self.slow[1] += other.slow[1];
        self.planning += other.planning;
        self.charting += other.charting;
    }
    fn mean_us(&self) -> f64 {
        self.time.as_secs_f64() * 1e6 / self.advices.max(1) as f64
    }
    /// Durée d’un conseil ou d’une garde : l’interface attend sa réponse pour jouer le tour.
    fn clock(&mut self, spent: Duration) {
        self.worst = self.worst.max(spent);
        self.slow[0] += u32::from(spent > Duration::from_millis(50));
        self.slow[1] += u32::from(spent > Duration::from_millis(100));
    }
}

fn distance(a: usize, b: usize) -> i32 {
    let ((ax, ay), (bx, by)) = (coords(a), coords(b));
    (ax - bx).abs() + (ay - by).abs()
}

fn option<T: std::str::FromStr>(name: &str) -> Option<T> {
    std::env::args().skip_while(|a| a != name).nth(1).and_then(|v| v.parse().ok())
}

/// Cases que vise le joueur : les peaux, et aussi les clés avec `--cles`.
fn wanted_tile(tile: u8) -> bool {
    tile == 4 || (matches!(tile, 13..=18) && std::env::args().any(|a| a == "--cles"))
}

fn wanted(name: &str) -> bool {
    std::env::var(name).is_ok()
}

/// Les treize lignes du plateau, une lettre par case.
fn draw(game: &Game) -> Vec<String> {
    (0..13)
        .map(|y| {
            (0..21)
                .map(|x| match game.cells[x * 13 + y].tile {
                    0 => '.',
                    1 => 'B',
                    3 => '#',
                    4 => 'p',
                    5 => 'o',
                    6 => 'O',
                    7 => 'V',
                    10 => 'G',
                    25 | 26 => ',',
                    13..=18 => 'k',
                    19..=24 => 'D',
                    _ => '?',
                })
                .collect()
        })
        .collect()
}

/// L’étage est-il perdu, Berti en `berti` : une peau hors d’atteinte même dans l’hypothèse
/// la plus favorable ?
fn hopeless(tiles: &[u8; CELLS], berti: usize) -> bool {
    Solver::new().hopeless(tiles, berti)
}

/// Plateau après la seule poussée de Berti de `from` vers `to`, avant que les monstres jouent.
fn pushed_alone(game: &Game, from: usize, to: usize) -> [u8; CELLS] {
    let mut tiles = board_of(game);
    let d = (to as isize - from as isize).signum() * if to.abs_diff(from) == 1 { 1 } else { 13 };
    let mut end = to as isize;
    while matches!(tiles[end as usize], 5 | 6) {
        end += d;
    }
    while end != to as isize {
        tiles[end as usize] = tiles[(end - d) as usize];
        end -= d;
    }
    tiles[to] = 0;
    tiles
}

fn play_level(level: u8, seed: u32, turns: usize, cautious: bool, tally: &mut Tally) {
    let mut game = Game::new(level).unwrap();
    game.set_seed(seed.wrapping_mul(0x9e37_79b9).wrapping_add(u32::from(level)));
    let mut guide = Guide::new();
    guide.set_cautious(cautious);
    let mut button = false;
    let mut target: Option<usize> = None;
    // Tour à partir duquel une case refusée sera proposée de nouveau.
    let mut refused = [0usize; CELLS];
    let mut guided = false;
    for turn in 0..turns {
        if game.status != Status::Playing {
            break;
        }
        let player = game.player().unwrap();
        if target.is_some_and(|t| !wanted_tile(game.cells[t].tile)) {
            target = None;
        }
        let mut input = None;
        let mut decided = false;
        for _attempt in 0..6 {
            if target.is_none() {
                target = (0..CELLS)
                    .filter(|&i| wanted_tile(game.cells[i].tile) && refused[i] <= turn)
                    .min_by_key(|&i| distance(player, i));
                // Comme un clic dans l’interface : la case est d’abord vérifiée.
                if let Some(goal) = target.filter(|&goal| !guide.reachable(&game, goal)) {
                    if wanted("REFUS") {
                        println!("  refus : étage {level} graine {seed} tour {turn} : case {:?}, Berti {:?}", coords(goal), coords(player));
                    }
                    tally.refused += 1;
                    refused[goal] = turn + 40;
                    target = None;
                    continue;
                }
            }
            let Some(goal) = target else { break };
            let before = guide.spent;
            let start = Instant::now();
            let advice = guide.advise(&game, button, goal);
            let spent = start.elapsed();
            tally.advices += 1;
            tally.time += spent;
            tally.clock(spent);
            if wanted("LENTS") && spent > Duration::from_millis(30) {
                let delta: Vec<_> = (0..6).map(|k| (guide.spent[k] - before[k]).as_millis()).collect();
                println!("  lent : étage {level} graine {seed} tour {turn} : {} ms, chemins/marches/impasse/défaire/solution/solveur {delta:?} ms, conseil {advice:?}", spent.as_millis());
            }
            match advice {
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
                    if advice == Advice::Guarded {
                        tally.guarded += 1;
                    } else {
                        tally.refused += 1;
                    }
                    // Réessayer cette case plus tard : un bloc, une porte ou un monstre peut bouger.
                    refused[goal] = turn + 40;
                    target = None;
                }
            }
        }
        // Sans case demandée, la garde veille comme dans l’interface.
        if !decided && cautious {
            let start = Instant::now();
            input = guide.guard(&game, button);
            let spent = start.elapsed();
            tally.clock(spent);
            if wanted("LENTS") && spent > Duration::from_millis(30) {
                println!("  lent : étage {level} graine {seed} tour {turn} : garde {} ms", spent.as_millis());
            }
        }
        // Le contrôle de capture ouvre le tour suivant : c’est ce conseil-ci qui compte.
        let before = guided;
        guided = decided;
        let previous = (wanted("EXPLIQUER") || wanted("PERTES")).then(|| game.clone());
        let lost_before = wanted("PERTES") && hopeless(&board_of(&game), player);
        // Case où Berti entre en poussant un bloc, s’il en pousse un.
        let push = input.and_then(|d| {
            let (x, y) = coords(player);
            let (dx, dy) = match d {
                Direction::Left => (-1, 0),
                Direction::Right => (1, 0),
                Direction::Up => (0, -1),
                Direction::Down => (0, 1),
            };
            banana_fr::position(x + dx, y + dy).filter(|&n| matches!(game.cells[n].tile, 5 | 6))
        });
        play(&mut game, &mut button, input);
        tally.turns += 1;
        if let (Some(previous), true) = (&previous, wanted("PERTES") && !lost_before && game.status == Status::Playing)
            && game.player().is_some_and(|p| hopeless(&board_of(&game), p)) {
            // Les monstres jouent après Berti et peuvent, dans le même tour, murer une peau :
            // seule compte la poussée de Berti rejouée seule sur le plateau d’avant.
            let by_berti = push.is_some_and(|to| game.player() == Some(to) && hopeless(&pushed_alone(previous, player, to), to));
            tally.lost[usize::from(by_berti)] += 1;
            println!("  perte étage {level} graine {seed} tour {turn} : poussée de Berti en cause {by_berti}, guidé {decided}, cible {:?}", target.map(coords));
            for (a, b) in draw(previous).iter().zip(draw(&game)) {
                println!("    {a}   {b}");
            }
        }
        if game.status == Status::Caught && !before {
            tally.idle += 1;
        }
        if let (Some(previous), true) = (&previous, wanted("EXPLIQUER") && game.status == Status::Caught) {
            println!("capture étage {level} graine {seed} tour {turn} : conseil {input:?} cible {target:?} guidé {decided}");
            for line in draw(previous) {
                println!("  {line}");
            }
        }
    }
    tally.planning += guide.spent[0];
    tally.charting += guide.spent[1];
    if wanted("DETAIL_TEMPS") {
        println!("  étage {level} graine {seed} : chemins {:?} marches {:?} impasse {:?} défaire {:?} solution {:?} solveur {:?}", guide.spent[0], guide.spent[1], guide.spent[2], guide.spent[3], guide.spent[4], guide.spent[5]);
    }
    match game.status {
        Status::Cleared => tally.cleared += 1,
        Status::Caught => tally.caught += 1,
        Status::Playing => tally.stalled += 1,
    }
}

fn main() {
    let detail = std::env::args().any(|a| a == "--detail");
    let seeds: u32 = option("--graines").unwrap_or(12);
    let turns: usize = option("--tours").unwrap_or(2500);
    let chosen: Vec<u8> = option::<String>("--etages")
        .map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect())
        .unwrap_or_default();
    let modes: &[bool] = if std::env::args().any(|a| a == "--prudent") { &[true] } else { &[true, false] };
    let mut totals = [Tally::default(); 2];
    if detail {
        println!("etage\tprudent_finis\tprudent_pris\tprudent_en_cours\tdirect_finis\tdirect_pris\tdirect_en_cours\tconseil_moyen_us\tconseil_max_us\tplus_50ms\tplus_100ms\trenoncements\trefus\tchemins_ms\tmarches_ms");
    }
    for level in 1..=LAST_LEVEL {
        if !chosen.is_empty() && !chosen.contains(&level) {
            continue;
        }
        let mut row = [Tally::default(); 2];
        for (mode, &cautious) in modes.iter().enumerate() {
            for seed in 0..seeds {
                play_level(level, seed, turns, cautious, &mut row[mode]);
            }
            totals[mode].add(&row[mode]);
        }
        if detail {
            println!(
                "{level}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.0}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                row[0].cleared,
                row[0].caught,
                row[0].stalled,
                row[1].cleared,
                row[1].caught,
                row[1].stalled,
                row[0].mean_us(),
                row[0].worst.as_micros(),
                row[0].slow[0],
                row[0].slow[1],
                row[0].guarded,
                row[0].refused,
                row[0].planning.as_millis(),
                row[0].charting.as_millis()
            );
        }
    }
    for (name, t) in ["prudent", "direct"].into_iter().zip(totals).take(modes.len()) {
        println!(
            "{name}: parties={} finies={} prises={} (dont {} sans case demandée) en_cours={} renoncements={} refus={} tours={} conseil_moyen_us={:.1} conseil_max_us={} plus_50ms={} plus_100ms={} chemins_ms={} marches_ms={}",
            t.cleared + t.caught + t.stalled,
            t.cleared,
            t.caught,
            t.idle,
            t.stalled,
            t.guarded,
            t.refused,
            t.turns,
            t.mean_us(),
            t.worst.as_micros(),
            t.slow[0],
            t.slow[1],
            t.planning.as_millis(),
            t.charting.as_millis()
        );
        if wanted("PERTES") {
            println!("{name}: étages perdus en cours de partie : {} par les monstres, {} par une poussée de Berti", t.lost[0], t.lost[1]);
        }
    }
}
