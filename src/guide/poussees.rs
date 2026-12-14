//! Chemin à travers blocs, clés et portes : recherche A* sur les plateaux successifs, et
//! vérification que chaque poussée laisse l’étage soluble ou se défait.
use super::*;

struct Route {
    /// Nœud d’arrivée, pour relire le chemin complet.
    goal: u32,
}

/// Effet d’un pas de Berti depuis `from` sur un plateau de recherche. Renvoie la case
/// d’arrivée et la nature du changement. Une clé retire la dernière porte de son numéro
/// (Code6:077d), ce qui compte aussi comme un changement.
fn apply(tiles: &mut Tiles, from: usize, d: usize) -> Option<(usize, Change)> {
    let to = step(from, d)?;
    match tiles[to] {
        0 | 4 => Some((to, Change::None)),
        key @ 13..=18 => {
            tiles[to] = 0;
            if let Some(door) = tiles.iter().rposition(|&t| t == key + 6) {
                tiles[door] = 0;
            }
            Some((to, Change::Key))
        }
        5 | 6 => {
            let mut end = to;
            loop {
                let next = step(end, d)?;
                match (tiles[end], tiles[next]) {
                    (_, 0) => {
                        end = next;
                        break;
                    }
                    // Seul un bloc clair transmet la poussée (Code9:006b et :0358).
                    (5, 5 | 6) => end = next,
                    _ => return None,
                }
            }
            let mut cell = end;
            while cell != to {
                let back = step(cell, d ^ 1).expect("chaîne de blocs");
                tiles[cell] = tiles[back];
                cell = back;
            }
            tiles[to] = 0;
            Some((to, Change::Push))
        }
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    None,
    Key,
    Push,
    /// Peau ramassée exprès : une solution connue la suppose ramassée avant la suite.
    Peel,
}

/// Comme `apply`, pour un pas du plan : un pas qui change le plateau en marchant sur une
/// peau la ramasse.
pub(super) fn apply_step(tiles: &mut Tiles, s: PlanStep) -> Option<(usize, Change)> {
    let to = step(usize::from(s.from), usize::from(s.dir))?;
    // Une peau déjà ramassée, ou un bloc que la partie a déplacé entre-temps : Berti passe.
    if s.changes && matches!(tiles[to], 0 | 4) {
        tiles[to] = 0;
        return Some((to, Change::Peel));
    }
    apply(tiles, usize::from(s.from), usize::from(s.dir))
}

/// Une disposition des blocs et des portes rencontrée pendant la recherche.
pub(super) struct Board {
    tiles: Tiles,
    /// Meilleur coût connu par case.
    best: [u16; CELLS],
    /// Couleurs dont une porte reste fermée sur ce plateau, une par bit.
    closed: u8,
}

#[derive(Clone, Copy)]
pub(super) struct Node {
    board: u16,
    pub(super) cell: u16,
    /// Rang de la direction prise pour arriver ici, 5 pour le départ.
    arrival: u8,
    /// La poussée qui mène ici reste à vérifier : elle ne l’est qu’au moment où ce nœud
    /// sort de la file, la plupart des poussées envisagées n’y arrivant jamais.
    pending: bool,
    cost: u16,
    parent: u32,
}

#[derive(Clone, Copy)]
pub(super) struct PlanStep {
    pub(super) from: u16,
    pub(super) dir: u8,
    /// Ce pas pousse un bloc ou ramasse une clé.
    pub(super) changes: bool,
}

/// Chemin retenu au dernier clic. Il reste valable tant que blocs, clés et portes sont
/// là où il les attend : Berti peut s’en écarter à pied sans le recalculer.
#[derive(Clone)]
pub(super) struct Plan {
    pub(super) target: usize,
    pub(super) expected: Tiles,
    pub(super) steps: Vec<PlanStep>,
    /// Rang du prochain pas qui modifie le plateau, ou longueur de `steps`.
    pub(super) change: usize,
}

impl Plan {
    pub(super) fn next_change(&self, after: usize) -> usize {
        (after..self.steps.len()).find(|&i| self.steps[i].changes).unwrap_or(self.steps.len())
    }
}

/// Le plateau réel correspond-il au plateau attendu, aux peaux ramassées près ?
fn agrees(actual: &Tiles, expected: &Tiles) -> bool {
    actual.iter().zip(expected).all(|(&a, &e)| a == e || (e == 4 && a == 0))
}

impl Guide {

    /// Le plan en cours tient-il toujours sur ce plateau ? Reconnaît le pas prévu une fois
    /// joué. Si le plateau a changé autrement, par un monstre violet qui a déplacé un bloc ou
    /// une clé ramassée en chemin, les changements qui restent au plan sont vérifiés de
    /// nouveau sur le plateau réel.
    pub(super) fn follow(&mut self, actual: &Tiles, player: usize, target: usize, allowance: u64) -> bool {
        let Some(plan) = &mut self.plan else { return false };
        if plan.target != target {
            return false;
        }
        if agrees(actual, &plan.expected) {
            // Une peau que le plan devait ramasser l’a été, maintenant ou plus tôt en passant :
            // l’étape est franchie. Seule une peau laisse sa case vide ou couverte d’une peau.
            while let Some(to) = plan.steps.get(plan.change).and_then(|s| step(usize::from(s.from), usize::from(s.dir))) {
                if !matches!(plan.expected[to], 0 | 4) || actual[to] == 4 {
                    break;
                }
                plan.change = plan.next_change(plan.change + 1);
            }
            plan.expected = *actual;
            return true;
        }
        let mut next = plan.change;
        if let Some(step) = plan.steps.get(next) {
            let mut after = plan.expected;
            if let Some((to, _)) = apply_step(&mut after, *step)
                && to == player {
                next = plan.next_change(next + 1);
                if agrees(actual, &after) {
                    plan.change = next;
                    plan.expected = *actual;
                    return true;
                }
            }
        }
        let clock = std::time::Instant::now();
        let kept = self.revalidate(actual, player, target, next, allowance);
        self.spent[0] += clock.elapsed();
        kept
    }

    /// Les changements du plan à partir du rang `first` se font-ils encore sur ce plateau,
    /// chaque poussée vérifiée comme dans la recherche de chemin, avant que Berti rejoigne
    /// le but à pied ? Bien moins coûteux qu’une nouvelle recherche. Sinon le plan est oublié.
    fn revalidate(&mut self, actual: &Tiles, player: usize, target: usize, first: usize, allowance: u64) -> bool {
        let Some(mut plan) = self.plan.take() else { return false };
        self.begin(actual, player, allowance);
        let mut board = *actual;
        let mut cell = player;
        let mut index = first;
        let mut valid = true;
        while valid && index < plan.steps.len() {
            let s = plan.steps[index];
            let from = usize::from(s.from);
            let before = board;
            valid = walkable(&board, cell, from)
                && match apply_step(&mut board, s) {
                    Some((to, Change::Push)) => {
                        cell = to;
                        self.push_cost(&before, from, &board, to).is_some()
                    }
                    Some((to, Change::Key | Change::Peel)) => {
                        cell = to;
                        true
                    }
                    _ => false,
                };
            index = plan.next_change(index + 1);
        }
        if !valid || !walkable(&board, cell, target) {
            return false;
        }
        plan.change = first;
        plan.expected = *actual;
        self.plan = Some(plan);
        true
    }

    /// Cherche un chemin complet, poussées et clés comprises, sans tenir compte des monstres.
    pub(super) fn replan(&mut self, tiles: &Tiles, start: usize, target: usize, allowance: u64) -> bool {
        let clock = std::time::Instant::now();
        self.begin(tiles, start, allowance);
        let found = self.replan_inner(tiles, start, target);
        self.spent[0] += clock.elapsed();
        found
    }
    fn replan_inner(&mut self, tiles: &Tiles, start: usize, target: usize) -> bool {
        self.plan = None;
        self.course = None;
        analyse(tiles, start, &[false; CELLS], &mut self.analysis);
        // Une case que l’analyse la plus favorable n’atteint pas est hors de portée pour de bon.
        if !self.analysis.reach[target] || self.forbidden[target] {
            return false;
        }
        // D’abord toutes les poussées : celles que Berti sait défaire, celles qui rejoignent
        // une solution connue, celles que le solveur prouve. Dans un champ de blocs, cette
        // recherche peut s’épuiser sur des poussées quelconques avant de trouver une longue
        // solution connue : la seconde ne suit que les solutions connues. Elle va vite, et la
        // première lui laisse la moitié du travail quand l’étage a une solution embarquée.
        (self.exhausted, self.refused) = (false, false);
        let deadline = self.deadline;
        let now = self.solver.clock.work;
        if self.embedded && deadline > now {
            self.deadline = now + (deadline - now) / 2;
            self.solver.clock.limit = Some(self.deadline);
        }
        let mut route = self.search(tiles, start, target);
        self.deadline = deadline;
        self.solver.clock.limit = Some(deadline);
        if route.is_none() && self.refused {
            // Une poussée refusée faute de preuve : une solution complète depuis la position
            // réelle peut en prouver d’autres.
            self.ensure_certificate();
        }
        if route.is_none() && (self.exhausted || !self.certificate.is_empty() || self.solver.knows_level()) {
            self.known_only = true;
            route = self.search(tiles, start, target);
            self.known_only = false;
        }
        let Some(route) = route else { return false };
        let steps = self.steps_of(route);
        let mut plan = Plan { target, expected: *tiles, steps, change: 0 };
        plan.change = plan.next_change(0);
        self.plan = Some(plan);
        true
    }

    /// Plateau où la peau en `cell` est ramassée.
    /// Une solution connue ramasse chaque peau tant qu’elle est à portée. Une poussée peut
    /// donc ne la rejoindre qu’une fois ramassées la peau où la file de blocs doit entrer et
    /// celles que la poussée va murer. Depuis le nœud `index`, Berti en fait alors le tour,
    /// la plus proche d’abord, revient et pousse vers `d`. Les pas du tour deviennent des
    /// nœuds du chemin sans passer par la file : seul le nœud d’après la poussée y entre.
    /// Sans ce tour, la recherche essaierait chaque façon de ramasser chaque peau, et un
    /// étage riche en peaux épuiserait ses plateaux.
    fn gather(&mut self, index: u32, d: usize) {
        if !self.solver.knows_level() {
            return;
        }
        let node = self.nodes[index as usize];
        let from = usize::from(node.cell);
        let mut tiles = self.boards[usize::from(node.board)].tiles;
        let mut here = [NONE; CELLS];
        walk_field(&tiles, from, &self.forbidden, &mut here);
        self.solver.clock.spend(FIELD_WORK);
        let mut lost = Vec::new();
        // Case où la file de blocs doit entrer : une peau à portée la gêne jusqu’à son ramassage.
        let Some(mut end) = step(from, d) else { return };
        while let Some(next) = step(end, d).filter(|_| matches!(tiles[end], 5 | 6)) {
            if tiles[end] == 6 && matches!(tiles[next], 5 | 6) {
                return;
            }
            end = next;
        }
        if tiles[end] == 4 && here[end] != NONE {
            lost.push(end);
        } else if here[end] == NONE {
            // La file s’arrête hors de la zone parcourue à pied : la poussée n’en sépare rien
            // et ne mure aucune peau à portée.
            return;
        }
        let mut after = tiles;
        for &i in &lost {
            after[i] = 0;
        }
        let Some((to, Change::Push)) = apply(&mut after, from, d) else { return };
        let mut there = [NONE; CELLS];
        walk_field(&after, to, &[false; CELLS], &mut there);
        self.solver.clock.spend(FIELD_WORK);
        let blocking = lost.len();
        lost.extend((0..CELLS).filter(|&i| after[i] == 4 && here[i] != NONE && there[i] == NONE));
        if lost.is_empty() {
            return;
        }
        for &i in &lost[blocking..] {
            after[i] = 0;
        }
        if !self.solver.known(&after, to) {
            return;
        }
        let (mut cell, mut parent, mut board, mut cost) = (from, index, node.board, node.cost);
        let mut field = [NONE; CELLS];
        while let Some(&next) = lost.iter().min_by_key(|&&i| here[i]).or((cell != from).then_some(&from)) {
            walk_field(&tiles, next, &self.forbidden, &mut field);
            self.solver.clock.spend(FIELD_WORK);
            while cell != next {
                let Some(dir) = (0..4).find(|&k| step(cell, k).is_some_and(|n| field[n] < field[cell])) else { return };
                cell = step(cell, dir).expect("voisin");
                if let Some(k) = lost.iter().position(|&i| i == cell) {
                    lost.swap_remove(k);
                    tiles[cell] = 0;
                    let Some(b) = self.board(&tiles) else { return };
                    board = b;
                }
                cost = cost.saturating_add(WALK);
                self.nodes.push(Node { board, cell: compact(cell), arrival: small(dir), pending: false, cost, parent });
                parent = rank(self.nodes.len()) - 1;
            }
            walk_field(&tiles, cell, &self.forbidden, &mut here);
            self.solver.clock.spend(FIELD_WORK);
        }
        let Some(board) = self.board(&after) else { return };
        self.relax(parent, board, to, small(d), false, cost.saturating_add(KNOWN_PUSH));
    }

    /// Pas du chemin menant au nœud d’arrivée `route`. En suivant une solution connue, une
    /// peau ramassée est un changement du plateau, une étape que Berti ne saute pas : la
    /// suite de la solution la suppose ramassée.
    fn steps_of(&self, route: Route) -> Vec<PlanStep> {
        let mut steps = Vec::new();
        let mut index = route.goal;
        while self.nodes[index as usize].arrival != 5 {
            let node = self.nodes[index as usize];
            let parent = self.nodes[node.parent as usize];
            steps.push(PlanStep { from: parent.cell, dir: node.arrival, changes: node.board != parent.board });
            index = node.parent;
        }
        steps.reverse();
        steps
    }

    /// Surcoût d’une poussée, ou `None` si elle est refusée. Une poussée est permise si
    /// Berti peut la défaire, ou si l’étage reste soluble après elle : une solution
    /// complète, rejouée ou trouvée par le solveur, le prouve. `before` est le plateau
    /// avant la poussée, Berti en `from`, `after` celui d’après, Berti en `to`.
    fn push_cost(&mut self, before: &Tiles, from: usize, after: &Tiles, to: usize) -> Option<u16> {
        let key = digest(before, from) ^ digest(after, to).rotate_left(17);
        if let Some(&known) = self.verdicts.get(&key) {
            self.refused |= known.is_none();
            return known;
        }
        // Le travail accordé à ce calcul est épuisé : refus provisoire, sans le retenir.
        if self.solver.clock.work > self.deadline {
            (self.undecided, self.refused) = (true, true);
            return None;
        }
        let clock = std::time::Instant::now();
        let hopeless = self.solver.hopeless(after, to);
        self.spent[2] += clock.elapsed();
        let clock = std::time::Instant::now();
        let reversible = !hopeless && self.solver.reversible(before, from, after, to, UNDO_BUDGET);
        self.spent[3] += clock.elapsed();
        let clock = std::time::Instant::now();
        let replays = !hopeless && !reversible && self.replays(after, to);
        self.spent[4] += clock.elapsed();
        let clock = std::time::Instant::now();
        // Un refus dû au budget de ce calcul, ou au travail accordé, n’est que provisoire.
        let mut provisional = true;
        let verdict = if hopeless {
            None
        } else if reversible {
            Some(0)
        } else if replays {
            // Sur une solution connue : aucun surcoût, Berti suit volontiers ce chemin.
            Some(0)
        } else if self.solve_spent < PLAN_SOLVE_BUDGET {
            provisional = false;
            let verdict = self.solver.check(after, to, SOLVE_BUDGET);
            self.solve_spent += self.solver.explored;
            match verdict {
                Verdict::Solvable => {
                    let solution = self.solver.solution().to_vec();
                    self.solver.learn(after, to, &solution);
                    Some(FREEZE)
                }
                // Sans preuve, Berti ne prend pas le risque.
                Verdict::Unsolvable | Verdict::Unknown => None,
            }
        } else {
            None
        };
        self.spent[5] += clock.elapsed();
        let late = self.solver.clock.work > self.deadline;
        if verdict.is_some() || hopeless || !(provisional || late || self.solver.timed_out) {
            self.verdicts.insert(key, verdict);
        } else {
            self.undecided = true;
        }
        self.refused |= verdict.is_none();
        verdict
    }

    /// La position après la poussée rejoint-elle une solution connue ? La première fois,
    /// une solution est cherchée depuis la position réelle.
    fn replays(&mut self, after: &Tiles, to: usize) -> bool {
        self.ensure_certificate();
        self.solver.known(after, to)
    }

    /// Solution de l’étage depuis la position réelle, cherchée une fois par recherche de
    /// chemin, à la première poussée qui en a besoin ou quand la recherche échoue.
    fn ensure_certificate(&mut self) {
        if let Some((tiles, start)) = self.root.take() {
            if !self.certificate.is_empty() && !self.solver.replay(&tiles, start, &self.certificate) {
                // Berti a peut-être suivi la solution : sa fin se rejoue alors telle quelle.
                let done = (1..self.certificate.len()).find(|&k| self.solver.replay(&tiles, start, &self.certificate[k..]));
                match done {
                    Some(k) => drop(self.certificate.drain(..k)),
                    None => {
                        self.certificate.clear();
                        self.learned.clear();
                    }
                }
            }
            let key = digest(&tiles, start);
            if !self.certificate.is_empty() {
                // La solution se rejoue depuis une position où elle n’a pas été apprise :
                // ses étapes sur ce plateau deviennent des positions connues.
                if self.learned.insert(key) {
                    // Des monstres violets qui déplacent sans cesse des blocs finiraient par
                    // remplir la table : elle repart alors de la solution en cours.
                    if self.solver.full() {
                        self.solver.forget();
                        self.solver.learn_level(self.level, &self.sealed);
                        self.learned.clear();
                        self.learned.insert(key);
                    }
                    let certificate = std::mem::take(&mut self.certificate);
                    self.solver.learn(&tiles, start, &certificate);
                    self.certificate = certificate;
                }
            } else if self.root_wait == 0 && !self.hard.contains(&key) {
                self.solver.clock.limit = Some(self.deadline.max(self.allow(ROOT_WORK)));
                // D’abord une solution qui laisse fermées les portes des monstres : Berti
                // pourra la suivre sans les libérer. Sinon n’importe laquelle.
                let mut verdict = Verdict::Unknown;
                let peels: Vec<usize> = (0..CELLS).filter(|&i| tiles[i] == 4).collect();
                let mut avoid = self.danger;
                for (i, a) in avoid.iter_mut().enumerate() {
                    *a = *a && reaches_without(&tiles, start, &peels, tiles[i] - 13);
                }
                if avoid.iter().any(|&d| d) {
                    self.solver.set_avoid(&avoid);
                    verdict = self.solver.check(&tiles, start, ROOT_SOLVE_BUDGET);
                    self.solver.set_avoid(&[false; CELLS]);
                }
                if verdict != Verdict::Solvable && !self.solver.timed_out {
                    verdict = self.solver.check(&tiles, start, ROOT_SOLVE_BUDGET);
                }
                // Les longues solutions échappent à la recherche en largeur : un faisceau
                // étroit en trouve souvent une. Il ne prouve rien d’autre.
                if verdict == Verdict::Unknown && !self.solver.timed_out {
                    verdict = self.solver.beam(&tiles, start, BEAM_WIDTH, BEAM_BUDGET);
                }
                match verdict {
                    Verdict::Solvable => {
                        self.certificate = self.solver.solution().to_vec();
                        let certificate = std::mem::take(&mut self.certificate);
                        self.solver.learn(&tiles, start, &certificate);
                        self.certificate = certificate;
                        self.learned.clear();
                        self.learned.insert(key);
                    }
                    // Faute de travail accordé, la recherche ne reprendra qu’après quelques autres.
                    _ if self.solver.timed_out => self.root_wait = ROOT_WAIT,
                    _ => {
                        self.hard.insert(key);
                    }
                }
                self.solver.clock.limit = Some(self.deadline);
            }
        }
    }

    fn board(&mut self, tiles: &Tiles) -> Option<u16> {
        let key = digest(tiles, 0);
        if let Some(&i) = self.board_index.get(&key)
            && self.boards[usize::from(i)].tiles == *tiles {
            return Some(i);
        }
        if self.used == MAX_BOARDS {
            self.exhausted = true;
            return None;
        }
        self.board_index.insert(key, self.used as u16);
        if self.used == self.boards.len() {
            self.boards.push(Board { tiles: *tiles, best: [u16::MAX; CELLS], closed: 0 });
        }
        let board = &mut self.boards[self.used];
        board.tiles = *tiles;
        board.closed = tiles.iter().filter(|&&t| matches!(t, 19..=24)).fold(0, |mask, &t| mask | 1 << (t - 19));
        board.best = [u16::MAX; CELLS];
        self.used += 1;
        Some(self.used as u16 - 1)
    }

    /// A* de `start` à `target` sur les dispositions du plateau, poussées et clés
    /// comprises, sans tenir compte des monstres.
    fn search(&mut self, tiles: &Tiles, start: usize, target: usize) -> Option<Route> {
        self.used = 0;
        self.board_index.clear();
        self.transitions.clear();
        self.nodes.clear();
        self.heap.clear();
        self.goal = target;
        self.goal_tiles = *tiles;
        for (color, keys) in self.goal_keys.iter_mut().enumerate() {
            keys.clear();
            keys.extend((0..CELLS).filter(|&i| usize::from(tiles[i]) == 13 + color).map(compact));
        }
        self.fields.clear();
        self.fields.resize(64, None);
        for color in 0..6u8 {
            let dangerous = self.goal_keys[usize::from(color)].iter().any(|&k| self.danger[usize::from(k)]);
            self.needed[usize::from(color)] = dangerous && !reaches_without(tiles, start, &[target], color);
        }
        let root = self.board(tiles)?;
        self.boards[0].best[start] = 0;
        self.nodes.push(Node { board: root, cell: compact(start), arrival: 5, pending: false, cost: 0, parent: 0 });
        let h = self.estimate(root, start)?;
        self.heap.push(Reverse((WALK * h, 0)));
        let mut pops = 0u32;
        while let Some(Reverse((_, index))) = self.heap.pop() {
            pops += 1;
            self.solver.clock.spend(POP_WORK);
            if pops.is_multiple_of(256) && self.solver.clock.work > self.deadline {
                self.undecided = true;
                return None;
            }
            let node = self.nodes[index as usize];
            let cell = node.cell as usize;
            if node.cost > self.boards[node.board as usize].best[cell] {
                continue;
            }
            if node.pending {
                let parent = self.nodes[node.parent as usize];
                let before = self.boards[parent.board as usize].tiles;
                let after = self.boards[node.board as usize].tiles;
                match self.push_cost(&before, parent.cell as usize, &after, cell) {
                    None => {
                        // Refusée : la case reste ouverte à un autre chemin vers ce plateau.
                        self.boards[node.board as usize].best[cell] = u16::MAX;
                        continue;
                    }
                    Some(0) => {}
                    Some(extra) => {
                        let cost = node.cost.saturating_add(extra);
                        self.boards[node.board as usize].best[cell] = cost;
                        self.nodes.push(Node { pending: false, cost, ..node });
                        let f = cost.saturating_add(WALK * self.estimate(node.board, cell).unwrap_or(0));
                        self.heap.push(Reverse((f, rank(self.nodes.len()) - 1)));
                        continue;
                    }
                }
            }
            if cell == target {
                return Some(Route { goal: index });
            }
            if self.nodes.len() >= MAX_NODES {
                self.exhausted = true;
                return None;
            }
            for d in 0..4 {
                let Some(to) = step(cell, d) else { continue };
                if self.forbidden[to] {
                    continue;
                }
                match self.boards[node.board as usize].tiles[to] {
                    0 | 4 => self.relax(index, node.board, to, small(d), false, node.cost + WALK),
                    tile @ (5 | 6 | 13..=18) => {
                        let changed = self.change(node.board, cell, to, d);
                        // Une poussée reste à vérifier, sauf si elle rejoint une solution connue,
                        // au besoin une fois ramassées les peaux qui la gênent.
                        let pending = tile <= 6 && changed.is_none_or(|(_, cost)| cost != KNOWN_PUSH);
                        if pending {
                            self.gather(index, d);
                        }
                        if let Some((board, cost)) = changed {
                            if pending && self.known_only {
                                continue;
                            }
                            self.relax(index, board, to, small(d), pending, node.cost + cost);
                        }
                    }
                    _ => {}
                }
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn relax(&mut self, parent: u32, board: u16, cell: usize, arrival: u8, pending: bool, cost: u16) {
        if cost >= self.boards[board as usize].best[cell] {
            return;
        }
        // Même la vue la plus favorable n’y mène plus au but : inutile d’aller plus loin.
        let Some(h) = self.estimate(board, cell) else { return };
        let f = cost.saturating_add(WALK * h);
        self.boards[board as usize].best[cell] = cost;
        self.nodes.push(Node { board, cell: compact(cell), arrival, pending, cost, parent });
        self.heap.push(Reverse((f, rank(self.nodes.len()) - 1)));
    }

    /// Pas restants jusqu’au but de la recherche dans la vue la plus favorable : les blocs se
    /// traversent, mais une porte fermée ne s’ouvre qu’après un détour par une clé de sa
    /// couleur. Estimation jamais trop forte, bien plus fine que la distance à vol d’oiseau
    /// quand le but est derrière une porte. `None` si même ainsi le but est hors d’atteinte.
    fn estimate(&mut self, board: u16, cell: usize) -> Option<u16> {
        let closed = self.boards[usize::from(board)].closed;
        self.prepare_field(closed);
        let steps = self.fields[usize::from(closed)].as_ref().expect("champ préparé")[cell];
        (steps != NONE).then_some(steps)
    }
    /// Champ des pas restants quand les portes des couleurs de `closed` sont fermées : depuis
    /// le but, ou depuis une clé d’une de ces couleurs avec le reste du chemin une fois sa
    /// porte ouverte.
    fn prepare_field(&mut self, closed: u8) {
        if self.fields[usize::from(closed)].is_some() {
            return;
        }
        let mut sources = vec![(self.goal, 0u16)];
        for color in 0..6 {
            if closed & 1 << color != 0 && !self.goal_keys[color].is_empty() {
                let opened = closed & !(1 << color);
                self.prepare_field(opened);
                let field = self.fields[usize::from(opened)].as_ref().expect("champ préparé");
                sources.extend(self.goal_keys[color].iter().map(|&k| (usize::from(k), field[usize::from(k)])).filter(|&(_, d)| d != NONE));
            }
        }
        self.solver.clock.spend(FIELD_WORK);
        let mut field = Box::new([NONE; CELLS]);
        let mut heap = BinaryHeap::new();
        for (cell, d) in sources {
            if d < field[cell] {
                field[cell] = d;
                heap.push(Reverse((d, compact(cell))));
            }
        }
        while let Some(Reverse((d, cell))) = heap.pop() {
            if d > field[usize::from(cell)] {
                continue;
            }
            for &n in &NEIGHBORS[usize::from(cell)] {
                let Some(n) = (n != NONE).then_some(usize::from(n)) else { continue };
                let tile = self.goal_tiles[n];
                if tile == 3 || (matches!(tile, 19..=24) && closed & 1 << (tile - 19) != 0) {
                    continue;
                }
                if d + 1 < field[n] {
                    field[n] = d + 1;
                    heap.push(Reverse((d + 1, compact(n))));
                }
            }
        }
        self.fields[usize::from(closed)] = Some(field);
    }

    /// Plateau obtenu quand Berti passe de `from` à `to` en poussant un bloc ou en
    /// ramassant une clé, avec le coût du pas. `None` si le moteur refuse le pas. Une
    /// poussée reste à vérifier : `search` le fait quand le nœud sort de la file.
    fn change(&mut self, board: u16, from: usize, to: usize, d: usize) -> Option<(u16, u16)> {
        let key = u32::from(board) << 12 | rank(to * 4 + d);
        if let Some(&known) = self.transitions.get(&key) {
            return (known != u32::MAX).then_some(((known >> 16) as u16, known as u16));
        }
        let mut tiles = self.boards[board as usize].tiles;
        let result = apply(&mut tiles, from, d).and_then(|(_, change)| {
            let cost = match change {
                // Prouvée d’emblée : elle rejoint une solution connue.
                Change::Push if self.solver.known(&tiles, to) => KNOWN_PUSH,
                Change::Push => PUSH,
                Change::Key if self.danger[to] && !self.needed[usize::from(self.boards[board as usize].tiles[to] - 13)] => WALK + DANGER,
                _ => WALK,
            };
            Some((self.board(&tiles)?, cost))
        });
        self.transitions.insert(key, result.map_or(u32::MAX, |(next, cost)| u32::from(next) << 16 | u32::from(cost)));
        result
    }
}
