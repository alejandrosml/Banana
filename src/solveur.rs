//! Solveur d’étage : toutes les peaux peuvent-elles encore être ramassées ?
//!
//! Le mode facile s’en sert avant chaque poussée : Berti ne pousse un bloc que si l’étage
//! reste soluble ensuite. Les monstres ne comptent pas ici : ils se déplacent, et un
//! monstre violet qui déplace un bloc échappe à Berti.
//!
//! Un état se résume aux blocs, aux peaux, clés et portes restantes, et à la zone où
//! Berti circule librement. Dans cette zone, il ramasse aussitôt peaux et clés : un objet
//! en moins ne gêne jamais, une porte ouverte non plus. Seules les poussées font donc
//! passer d’un état à l’autre. Une solution trouvée est une suite de poussées, rejouable
//! sur le plateau : c’est le certificat que l’étage reste soluble.
use crate::guide::{step, Tiles, NEIGHBORS, NONE};
use crate::{compact, rank, small, CELLS};
use std::collections::{BinaryHeap, HashMap};
use std::hash::{BuildHasherDefault, Hash, Hasher};

mod catalogue;

const WORDS: usize = CELLS.div_ceil(64);
/// États gardés en mémoire au plus par une recherche, soit une centaine de mégaoctets.
const MAX_STATES: usize = 400_000;

/// Cases d’une même ligne `row`, ou de tout le plateau si `row` vaut 13.
const fn cells_of_row(row: usize) -> Bits {
    let mut words = [0u64; WORDS];
    let mut i = 0;
    while i < CELLS {
        if row == 13 || i % 13 == row {
            words[i / 64] |= 1 << (i % 64);
        }
        i += 1;
    }
    Bits(words)
}
/// Rangées du haut et du bas, et le plateau entier : les cases vont par colonnes de 13,
/// la case du dessous suit celle du dessus.
const TOP: Bits = cells_of_row(0);
const BOTTOM: Bits = cells_of_row(12);
const BOARD: Bits = cells_of_row(13);

/// Ensemble de cases.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub(crate) struct Bits([u64; WORDS]);
impl Bits {
    /// Décale vers les cases de rang plus élevé, de `n` < 64.
    #[inline]
    fn shl(self, n: u32) -> Bits {
        let mut out = [0u64; WORDS];
        let mut carry = 0;
        for (o, &w) in out.iter_mut().zip(&self.0) {
            *o = w << n | carry;
            carry = w >> (64 - n);
        }
        Bits(out)
    }
    /// Décale vers les cases de rang moins élevé, de `n` < 64.
    #[inline]
    fn shr(self, n: u32) -> Bits {
        let mut out = [0u64; WORDS];
        let mut carry = 0;
        for (o, &w) in out.iter_mut().zip(&self.0).rev() {
            *o = w >> n | carry;
            carry = w << (64 - n);
        }
        Bits(out)
    }
    /// Cases de `self` d’où Berti peut tenter de pousser un des blocs `blocks` vers chacune
    /// des quatre directions : celles qui touchent un bloc de ce côté. Les autres poussées
    /// échouent d’emblée ; inutile de les essayer.
    fn pushers(self, blocks: Bits) -> [Bits; 4] {
        [
            self.and(blocks.shl(13)),
            self.and(blocks.shr(13)),
            self.and(blocks.shl(1)).minus(TOP),
            self.and(blocks.shr(1)).minus(BOTTOM),
        ]
    }
    /// Les cases voisines de celles-ci, haut, bas, gauche et droite.
    #[inline]
    fn grow(self) -> Bits {
        self.shr(1).minus(BOTTOM).or(self.shl(1).minus(TOP)).or(self.shr(13)).or(self.shl(13)).and(BOARD)
    }
    /// Les cases atteintes depuis celles-ci en ne passant que par `free`.
    fn flood(self, free: Bits) -> Bits {
        let up = free.minus(BOTTOM);
        let down = free.minus(TOP);
        let mut region = self;
        loop {
            let grown = region.or(region.shr(1).and(up)).or(region.shl(1).and(down))
                .or(region.shr(13).or(region.shl(13)).and(free));
            if grown == region {
                return region;
            }
            region = grown;
        }
    }
    #[inline]
    pub(crate) fn has(&self, i: usize) -> bool {
        self.0[i / 64] >> (i % 64) & 1 != 0
    }
    #[inline]
    fn put(&mut self, i: usize) {
        self.0[i / 64] |= 1 << (i % 64);
    }
    #[inline]
    fn take(&mut self, i: usize) {
        self.0[i / 64] &= !(1 << (i % 64));
    }
    fn none(&self) -> bool {
        self.0.iter().all(|&w| w == 0)
    }
    fn count(&self) -> u32 {
        self.0.iter().map(|w| w.count_ones()).sum()
    }
    fn and(mut self, other: Bits) -> Bits {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a &= b;
        }
        self
    }
    fn or(mut self, other: Bits) -> Bits {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a |= b;
        }
        self
    }
    fn minus(mut self, other: Bits) -> Bits {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a &= !b;
        }
        self
    }
    fn first(&self) -> Option<usize> {
        self.0.iter().enumerate().find(|&(_, &w)| w != 0).map(|(k, w)| k * 64 + w.trailing_zeros() as usize)
    }
    fn ones(self) -> impl Iterator<Item = usize> {
        self.0.into_iter().enumerate().flat_map(|(k, mut w)| {
            std::iter::from_fn(move || {
                (w != 0).then(|| {
                    let bit = w.trailing_zeros() as usize;
                    w &= w - 1;
                    k * 64 + bit
                })
            })
        })
    }
}

/// Ce que Berti peut encore atteindre et déplacer sur un plateau, dans l’hypothèse la
/// plus favorable. Un bloc absent de `movable` ne bougera plus jamais et une case absente
/// de `reach` ne sera plus jamais foulée : les deux conclusions sont sûres.
pub(crate) struct Analysis {
    pub(crate) reach: [bool; CELLS],
    pub(crate) movable: [bool; CELLS],
}

/// Le bloc en `cell` peut-il avancer vers `d` une fois dégagé ce qui peut l’être ?
fn chain_free(tiles: &Tiles, a: &Analysis, keys: u8, cell: usize, d: usize) -> bool {
    let mut i = cell;
    loop {
        let Some(next) = step(i, d) else { return false };
        match tiles[next] {
            0 => return true,
            // Un objet doit d’abord être ramassé, une porte ouverte par sa clé.
            4 | 13..=18 => return a.reach[next],
            tile @ 19..=24 => return keys & (1 << (tile - 19)) != 0,
            5 | 6 => {
                if a.movable[next] {
                    return true;
                }
                // Seul un bloc clair transmet la poussée (Code9:006b).
                if tiles[i] == 6 {
                    return false;
                }
                i = next;
            }
            _ => return false,
        }
    }
}

/// Plus petit point fixe : Berti atteint une case, donc pousse un bloc, donc atteint
/// d’autres cases. `helper` marque les cases d’où un monstre violet peut aussi pousser.
pub(crate) fn analyse(tiles: &Tiles, player: usize, helper: &[bool; CELLS], a: &mut Analysis) {
    a.movable = [false; CELLS];
    let mut keys = 0u8;
    let mut stack = [0u16; CELLS];
    loop {
        a.reach = [false; CELLS];
        a.reach[player] = true;
        stack[0] = compact(player);
        let mut top = 1;
        let mut found = keys;
        while top > 0 {
            top -= 1;
            let cell = stack[top] as usize;
            for &n in &NEIGHBORS[cell] {
                if n == NONE || a.reach[n as usize] {
                    continue;
                }
                let n = n as usize;
                let open = match tiles[n] {
                    0 | 4 => true,
                    tile @ 13..=18 => {
                        found |= 1 << (tile - 13);
                        true
                    }
                    5 | 6 => a.movable[n],
                    tile @ 19..=24 => keys & (1 << (tile - 19)) != 0,
                    _ => false,
                };
                if open {
                    a.reach[n] = true;
                    stack[top] = compact(n);
                    top += 1;
                }
            }
        }
        let mut changed = found != keys;
        keys = found;
        for cell in 0..CELLS {
            if !matches!(tiles[cell], 5 | 6) || a.movable[cell] {
                continue;
            }
            for d in 0..4 {
                let Some(side) = step(cell, d ^ 1) else { continue };
                if (a.reach[side] || helper[side]) && chain_free(tiles, a, keys, cell, d) {
                    a.movable[cell] = true;
                    changed = true;
                    break;
                }
            }
        }
        if !changed {
            break;
        }
    }
}

/// Hachage FxHash : rapide, et suffisant pour des états que la table compare en entier.
#[derive(Default)]
pub(crate) struct Fx(u64);
impl Hasher for Fx {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        let (chunks, reste) = bytes.as_chunks::<8>();
        for &chunk in chunks {
            self.write_u64(u64::from_le_bytes(chunk));
        }
        for &b in reste {
            self.write_u64(u64::from(b));
        }
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    fn write_u16(&mut self, v: u16) {
        self.write_u64(u64::from(v));
    }
    fn write_u32(&mut self, v: u32) {
        self.write_u64(u64::from(v));
    }
}
pub(crate) type FxMap<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;
pub(crate) type FxSet<K> = std::collections::HashSet<K, BuildHasherDefault<Fx>>;

/// Cases atteintes depuis la zone de Berti en traversant au plus `k` blocs ou portes, couche
/// après couche : les murs arrêtent, le reste se traverse librement. Chaque couche ajoute les
/// blocs voisins de la précédente, puis tout ce qu’ils ouvrent.
struct Layers {
    passable: Bits,
    free: Bits,
    reached: Bits,
}
impl Layers {
    /// `blocks` : les blocs, et les portes, qui comptent comme tels : leur clé peut se
    /// trouver plus loin.
    fn new(walls: Bits, blocks: Bits, region: Bits, avoided_keys: Bits) -> Self {
        let passable = BOARD.minus(walls);
        let free = passable.minus(blocks);
        // close_with a déjà parcouru toute la composante libre, sauf si
        // certaines clés ont été évitées. Ici ces clés redeviennent du sol.
        let reached = if avoided_keys.none() { region } else { region.flood(free) };
        Self { passable, free, reached }
    }
    /// Passe à la couche suivante. Faux si elle n’ajoute rien.
    fn next(&mut self) -> bool {
        let more = self.reached.or(self.reached.grow().and(self.passable)).flood(self.free);
        let grew = more != self.reached;
        self.reached = more;
        grew
    }
}

/// États déjà rencontrés par une recherche. Chaque case de la table garde le rang de l’état
/// dans la liste des états, plus un (zéro : case libre), et le haut de son empreinte : huit
/// octets au lieu d’une copie de l’état, qui en fait plus de deux cents.
#[derive(Default)]
struct Seen {
    slots: Vec<(u32, u32)>,
    len: usize,
}
impl Seen {
    fn clear(&mut self) {
        self.slots.fill((0, 0));
        self.len = 0;
    }
    fn len(&self) -> usize {
        self.len
    }
    /// Retient que `state` a le rang `rank` dans `states`, où il sera rangé juste après.
    /// Faux si un état égal y est déjà : rien n’est retenu.
    fn insert(&mut self, states: &[State], state: &State, rank: u32) -> bool {
        if (self.len + 1) * 2 > self.slots.len() {
            self.grow();
        }
        let mut hasher = Fx::default();
        state.hash(&mut hasher);
        let print = (hasher.finish() >> 32) as u32;
        let mask = self.slots.len() - 1;
        let mut i = print as usize & mask;
        loop {
            match self.slots[i] {
                (0, _) => {
                    self.slots[i] = (rank + 1, print);
                    self.len += 1;
                    return true;
                }
                (r, p) if p == print && states[(r - 1) as usize] == *state => return false,
                _ => i = (i + 1) & mask,
            }
        }
    }
    fn grow(&mut self) {
        let size = (self.slots.len() * 2).max(1024);
        let old = std::mem::replace(&mut self.slots, vec![(0, 0); size]);
        let mask = size - 1;
        for (rank, print) in old.into_iter().filter(|&(rank, _)| rank != 0) {
            let mut i = print as usize & mask;
            while self.slots[i].0 != 0 {
                i = (i + 1) & mask;
            }
            self.slots[i] = (rank, print);
        }
    }
}

/// Une poussée d’une solution : Berti, en `from`, pousse vers la direction de rang `dir`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Push {
    pub from: u16,
    pub dir: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// Une solution existe : `Solver::solution` la donne.
    Solvable,
    /// Aucune suite de poussées ne ramasse toutes les peaux.
    Unsolvable,
    /// Le budget de recherche est épuisé avant la réponse.
    Unknown,
}

/// État du solveur. `items` : les peaux, clés et portes encore en place. Ces trois sortes
/// de cases ne bougent jamais et ne font que disparaître : un seul ensemble les garde, et la
/// sorte de chacune se lit dans les masques du plateau chargé. L’état tient en 128 octets au
/// lieu de 208. `rep` est la plus petite case de la zone de Berti.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct State {
    light: Bits,
    heavy: Bits,
    items: Bits,
    rep: u16,
}

#[derive(Clone, Copy)]
struct Visit {
    parent: u32,
    push: Push,
}

/// Position traversée par une solution déjà trouvée, donc soluble, avec le rang de cette
/// solution et celui de la poussée qui suit. Toute position aux mêmes blocs, avec moins
/// de peaux, de clés et de portes, et dont la zone contient la sienne, l’est aussi.
#[derive(Clone, Copy)]
struct Anchor {
    items: Bits,
    rep: u16,
    solution: u32,
    step: u32,
}
/// Ancres retenues au plus pour un étage.
const MAX_ANCHORS: usize = 4096;

/// Solutions trouvées hors du jeu, depuis la position de départ, pour les étages que le
/// solveur ne résout pas dans le temps d’un clic : (étage, poussées (case, direction)).
/// Celle de l’étage 7 ne ramasse pas les clés b et d, qui ouvriraient la salle aux monstres.
/// À l’étage 34, les quatre monstres verts sont emmurés pour toujours et comptent comme des
/// murs. Un test les rejoue toutes.
const KNOWN: &[(u8, &[(u16, u8)])] = &[
    (7, &[(122, 2), (148, 2), (121, 1), (150, 1), (163, 3), (124, 3), (148, 1), (150, 3), (125, 1), (161, 2)]),
    (
        11,
        &[
            (121, 2), (120, 2), (119, 2), (105, 0), (92, 0), (79, 0), (66, 0), (54, 3), (68, 3), (69, 3), (60, 3),
            (72, 1), (75, 1), (88, 1), (113, 1), (124, 3), (69, 1), (85, 1), (120, 3), (82, 1),
        ],
    ),
    (12, &[(28, 3), (34, 3), (70, 3), (71, 1), (82, 3), (83, 1), (96, 1)]),
    (
        25,
        &[
            (108, 1), (159, 3), (121, 1), (217, 2), (47, 1), (226, 0), (60, 1), (217, 2), (73, 1),
            (230, 2), (86, 1), (230, 2), (99, 1), (230, 2), (112, 1), (121, 3), (122, 3),
        ],
    ),
    (
        29,
        &[
            (43, 1), (105, 3), (106, 3), (107, 3), (108, 3), (109, 3), (110, 3), (111, 3), (100, 1), (113, 3), (114, 3),
            (115, 1), (128, 1), (22, 1), (35, 1), (48, 2), (115, 0), (102, 0), (266, 2), (265, 2), (251, 2), (250, 2),
            (261, 0), (248, 0), (197, 2), (235, 0), (225, 0),
        ],
    ),
    (
        34,
        &[
            (136, 3), (137, 3), (138, 0), (125, 0), (112, 3), (113, 3), (114, 0), (101, 0), (88, 0), (138, 1), (151, 1),
            (164, 3), (165, 3), (166, 1), (179, 1), (192, 1),
        ],
    ),
    (39, &[(135, 0), (122, 0), (109, 0), (96, 0), (83, 0), (70, 3), (34, 3), (135, 1), (148, 1), (161, 1), (174, 1), (187, 1), (200, 3)]),
];

/// Solveur réutilisable : ses tables ne sont allouées qu’une fois.
/// Recherche mise de côté, reprise plus tard.
struct Stash {
    states: Vec<State>,
    visits: Vec<Visit>,
    seen: Seen,
    heap: BinaryHeap<std::cmp::Reverse<(u32, u32)>>,
    explored: usize,
}

/// Travail compté à la place du temps : une recherche s’arrête au même point sur toutes les
/// machines, et le mode facile joue partout de la même façon. Une unité vaut environ un
/// dixième de microseconde sur la machine qui a servi à l’étalonnage.
#[derive(Clone, Copy, Default, Debug)]
pub struct Clock {
    /// Travail effectué depuis la création du solveur.
    pub work: u64,
    /// Travail au-delà duquel la recherche en cours s’arrête sans réponse.
    pub limit: Option<u64>,
}
impl Clock {
    #[inline]
    pub fn spend(&mut self, units: u64) {
        self.work += units;
    }
    #[inline]
    pub fn late(&self) -> bool {
        self.limit.is_some_and(|limit| self.work > limit)
    }
}
/// Coût d’un état exploré, d’une zone inondée et d’un plateau chargé, en unités de travail.
const STATE_WORK: u64 = 18;
const CLOSE_WORK: u64 = 8;
const LOAD_WORK: u64 = 1;

pub struct Solver {
    /// Préfixe exact des apprentissages depuis le dernier oubli. Une divergence
    /// interdit toute consultation du catalogue jusqu’au prochain étage.
    prefix: Option<u16>,
    walls: Bits,
    /// Cases des peaux, des clés et des portes du plateau chargé.
    peel_cells: Bits,
    key_cells: Bits,
    door_cells: Bits,
    /// Numéro de chaque clé et de chaque porte, tel qu’au départ de la recherche.
    kind: [u8; CELLS],
    /// Cases des portes de chaque numéro, rangées par case croissante.
    doors_of: [Vec<u16>; 6],
    states: Vec<State>,
    visits: Vec<Visit>,
    seen: Seen,
    // La preuve de réversibilité ne consulte que quelques dizaines d’états. Son propre
    // index évite d’effacer celui d’une grande recherche à chaque poussée envisagée.
    undo_seen: Seen,
    heap: BinaryHeap<std::cmp::Reverse<(u32, u32)>>,
    solution: Vec<Push>,
    /// Positions connues solubles, rangées par disposition des blocs, et les solutions
    /// qui les ont révélées. Une recherche s’arrête dès qu’elle en rejoint une.
    anchors: FxMap<(Bits, Bits), Vec<Anchor>>,
    solutions: Vec<Vec<Push>>,
    anchored: usize,
    /// États examinés par la dernière recherche.
    pub explored: usize,
    /// Travail effectué et limite de la recherche en cours.
    pub clock: Clock,
    /// La dernière recherche s’est arrêtée sur sa limite de travail, avant d’avoir épuisé
    /// son budget.
    pub timed_out: bool,
    /// États gardés en mémoire au plus par une recherche.
    pub max_states: usize,
    /// Stratégie de la dernière recherche : vrai, elle creuse d’abord vers la peau la moins
    /// enfouie ; faux, elle avance en largeur, poussée par poussée.
    dig: bool,
    /// Clés à laisser où elles sont : Berti ne marche pas dessus. Le guide y range celles
    /// dont la porte ouvrirait le chemin aux monstres.
    avoid: Bits,
    /// Largeur pure, sans préférer les positions qui laissent moins de peaux : plus lente,
    /// mais elle ne s’enferme pas dans un palier où la dernière peau est déjà perdue. C’est
    /// ainsi que la solution de l’étage 11 a été trouvée, hors du jeu.
    fifo: bool,
}
impl Default for Solver {
    fn default() -> Self {
        Self::new()
    }
}

impl Solver {
    pub fn new() -> Self {
        Self {
            prefix: Some(0),
            walls: Bits::default(),
            peel_cells: Bits::default(),
            key_cells: Bits::default(),
            door_cells: Bits::default(),
            kind: [0; CELLS],
            doors_of: Default::default(),
            states: Vec::new(),
            visits: Vec::new(),
            seen: Seen::default(),
            undo_seen: Seen::default(),
            heap: BinaryHeap::new(),
            solution: Vec::new(),
            anchors: FxMap::default(),
            solutions: Vec::new(),
            anchored: 0,
            explored: 0,
            clock: Clock::default(),
            timed_out: false,
            max_states: MAX_STATES,
            dig: false,
            avoid: Bits::default(),
            fifo: false,
        }
    }

    /// Étude : mémoire retenue par les tables, en octets.
    #[cfg(test)]
    pub(crate) fn memory(&self) -> Vec<(&'static str, usize)> {
        use std::mem::size_of;
        vec![
            ("solveur états", self.states.capacity() * size_of::<State>()),
            ("solveur visites", self.visits.capacity() * size_of::<Visit>()),
            ("solveur index", (self.seen.slots.capacity() + self.undo_seen.slots.capacity()) * 8),
            ("solveur file", self.heap.capacity() * 8),
            ("solveur ancres", self.anchors.capacity() * 80 + self.anchors.values().map(|v| v.capacity() * size_of::<Anchor>()).sum::<usize>()),
            ("solveur solutions", self.solutions.iter().map(|v| v.capacity() * size_of::<Push>()).sum::<usize>()),
        ]
    }

    /// Clés que les prochaines recherches laissent en place, comme des murs.
    pub(crate) fn set_avoid(&mut self, cells: &[bool; CELLS]) {
        self.avoid = Bits::default();
        for (i, _) in cells.iter().enumerate().filter(|&(_, &a)| a) {
            self.avoid.put(i);
        }
    }

    /// Poussées de la dernière solution trouvée, dans l’ordre.
    pub fn solution(&self) -> &[Push] {
        &self.solution
    }

    /// Rend la mémoire des tables de recherche.
    pub(crate) fn release(&mut self) {
        self.states = Vec::new();
        self.visits = Vec::new();
        self.seen = Seen::default();
        self.undo_seen = Seen::default();
        self.heap = BinaryHeap::new();
    }

    /// Oublie les positions connues solubles : elles ne valent que pour un étage.
    pub fn forget(&mut self) {
        self.prefix = Some(0);
        self.anchors.clear();
        self.solutions.clear();
        self.anchored = 0;
    }

    /// Une solution de l’étage est-elle connue ?
    pub fn knows_level(&self) -> bool {
        !self.solutions.is_empty()
    }

    /// La table des positions connues est-elle pleine ?
    pub fn full(&self) -> bool {
        self.anchored >= MAX_ANCHORS
    }

    /// Retient la solution embarquée de cet étage, s’il en a une. `sealed` : cases des
    /// monstres emmurés depuis le départ, murs de plus sur le plateau de départ. Une solution
    /// qu’ils rendent impossible n’est pas retenue.
    pub fn learn_level(&mut self, level: u8, sealed: &[u16]) {
        let Some((_, pushes)) = KNOWN.iter().find(|(l, _)| *l == level) else { return };
        let Some(game) = crate::Game::new(level) else { return };
        let Some(berti) = game.player() else { return };
        let pushes: Vec<Push> = pushes.iter().map(|&(from, dir)| Push { from, dir }).collect();
        let mut tiles = crate::guide::board_of(&game);
        for &i in sealed {
            tiles[usize::from(i)] = 3;
        }
        self.learn(&tiles, berti, &pushes);
    }

    /// Retient une solution, Berti en `berti` sur ce plateau : chaque position qu’elle
    /// traverse devient une ancre pour les recherches suivantes. Elle est d’abord rejouée
    /// jusqu’au bout : une seule poussée impossible et aucune de ses positions n’est sûre.
    pub fn learn(&mut self, tiles: &Tiles, berti: usize, pushes: &[Push]) {
        if self.anchored >= MAX_ANCHORS || !self.replay(tiles, berti, pushes) {
            return;
        }
        self.prefix = self.advance(tiles, berti, pushes);
        let id = rank(self.solutions.len());
        self.solutions.push(pushes.to_vec());
        let mut s = self.load(tiles);
        let mut region = self.close(&mut s, berti);
        for (step, p) in pushes.iter().enumerate() {
            self.anchor(&s, id, rank(step));
            if !region.has(usize::from(p.from)) {
                return;
            }
            let Some((to, _)) = Self::push(&mut s, &self.walls, usize::from(p.from), usize::from(p.dir)) else { return };
            region = self.close(&mut s, to);
        }
    }
    /// Peaux encore en place dans cet état.
    #[inline]
    fn peels(&self, s: &State) -> Bits {
        s.items.and(self.peel_cells)
    }
    #[inline]
    fn keys(&self, s: &State) -> Bits {
        s.items.and(self.key_cells)
    }
    #[inline]
    fn doors(&self, s: &State) -> Bits {
        s.items.and(self.door_cells)
    }
    fn anchor(&mut self, s: &State, solution: u32, step: u32) {
        let list = self.anchors.entry((s.light, s.heavy)).or_default();
        if list.iter().any(|a| a.rep == s.rep && a.items == s.items) {
            return;
        }
        list.push(Anchor { items: s.items, rep: s.rep, solution, step });
        self.anchored += 1;
    }
    /// Ce plateau, Berti en `berti`, rejoint-il sans poussée une position connue soluble ?
    pub fn known(&mut self, tiles: &Tiles, berti: usize) -> bool {
        let mut s = self.load(tiles);
        let region = self.close(&mut s, berti);
        self.peels(&s).none() || self.dominated(&s, &region).is_some()
    }
    /// Ancre que cet état domine, s’il y en a une : la fin de sa solution le termine.
    fn dominated(&self, s: &State, region: &Bits) -> Option<(u32, u32)> {
        let list = self.anchors.get(&(s.light, s.heavy))?;
        list.iter()
            .find(|a| s.items.minus(a.items).none() && region.has(usize::from(a.rep)))
            .map(|a| (a.solution, a.step))
    }

    /// Lit un plateau de recherche (sans Berti ni monstres) et renvoie son état.
    fn load(&mut self, tiles: &Tiles) -> State {
        self.clock.spend(LOAD_WORK);
        let mut s = State { light: Bits::default(), heavy: Bits::default(), items: Bits::default(), rep: 0 };
        self.walls = Bits::default();
        self.peel_cells = Bits::default();
        self.key_cells = Bits::default();
        self.door_cells = Bits::default();
        for doors in &mut self.doors_of {
            doors.clear();
        }
        for (i, &tile) in tiles.iter().enumerate() {
            self.kind[i] = tile;
            match tile {
                4 => {
                    s.items.put(i);
                    self.peel_cells.put(i);
                }
                5 => s.light.put(i),
                6 => s.heavy.put(i),
                13..=18 => {
                    s.items.put(i);
                    self.key_cells.put(i);
                }
                19..=24 => {
                    s.items.put(i);
                    self.door_cells.put(i);
                    self.doors_of[usize::from(tile - 19)].push(compact(i));
                }
                0 => {}
                _ => self.walls.put(i),
            }
        }
        s
    }

    /// Zone parcourue librement depuis `from`, peaux et clés ramassées, portes ouvertes.
    fn close(&mut self, s: &mut State, from: usize) -> Bits {
        self.close_with(s, from, Bits::default())
    }
    /// Comme `close`, quand la zone contient d’avance les cases `seed` : l’inondation part
    /// de toutes, et non de la seule case de Berti. Une porte ouverte ne fait qu’agrandir la
    /// zone : la suivante repart de la précédente.
    fn close_with(&mut self, s: &mut State, from: usize, seed: Bits) -> Bits {
        let mut start = seed;
        start.put(from);
        loop {
            self.clock.spend(CLOSE_WORK);
            let solid = self.walls.or(s.light).or(s.heavy).or(self.doors(s)).or(self.avoid.and(self.keys(s)));
            let region = start.flood(BOARD.minus(solid));
            s.items = s.items.minus(region.and(self.peel_cells));
            let found = self.keys(s).and(region);
            if found.none() {
                s.rep = compact(region.first().unwrap_or(from));
                return region;
            }
            for key in found.ones() {
                s.items.take(key);
                // Code6:077d : la clé retire la dernière porte de son numéro.
                let doors = &self.doors_of[usize::from(self.kind[key] - 13)];
                if let Some(&door) = doors.iter().rev().find(|&&d| s.items.has(d as usize)) {
                    s.items.take(door as usize);
                }
            }
            start = region;
        }
    }
    /// Seule la destination du dernier bloc peut couper la zone. La case
    /// derrière lui était déjà occupée. Vérifier si ses trois autres voisins
    /// accessibles restent reliés entre eux, en passant par les coins avant.
    #[inline]
    fn kept(mut region: Bits, end: usize, d: usize) -> Bits {
        if !region.has(end) {
            return region;
        }
        region.take(end);
        let side = (d & 2) ^ 2;
        let inside = |cell, dir| step(cell, dir).is_some_and(|n| region.has(n));
        let a = inside(end, side);
        let b = inside(end, side + 1);
        let joined = match step(end, d).filter(|&n| region.has(n)) {
            Some(front) => (!a || inside(front, side)) && (!b || inside(front, side + 1)),
            None => !a || !b,
        };
        // Sans preuve locale, repartir de Berti comme pour une coupure réelle.
        if joined { region } else { Bits::default() }
    }

    /// Plateau de recherche correspondant à un état.
    #[cfg(test)]
    fn tiles_of(&self, s: &State) -> Tiles {
        std::array::from_fn(|i| {
            if self.walls.has(i) {
                3
            } else if s.light.has(i) {
                5
            } else if s.heavy.has(i) {
                6
            } else if s.items.has(i) {
                self.kind[i]
            } else {
                0
            }
        })
    }

    /// Vrai si une peau reste hors d’atteinte même dans l’hypothèse la plus favorable
    /// de `analyse` : aucune suite de poussées ne la rendra accessible.
    fn dead(&self, s: &State) -> bool {
        self.viable_region(s).is_none()
    }

    /// En cas de succès, conserver la toute première zone pour l’exploration. Les
    /// suivantes supposent déjà des blocs déplacés ou des portes ouvertes.
    fn viable_region(&self, s: &State) -> Option<Bits> {
        let blocks = s.light.or(s.heavy);
        let doors = self.doors(s);
        let keys = self.keys(s);
        let peels = self.peels(s);
        let floor = BOARD.minus(self.walls);
        let mut start = Bits::default();
        start.put(usize::from(s.rep));
        let initial = start.flood(floor.minus(blocks).minus(doors));
        let mut reach = initial;
        let mut movable = Bits::default();
        let mut open = Bits::default();
        let mut colors = 0u8;
        loop {
            if peels.minus(reach).none() {
                return Some(initial);
            }
            let mut changed = false;
            for key in keys.and(reach).ones() {
                let color = usize::from(self.kind[key] - 13);
                if colors & 1 << color == 0 {
                    colors |= 1 << color;
                    changed = true;
                    for &door in &self.doors_of[color] {
                        open.put(usize::from(door));
                    }
                }
            }
            for d in 0..4 {
                // Blocs dont la case de derrière, d’où Berti pousserait vers `d`, est atteinte.
                let behind = match d {
                    0 => reach.shr(13),
                    1 => reach.shl(13).and(BOARD),
                    2 => reach.shr(1).minus(BOTTOM),
                    _ => reach.shl(1).minus(TOP),
                };
                for cell in blocks.minus(movable).and(behind).ones() {
                    if self.chain_free(s, reach, movable, open, cell, d) {
                        movable.put(cell);
                        changed = true;
                    }
                }
            }
            if !changed {
                return None;
            }
            // Les cases traversables ne font que s’ajouter. Les précédentes restent
            // toutes atteintes et servent de départ à l’inondation suivante.
            let passable = floor.minus(blocks.minus(movable)).minus(doors.minus(open));
            reach = reach.flood(passable);
        }
    }

    /// Les états de la file ont déjà ramassé leurs clés accessibles. Si la première
    /// zone de l’analyse en contient, elle passe par une clé que le guide veut éviter.
    /// Dans ce cas seul le calcul ordinaire donne la zone autorisée.
    fn expansion_region(&mut self, state: &State, check_dead: bool) -> Option<Bits> {
        if check_dead {
            let region = self.viable_region(state)?;
            if self.keys(state).and(region).none() {
                // Sans clé, close ferait exactement une passe sur cette même zone.
                self.clock.spend(CLOSE_WORK);
                return Some(region);
            }
        }
        let mut probe = *state;
        Some(self.close(&mut probe, usize::from(state.rep)))
    }

    /// Comme `chain_free`, sur un état du solveur.
    fn chain_free(&self, s: &State, reach: Bits, movable: Bits, open: Bits, cell: usize, d: usize) -> bool {
        let mut i = cell;
        loop {
            let Some(next) = step(i, d) else { return false };
            if self.walls.has(next) {
                return false;
            }
            if s.light.has(next) || s.heavy.has(next) {
                if movable.has(next) {
                    return true;
                }
                // Seul un bloc clair transmet la poussée (Code9:006b).
                if s.heavy.has(i) {
                    return false;
                }
                i = next;
                continue;
            }
            if s.items.has(next) && self.door_cells.has(next) {
                return open.has(next);
            }
            if s.items.has(next) {
                return reach.has(next);
            }
            return true;
        }
    }

    /// Nombre minimal de blocs et de portes à traverser depuis la zone de Berti jusqu’à la
    /// peau la plus proche, `u16::MAX` si aucune ne s’atteint même ainsi : la recherche
    /// creuse d’abord là où une peau est presque dégagée.
    fn obstruction(&self, s: &State, region: &Bits) -> u32 {
        let mut layers = Layers::new(
            self.walls, s.light.or(s.heavy).or(self.doors(s)), *region, self.avoid.and(self.keys(s)),
        );
        let peels = self.peels(s);
        let mut crossed = 0;
        loop {
            if !layers.reached.and(peels).none() {
                return crossed;
            }
            if !layers.next() {
                return u32::from(u16::MAX);
            }
            crossed += 1;
        }
    }

    /// Pousse la chaîne de blocs voisine de `from` vers `d`, comme `Game::path_end` :
    /// des blocs clairs, puis au plus un bloc lourd en dernier, devant une case vide.
    /// Renvoie la case de Berti et celle du dernier bloc après la poussée.
    fn push(s: &mut State, walls: &Bits, from: usize, d: usize) -> Option<(usize, usize)> {
        let first = step(from, d)?;
        if !s.light.has(first) && !s.heavy.has(first) {
            return None;
        }
        let blocked = walls.or(s.items);
        let mut i = first;
        let end = loop {
            let next = step(i, d)?;
            if s.light.has(next) || s.heavy.has(next) {
                if s.heavy.has(i) {
                    return None;
                }
                i = next;
            } else if blocked.has(next) {
                return None;
            } else {
                break next;
            }
        };
        // Les blocs intermédiaires sont tous clairs. Seules les extrémités changent,
        // ainsi que la place libérée par un éventuel dernier bloc lourd.
        if s.heavy.has(i) {
            s.heavy.take(i);
            s.heavy.put(end);
            if i != first {
                s.light.take(first);
                s.light.put(i);
            }
        } else {
            s.light.take(first);
            s.light.put(end);
        }
        Some((first, end))
    }

    /// L’étage reste-t-il soluble, Berti en `berti` sur ce plateau ? `budget` borne le
    /// nombre d’états explorés. Une réponse `Solvable` laisse la solution dans `solution`.
    ///
    /// Deux stratégies se partagent le budget : avancer en largeur résout vite les étages
    /// où il faut d’abord s’écarter du but, creuser vers la peau la moins enfouie trouve la
    /// plupart des autres solutions. Un « insoluble » de l’une ou l’autre est définitif.
    pub fn check(&mut self, tiles: &Tiles, berti: usize, budget: usize) -> Verdict {
        self.check_catalogue(tiles, berti, budget)
    }

    fn check_full(&mut self, tiles: &Tiles, berti: usize, budget: usize) -> Verdict {
        self.timed_out = false;
        self.dig = false;
        if let Some(verdict) = self.begin(tiles, berti) {
            return verdict;
        }
        let verdict = self.run(budget / 8);
        if verdict != Verdict::Unknown || self.timed_out {
            return verdict;
        }
        // La recherche en largeur est mise de côté le temps de creuser, puis reprise là où
        // elle s’était arrêtée : aucun état n’est examiné deux fois.
        let wide = self.stash();
        self.dig = true;
        let verdict = match self.begin(tiles, berti) {
            Some(verdict) => verdict,
            None => self.run(budget / 2),
        };
        let dug = self.explored;
        if verdict != Verdict::Unknown || self.timed_out {
            self.explored += wide.explored;
            return verdict;
        }
        self.unstash(wide);
        self.dig = false;
        let verdict = self.run(budget - budget / 2);
        self.explored += dug;
        verdict
    }

    /// Une seule stratégie, `dig` ou en largeur. Public pour les recherches hors du jeu.
    #[doc(hidden)]
    pub fn search_with(&mut self, tiles: &Tiles, berti: usize, budget: usize, dig: bool) -> Verdict {
        self.dig = dig;
        self.timed_out = false;
        match self.begin(tiles, berti) {
            Some(verdict) => verdict,
            None => self.run(budget),
        }
    }

    /// Prépare une recherche depuis ce plateau. `Some` si la réponse est immédiate.
    fn begin(&mut self, tiles: &Tiles, berti: usize) -> Option<Verdict> {
        self.solution.clear();
        self.states.clear();
        self.visits.clear();
        self.seen.clear();
        self.heap.clear();
        self.explored = 0;
        let mut root = self.load(tiles);
        let reach = self.close(&mut root, berti);
        if self.peels(&root).none() {
            return Some(Verdict::Solvable);
        }
        if let Some((id, step)) = self.dominated(&root, &reach) {
            self.solution = self.solutions[id as usize][step as usize..].to_vec();
            return Some(Verdict::Solvable);
        }
        self.seen.insert(&self.states, &root, 0);
        self.states.push(root);
        self.visits.push(Visit { parent: u32::MAX, push: Push { from: compact(berti), dir: 0 } });
        if self.dead(&root) {
            return Some(Verdict::Unsolvable);
        }
        self.heap.push(std::cmp::Reverse((0, 0)));
        None
    }

    /// Poursuit la recherche préparée jusqu’à `budget` états explorés en tout.
    fn run(&mut self, budget: usize) -> Verdict {
        loop {
            let late = self.clock.late();
            // Le budget compte les états explorés ; la mémoire, les états engendrés.
            if self.explored >= budget || self.states.len() > self.max_states || late {
                self.timed_out |= late;
                return Verdict::Unknown;
            }
            let Some(std::cmp::Reverse((_, at))) = self.heap.pop() else { return Verdict::Unsolvable };
            self.explored += 1;
            self.clock.spend(STATE_WORK);
            let state = self.states[at as usize];
            // L’impasse ne se vérifie qu’au moment d’explorer : bien des états ne le sont jamais.
            let Some(region) = self.expansion_region(&state, at != 0) else { continue };
            let pushers = region.pushers(state.light.or(state.heavy));
            for cell in pushers[0].or(pushers[1]).or(pushers[2]).or(pushers[3]).ones() {
                for d in (0..4).filter(|&d| pushers[d].has(cell)) {
                    let mut next = state;
                    let Some((to, end)) = Self::push(&mut next, &self.walls, cell, d) else { continue };
                    let reach = self.close_with(&mut next, to, Self::kept(region, end, d));
                    let fresh = rank(self.states.len());
                    if !self.seen.insert(&self.states, &next, fresh) {
                        continue;
                    }
                    self.states.push(next);
                    self.visits.push(Visit { parent: at, push: Push { from: compact(cell), dir: small(d) } });
                    let anchor = self.dominated(&next, &reach);
                    if self.peels(&next).none() || anchor.is_some() {
                        self.trace(fresh);
                        if let Some((id, step)) = anchor {
                            self.solution.extend_from_slice(&self.solutions[id as usize][step as usize..]);
                        }
                        return Verdict::Solvable;
                    }
                    // D’abord les états qui laissent le moins de peaux. À égalité, en largeur
                    // ou vers la prochaine peau la moins enfouie, puis les plus anciens.
                    let mut priority = if self.fifo { 0 } else { self.peels(&next).count() << 16 };
                    if self.dig {
                        priority |= self.obstruction(&next, &reach).min(0xffff);
                    }
                    self.heap.push(std::cmp::Reverse((priority, fresh)));
                }
            }
        }
    }

    /// Met de côté la recherche en cours.
    fn stash(&mut self) -> Stash {
        Stash {
            states: std::mem::take(&mut self.states),
            visits: std::mem::take(&mut self.visits),
            seen: std::mem::take(&mut self.seen),
            heap: std::mem::take(&mut self.heap),
            explored: self.explored,
        }
    }
    /// Reprend une recherche mise de côté.
    fn unstash(&mut self, stash: Stash) {
        (self.states, self.visits, self.seen, self.heap, self.explored) = (stash.states, stash.visits, stash.seen, stash.heap, stash.explored);
    }

    /// Recherche en faisceau : à chaque poussée de plus, seules les `width` positions les
    /// plus prometteuses continuent, d’abord celles qui laissent le moins de peaux, puis
    /// celles où il reste le moins de blocs à traverser pour atteindre chacune. Incomplète,
    /// elle ne prouve jamais qu’un étage est perdu, mais trouve en peu d’états les longues
    /// solutions que la recherche en largeur n’atteint pas. `budget` borne les états
    /// explorés.
    pub fn beam(&mut self, tiles: &Tiles, berti: usize, width: usize, budget: usize) -> Verdict {
        self.timed_out = false;
        self.solution.clear();
        self.explored = 0;
        self.states.clear();
        self.seen.clear();
        let mut root = self.load(tiles);
        let reach = self.close(&mut root, berti);
        if self.peels(&root).none() {
            return Verdict::Solvable;
        }
        if let Some((id, step)) = self.dominated(&root, &reach) {
            self.solution = self.solutions[id as usize][step as usize..].to_vec();
            return Verdict::Solvable;
        }
        if self.dead(&root) {
            return Verdict::Unsolvable;
        }
        self.seen.insert(&self.states, &root, 0);
        self.states.push(root);
        let mut layers: Vec<Vec<(State, u32, Push)>> = vec![vec![(root, u32::MAX, Push { from: compact(berti), dir: 0 })]];
        let mut candidates: Vec<(u64, State, u32, Push)> = Vec::new();
        loop {
            let depth = layers.len() - 1;
            candidates.clear();
            for k in 0..layers[depth].len() {
                let state = layers[depth][k].0;
                self.explored += 1;
                self.clock.spend(STATE_WORK);
                let late = self.clock.late();
                if self.explored > budget || self.seen.len() > self.max_states || late {
                    self.timed_out |= late;
                    return Verdict::Unknown;
                }
                let Some(region) = self.expansion_region(&state, depth > 0) else { continue };
                let pushers = region.pushers(state.light.or(state.heavy));
                for cell in pushers[0].or(pushers[1]).or(pushers[2]).or(pushers[3]).ones() {
                    for d in (0..4).filter(|&d| pushers[d].has(cell)) {
                        let mut next = state;
                        let Some((to, end)) = Self::push(&mut next, &self.walls, cell, d) else { continue };
                        let reach = self.close_with(&mut next, to, Self::kept(region, end, d));
                        if !self.seen.insert(&self.states, &next, rank(self.states.len())) {
                            continue;
                        }
                        self.states.push(next);
                        let push = Push { from: compact(cell), dir: small(d) };
                        let anchor = self.dominated(&next, &reach);
                        if self.peels(&next).none() || anchor.is_some() {
                            let mut pushes = vec![push];
                            let mut at = rank(k);
                            for back in (1..=depth).rev() {
                                let (_, parent, p) = layers[back][at as usize];
                                pushes.push(p);
                                at = parent;
                            }
                            pushes.reverse();
                            if let Some((id, step)) = anchor {
                                pushes.extend_from_slice(&self.solutions[id as usize][step as usize..]);
                            }
                            self.solution = pushes;
                            return Verdict::Solvable;
                        }
                        let spread = self.spread(&next, &reach);
                        let score = u64::from(self.peels(&next).count()) << 40 | u64::from(spread) << 16 | u64::from(0xffff - reach.count());
                        candidates.push((score, next, rank(k), push));
                    }
                }
            }
            if candidates.is_empty() {
                return Verdict::Unknown;
            }
            candidates.sort_unstable_by_key(|c| c.0);
            candidates.truncate(width);
            layers.push(candidates.iter().map(|&(_, s, parent, push)| (s, parent, push)).collect());
        }
    }

    /// Somme, sur les peaux restantes, des blocs et portes à traverser au moins depuis la
    /// zone de Berti pour atteindre chacune.
    fn spread(&self, s: &State, region: &Bits) -> u32 {
        let mut layers = Layers::new(
            self.walls, s.light.or(s.heavy).or(self.doors(s)), *region, self.avoid.and(self.keys(s)),
        );
        let mut left = self.peels(s);
        let mut sum = 0;
        for crossed in 0..60 {
            let found = left.and(layers.reached);
            sum += found.count() * crossed;
            left = left.minus(found);
            if left.none() || !layers.next() {
                break;
            }
        }
        sum + left.count() * 60
    }

    fn trace(&mut self, mut at: u32) {
        self.solution.clear();
        while self.visits[at as usize].parent != u32::MAX {
            self.solution.push(self.visits[at as usize].push);
            at = self.visits[at as usize].parent;
        }
        self.solution.reverse();
    }

    /// Une peau est-elle hors d’atteinte pour de bon, même dans l’hypothèse la plus
    /// favorable ? Alors l’étage est insoluble, Berti en `berti` sur ce plateau.
    pub fn hopeless(&mut self, tiles: &Tiles, berti: usize) -> bool {
        let mut s = self.load(tiles);
        self.close(&mut s, berti);
        self.dead(&s)
    }

    /// Après une poussée, Berti peut-il retrouver une disposition au moins aussi favorable
    /// qu’avant : les mêmes blocs, et une zone qui contient la sienne ? Si oui, la poussée
    /// ne peut pas rendre l’étage insoluble, qu’il l’ait été ou non. `before` est le
    /// plateau avant la poussée, Berti en `from` ; `after` le plateau après, Berti en `to`.
    /// `budget` borne le nombre d’états examinés.
    pub fn reversible(&mut self, before: &Tiles, from: usize, after: &Tiles, to: usize, budget: usize) -> bool {
        self.timed_out = false;
        let mut goal = self.load(before);
        self.close(&mut goal, from);
        let mut root = self.load(after);
        self.close(&mut root, to);
        self.states.clear();
        self.undo_seen.clear();
        self.undo_seen.insert(&self.states, &root, 0);
        self.states.push(root);
        let mut head = 0;
        while head < self.states.len() && self.states.len() <= budget {
            let state = self.states[head];
            head += 1;
            self.clock.spend(STATE_WORK);
            if self.clock.late() {
                self.timed_out = true;
                return false;
            }
            let mut probe = state;
            let region = self.close(&mut probe, usize::from(state.rep));
            // Seuls les blocs déplacés ont à revenir : les autres restent où ils sont.
            let pushers = region.pushers(state.light.minus(goal.light).or(state.heavy.minus(goal.heavy)));
            for cell in pushers[0].or(pushers[1]).or(pushers[2]).or(pushers[3]).ones() {
                for d in (0..4).filter(|&d| pushers[d].has(cell)) {
                    let mut next = state;
                    let Some((to, end)) = Self::push(&mut next, &self.walls, cell, d) else { continue };
                    let reach = self.close_with(&mut next, to, Self::kept(region, end, d));
                    // Mêmes blocs, peaux, clés et portes en moins : la zone contient celle
                    // d’avant dès qu’elle en contient une case.
                    if next.light == goal.light && next.heavy == goal.heavy && reach.has(usize::from(goal.rep)) {
                        return true;
                    }
                    if self.undo_seen.insert(&self.states, &next, rank(self.states.len())) {
                        self.states.push(next);
                    }
                }
            }
        }
        false
    }

    /// Rejoue une solution sur ce plateau, Berti en `berti`. Vrai si chaque poussée reste
    /// possible et que toutes les peaux sont ramassées à la fin.
    pub fn replay(&mut self, tiles: &Tiles, berti: usize, pushes: &[Push]) -> bool {
        let mut s = self.load(tiles);
        let mut region = self.close(&mut s, berti);
        for p in pushes {
            if !region.has(usize::from(p.from)) {
                return false;
            }
            let Some((to, _)) = Self::push(&mut s, &self.walls, usize::from(p.from), usize::from(p.dir)) else {
                return false;
            };
            region = self.close(&mut s, to);
        }
        self.peels(&s).none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guide::board_of;
    use crate::{position, Game, LAST_LEVEL};

    fn carve(cells: &[(i32, i32, u8)]) -> (Tiles, usize) {
        let mut tiles = [3; CELLS];
        let mut berti = 0;
        for &(x, y, tile) in cells {
            let i = position(x, y).unwrap();
            if tile == 1 {
                berti = i;
                tiles[i] = 0;
            } else {
                tiles[i] = tile;
            }
        }
        (tiles, berti)
    }

    #[test]
    #[ignore = "recherche longue hors du jeu : ETAGE=11 BUDGET=5000000"]
    fn chercher_une_solution_hors_du_jeu() {
        let level: u8 = std::env::var("ETAGE").ok().and_then(|v| v.parse().ok()).unwrap_or(11);
        let budget: usize = std::env::var("BUDGET").ok().and_then(|v| v.parse().ok()).unwrap_or(5_000_000);
        let dig = std::env::var("CREUSER").is_ok();
        let game = Game::new(level).unwrap();
        let tiles = board_of(&game);
        let berti = game.player().unwrap();
        let mut solver = Solver::new();
        solver.max_states = std::env::var("MEMOIRE").ok().and_then(|v| v.parse().ok()).unwrap_or(4_000_000);
        let start = std::time::Instant::now();
        let verdict = solver.search_with(&tiles, berti, budget, dig);
        println!("étage {level} creuser {dig} : {verdict:?}, {} états explorés, {} gardés, {:?}", solver.explored, solver.states.len(), start.elapsed());
        if verdict == Verdict::Solvable {
            let pushes: Vec<String> = solver.solution().iter().map(|p| format!("({}, {})", p.from, p.dir)).collect();
            println!("SOLUTION {level} : [{}]", pushes.join(", "));
        }
    }

    /// Étude : recherche longue avec un relevé régulier de la meilleure position atteinte.
    /// `ETAGE`, `BUDGET`, `CREUSER`, `MEMOIRE`.
    #[test]
    #[ignore = "étude hors du jeu"]
    fn etude_progression() {
        let level: u8 = std::env::var("ETAGE").ok().and_then(|v| v.parse().ok()).unwrap_or(11);
        let budget: usize = std::env::var("BUDGET").ok().and_then(|v| v.parse().ok()).unwrap_or(1_000_000);
        let game = Game::new(level).unwrap();
        let tiles = board_of(&game);
        let berti = game.player().unwrap();
        let mut solver = Solver::new();
        solver.max_states = std::env::var("MEMOIRE").ok().and_then(|v| v.parse().ok()).unwrap_or(4_000_000);
        solver.dig = std::env::var("CREUSER").is_ok();
        solver.fifo = std::env::var("LARGEUR_PURE").is_ok();
        let start = std::time::Instant::now();
        assert!(solver.begin(&tiles, berti).is_none());
        let mut step = 0;
        let mut verdict = Verdict::Unknown;
        while step < budget {
            step = (step + 200_000).min(budget);
            verdict = solver.run(step);
            let best = solver.states.iter().map(|s| solver.peels(s).count()).min().unwrap_or(0);
            let mut counts = [0usize; 70];
            for std::cmp::Reverse((p, _)) in solver.heap.iter() {
                counts[((p >> 16) as usize).min(69)] += 1;
            }
            let spread: Vec<_> = counts.iter().enumerate().filter(|&(_, &c)| c > 0).map(|(k, c)| format!("{k}:{c}")).collect();
            println!("{:>9} explorés, {:>9} gardés, meilleure position {best} peaux, file {spread:?}, {:?}", solver.explored, solver.states.len(), start.elapsed());
            let mut last = std::collections::BTreeMap::new();
            for st in solver.states.iter().filter(|s| solver.peels(s).count() == best) {
                let key: Vec<_> = solver.peels(st).ones().map(crate::coords).collect();
                *last.entry(key).or_insert(0usize) += 1;
            }
            println!("    peaux restantes dans les meilleures positions : {last:?}");
            if verdict != Verdict::Unknown {
                break;
            }
        }
        println!("{verdict:?}");
        if verdict == Verdict::Solvable {
            let pushes: Vec<String> = solver.solution().iter().map(|p| format!("({}, {})", p.from, p.dir)).collect();
            println!("SOLUTION {level} : [{}]", pushes.join(", "));
        }
    }

    #[test]
    #[ignore = "mesure : budget du jeu sur les cinquante étages"]
    fn mesurer_le_solveur_sur_chaque_etage() {
        let budget: usize = std::env::var("BUDGET").ok().and_then(|v| v.parse().ok()).unwrap_or(12_000);
        let mut solver = Solver::new();
        for level in 1..=LAST_LEVEL {
            let game = Game::new(level).unwrap();
            let tiles = board_of(&game);
            let berti = game.player().unwrap();
            let start = std::time::Instant::now();
            let verdict = solver.check(&tiles, berti, budget);
            println!("étage {level:2} : {verdict:?} en {} poussées, {} états, {:?}", solver.solution().len(), solver.explored, start.elapsed());
        }
    }

    #[test]
    fn un_bloc_pousse_au_mauvais_endroit_rend_l_etage_insoluble() {
        // Couloir sans issue : Berti, bloc, case vide, peau. Toute poussée mure la peau.
        let (tiles, berti) = carve(&[(1, 1, 1), (2, 1, 5), (3, 1, 0), (4, 1, 4)]);
        assert_eq!(Solver::new().check(&tiles, berti, 1000), Verdict::Unsolvable);
        // Boucle par le bas : la peau (5, 1) s’atteint à pied, sans toucher au bloc.
        //   B o . . p
        //   . # . # #
        //   . . . # #
        let ring = [(1, 1, 1), (2, 1, 5), (3, 1, 0), (4, 1, 0), (5, 1, 4), (1, 2, 0), (3, 2, 0), (1, 3, 0), (2, 3, 0), (3, 3, 0)];
        let (tiles, berti) = carve(&ring);
        let mut solver = Solver::new();
        assert_eq!(solver.check(&tiles, berti, 1000), Verdict::Solvable);
        assert!(solver.solution().is_empty());
        // Poussé d’un cran vers la droite, le bloc ferme la boucle et la peau pour de bon.
        let mut pushed = tiles;
        (pushed[position(2, 1).unwrap()], pushed[position(3, 1).unwrap()]) = (0, 5);
        assert_eq!(solver.check(&pushed, position(2, 1).unwrap(), 1000), Verdict::Unsolvable);
    }

    #[test]
    fn une_poussee_preserve_uniquement_les_cases_reellement_accessibles() {
        let mut solver = Solver::new();
        for level in 1..=LAST_LEVEL {
            let game = Game::new(level).unwrap();
            let mut state = solver.load(&board_of(&game));
            let region = solver.close(&mut state, game.player().unwrap());
            for from in region.ones() {
                for d in 0..4 {
                    let mut next = state;
                    let Some((to, end)) = Solver::push(&mut next, &solver.walls, from, d) else { continue };
                    let mut reference = next;
                    let expected = solver.close(&mut reference, to);
                    let actual = solver.close_with(&mut next, to, Solver::kept(region, end, d));
                    assert_eq!(actual, expected, "étage {level} depuis {from}, direction {d}");
                    assert!(next == reference);
                }
            }
        }
    }

    #[test]
    fn les_couches_comptent_les_cles_evitees_comme_du_sol() {
        let (tiles, berti) = carve(&[(1, 1, 1), (2, 1, 13), (3, 1, 4), (4, 1, 5), (5, 1, 4)]);
        let mut forbidden = [false; CELLS];
        forbidden[position(2, 1).unwrap()] = true;
        let mut solver = Solver::new();
        solver.set_avoid(&forbidden);
        let mut state = solver.load(&tiles);
        let region = solver.close(&mut state, berti);
        assert_eq!(solver.obstruction(&state, &region), 0);
        assert_eq!(solver.spread(&state, &region), 1);
        solver.set_avoid(&[false; CELLS]);
        let region = solver.close(&mut state, berti);
        assert_eq!(solver.obstruction(&state, &region), 1);
        assert_eq!(solver.spread(&state, &region), 1);
    }

    #[test]
    fn la_zone_reutilisee_respecte_les_cles_evitees_et_le_budget() {
        let (tiles, berti) = carve(&[(1, 1, 1), (2, 1, 13), (3, 1, 4)]);
        let mut solver = Solver::new();
        for avoid in [false, true] {
            let mut forbidden = [false; CELLS];
            forbidden[position(2, 1).unwrap()] = avoid;
            solver.set_avoid(&forbidden);
            let mut state = solver.load(&tiles);
            let expected = solver.close(&mut state, berti);
            assert_eq!(expected.has(position(3, 1).unwrap()), !avoid);
            let before = solver.clock.work;
            assert_eq!(solver.expansion_region(&state, true), Some(expected));
            assert_eq!(solver.clock.work, before + CLOSE_WORK);
        }
        // Une impasse écartée avant l’expansion ne coûte aucune passe supplémentaire.
        let (tiles, berti) = carve(&[(1, 1, 1), (3, 1, 4)]);
        let mut state = solver.load(&tiles);
        solver.close(&mut state, berti);
        let before = solver.clock.work;
        assert_eq!(solver.expansion_region(&state, true), None);
        assert_eq!(solver.clock.work, before);
    }

    #[test]
    fn une_file_de_blocs_ne_deplace_que_ses_extremites_et_le_dernier_bloc_lourd() {
        let mut solver = Solver::new();
        for (line, expected) in [
            ([5, 5, 5, 0], [0, 5, 5, 5]),
            ([5, 5, 6, 0], [0, 5, 5, 6]),
            ([6, 0, 0, 0], [0, 6, 0, 0]),
        ] {
            let (tiles, berti) = carve(&[
                (1, 1, 1), (2, 1, line[0]), (3, 1, line[1]), (4, 1, line[2]), (5, 1, line[3]),
            ]);
            let mut state = solver.load(&tiles);
            let (to, end) = Solver::push(&mut state, &solver.walls, berti, crate::Direction::Right.index()).unwrap();
            assert_eq!(to, position(2, 1).unwrap());
            assert_eq!(end, position(if line[0] == 6 { 3 } else { 5 }, 1).unwrap());
            let after = solver.tiles_of(&state);
            assert_eq!([2, 3, 4, 5].map(|x| after[position(x, 1).unwrap()]), expected);
        }
    }

    #[test]
    fn une_poussee_que_berti_peut_defaire_est_reversible() {
        // Salle ouverte : le bloc poussé d’un cran se repousse par l’autre côté.
        let mut cells = vec![(1, 1, 1), (2, 1, 5), (5, 5, 4)];
        for x in 1..=5 {
            for y in 1..=5 {
                if !cells.iter().any(|&(a, b, _)| (a, b) == (x, y)) {
                    cells.push((x, y, 0));
                }
            }
        }
        let (before, berti) = carve(&cells);
        let mut after = before;
        (after[position(2, 1).unwrap()], after[position(3, 1).unwrap()]) = (0, 5);
        let mut solver = Solver::new();
        assert!(solver.reversible(&before, berti, &after, position(2, 1).unwrap(), 200));
        // Dans un couloir, Berti reste du mauvais côté : la poussée ne se défait pas.
        let (before, berti) = carve(&[(1, 1, 1), (2, 1, 5), (3, 1, 0), (4, 1, 0), (5, 1, 4)]);
        let mut after = before;
        (after[position(2, 1).unwrap()], after[position(3, 1).unwrap()]) = (0, 5);
        assert!(!solver.reversible(&before, berti, &after, position(2, 1).unwrap(), 200));
    }

    #[test]
    fn les_solutions_embarquees_terminent_leur_etage() {
        let mut solver = Solver::new();
        for &(level, pushes) in KNOWN {
            let game = Game::new(level).unwrap();
            let pushes: Vec<Push> = pushes.iter().map(|&(from, dir)| Push { from, dir }).collect();
            assert!(solver.replay(&board_of(&game), game.player().unwrap(), &pushes), "étage {level}");
            // Retenue, la solution prouve d’emblée la position de départ.
            solver.forget();
            solver.learn_level(level, &[]);
            assert_eq!(solver.check(&board_of(&game), game.player().unwrap(), 1), Verdict::Solvable);
            assert_eq!(solver.explored, 0);
        }
    }

    /// Les solutions embarquées se jouent aussi dans le moteur. Seuls les monstres emmurés
    /// pour toujours restent : ils ne bougent pas et empêchent qu’un bloc prenne leur place.
    /// Berti ramasse les clés à sa portée, marche jusqu’à chaque poussée et la fait, puis
    /// ramasse les peaux. Le modèle du solveur suit donc bien les règles du jeu.
    #[test]
    fn les_solutions_embarquees_se_jouent_dans_le_moteur() {
        fn walk_to(game: &mut Game, goal: usize) -> bool {
            let tiles = board_of(game);
            let start = game.player().unwrap();
            let mut from = [usize::MAX; CELLS];
            from[start] = start;
            let mut queue = std::collections::VecDeque::from([start]);
            while let Some(cell) = queue.pop_front() {
                for d in 0..4 {
                    let Some(n) = step(cell, d) else { continue };
                    if from[n] == usize::MAX && (n == goal || matches!(tiles[n], 0 | 4)) {
                        from[n] = cell;
                        queue.push_back(n);
                    }
                }
            }
            if from[goal] == usize::MAX {
                return false;
            }
            let mut path = vec![goal];
            while *path.last().unwrap() != start {
                path.push(from[*path.last().unwrap()]);
            }
            for pair in path.windows(2).rev() {
                let d = (0..4).find(|&d| step(pair[1], d) == Some(pair[0])).unwrap();
                game.tick(Some(crate::DIRECTIONS[d]));
                game.finish_door_animation();
            }
            game.player() == Some(goal)
        }
        /// Ramasse les clés et les peaux que Berti peut atteindre, comme le solveur le
        /// suppose : une poussée suivante pourrait les murer.
        fn take_items(game: &mut Game) {
            while let Some(item) = (0..CELLS).find(|&i| matches!(game.cells[i].tile, 4 | 13..=18) && {
                let mut probe = game.clone();
                walk_to(&mut probe, i)
            }) {
                assert!(walk_to(game, item));
                game.tick(None);
                game.finish_door_animation();
            }
        }
        for &(level, pushes) in KNOWN {
            let start = Game::new(level).unwrap();
            let board = board_of(&start);
            let tiles: [u8; CELLS] = std::array::from_fn(|i| match start.cells[i].tile {
                7 => 0,
                10 if board[i] != 3 => 0,
                t => t,
            });
            let mut game = Game::from_tiles(level, &tiles);
            for &(from, dir) in pushes {
                take_items(&mut game);
                assert!(walk_to(&mut game, usize::from(from)), "étage {level} : Berti n’atteint pas {:?}", crate::coords(usize::from(from)));
                let to = step(usize::from(from), usize::from(dir)).unwrap();
                game.tick(Some(crate::DIRECTIONS[usize::from(dir)]));
                game.finish_door_animation();
                assert_eq!(game.player(), Some(to), "étage {level} : la poussée depuis {:?} n’a pas eu lieu", crate::coords(usize::from(from)));
            }
            take_items(&mut game);
            assert_eq!(game.remaining, 0, "étage {level} : peaux hors d’atteinte");
            game.tick(None);
            assert_eq!(game.status, crate::Status::Cleared, "étage {level}");
        }
    }

    #[test]
    fn le_faisceau_trouve_les_longues_solutions_que_la_largeur_manque() {
        // Étage 11 : la recherche du jeu s’épuise sur un palier où la dernière peau est déjà
        // perdue ; un faisceau de 300 positions trouve une solution de 20 poussées.
        let game = Game::new(11).unwrap();
        let (tiles, berti) = (board_of(&game), game.player().unwrap());
        let mut solver = Solver::new();
        assert_eq!(solver.check(&tiles, berti, 3_000), Verdict::Unknown);
        assert_eq!(solver.beam(&tiles, berti, 300, 20_000), Verdict::Solvable);
        let pushes = solver.solution().to_vec();
        assert!(solver.replay(&tiles, berti, &pushes));
    }

    #[test]
    fn une_position_qui_rejoint_une_solution_connue_est_soluble() {
        // Étage 44 : la solution du départ est retenue. Après un écart d’une poussée que la
        // recherche ne saurait pas prouver seule avec ce budget, l’ancre suffit.
        let game = crate::Game::new(44).unwrap();
        let tiles = board_of(&game);
        let berti = game.player().unwrap();
        let mut solver = Solver::new();
        assert_eq!(solver.check(&tiles, berti, 20_000), Verdict::Solvable);
        let pushes = solver.solution().to_vec();
        solver.learn(&tiles, berti, &pushes);
        // Après la première poussée de la solution, la recherche aboutit d’emblée.
        let mut s = solver.load(&tiles);
        let region = solver.close(&mut s, berti);
        assert!(region.has(usize::from(pushes[0].from)));
        let (to, _) = Solver::push(&mut s, &solver.walls, usize::from(pushes[0].from), usize::from(pushes[0].dir)).unwrap();
        let after = solver.tiles_of(&s);
        assert_eq!(solver.check(&after, to, 1), Verdict::Solvable);
        assert_eq!(solver.explored, 0);
        let pushes = solver.solution().to_vec();
        assert!(solver.replay(&after, to, &pushes));
    }

    #[test]
    fn une_solution_trouvee_se_rejoue_poussee_par_poussee() {
        // La peau (3, 2) est au fond d’une niche que le bloc doit d’abord quitter.
        let (tiles, berti) = carve(&[(1, 1, 1), (2, 1, 5), (3, 1, 0), (4, 1, 0), (3, 2, 4)]);
        let mut solver = Solver::new();
        assert_eq!(solver.check(&tiles, berti, 1000), Verdict::Solvable);
        let pushes = solver.solution().to_vec();
        assert_eq!(pushes.len(), 2);
        assert!(solver.replay(&tiles, berti, &pushes));
        assert!(!solver.replay(&tiles, berti, &pushes[..1]));
    }

    #[test]
    fn la_cle_ouvre_la_derniere_porte_de_son_numero() {
        // Deux portes 1 : la clé n’ouvre que la seconde, celle de la plus grande case.
        let (tiles, berti) = carve(&[(1, 1, 1), (1, 2, 13), (2, 1, 19), (3, 1, 4), (1, 3, 0), (2, 3, 19), (3, 3, 4)]);
        assert_eq!(Solver::new().check(&tiles, berti, 1000), Verdict::Unsolvable);
        let (tiles, berti) = carve(&[(1, 1, 1), (1, 2, 13), (2, 1, 19), (3, 1, 0), (1, 3, 0), (2, 3, 19), (3, 3, 4)]);
        assert_eq!(Solver::new().check(&tiles, berti, 1000), Verdict::Solvable);
    }

    /// Étude : recherche en faisceau depuis le départ. `ETAGE`, `LARGEUR`, `BUDGET`.
    #[test]
    #[ignore = "étude"]
    fn etude_faisceau() {
        let level: u8 = std::env::var("ETAGE").ok().and_then(|v| v.parse().ok()).unwrap_or(34);
        let width: usize = std::env::var("LARGEUR").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
        let budget: usize = std::env::var("BUDGET").ok().and_then(|v| v.parse().ok()).unwrap_or(10_000_000);
        let game = Game::new(level).unwrap();
        let mut solver = Solver::new();
        solver.max_states = 20_000_000;
        let start = std::time::Instant::now();
        let verdict = solver.beam(&board_of(&game), game.player().unwrap(), width, budget);
        println!("étage {level} largeur {width} : {verdict:?} en {} poussées, {} états, {:?}", solver.solution().len(), solver.explored, start.elapsed());
        if verdict == Verdict::Solvable {
            let text: Vec<String> = solver.solution().iter().map(|p| format!("({}, {})", p.from, p.dir)).collect();
            println!("SOLUTION {level} : [{}]", text.join(", "));
        }
    }
}
