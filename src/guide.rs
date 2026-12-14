//! Mode facile à la souris : choisit, tour par tour, le prochain pas de Berti vers une case.
//!
//! Trois niveaux de décision.
//! 1. Le chemin. Un A* sur les dispositions du plateau, poussées et clés comprises, sans
//!    les monstres. Une poussée n’y entre que si elle ne peut pas rendre l’étage insoluble
//!    (voir `solveur`) : Berti sait la défaire, ou une solution complète de l’étage existe
//!    après elle.
//! 2. Le moment. Le moteur est déterministe et l’interface ne tire au sort qu’au rythme des
//!    impulsions : le planificateur rejoue donc exactement la suite de la partie sur des
//!    copies du moteur. Il cherche, tour par tour, la marche la plus rapide qui suit le
//!    chemin sans qu’aucun monstre ne touche Berti : attendre, s’écarter, faire un détour
//!    à pied ou passer derrière un monstre qui s’éloigne.
//! 3. Le recours. Si aucun passage sûr n’apparaît, Berti cherche un autre chemin qui évite
//!    la case gardée. Après un temps borné sans issue, il renonce et le signale.
//!
//! La prévision reste exacte tant que la partie se déroule sans interruption. Une pause,
//! un dialogue ou une touche la rompent : le planificateur le voit à l’empreinte de la
//! partie et recalcule. Le module ne modifie jamais la partie : il travaille sur des copies.
use crate::solveur::{analyse, Analysis, FxMap, FxSet, Push, Solver, Verdict};
use crate::{compact, coords, rank, small, Direction, Game, Status, CELLS, DIRECTIONS, HEIGHT, WIDTH};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

mod bornes;
pub mod parcours;
mod raccourcis;
mod champs;
mod poussees;
mod temps;
use champs::{downhill, flood, reaches_without, walk_field, walkable};
use poussees::{apply_step, Board, Change, Node, Plan};
use temps::{Course, Leg, Link, Probe, Reach};

const WALK: u16 = 10;
/// Une poussée coûte deux pas et demi de plus : Berti contourne un bloc quand le détour est court.
const PUSH: u16 = WALK + 25;
/// Surcoût d’une poussée que Berti ne saurait pas défaire : elle n’est permise qu’avec une
/// solution complète de l’étage, et Berti lui préfère un détour.
const FREEZE: u16 = 30;
/// Coût d’une poussée qui mène à une position connue soluble : à peine plus qu’un pas, pour
/// que le chemin suive d’abord les solutions connues, même longues.
const KNOWN_PUSH: u16 = WALK + 1;
/// Surcoût d’une clé dont la porte ouvrirait à des monstres le chemin de Berti : il ne la
/// ramasse que si aucun autre chemin ne mène au but.
const DANGER: u16 = 200 * WALK;
const MAX_NODES: usize = 40_000;
const MAX_BOARDS: usize = 4096;
/// États examinés pour savoir si Berti peut défaire une poussée.
const UNDO_BUDGET: usize = 64;
/// États examinés par le solveur pour une poussée qu’on ne peut pas défaire, puis pour
/// l’ensemble d’un calcul de chemin, enfin pour établir une solution depuis la position
/// réelle, rejouée ensuite sur chaque poussée envisagée.
const SOLVE_BUDGET: usize = 1_500;
const PLAN_SOLVE_BUDGET: usize = 6_000;
const ROOT_SOLVE_BUDGET: usize = 12_000;
/// Positions gardées à chaque poussée par la recherche en faisceau, et positions qu’elle
/// examine au plus.
const BEAM_WIDTH: usize = 300;
const BEAM_BUDGET: usize = 6_000;
// Les recherches se mesurent en travail, compté par l’horloge du solveur, et non en temps :
// Berti fait les mêmes choix sur toutes les machines. Une unité vaut environ un dixième de
// microseconde sur la machine d’étalonnage : 10 000 unités y font une milliseconde.
/// Travail accordé aux vérifications de poussées pendant un calcul de chemin. Au-delà, les
/// poussées encore à prouver sont refusées pour ce calcul-ci, sans que ce refus soit retenu.
const PLAN_WORK: u64 = 400_000;
/// Travail accordé, au moins, à la recherche d’une solution depuis la position réelle.
const ROOT_WORK: u64 = 600_000;
/// Recherches de chemin sans nouvelle tentative après une solution cherchée en vain faute
/// de travail accordé.
const ROOT_WAIT: u8 = 8;
/// Après un clic, le joueur attend une réponse : le calcul du chemin dispose de plus de travail.
const CLICK_WORK: u64 = 2_500_000;
/// Travail au-delà duquel un conseil ne cherche plus de détour.
const ADVISE_WORK: u64 = 600_000;
/// Coût d’un tour simulé, d’un nœud de la recherche de chemin et d’un champ de distances.
const PLAY_WORK: u64 = 4;
const POP_WORK: u64 = 1;
const FIELD_WORK: u64 = 34;
/// Tours que Berti doit pouvoir tenir après son arrivée : il ne s’arrête pas dans un piège.
const AFTERMATH: usize = 24;
/// Quand le but reste hors d’atteinte, la marche d’attente cherche à durer ce nombre de
/// tours, quitte à s’éloigner du chemin, puis à finir au plus près du but.
const SURVIVE: usize = 32;
/// Tours d’attente ou de détour qu’une recherche dans le temps s’accorde au-delà du chemin
/// le plus court, par paliers : la plupart des marches sûres sont presque directes.
const SLACKS: [usize; 3] = [4, 16, 48];
/// Au-delà de cette distance au monstre le plus proche, une partie n’est pas jugée plus
/// sûre qu’une autre : Berti préfère alors celle où il a fait le moins de pas, puisque le
/// compteur de pas reste celui du joueur.
const ROOM: u8 = 3;
/// Une marche qui ne mène pas encore au but est recalculée au bout de ce nombre de tours.
const REFRESH: usize = 8;
/// Recherches sans issue avant que Berti renonce, et détours essayés à chacune.
const GIVE_UP: u32 = 8;
/// Conseils successifs où le temps a manqué pour prouver une poussée : Berti patiente,
/// gardé, avant de déclarer la case inaccessible.
const PATIENCE: u32 = 4;
const DETOURS: usize = 3;
/// Travail au plus d’une recherche de chemin pour un détour : il est facultatif.
const DETOUR_WORK: u64 = 200_000;
/// Tours que Berti doit pouvoir passer immobile avant que la garde ne le fasse bouger.
const GUARD: usize = 24;
pub(crate) const NONE: u16 = u16::MAX;
/// Geste « rester sur place » dans les tables de la recherche, après les quatre directions.
const STAY: u8 = 4;

pub(crate) type Tiles = [u8; CELLS];

pub(crate) const NEIGHBORS: [[u16; 4]; CELLS] = {
    let mut table = [[NONE; 4]; CELLS];
    let mut i = 0;
    while i < CELLS {
        let (x, y) = (i / HEIGHT, i % HEIGHT);
        if x > 0 {
            table[i][0] = compact(i - HEIGHT);
        }
        if x + 1 < WIDTH {
            table[i][1] = compact(i + HEIGHT);
        }
        if y > 0 {
            table[i][2] = compact(i - 1);
        }
        if y + 1 < HEIGHT {
            table[i][3] = compact(i + 1);
        }
        i += 1;
    }
    table
};
/// Case voisine dans la direction de rang `d` (ordre de `DIRECTIONS`, l’opposée est `d ^ 1`).
#[inline]
pub(crate) fn step(i: usize, d: usize) -> Option<usize> {
    let n = NEIGHBORS[i][d];
    (n != NONE).then_some(n as usize)
}
fn manhattan(a: usize, b: usize) -> u16 {
    let ((ax, ay), (bx, by)) = (coords(a), coords(b));
    ((ax - bx).abs() + (ay - by).abs()) as u16
}
const fn is_item(tile: u8) -> bool {
    matches!(tile, 4 | 13..=18)
}

/// Monstres verts emmurés pour toujours. Chacun de leurs voisins est un mur, un bord, un
/// autre monstre emmuré ou un bloc figé : le long de chaque axe, la file de blocs figés
/// qui le contient bute sur un mur, un bord ou un monstre emmuré. Ce butoir arrête la file
/// d’un côté, et personne ne peut s’y tenir pour la pousser de l’autre. Un monstre vert ne
/// pousse rien et un bloc n’entre pas sur un monstre. C’est le plus grand ensemble stable :
/// tant qu’aucun de ses membres n’a bougé, aucun ne peut bouger le premier.
fn sealed_monsters(tiles: &Tiles) -> [bool; CELLS] {
    let block = |t: u8| matches!(t, 5 | 6);
    let mut fixed: [bool; CELLS] = std::array::from_fn(|i| matches!(tiles[i], 3 | 5 | 6 | 10));
    loop {
        let mut changed = false;
        for i in 0..CELLS {
            if !fixed[i] || tiles[i] == 3 {
                continue;
            }
            let stays = if tiles[i] == 10 {
                (0..4).all(|d| step(i, d).is_none_or(|n| fixed[n]))
            } else {
                let stops = |d: usize| {
                    let mut j = i;
                    loop {
                        match step(j, d) {
                            None => return true,
                            Some(n) if fixed[n] && block(tiles[n]) => j = n,
                            Some(n) => return fixed[n] && matches!(tiles[n], 3 | 10),
                        }
                    }
                };
                (stops(0) || stops(1)) && (stops(2) || stops(3))
            };
            if !stays {
                fixed[i] = false;
                changed = true;
            }
        }
        if !changed {
            return std::array::from_fn(|i| fixed[i] && tiles[i] == 10);
        }
    }
}

/// Plateau de recherche : ni Berti, ni monstres, ni marqueurs. Une porte dont la clé
/// vient d’être ramassée est déjà retirée. Un monstre emmuré pour toujours devient un mur :
/// aucune poussée ne pourra mettre un bloc à sa place.
#[doc(hidden)]
pub fn board_of(game: &Game) -> Tiles {
    let mut tiles: Tiles = std::array::from_fn(|i| match game.cells[i].tile {
        1 | 2 | 7 | 25 | 26 => 0,
        tile => tile,
    });
    if tiles.contains(&10) {
        let sealed = sealed_monsters(&tiles);
        for (tile, sealed) in tiles.iter_mut().zip(sealed) {
            if *tile == 10 {
                *tile = if sealed { 3 } else { 0 };
            }
        }
    }
    if let Some(i) = game.opening_door {
        tiles[i] = 0;
    }
    if let Some(i) = game.key.and_then(|key| tiles.iter().rposition(|&t| t == key + 6)) {
        tiles[i] = 0;
    }
    tiles
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Advice {
    /// Avancer d’une case.
    Step(Direction),
    /// Rester sur place ce tour-ci : le chemin est momentanément exposé ou fermé.
    Wait,
    /// Berti est sur la case demandée.
    Arrived,
    /// Aucun chemin admissible, même sans monstre.
    Unreachable,
    /// Un monstre garde le passage depuis trop longtemps et aucun détour n’existe.
    Guarded,
}

/// Un tour de la partie tel que l’interface le joue : le pas de Berti, puis quatre
/// impulsions de 100 ms dont chacune tire au sort le clignement du bouton central.
/// `button` est l’état du bouton au moment du conseil, puis au conseil suivant.
pub fn play(game: &mut Game, button: &mut bool, input: Option<Direction>) {
    game.tick(input);
    between_turns(game, button);
}
/// Ce que les quatre impulsions d’un tour changent à la partie après le pas de Berti : le
/// clignement du bouton tiré à chacune, et la porte ouverte qui disparaît.
pub fn between_turns(game: &mut Game, button: &mut bool) {
    for _ in 0..4 {
        if game.status == Status::Playing {
            *button = game.next_button_blink(*button);
        }
    }
    game.finish_door_animation();
}
fn fingerprint(game: &Game, button: bool) -> u64 {
    game.fingerprint() ^ u64::from(button)
}
/// Distance de `cell` au monstre le plus proche, diagonales comprises.
fn safety(game: &Game, cell: usize) -> u8 {
    let (x, y) = coords(cell);
    game.actors
        .iter()
        .filter(|&&i| matches!(game.cells[i].tile, 7 | 10))
        .map(|&i| {
            let (a, b) = coords(i);
            (a - x).abs().max((b - y).abs())
        })
        .min()
        .unwrap_or(99)
        .min(99) as u8
}
fn has_monsters(game: &Game) -> bool {
    game.actors.iter().any(|&i| matches!(game.cells[i].tile, 7 | 10))
}
fn digest(tiles: &Tiles, cell: usize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (tiles, cell).hash(&mut h);
    h.finish()
}

/// Planificateur réutilisable d’un tour à l’autre : ses tampons ne sont alloués qu’une fois.
pub struct Guide {
    boards: Vec<Board>,
    used: usize,
    /// Rang de chaque plateau rencontré, par empreinte.
    board_index: FxMap<u64, u16>,
    /// Pas déjà examinés qui modifient un plateau, par plateau, case d’arrivée et direction :
    /// plateau obtenu et coût, ou `u32::MAX` si le pas est refusé. Une table creuse : chaque
    /// plateau n’en voit que quelques-uns.
    transitions: FxMap<u32, u32>,
    nodes: Vec<Node>,
    heap: BinaryHeap<Reverse<(u16, u32)>>,
    analysis: Analysis,
    plan: Option<Plan>,
    /// Cases qu’un détour doit éviter.
    forbidden: [bool; CELLS],
    /// Seconde recherche de chemin : seules les poussées qui rejoignent une solution connue.
    known_only: bool,
    /// Clés dont la porte s’ouvre sur la zone d’un monstre qui ne peut pas encore atteindre
    /// Berti, quand le but s’en passe : voir `assess`.
    danger: [bool; CELLS],
    /// Couleurs des clés dangereuses dont la recherche de chemin en cours ne peut pas se
    /// passer : le but est derrière une de leurs portes.
    needed: [bool; 6],
    /// But de la recherche de chemin en cours, clés par couleur et couleur de chaque porte
    /// sur le plateau de départ, puis estimations du chemin restant, par jeu de couleurs
    /// encore fermées : voir `estimate`.
    goal: usize,
    goal_tiles: Tiles,
    goal_keys: [Vec<u16>; 6],
    fields: Vec<Option<Box<[u16; CELLS]>>>,
    /// La recherche en cours a atteint le nombre maximal de nœuds ou de plateaux.
    exhausted: bool,
    /// La recherche en cours a refusé au moins une poussée.
    refused: bool,
    solver: Solver,
    /// Décisions déjà prises sur des poussées : permise (avec son surcoût) ou refusée.
    verdicts: FxMap<u64, Option<u16>>,
    /// Solution de l’étage depuis la position réelle : elle prouve toute poussée qui la
    /// laisse jouable. Elle n’est cherchée qu’à la première poussée irréversible envisagée,
    /// et une position où la recherche a échoué n’est pas réexaminée.
    certificate: Vec<Push>,
    root: Option<(Tiles, usize)>,
    hard: FxSet<u64>,
    /// Positions d’où la solution en cours a été apprise : un monstre violet qui déplace un
    /// bloc sans la gêner la laisse valable, mais ses positions changent.
    learned: FxSet<u64>,
    /// Recherches de chemin ou vérifications à laisser passer, après une recherche de
    /// solution interrompue faute de temps, avant d’en tenter une autre.
    root_wait: u8,
    solve_spent: usize,
    /// Une poussée a été refusée faute de travail accordé ou de budget pendant la dernière
    /// recherche de chemin : son échec n’est pas définitif.
    undecided: bool,
    /// Conseils successifs restés sans chemin faute de travail accordé.
    patience: u32,
    /// Fin du travail accordé à la recherche de chemin en cours, sur l’horloge du solveur.
    deadline: u64,
    /// Fin du travail accordé au conseil en cours.
    limit: u64,
    level: u8,
    /// Monstres emmurés pour toujours, devenus des murs du plateau de recherche. Un nouveau
    /// venu change le modèle : les positions connues solubles sont oubliées.
    sealed: Vec<u16>,
    /// L’étage a une solution embarquée.
    embedded: bool,
    legs: Vec<Leg>,
    layers: [Vec<Probe>; 2],
    sizes: [usize; 2],
    links: Vec<Vec<Link>>,
    slots: Vec<u32>,
    touched: Vec<usize>,
    scratch: Option<Probe>,
    /// Couches de la vérification qu’une arrivée n’est pas un piège, et leurs liens.
    spare: [Vec<Game>; 2],
    spare_links: Vec<Vec<Link>>,
    course: Option<Course>,
    /// Recherches successives sans marche jusqu’au but, pour la destination en cours.
    failures: u32,
    holding: bool,
    cautious: bool,
    /// Sans limite de travail : seuls les budgets des tables bornent les recherches. Pour
    /// les tests.
    unhurried: bool,
    /// Temps passé à chercher des chemins, puis des marches dans le temps, enfin dans les
    /// vérifications de poussées. Pour les mesures.
    #[doc(hidden)]
    pub spent: [std::time::Duration; 6],
    /// Recherches dans le temps effectuées : une prévision juste n’en demande qu’une par
    /// trajet sûr. Pour les tests.
    #[doc(hidden)]
    pub searches: u32,
}
impl Default for Guide {
    fn default() -> Self {
        Self::new()
    }
}

impl Guide {
    pub fn new() -> Self {
        Self {
            boards: Vec::new(),
            used: 0,
            board_index: FxMap::default(),
            transitions: FxMap::default(),
            nodes: Vec::new(),
            heap: BinaryHeap::new(),
            analysis: Analysis { reach: [false; CELLS], movable: [false; CELLS] },
            plan: None,
            forbidden: [false; CELLS],
            known_only: false,
            danger: [false; CELLS],
            needed: [false; 6],
            goal: 0,
            goal_tiles: [0; CELLS],
            goal_keys: Default::default(),
            fields: Vec::new(),
            exhausted: false,
            refused: false,
            solver: Solver::new(),
            verdicts: FxMap::default(),
            certificate: Vec::new(),
            root: None,
            hard: FxSet::default(),
            learned: FxSet::default(),
            root_wait: 0,
            solve_spent: 0,
            undecided: false,
            patience: 0,
            deadline: 0,
            limit: 0,
            level: u8::MAX,
            sealed: Vec::new(),
            embedded: false,
            legs: Vec::new(),
            layers: [Vec::new(), Vec::new()],
            sizes: [0; 2],
            links: Vec::new(),
            slots: Vec::new(),
            touched: Vec::new(),
            scratch: None,
            spare: [Vec::new(), Vec::new()],
            spare_links: Vec::new(),
            course: None,
            failures: 0,
            holding: false,
            cautious: true,
            unhurried: false,
            spent: [std::time::Duration::ZERO; 6],
            searches: 0,
        }
    }
    /// Sert aux mesures : sans prudence, le planificateur ignore les monstres.
    #[doc(hidden)]
    pub fn set_cautious(&mut self, cautious: bool) {
        self.cautious = cautious;
    }
    /// Sert aux tests : aucune limite de travail, seulement les budgets des tables.
    #[doc(hidden)]
    pub fn set_unhurried(&mut self, unhurried: bool) {
        self.unhurried = unhurried;
    }
    /// Travail effectué depuis la création du guide, en unités de l’horloge du solveur.
    /// Pour les mesures et les tests de reproductibilité.
    #[doc(hidden)]
    pub fn work(&self) -> u64 {
        self.solver.clock.work
    }
    /// Vrai quand le dernier conseil fait patienter Berti ou l’écarte de son chemin à
    /// cause d’un monstre.
    pub fn holding(&self) -> bool {
        self.holding
    }
    /// Oublie le chemin en cours, par exemple quand le joueur reprend la main.
    pub fn reset(&mut self) {
        self.plan = None;
        self.course = None;
        self.failures = 0;
        self.patience = 0;
        self.holding = false;
    }
    /// Repère les clés dangereuses : celles dont la porte touche la zone d’un monstre, quand
    /// cette zone n’atteint pas encore Berti. Un monstre ne traverse ni peau, ni clé, ni porte,
    /// et seul le violet pousse des blocs.
    fn assess(&mut self, game: &Game) {
        self.danger = [false; CELLS];
        let mut zone = [false; CELLS];
        let mut queue: Vec<usize> = Vec::new();
        for &i in &game.actors {
            if matches!(game.cells[i].tile, 7 | 10) && !zone[i] {
                let purple = game.cells[i].tile == 7;
                zone[i] = true;
                queue.clear();
                queue.push(i);
                while let Some(cell) = queue.pop() {
                    for &n in &NEIGHBORS[cell] {
                        let Some(n) = (n != NONE).then_some(usize::from(n)) else { continue };
                        let open = match game.cells[n].tile {
                            0 | 1 | 7 | 10 | 25 | 26 => true,
                            5 | 6 => purple,
                            _ => false,
                        };
                        if open && !zone[n] {
                            zone[n] = true;
                            queue.push(n);
                        }
                    }
                }
            }
        }
        if game.player().is_none_or(|p| zone[p]) {
            return;
        }
        for i in 0..CELLS {
            if let key @ 13..=18 = game.cells[i].tile {
                let door = game.cells.iter().rposition(|c| c.tile == key + 6);
                self.danger[i] = door.is_some_and(|d| NEIGHBORS[d].iter().any(|&n| n != NONE && zone[usize::from(n)]));
            }
        }
    }

    /// Les décisions sur les poussées ne valent que pour l’étage où elles ont été prises.
    fn sync_level(&mut self, game: &Game) -> Tiles {
        let board = board_of(game);
        let sealed: Vec<u16> = (0..CELLS).filter(|&i| board[i] == 3 && game.cells[i].tile == 10).map(compact).collect();
        // Un monstre emmuré en cours de partie rend fausses les solutions qui passaient par
        // sa case : elles avaient été trouvées sans lui.
        if game.level != self.level || sealed != self.sealed {
            self.level = game.level;
            self.sealed = sealed;
            self.verdicts.clear();
            self.certificate.clear();
            self.hard.clear();
            self.learned.clear();
            self.root_wait = 0;
            self.solver.forget();
            self.release();
            self.solver.learn_level(game.level, &self.sealed);
            self.embedded = self.solver.knows_level();
            self.reset();
        }
        board
    }

    /// Rend la mémoire des grandes tables : elles ne servent qu’à un étage, et le suivant
    /// n’en demande peut-être pas autant.
    fn release(&mut self) {
        self.boards = Vec::new();
        self.used = 0;
        self.board_index = FxMap::default();
        self.transitions = FxMap::default();
        self.nodes = Vec::new();
        self.heap = BinaryHeap::new();
        self.layers = [Vec::new(), Vec::new()];
        self.links = Vec::new();
        self.slots = Vec::new();
        self.spare = [Vec::new(), Vec::new()];
        self.spare_links = Vec::new();
        self.verdicts = FxMap::default();
        self.solver.release();
    }

    /// Berti peut-il rejoindre `target`, poussées et clés comprises, sans rendre l’étage
    /// insoluble ? Ne tient pas compte des monstres. Sert à refuser un clic d’emblée.
    pub fn reachable(&mut self, game: &Game, target: usize) -> bool {
        let tiles = self.sync_level(game);
        self.assess(game);
        let Some(start) = game.player() else { return false };
        if target >= CELLS {
            return false;
        }
        if start == target {
            return true;
        }
        self.follow(&tiles, start, target, CLICK_WORK) || self.replan(&tiles, start, target, CLICK_WORK)
    }

    /// Prochain geste de Berti pour rejoindre `target` depuis l’état actuel de la partie.
    /// À appeler juste avant `Game::tick`, qui reçoit la direction conseillée, avec l’état
    /// du bouton central après le tirage de l’impulsion en cours.
    pub fn advise(&mut self, game: &Game, button: bool, target: usize) -> Advice {
        self.holding = false;
        self.limit = self.allow(ADVISE_WORK);
        let tiles = self.sync_level(game);
        self.assess(game);
        if game.status != Status::Playing {
            return Advice::Wait;
        }
        let Some(start) = game.player() else { return Advice::Unreachable };
        if target >= CELLS {
            return Advice::Unreachable;
        }
        if start == target {
            self.reset();
            return Advice::Arrived;
        }
        // Après un échec faute de travail accordé, chaque nouvel essai en reçoit deux fois
        // plus, jusqu’à ce qu’avait reçu le clic qui avait accepté la case.
        let allowance = (PLAN_WORK << self.patience.min(3)).min(CLICK_WORK);
        if !self.follow(&tiles, start, target, allowance) {
            self.course = None;
            if !self.replan(&tiles, start, target, allowance) {
                // Le temps a manqué pour prouver une poussée : la recherche reprendra au
                // conseil suivant, Berti gardé en attendant.
                if self.undecided && self.patience < PATIENCE {
                    self.patience += 1;
                    let step = self.guard(game, button);
                    self.holding = true;
                    return step.map_or(Advice::Wait, Advice::Step);
                }
                self.reset();
                return Advice::Unreachable;
            }
        }
        self.patience = 0;
        if !has_monsters(game) || !self.cautious {
            return self.direct(game, &tiles, start);
        }
        let print = fingerprint(game, button);
        let mut current = None;
        if let Some(course) = self.course.take()
            && course.target == target && course.next < course.inputs.len() && course.expected[course.next] == print {
            if course.complete || course.next - course.since < REFRESH {
                self.course = Some(course);
                return self.next_step();
            }
            current = Some(course);
        }
        match self.chart_or_detour(game, button, &tiles, start, target) {
            Some(course) => {
                // Une marche partielle qui tient moins longtemps que le reste de la marche en
                // cours ne la remplace pas : Berti ne troque pas une survie sûre contre une
                // plus courte.
                self.course = Some(match current {
                    Some(mut old) if !course.complete && old.inputs.len() - old.next > course.inputs.len() => {
                        old.since = old.next;
                        old
                    }
                    _ => course,
                });
                self.next_step()
            }
            None => {
                self.reset();
                Advice::Guarded
            }
        }
    }

    /// Geste suivant de la marche en cours.
    fn next_step(&mut self) -> Advice {
        let course = self.course.as_mut().expect("marche établie");
        let i = course.next;
        course.next += 1;
        self.holding = course.holding[i];
        course.inputs[i].map_or(Advice::Wait, Advice::Step)
    }

    /// Sans monstre, le chemin le plus court suffit. Le moteur confirme le pas : une porte
    /// met un tour à s’effacer après le ramassage de sa clé.
    fn direct(&mut self, game: &Game, tiles: &Tiles, start: usize) -> Advice {
        let plan = self.plan.as_ref().expect("plan établi");
        let (waypoint, planned) = match plan.steps.get(plan.change) {
            Some(s) => (s.from as usize, (s.from as usize == start).then(|| DIRECTIONS[s.dir as usize])),
            None => (plan.target, None),
        };
        let mut field = [NONE; CELLS];
        flood(tiles, waypoint, &mut field);
        self.solver.clock.spend(FIELD_WORK + PLAY_WORK);
        let Some(d) = planned.or_else(|| downhill(&field, start, game.cells[start].facing)) else { return Advice::Wait };
        let mut next = game.clone();
        next.tick(Some(d));
        if next.player() != Some(start) {
            Advice::Step(d)
        } else {
            Advice::Wait
        }
    }

    /// Garde de Berti à l’arrêt, en mode facile. S’il peut rester immobile `GUARD` tours
    /// sans être pris, rien. Sinon le premier geste de la marche qui le garde en vie
    /// pendant ce temps en l’éloignant le moins de sa case.
    pub fn guard(&mut self, game: &Game, button: bool) -> Option<Direction> {
        self.sync_level(game);
        self.assess(game);
        if game.status != Status::Playing || !self.cautious || !has_monsters(game) {
            return None;
        }
        let start = game.player()?;
        let print = fingerprint(game, button);
        if let Some(course) = &mut self.course
            && course.target == CELLS && course.next < course.inputs.len() && course.expected[course.next] == print {
            let i = course.next;
            course.next += 1;
            return course.inputs[i];
        }
        self.course = None;
        let mut idle = game.clone();
        let mut blink = button;
        for _ in 0..GUARD {
            self.solver.clock.spend(PLAY_WORK);
            play(&mut idle, &mut blink, None);
            if idle.threatened() || idle.status != Status::Playing {
                break;
            }
        }
        if !idle.threatened() {
            return None;
        }
        let (end, _) = self.explore(game, button, start, None, GUARD, false);
        let mut course = self.course_to(game, button, end, CELLS, false);
        if end.depth < GUARD
            && let Some(other) = self.endure(game, button, start, CELLS, false, GUARD)
            && course.as_ref().is_none_or(|c| other.inputs.len() > c.inputs.len()) {
            course = Some(other);
        }
        let mut course = course?;
        let first = course.inputs[0];
        course.next = 1;
        self.course = Some(course);
        first
    }

    /// Recherche dans le temps sur le chemin en cours, puis, si elle n’aboutit pas, sur des
    /// chemins qui évitent la case gardée. `None` si Berti doit renoncer.
    fn chart_or_detour(&mut self, game: &Game, button: bool, tiles: &Tiles, start: usize, target: usize) -> Option<Course> {
        let (course, mut reach) = self.chart(game, button, start, target);
        if course.complete {
            self.failures = 0;
            return Some(course);
        }
        self.failures += 1;
        let original = self.plan.clone();
        // D’abord un tout autre chemin, qui évite toute la suite de celui où Berti n’a pas pu
        // avancer : dans un couloir, éviter une seule case ne mène qu’un peu plus loin dans le
        // même couloir. Ensuite des détours plus proches.
        if let (Some(r), Some(left)) = (reach, self.limit.checked_sub(self.solver.clock.work)) {
            let rest = self.rest_of_path(r, target);
            if !rest.is_empty() {
                for &cell in &rest {
                    self.forbidden[cell] = true;
                }
                if self.replan(tiles, start, target, left.min(DETOUR_WORK)) && self.solver.clock.work < self.limit {
                    let (detour, _) = self.chart(game, button, start, target);
                    if detour.complete {
                        self.forbidden = [false; CELLS];
                        self.failures = 0;
                        return Some(detour);
                    }
                }
                self.forbidden = [false; CELLS];
                self.plan.clone_from(&original);
                if self.plan.is_some() {
                    self.prepare_legs();
                }
            }
        }
        for _ in 0..DETOURS {
            let Some(left) = self.limit.checked_sub(self.solver.clock.work) else { break };
            let Some(blocked) = reach.and_then(|r| self.blocked(r, target)) else { break };
            self.forbidden[blocked] = true;
            if !self.replan(tiles, start, target, left.min(DETOUR_WORK)) || self.solver.clock.work >= self.limit {
                break;
            }
            let (detour, next) = self.chart(game, button, start, target);
            if detour.complete {
                self.forbidden = [false; CELLS];
                self.failures = 0;
                return Some(detour);
            }
            reach = next;
        }
        self.forbidden = [false; CELLS];
        self.plan = original;
        if self.failures > GIVE_UP {
            return None;
        }
        Some(course)
    }

    /// Cases du chemin prévu au-delà du point le plus avancé de la marche partielle, but exclu.
    fn rest_of_path(&self, reach: Reach, target: usize) -> Vec<usize> {
        let mut cells = Vec::new();
        let (mut cell, mut leg) = (reach.cell, reach.leg);
        while let Some(l) = self.legs.get(leg) {
            let next = if cell == usize::from(l.waypoint) {
                if l.landing == NONE {
                    break;
                }
                leg += 1;
                usize::from(l.landing)
            } else {
                let Some(next) = downhill(&l.field, cell, None).and_then(|d| step(cell, d.index())) else { break };
                next
            };
            if next == target || cells.len() >= CELLS {
                break;
            }
            cells.push(next);
            cell = next;
        }
        cells
    }

    /// Case où la meilleure marche partielle n’a pas pu entrer : la suivante sur le chemin.
    fn blocked(&self, reach: Reach, target: usize) -> Option<usize> {
        let leg = self.legs.get(reach.leg)?;
        let next = if reach.cell == usize::from(leg.waypoint) && leg.landing != NONE {
            usize::from(leg.landing)
        } else {
            let d = downhill(&leg.field, reach.cell, None)?;
            step(reach.cell, d.index())?
        };
        (next != target).then_some(next)
    }

    /// Prépare les étapes du chemin en cours, puis cherche la marche la plus rapide, en
    /// élargissant peu à peu la marge accordée aux attentes et aux détours.
    fn chart(&mut self, game: &Game, button: bool, start: usize, target: usize) -> (Course, Option<Reach>) {
        self.searches += 1;
        let clock = std::time::Instant::now();
        let result = self.chart_inner(game, button, start, target);
        self.spent[1] += clock.elapsed();
        result
    }
    fn chart_inner(&mut self, game: &Game, button: bool, start: usize, target: usize) -> (Course, Option<Reach>) {
        self.prepare_legs();
        let mut last = None;
        for slack in SLACKS {
            let (end, _) = self.explore(game, button, start, Some(target), slack, true);
            if let Some(course) = self.course_to(game, button, end, target, true)
                && course.complete {
                return (course, None);
            }
        }
        // Sans arrivée possible pour l’instant : durer, au plus près du but.
        let (end, reach) = self.explore(game, button, start, Some(target), SURVIVE, false);
        if let Some(course) = self.course_to(game, button, end, target, true) {
            last = Some((course, reach));
        }
        if end.depth < SURVIVE
            && let Some(course) = self.endure(game, button, start, target, true, SURVIVE)
            && last.as_ref().is_none_or(|(c, _)| course.inputs.len() > c.inputs.len()) {
            last = Some((course, reach));
        }
        last.unwrap_or_else(|| {
            // Aucune marche ne survit au tour suivant : Berti reste sur place.
            let course = Course { target, inputs: vec![None], expected: vec![fingerprint(game, button)], holding: vec![true], next: 0, since: 0, complete: false };
            (course, None)
        })
    }

    /// Fin du travail accordé à partir de maintenant, sans fin pour les tests.
    fn allow(&self, allowance: u64) -> u64 {
        if self.unhurried { u64::MAX } else { self.solver.clock.work.saturating_add(allowance) }
    }
    /// Travail, budgets et position de départ d’une recherche de chemin ou d’une vérification.
    fn begin(&mut self, tiles: &Tiles, start: usize, allowance: u64) {
        self.deadline = self.allow(allowance);
        self.solver.clock.limit = Some(self.deadline);
        self.solve_spent = 0;
        self.undecided = false;
        self.root = Some((*tiles, start));
        self.root_wait = self.root_wait.saturating_sub(1);
    }
}

#[cfg(test)]
mod tests;
