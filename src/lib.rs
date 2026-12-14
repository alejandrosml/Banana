#![forbid(unsafe_code)]

//! Moteur logique de Banana. Il ne dépend ni de SDL, ni de l’horloge, ni du système.
pub mod grille;
pub mod guide;
pub mod solveur;

pub const WIDTH: usize = 21;
pub const HEIGHT: usize = 13;
pub const CELLS: usize = WIDTH * HEIGHT;
pub const LAST_LEVEL: u8 = 50;
const LEVELS: &[u8; CELLS * 51] = include_bytes!("../ressources/niveaux.bin");

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}
pub const DIRECTIONS: [Direction; 4] = [
    Direction::Left,
    Direction::Right,
    Direction::Up,
    Direction::Down,
];
impl Direction {
    pub fn delta(self) -> (i32, i32) {
        match self {
            Self::Left => (-1, 0),
            Self::Right => (1, 0),
            Self::Up => (0, -1),
            Self::Down => (0, 1),
        }
    }
    pub fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Up => Self::Down,
            Self::Down => Self::Up,
        }
    }
    pub fn horizontal(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
    fn marker(self) -> u8 {
        if self.horizontal() {
            26
        } else {
            25
        }
    }
    /// Rang dans `DIRECTIONS`.
    pub fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
            Self::Up => 2,
            Self::Down => 3,
        }
    }
    pub fn column(self) -> i32 {
        match self {
            Self::Left => 1,
            Self::Right => 2,
            Self::Up => 3,
            Self::Down => 4,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Status {
    Playing,
    Caught,
    Cleared,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sound {
    Peel,
    Door,
    Block,
    Win,
    Caught,
    AttackPurple,
    AttackGreen,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Cell {
    pub tile: u8,
    pub facing: Option<Direction>,
    visible: Option<Direction>,
    /// `PUSHING`, `BLINK`, `COLLECTING` et `ALARMED`, un bit chacun.
    flags: u8,
    // Dernière case où le monstre a vu le joueur, `NO_TARGET` sinon. Seize bits suffisent
    // pour 273 cases : la cellule tient en six octets et le plateau en 1,6 Ko, que le guide
    // recopie à chaque partie qu’il envisage.
    target: u16,
}
const PUSHING: u8 = 1;
const BLINK: u8 = 2;
const COLLECTING: u8 = 4;
const ALARMED: u8 = 8;
const NO_TARGET: u16 = u16::MAX;
impl Cell {
    fn new(tile: u8) -> Self {
        Self { tile, facing: None, visible: None, flags: 0, target: NO_TARGET }
    }
    /// L’acteur pousse une file de blocs ce tour-ci.
    pub fn pushing(&self) -> bool {
        self.flags & PUSHING != 0
    }
    /// Le joueur cligne des yeux.
    pub fn blink(&self) -> bool {
        self.flags & BLINK != 0
    }
    /// Le joueur ramasse une peau ou une clé.
    pub fn collecting(&self) -> bool {
        self.flags & COLLECTING != 0
    }
    fn alarmed(&self) -> bool {
        self.flags & ALARMED != 0
    }
    fn set(&mut self, flag: u8, on: bool) {
        if on {
            self.flags |= flag;
        } else {
            self.flags &= !flag;
        }
    }
    pub fn set_pushing(&mut self, on: bool) {
        self.set(PUSHING, on);
    }
    pub fn set_collecting(&mut self, on: bool) {
        self.set(COLLECTING, on);
    }
    fn set_blink(&mut self, on: bool) {
        self.set(BLINK, on);
    }
    fn set_alarmed(&mut self, on: bool) {
        self.set(ALARMED, on);
    }
    fn target(&self) -> Option<u16> {
        (self.target != NO_TARGET).then_some(self.target)
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Motion {
    pub from: usize,
    pub to: usize,
}
#[derive(Clone, PartialEq)]
pub struct Game {
    pub cells: [Cell; CELLS],
    pub level: u8,
    pub steps: u32,
    pub remaining: u16,
    pub status: Status,
    pub motions: Vec<Motion>,
    pub sounds: Vec<Sound>,
    rng: u32,
    actors: Vec<usize>,
    key: Option<u8>,
    peel: bool,
    pub opening_door: Option<usize>,
    pub wow: bool,
    /// Dernière case connue du joueur. `player` la confirme avant de s’y fier.
    berti: u16,
    /// Vrai tant que le plateau n’a pas été balayé en entier : au premier tour, puis
    /// chaque fois que `sweep_next_turn` le demande.
    sweep: bool,
}

/// Rang de la case en colonne `x` et ligne `y`, s’il y en a une. Colonnes et lignes sont
/// des `i32`, comme les pixels : une case voisine ou décalée se calcule sans conversion.
pub fn position(x: i32, y: i32) -> Option<usize> {
    let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
    (x < WIDTH && y < HEIGHT).then_some(x * HEIGHT + y)
}
/// Colonne et ligne de la case `i`.
#[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)] // 21 colonnes, 13 lignes
pub const fn coords(i: usize) -> (i32, i32) {
    ((i / HEIGHT) as i32, (i % HEIGHT) as i32)
}
/// Rang d’une case tel que les tables du guide, du solveur et du moteur le rangent, sur
/// deux octets : les 273 cases y tiennent largement.
#[allow(clippy::cast_possible_truncation)]
pub const fn compact(i: usize) -> u16 {
    debug_assert!(i <= CELLS);
    i as u16
}
/// Rang d’un nœud, d’un état ou d’une solution dans les grandes tables du guide et du
/// solveur, rangé sur quatre octets : leurs budgets les arrêtent bien avant.
#[allow(clippy::cast_possible_truncation)]
pub(crate) const fn rank(i: usize) -> u32 {
    debug_assert!(i <= u32::MAX as usize);
    i as u32
}
/// Petit nombre rangé sur un octet : rang d’une direction ou d’une étape de chemin.
#[allow(clippy::cast_possible_truncation)]
pub(crate) const fn small(n: usize) -> u8 {
    debug_assert!(n <= u8::MAX as usize);
    n as u8
}
/// Case voisine, lue dans la table des voisins plutôt que recalculée.
fn neighbor(i: usize, d: Direction) -> Option<usize> {
    guide::step(i, d.index())
}
/// Borland Pascal Random(n), shared by the game and its Win16 save format.
pub fn borland_random(seed: &mut u32, limit: u32) -> u32 {
    *seed = seed.wrapping_mul(0x0808_8405).wrapping_add(1);
    ((*seed >> 16) * limit) >> 16
}

impl Game {
    pub fn new(level: u8) -> Option<Self> {
        if level > LAST_LEVEL {
            return None;
        }
        let offset = usize::from(level) * CELLS;
        Some(Self::from_tiles(level, LEVELS[offset..offset + CELLS].try_into().ok()?))
    }
    pub fn from_tiles(level: u8, tiles: &[u8; CELLS]) -> Self {
        let cells = std::array::from_fn(|i| Cell::new(tiles[i]));
        let remaining = tiles.iter().filter(|&&t| t == 4).count() as u16;
        let actors = (0..CELLS)
            .filter(|&i| matches!(tiles[i], 2 | 7 | 10))
            .collect();
        Self {
            berti: compact(tiles.iter().position(|&t| t == 1).unwrap_or(CELLS)),
            sweep: true,
            cells,
            level,
            remaining,
            actors,
            steps: 0,
            status: Status::Playing,
            motions: Vec::new(),
            sounds: Vec::new(),
            rng: 0,
            key: None,
            peel: false,
            opening_door: None,
            wow: false,
        }
    }
    pub fn set_seed(&mut self, seed: u32) {
        self.rng = seed;
    }
    /// Graine du générateur Borland : avec les gestes du joueur, elle décide de toute la
    /// suite de la partie. Les rejeux la notent au départ de chaque étage.
    pub fn seed(&self) -> u32 {
        self.rng
    }
    /// À appeler après avoir posé à la main, dans `cells`, un marqueur ou un bloc en
    /// mouvement : le tour suivant balaie alors tout le plateau, comme le premier tour.
    pub fn sweep_next_turn(&mut self) {
        self.sweep = true;
    }
    pub fn player(&self) -> Option<usize> {
        // Le moteur suit le joueur de case en case. Le parcours complet ne sert que si le
        // plateau a été modifié de l’extérieur, comme dans les contrôles graphiques.
        let known = usize::from(self.berti);
        if self.cells.get(known).is_some_and(|c| c.tile == 1) {
            return Some(known);
        }
        self.cells.iter().position(|c| c.tile == 1)
    }
    pub fn change_level(&self, level: u8) -> Option<Self> {
        let mut next = Self::new(level)?;
        next.rng = self.rng;
        Some(next)
    }
    // Code19:0918 met à jour DX:AX, Code19:08d1 multiplie le mot haut
    // par la borne et conserve le mot haut de ce produit.
    fn bounded_random(&mut self, bound: u32) -> u32 {
        borland_random(&mut self.rng, bound)
    }
    // Code9:006b et :0358. Un bloc déjà déplacé attend le tour suivant.
    fn path_end(&self, from: usize, dir: Direction) -> Option<usize> {
        let mut i = from;
        loop {
            let piece = self.cells[i];
            if matches!(piece.tile, 5 | 6) && piece.facing.is_some() {
                return None;
            }
            let next = neighbor(i, dir)?;
            let target = self.cells[next].tile;
            match (piece.tile, target) {
                (_, 0) | (1, 4 | 13..=18) | (2, 25 | 26) => return Some(next),
                (5 | 6 | 7 | 10, t) if t == dir.marker() => return Some(next),
                (1 | 2 | 5 | 7, 5 | 6) => i = next,
                _ => return None,
            }
        }
    }
    fn move_actor(&mut self, from: usize, dir: Direction) -> Option<usize> {
        let end = self.path_end(from, dir)?;
        Some(self.move_along(from, dir, end))
    }
    fn move_piece(&mut self, from: usize, to: usize, dir: Direction) {
        self.cells[to] = self.cells[from];
        self.cells[to].facing = Some(dir);
        self.motions.push(Motion { from, to });
    }
    /// Applique le trajet validé par `path_end` sur ce plateau.
    fn move_along(&mut self, from: usize, dir: Direction, end: usize) -> usize {
        let first = neighbor(from, dir).expect("trajet vérifié");
        let item = self.cells[end].tile;
        let player = self.cells[from].tile == 1;
        if player {
            self.berti = compact(first);
            self.steps += 1;
            self.peel = item == 4;
            if self.peel {
                self.remaining -= 1;
            }
            self.key = (13..=18).contains(&item).then_some(item);
        }
        // Déplacer les blocs du plus éloigné au plus proche, puis l’acteur.
        // Sans poussée, son départ est déjà connu et la boucle est vide.
        let mut dst = end;
        while dst != first {
            let src = neighbor(dst, dir.opposite()).expect("trajet vérifié");
            self.move_piece(src, dst, dir);
            dst = src;
        }
        self.move_piece(from, first, dir);
        // Code7:0fd0 libère immédiatement la case du monstre vert.
        self.cells[from] = Cell::new(if self.cells[from].tile == 10 {
            0
        } else {
            dir.marker()
        });
        self.cells[first].set_pushing(first != end);
        self.cells[first].set_collecting(player && (self.peel || self.key.is_some()));
        first
    }
    fn box_stops(&self, mut i: usize, dir: Direction) -> bool {
        while let Some(next) = neighbor(i, dir) {
            match self.cells[next].tile {
                5 | 6 => i = next,
                t => return matches!(t, 3 | 19..=24),
            }
        }
        true
    }
    // Real48 utilise 40 bits significatifs. Les routines :0581 et :0749 du
    // runtime arrondissent chaque opération avant de passer à la case suivante.
    fn real48(v: f64) -> f64 {
        f64::from_bits((v.to_bits() + (1 << 12)) & !0x1fff)
    }
    fn sight(&self, from: usize, to: usize) -> Option<Direction> {
        let piece = self.cells[from];
        let (x, y) = coords(from);
        let (tx, ty) = coords(to);
        let (fx, fy) = piece.facing.unwrap_or(Direction::Down).delta();
        let distance = (tx - x).abs() + (ty - y).abs();
        if distance == 0 || (tx - x) * fx + (ty - y) * fy < 0 {
            return None;
        }
        let mut sx = f64::from(x + 1) + 0.5 * f64::from(fx);
        let mut sy = f64::from(y + 1) + 0.5 * f64::from(fy);
        let dx = Self::real48((f64::from(tx + 1) - sx) / f64::from(distance));
        let dy = Self::real48((f64::from(ty + 1) - sy) / f64::from(distance));
        for _ in 1..distance {
            sx = Self::real48(sx + dx);
            sy = Self::real48(sy + dy);
            // Coordonnées arrondies d’une case du plateau, ou à peine au-delà du bord.
            #[allow(clippy::cast_possible_truncation)]
            if let Some(i) = position(sx.round() as i32 - 1, sy.round() as i32 - 1) {
                let t = self.cells[i].tile;
                if t != 0 && t != 1 && t != piece.tile {
                    return None;
                }
            }
        }
        Some(if dx.abs() > dy.abs() {
            if dx > 0.0 {
                Direction::Right
            } else {
                Direction::Left
            }
        } else if dy > 0.0 {
            Direction::Down
        } else {
            Direction::Up
        })
    }
    fn toward(from: usize, to: usize) -> Direction {
        let (x, y) = coords(from);
        let (tx, ty) = coords(to);
        if (tx - x).abs() > (ty - y).abs() {
            if tx < x {
                Direction::Left
            } else {
                Direction::Right
            }
        } else if ty < y {
            Direction::Up
        } else {
            Direction::Down
        }
    }
    fn choose_direction(&mut self, from: usize) -> Option<(Direction, usize)> {
        let actor = self.cells[from];
        let heading = actor
            .facing
            .unwrap_or_else(|| DIRECTIONS[self.bounded_random(4) as usize]);
        let mut directions = [Direction::Left; 4];
        // Les cases restent en place jusqu’au mouvement de cet acteur. Conserver
        // les fins de trajet évite de reparcourir la file de blocs une fois le choix fait.
        let mut ends = [CELLS; 4];
        let mut count = 0;
        let mut candidates = [None; 2];
        for d in DIRECTIONS {
            if let Some(end) = self.path_end(from, d) {
                ends[d.index()] = end;
                directions[count] = d;
                count += 1;
                let candidate = &mut candidates[usize::from(!d.horizontal())];
                if candidate.is_none() || self.bounded_random(2) == 0 {
                    *candidate = Some(d);
                }
            }
        }
        let path = |d: Direction| {
            let end = ends[d.index()];
            (end != CELLS).then_some((d, end))
        };
        let viable = &directions[..count];
        if viable.len() < 2 {
            return viable.first().copied().and_then(path);
        }
        if let Some(route) = actor.visible.and_then(path) {
            if !actor.alarmed() {
                self.sounds.push(if actor.tile == 7 {
                    Sound::AttackPurple
                } else {
                    Sound::AttackGreen
                });
                self.cells[from].set_alarmed(true);
            }
            return Some(route);
        }
        if let Some(target) = actor.target() {
            let d = Self::toward(from, usize::from(target));
            if heading.opposite() != d && let Some(route) = path(d) {
                if actor.tile == 7 {
                    self.cells[from].set_alarmed(false);
                }
                return Some(route);
            }
            self.cells[from].target = NO_TARGET;
        } else if actor.tile == 10 {
            self.cells[from].set_alarmed(false);
        }
        let turn = viable.len() >= 3 && self.bounded_random(5) == 0;
        if !turn && let Some(route) = path(heading) {
            if actor.tile == 7 {
                self.cells[from].set_alarmed(false);
            }
            return Some(route);
        }
        let perpendicular = candidates[usize::from(heading.horizontal())];
        path(perpendicular.unwrap_or_else(|| viable[self.bounded_random(viable.len() as u32) as usize]))
    }
    #[cfg(test)]
    fn caught(&self) -> bool {
        self.player().is_some_and(|i| self.caught_at(i))
    }
    /// Un monstre touche Berti : le contrôle qui ouvre le tour suivant le prendra.
    pub fn threatened(&self) -> bool {
        self.status == Status::Playing && self.player().is_some_and(|p| self.caught_at(p))
    }
    /// Empreinte de tout ce qui décide de la suite de la partie, tirage compris. Deux
    /// parties de même empreinte joueront les mêmes tours pour les mêmes gestes.
    pub fn fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.cells.hash(&mut h);
        (self.level, self.steps, self.remaining, self.status, self.rng).hash(&mut h);
        (&self.motions, &self.actors, self.key, self.peel, self.opening_door, self.berti, self.sweep).hash(&mut h);
        h.finish()
    }
    /// Recopie `other` en réutilisant la mémoire déjà allouée.
    pub fn copy_from(&mut self, other: &Game) {
        self.cells = other.cells;
        self.level = other.level;
        self.steps = other.steps;
        self.remaining = other.remaining;
        self.status = other.status;
        self.motions.clone_from(&other.motions);
        self.sounds.clone_from(&other.sounds);
        self.rng = other.rng;
        self.actors.clone_from(&other.actors);
        self.key = other.key;
        self.peel = other.peel;
        self.opening_door = other.opening_door;
        self.wow = other.wow;
        self.berti = other.berti;
        self.sweep = other.sweep;
    }
    /// Un monstre touche-t-il la case `i`, où se tient le joueur ?
    fn caught_at(&self, i: usize) -> bool {
        let (x, y) = coords(i);
        for dx in -1..=1 {
            for dy in -1..=1 {
                let Some(other) = position(x + dx, y + dy) else {
                    continue;
                };
                if !matches!(self.cells[other].tile, 7 | 10) {
                    continue;
                }
                if dx == 0
                    || dy == 0
                    || (self.cells[position(x + dx, y).unwrap()].tile == 0
                        && self.cells[position(x, y + dy).unwrap()].tile == 0)
                {
                    return true;
                }
            }
        }
        false
    }
    /// Efface les marqueurs du tour précédent et arrête ses blocs. Renvoie vrai si l’un
    /// d’eux bute contre un mur ou une porte.
    ///
    /// Marqueurs et blocs en mouvement naissent dans `move_along`, qui inscrit chaque
    /// déplacement dans `motions` : un marqueur occupe la case de départ d’un acteur, un
    /// bloc déplacé sa case d’arrivée. Il suffit donc de revoir ces cases au lieu des 273.
    /// L’ordre est indifférent : `box_stops` lit les tuiles de blocs, de murs et de portes,
    /// que ce passage ne modifie pas.
    fn settle(&mut self) -> bool {
        let mut block_sound = false;
        if std::mem::take(&mut self.sweep) {
            for i in 0..CELLS {
                block_sound |= self.settle_cell(i);
            }
        } else {
            for k in 0..self.motions.len() {
                let Motion { from, to } = self.motions[k];
                if from < CELLS && to < CELLS {
                    block_sound |= self.settle_cell(from);
                    block_sound |= self.settle_cell(to);
                }
            }
            debug_assert!(
                self.cells
                    .iter()
                    .all(|c| !matches!(c.tile, 25 | 26)
                        && !(matches!(c.tile, 5 | 6) && c.facing.is_some())),
                "plateau modifié hors du moteur : appeler sweep_next_turn"
            );
        }
        self.motions.clear();
        block_sound
    }
    fn settle_cell(&mut self, i: usize) -> bool {
        let c = self.cells[i];
        match c.tile {
            25 | 26 => {
                self.cells[i] = Cell::new(0);
                false
            }
            5 | 6 => {
                self.cells[i].facing = None;
                c.facing.is_some_and(|d| self.box_stops(i, d))
            }
            _ => false,
        }
    }
    /// Code6:0c46 retire la porte pendant la troisième phase de l’animation.
    pub fn finish_door_animation(&mut self) {
        if let Some(i) = self.opening_door.take() {
            self.cells[i] = Cell::new(0);
        }
    }
    /// Clignement du bouton central de 32 × 32 de Code2:0baf.
    pub fn next_button_blink(&mut self, was_closed: bool) -> bool {
        !was_closed && self.bounded_random(20) == 0
    }
    /// Le choix de la bulle appartient à Code6:0f05, appelé après la simulation.
    pub fn select_end_bubble(&mut self) {
        if self.status == Status::Cleared {
            self.wow = self.bounded_random(2) == 0;
        }
    }
    pub fn tick(&mut self, input: Option<Direction>) {
        if let Some(block_sound) = self.player_turn(input) {
            self.actor_turn(block_sound);
        }
    }
    /// Première moitié de Code6:077d, jusqu’au pas du joueur compris. Renvoie `None` si
    /// la partie était déjà terminée, sinon le son de bloc en attente.
    fn player_turn(&mut self, input: Option<Direction>) -> Option<bool> {
        self.sounds.clear();
        if self.status != Status::Playing {
            self.motions.clear();
            return None;
        }
        self.finish_door_animation();
        let player = self.player();
        if let Some(p) = player {
            self.status = if self.caught_at(p) {
                Status::Caught
            } else if self.remaining == 0 {
                Status::Cleared
            } else {
                Status::Playing
            };
        }
        let block_sound = self.settle();
        if let Some(p) = player {
            if self.status == Status::Playing {
                for &i in &self.actors {
                    if matches!(self.cells[i].tile, 7 | 10) {
                        let visible = self.sight(i, p);
                        self.cells[i].visible = visible;
                        if visible.is_some() {
                            self.cells[i].target = compact(p);
                        }
                    }
                }
            }
            if std::mem::take(&mut self.peel) {
                self.sounds.push(Sound::Peel);
            }
            if let Some(key) = self.key.take() {
                self.sounds.push(Sound::Door);
                self.opening_door = self.cells.iter().rposition(|c| c.tile == key + 6);
            }
            self.cells[p].set_collecting(false);
            self.cells[p].set_pushing(false);
            self.cells[p].set_blink(false);
            self.cells[p].facing = None;
            if self.status == Status::Playing && input.and_then(|d| self.move_actor(p, d)).is_none()
            {
                let blink = self.bounded_random(10) == 0;
                self.cells[p].set_blink(blink);
            }
        }
        Some(block_sound)
    }
    /// Seconde moitié du tour : les acteurs jouent dans leur ordre de création.
    fn actor_turn(&mut self, block_sound: bool) {
        for a in 0..self.actors.len() {
            let i = self.actors[a];
            self.cells[i].set_pushing(false);
            if (self.status == Status::Playing || self.cells[i].tile == 2)
                && let Some((d, end)) = self.choose_direction(i) {
                self.actors[a] = self.move_along(i, d, end);
                continue;
            }
            self.cells[i].facing = None;
        }
        if block_sound {
            self.sounds.push(Sound::Block);
        }
        match self.status {
            Status::Caught => self.sounds.push(Sound::Caught),
            Status::Cleared => self.sounds.push(Sound::Win),
            Status::Playing => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(tiles: &[u8]) -> Game {
        let mut board = [0; CELLS];
        for (x, &tile) in tiles.iter().enumerate() {
            board[x * HEIGHT] = tile;
        }
        board[CELLS - 1] = 4;
        Game::from_tiles(1, &board)
    }
    #[test]
    fn edition_francaise() {
        for n in 0..=50 {
            let g = Game::new(n).unwrap();
            assert_eq!(
                g.cells.iter().filter(|c| c.tile == 1).count(),
                usize::from(n != 0)
            );
            if n > 0 {
                assert!(g.remaining > 0);
            }
        }
        assert!(Game::new(51).is_none());
    }
    #[test]
    fn poussee_en_chaine() {
        let mut g = row(&[1, 5, 5, 6, 0]);
        g.tick(Some(Direction::Right));
        assert_eq!(g.steps, 1);
        assert_eq!(g.cells[4 * HEIGHT].tile, 6);
    }
    #[test]
    fn bloc_lourd_bloque_sans_mutation() {
        let mut g = row(&[1, 6, 5, 0]);
        let before = g.cells;
        g.tick(Some(Direction::Right));
        assert_eq!(g.cells.map(|c| c.tile), before.map(|c| c.tile));
        assert_eq!(g.steps, 0);
    }
    #[test]
    fn cle_ouvre_la_porte_apres_le_tour_suivant() {
        let mut g = row(&[1, 14, 20, 19]);
        g.tick(Some(Direction::Right));
        assert_eq!(g.cells[2 * HEIGHT].tile, 20);
        g.tick(Some(Direction::Right));
        assert_eq!(g.player(), Some(HEIGHT));
        assert_eq!(g.opening_door, Some(2 * HEIGHT));
        assert!(g.sounds.contains(&Sound::Door));
        g.finish_door_animation();
        assert_eq!(g.cells[2 * HEIGHT].tile, 0);
        assert_eq!(g.cells[3 * HEIGHT].tile, 19);
        g.tick(Some(Direction::Right));
        assert_eq!(g.player(), Some(2 * HEIGHT));
    }
    #[test]
    fn derniere_peau() {
        let mut g = row(&[1, 4, 4]);
        g.cells[CELLS - 1] = Cell::new(0);
        g.remaining = 2;
        g.tick(Some(Direction::Right));
        assert_eq!(g.remaining, 1);
        g.tick(Some(Direction::Right));
        assert_eq!(g.remaining, 0);
        assert_eq!(g.status, Status::Playing);
        g.tick(None);
        assert_eq!(g.status, Status::Cleared);
    }
    #[test]
    fn diagonale_protegee() {
        let mut g = row(&[1, 3]);
        g.cells[HEIGHT + 1] = Cell::new(7);
        assert!(!g.caught());
        g.cells[HEIGHT] = Cell::new(0);
        assert!(g.caught());
    }
    #[test]
    fn vert_ne_pousse_pas() {
        let mut g = row(&[10, 5, 0]);
        assert!(g.move_actor(0, Direction::Right).is_none());
        g.cells[0] = Cell::new(7);
        assert!(g.move_actor(0, Direction::Right).is_some());
    }
    #[test]
    fn trajet_complet_premier_etage() {
        let mut game = Game::new(1).unwrap();
        let route = "RUUUUUURRDDDDDDRRRRDDDDDDRRUUUUUURRRRUUUUUURRDDDDDDRRR";
        for ch in route.chars() {
            let d = match ch {
                'L' => Direction::Left,
                'R' => Direction::Right,
                'U' => Direction::Up,
                'D' => Direction::Down,
                _ => unreachable!(),
            };
            game.tick(Some(d));
        }
        assert_eq!(game.steps, 54);
        assert_eq!(game.remaining, 0);
        game.tick(None);
        assert_eq!(game.status, Status::Cleared);
    }
    #[test]
    fn graine_du_runtime_16_bits() {
        let mut g = Game::new(1).unwrap();
        for (seed, bounded) in [(1, 0), (0x08088406, 3), (0xdc6dac1f, 86), (0x33dc589c, 20)] {
            assert_eq!(g.bounded_random(100), bounded);
            assert_eq!(g.rng, seed);
        }
    }
    #[test]
    fn limites() {
        let mut g = row(&[1]);
        g.tick(Some(Direction::Left));
        assert_eq!(g.steps, 0);
        assert_eq!(neighbor(HEIGHT - 1, Direction::Down), None);
    }
    #[test]
    fn le_contact_emporte_la_derniere_peau() {
        let mut board = [3; CELLS];
        for (x, t) in [1, 4, 0, 10].into_iter().enumerate() {
            board[(x + 4) * HEIGHT + 1] = t;
        }
        let mut g = Game::from_tiles(1, &board);
        g.tick(Some(Direction::Right));
        assert_eq!((g.remaining, g.status), (0, Status::Playing));
        g.tick(None);
        assert_eq!(g.status, Status::Caught);
    }
    #[test]
    fn comparer_chaque_tour_au_code_win16() {
        verifier_trace(
            include_str!("../analyse/traces-win16.tsv"),
            include_bytes!("../analyse/grilles-win16.bin"),
        );
    }

    #[test]
    fn simulation_prolongee_sur_les_cinquante_etages_et_la_demo() {
        let mut directions = 0x9e37_79b9u32;
        for level in 0..=LAST_LEVEL {
            let mut g = Game::new(level).unwrap();
            for turn in 0..2048 {
                directions = directions.wrapping_mul(1664525).wrapping_add(1013904223);
                let d = match (directions >> 16) % 5 {
                    0 => None,
                    index => Some(DIRECTIONS[(index - 1) as usize]),
                };
                g.tick(d);
                assert_eq!(
                    usize::from(g.remaining),
                    g.cells.iter().filter(|c| c.tile == 4).count(),
                    "étage {level} tour {turn}"
                );
                assert!(g.motions.iter().all(|m| m.from < CELLS && m.to < CELLS));
                if level > 0 {
                    assert_eq!(g.cells.iter().filter(|c| c.tile == 1).count(), 1);
                }
                g.finish_door_animation();
                if g.status != Status::Playing {
                    g = g.change_level(level).unwrap();
                }
            }
        }
    }

    #[test]
    fn le_tour_abrege_equivaut_au_balayage_complet_du_plateau() {
        // Deux parties jumelles : l’une ne revoit que les cases déplacées au tour
        // précédent, l’autre balaie les 273 cases comme la version 1.5.7.
        let mut directions = 0x51ed_270bu32;
        let mut sounds = 0;
        for level in 0..=LAST_LEVEL {
            let mut quick = Game::new(level).unwrap();
            quick.set_seed(u32::from(level) * 7919 + 3);
            let mut full = quick.clone();
            for turn in 0..2048 {
                directions = directions.wrapping_mul(1664525).wrapping_add(1013904223);
                let d = match (directions >> 16) % 5 {
                    0 => None,
                    index => Some(DIRECTIONS[(index - 1) as usize]),
                };
                full.sweep_next_turn();
                quick.tick(d);
                full.tick(d);
                let place = format!("étage {level} tour {turn}");
                assert_eq!(quick.cells, full.cells, "{place}");
                assert_eq!(quick.sounds, full.sounds, "{place}");
                assert!(quick.motions.iter().map(|m| (m.from, m.to)).eq(full.motions.iter().map(|m| (m.from, m.to))), "{place}");
                assert_eq!((quick.status, quick.remaining, quick.steps, quick.rng), (full.status, full.remaining, full.steps, full.rng), "{place}");
                assert_eq!(quick.player(), quick.cells.iter().position(|c| c.tile == 1), "{place}");
                sounds += quick.sounds.len();
                quick.finish_door_animation();
                full.finish_door_animation();
                if quick.status != Status::Playing {
                    quick = quick.change_level(level).unwrap();
                    full = quick.clone();
                }
            }
        }
        assert!(sounds > 1000, "{sounds} sons comparés");
    }

    #[test]
    #[ignore = "demande une trace QEMU indépendante, voir le guide"]
    fn verifier_un_parcours_externe() {
        let prefix = std::env::var("BANANA_TRACE").expect("préfixe des fichiers .tsv et .bin");
        verifier_trace(
            &std::fs::read_to_string(format!("{prefix}.tsv")).unwrap(),
            &std::fs::read(format!("{prefix}.bin")).unwrap(),
        );
    }

    fn verifier_trace(trace: &str, boards: &[u8]) {
        let mut game = Game::new(0).unwrap();
        let mut rows = 0;
        let mut failures = Vec::new();
        let mut failed = false;
        for (index, line) in trace.lines().skip(1).enumerate() {
            rows += 1;
            let fields: Vec<_> = line.split('\t').collect();
            if fields[3] == "1" {
                game = Game::new(fields[1].parse().unwrap()).unwrap();
                game.rng = u32::from_str_radix(fields[2], 16).unwrap();
                failed = false;
            }
            if failed {
                continue;
            }
            let input = match fields[4] {
                "L" => Some(Direction::Left),
                "R" => Some(Direction::Right),
                "U" => Some(Direction::Up),
                "D" => Some(Direction::Down),
                "." => None,
                _ => panic!("touche inconnue"),
            };
            game.tick(input);
            let expected = &boards[index * CELLS..(index + 1) * CELLS];
            let diff = (0..CELLS).find(|&i| game.cells[i].tile != expected[i]);
            let (ended, caught) = (
                game.status != Status::Playing,
                game.status == Status::Caught,
            );
            let rng = u32::from_str_radix(fields[8], 16).unwrap();
            // La bulle de fin est jouée par le dessin, après le relevé de Code6:077d.
            let sounds = game
                .sounds
                .iter()
                .filter_map(|s| match s {
                    Sound::Peel => Some("68"),
                    Sound::Door => Some("67"),
                    Sound::Block => Some("6d"),
                    Sound::AttackPurple => Some("6e"),
                    Sound::AttackGreen => Some("6f"),
                    Sound::Win | Sound::Caught => None,
                })
                .collect::<Vec<_>>()
                .join(",");
            if diff.is_some()
                || sounds != fields[10]
                || ended != (fields[5] == "1")
                || caught != (fields[6] == "1")
                || game.remaining != fields[7].parse::<u16>().unwrap()
                || rng != game.rng
            {
                failures.push(format!(
                    "essai {} étage {} tour {} graine {:08x}/{:08x}, sons [{}]/[{}], case {:?}",
                    fields[0],
                    fields[1],
                    fields[3],
                    game.rng,
                    rng,
                    sounds,
                    fields[10],
                    diff.map(|i| (coords(i), game.cells[i].tile, expected[i]))
                ));
                failed = true;
            }
        }
        assert_eq!(rows * CELLS, boards.len());
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
