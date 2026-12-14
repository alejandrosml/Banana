//! Résultats exacts de recherches coûteuses de `check`, produits hors du jeu.
//! Un arc du préfixe représente un appel à `learn` accepté, avec son plateau,
//! ses clés évitées et toutes ses poussées. On compare les clés en entier,
//! sans conserver de journal par solveur. Un écart fait reprendre la recherche.
//!
//! Format v1, entiers petits-boutistes. En-tête (marque, règles, somme du
//! contenu), nombres d’arcs et de réponses (u16), arcs dans l’ordre des
//! parents puis réponses. Le préfixe 0 est vide. Un arc est une position puis
//! une suite de poussées. Une réponse est une requête puis son résultat.
//! Voir `generation.rs` pour l’encodage réciproque.

use super::{Bits, CELLS, FxMap, MAX_STATES, Push, Solver, Tiles, Verdict, WORDS};
use std::sync::OnceLock;

#[cfg(test)]
#[path = "generation.rs"]
mod generation;

const MAGIC: &[u8; 8] = b"BANASOL\x01";
const DATA: &[u8] = include_bytes!("catalogue.bin");
const MIN_WORK: u64 = 5_000;

// FNV-1a sert uniquement à détecter une modification accidentelle du fichier
// ou une révision des règles. Les positions, elles, ne sont jamais abrégées.
const fn checksum(mut hash: u64, bytes: &[u8], source: bool) -> u64 {
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if !source || b != b'\r' {
            hash = (hash ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
        i += 1;
    }
    hash
}
const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
// Le solveur utilise les voisins du guide et les règles de lib.rs. Le calcul
// se fait à la compilation, sans lecture des sources au démarrage du jeu.
const RULES: u64 = {
    let h = checksum(OFFSET, include_bytes!("../solveur.rs"), true);
    let h = checksum(h, include_bytes!("catalogue.rs"), true);
    let h = checksum(h, include_bytes!("../guide.rs"), true);
    let h = checksum(h, include_bytes!("../lib.rs"), true);
    checksum(h, include_bytes!("../../ressources/niveaux.bin"), false)
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Position {
    prefix: u16,
    berti: u16,
    avoid: Bits,
    tiles: Tiles,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Request {
    pos: Position,
    budget: u32,
    remaining: u64,
}

#[derive(Debug, PartialEq, Eq)]
struct Answer {
    work: u64,
    explored: u32,
    timed_out: bool,
    dig: bool,
    verdict: Verdict,
    solution: Vec<Push>,
}

#[derive(Default)]
struct Catalogue {
    arcs: FxMap<Position, Vec<(Vec<Push>, u16)>>,
    results: FxMap<Request, Answer>,
}

fn catalogue() -> Option<&'static Catalogue> {
    static TABLE: OnceLock<Option<Catalogue>> = OnceLock::new();
    TABLE.get_or_init(|| Catalogue::decode(DATA)).as_ref()
}

impl Solver {
    fn position_key(&self, tiles: &Tiles, berti: usize) -> Option<Position> {
        Some(Position {
            prefix: self.prefix?,
            berti: u16::try_from(berti).ok()?,
            avoid: self.avoid,
            tiles: *tiles,
        })
    }

    pub(super) fn advance(&self, tiles: &Tiles, berti: usize, pushes: &[Push]) -> Option<u16> {
        let pos = self.position_key(tiles, berti)?;
        #[cfg(test)]
        if let Some(id) = generation::learn(pos, pushes) {
            return Some(id);
        }
        catalogue()?
            .arcs
            .get(&pos)?
            .iter()
            .find(|(path, _)| path == pushes)
            .map(|(_, id)| *id)
    }

    // Tous les cas de la v1 concernent check avec ordre normal, plafond
    // d’états standard et limite de travail positive ou nulle. Le faisceau
    // et toute autre configuration utilisent toujours leur calcul complet.
    fn request(&self, tiles: &Tiles, berti: usize, budget: usize) -> Option<Request> {
        if self.fifo || self.max_states != MAX_STATES {
            return None;
        }
        Some(Request {
            remaining: self.clock.limit?.checked_sub(self.clock.work)?,
            budget: u32::try_from(budget).ok()?,
            pos: self.position_key(tiles, berti)?,
        })
    }

    pub(super) fn check_catalogue(&mut self, tiles: &Tiles, berti: usize, budget: usize) -> Verdict {
        let Some(key) = self.request(tiles, berti, budget) else {
            return self.check_full(tiles, berti, budget);
        };
        #[cfg(test)]
        if generation::active() {
            let before = self.clock.work;
            let verdict = self.check_full(tiles, berti, budget);
            generation::record(key, self, verdict, self.clock.work - before);
            return verdict;
        }
        let Some(answer) = catalogue().and_then(|table| table.results.get(&key)) else {
            return self.check_full(tiles, berti, budget);
        };
        // Les recherches suivantes restent soumises au même budget logique.
        self.clock.spend(answer.work);
        self.explored = answer.explored as usize;
        self.timed_out = answer.timed_out;
        self.dig = answer.dig;
        self.solution.clone_from(&answer.solution);
        answer.verdict
    }
}

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn read<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*head)
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.read()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.read()?))
    }
    fn position(&mut self, last_prefix: u16) -> Option<Position> {
        let prefix = self.u16()?;
        let berti = self.u16()?;
        let mut avoid = Bits([0; WORDS]);
        for word in &mut avoid.0 {
            *word = self.u64()?;
        }
        let tiles: Tiles = self.read()?;
        if prefix > last_prefix
            || usize::from(berti) >= CELLS
            || !avoid.minus(super::BOARD).none()
            || !tiles.iter().all(|t| matches!(t, 0 | 3..=6 | 13..=24))
        {
            return None;
        }
        Some(Position {
            prefix,
            berti,
            avoid,
            tiles,
        })
    }
    fn pushes(&mut self) -> Option<Vec<Push>> {
        let mut pushes = Vec::new();
        for _ in 0..self.u16()? {
            let from = self.u16()?;
            let [dir] = self.read()?;
            if usize::from(from) >= CELLS || dir >= 4 {
                return None;
            }
            pushes.push(Push { from, dir });
        }
        Some(pushes)
    }
}

impl Position {
    fn valid(&self, pushes: &[Push]) -> bool {
        let mut solver = Solver::new();
        solver.avoid = self.avoid;
        solver.replay(&self.tiles, usize::from(self.berti), pushes)
    }
}

impl Catalogue {
    // Une erreur, même dans une seule entrée, désactive tout le catalogue.
    fn decode(bytes: &[u8]) -> Option<Self> {
        let mut r = Reader(bytes);
        if &r.read()? != MAGIC || r.u64()? != RULES || r.u64()? != checksum(OFFSET, r.0, false) {
            return None;
        }
        let n_arcs = r.u16()?;
        let n_results = r.u16()?;
        let mut table = Self::default();
        for id in 1..=n_arcs {
            let pos = r.position(id - 1)?;
            let pushes = r.pushes()?;
            let arcs = table.arcs.entry(pos).or_default();
            if arcs.iter().any(|(path, _)| *path == pushes) || !pos.valid(&pushes) {
                return None;
            }
            arcs.push((pushes, id));
        }
        for _ in 0..n_results {
            let pos = r.position(n_arcs)?;
            let budget = u32::from_le_bytes(r.read()?);
            let remaining = r.u64()?;
            let key = Request { pos, budget, remaining };
            let work = r.u64()?;
            let explored = u32::from_le_bytes(r.read()?);
            let [flags, code] = r.read()?;
            let timed_out = flags & 1 != 0;
            let dig = flags & 2 != 0;
            let solution = r.pushes()?;
            let verdict = match code {
                0 if solution.is_empty() => Verdict::Unsolvable,
                1 if pos.valid(&solution) => Verdict::Solvable,
                2 if solution.is_empty() => Verdict::Unknown,
                _ => return None,
            };
            let answer = Answer {
                work,
                explored,
                timed_out,
                dig,
                verdict,
                solution,
            };
            if flags > 3
                || work < MIN_WORK
                || explored == 0
                || explored > budget
                || (timed_out && (work <= remaining || verdict != Verdict::Unknown))
                || table.results.insert(key, answer).is_some()
            {
                return None;
            }
        }
        (r.0.is_empty() && n_results != 0).then_some(table)
    }
}
