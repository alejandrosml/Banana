//! Recherche dans le temps : les parties possibles tour après tour, monstres compris, pour
//! conduire Berti sain et sauf au bout du chemin ou le garder en vie en attendant.
use super::*;

/// Étape d’un chemin entre deux changements du plateau.
pub(super) struct Leg {
    /// Case d’où part le changement, ou destination pour la dernière étape.
    pub(super) waypoint: u16,
    /// Case où le changement amène Berti, `NONE` pour la dernière étape.
    pub(super) landing: u16,
    /// Direction de la poussée, ou `STAY` pour une clé, ramassée de n’importe quel côté.
    pub(super) dir: u8,
    /// Distance à pied jusqu’à `waypoint` sur le plateau attendu pendant cette étape.
    pub(super) field: [u16; CELLS],
    /// Pas restants une fois `waypoint` atteint.
    after: u16,
}

/// Une partie possible pendant la recherche dans le temps, telle qu’au conseil suivant.
pub(super) struct Probe {
    game: Game,
    button: bool,
    pub(super) leg: u8,
    /// Distance de Berti au monstre le plus proche, en cases, diagonales comprises.
    safety: u8,
    moves: u16,
    /// Somme des pas restants jusqu’au but, tour après tour : plus elle est faible, plus
    /// Berti s’est approché tôt.
    effort: u32,
}

#[derive(Clone, Copy)]
pub(super) struct Link {
    parent: u32,
    input: u8,
}

/// Marche calculée tour par tour, avec l’empreinte attendue de la partie avant chaque
/// geste : tant qu’elles concordent, la prévision tient et la marche se poursuit.
pub(super) struct Course {
    /// Destination, ou `CELLS` pour une marche de la garde.
    pub(super) target: usize,
    pub(super) inputs: Vec<Option<Direction>>,
    pub(super) expected: Vec<u64>,
    /// Le geste fait-il patienter Berti ou l’écarte-t-il du chemin le plus court ?
    pub(super) holding: Vec<bool>,
    pub(super) next: usize,
    /// Rang du geste où la marche a été établie ou confirmée en dernier.
    pub(super) since: usize,
    /// La marche atteint la destination. Sinon elle garde seulement Berti en vie.
    pub(super) complete: bool,
}

/// Fin d’une recherche dans le temps : couche, rang de la partie retenue, arrivée ou non.
#[derive(Clone, Copy)]
pub(super) struct End {
    pub(super) depth: usize,
    index: u32,
    arrived: bool,
}

/// Case la plus avancée où Berti reste sauf quand la recherche n’atteint pas le but, et
/// l’étape du chemin où il se trouve alors.
#[derive(Clone, Copy)]
pub(super) struct Reach {
    pub(super) cell: usize,
    pub(super) leg: usize,
}

impl Guide {

    /// Étapes du plan à partir du prochain changement : plateau attendu, champ de distances
    /// jusqu’au point de passage, pas restants au-delà.
    pub(super) fn prepare_legs(&mut self) {
        let plan = self.plan.as_ref().expect("plan établi");
        let mut board = plan.expected;
        let mut specs = Vec::new();
        let mut index = plan.change;
        while index < plan.steps.len() {
            let s = plan.steps[index];
            let mut after = board;
            let (landing, change) = apply_step(&mut after, s).expect("pas du plan");
            let dir = if matches!(change, Change::Key | Change::Peel) { STAY } else { s.dir };
            specs.push((board, s.from, compact(landing), dir));
            board = after;
            index = plan.next_change(index + 1);
        }
        specs.push((board, compact(plan.target), NONE, STAY));
        self.legs.truncate(specs.len());
        while self.legs.len() < specs.len() {
            self.legs.push(Leg { waypoint: 0, landing: NONE, dir: STAY, field: [NONE; CELLS], after: 0 });
        }
        for (leg, (board, waypoint, landing, dir)) in self.legs.iter_mut().zip(&specs) {
            leg.waypoint = *waypoint;
            leg.landing = *landing;
            leg.dir = *dir;
            flood(board, usize::from(*waypoint), &mut leg.field);
        }
        self.solver.clock.spend(FIELD_WORK * specs.len() as u64);
        // Les pas restants se comptent de la dernière étape vers la première.
        let mut after = 0u16;
        for k in (0..self.legs.len()).rev() {
            self.legs[k].after = after;
            if k > 0 {
                let landing = usize::from(self.legs[k - 1].landing);
                after = after.saturating_add(1).saturating_add(self.legs[k].field[landing]);
            }
        }
    }
    /// Pas restants jusqu’au but depuis `cell`, à l’étape `leg` du chemin.
    fn remaining(&self, leg: usize, cell: usize) -> usize {
        match self.legs.get(leg) {
            Some(l) if l.field[cell] != NONE => usize::from(l.field[cell]) + usize::from(l.after),
            _ => usize::MAX,
        }
    }

    /// Recherche dans le temps, couche par couche : chaque couche contient les parties
    /// possibles au conseil suivant, une seule par case et par étape, celle où les monstres
    /// sont le plus loin. Avec une destination, la recherche s’arrête à la première arrivée.
    /// Avec `prune`, elle écarte les parties qui ne peuvent plus arriver dans la marge
    /// `horizon` ; sinon elle cherche à durer `horizon` tours et retient la partie la plus
    /// proche du but. Renvoie la partie retenue et, sans arrivée, la case la plus avancée
    /// où Berti reste sauf.
    pub(super) fn explore(&mut self, game: &Game, button: bool, start: usize, target: Option<usize>, horizon: usize, prune: bool) -> (End, Option<Reach>) {
        let legs = if target.is_some() { self.legs.len() } else { 1 };
        let bound = match target {
            Some(_) if prune => self.remaining(0, start).saturating_add(horizon),
            _ => horizon,
        };
        let nothing = End { depth: 0, index: 0, arrived: false };
        if bound == usize::MAX {
            return (nothing, None);
        }
        self.slots.clear();
        self.slots.resize(CELLS * legs, u32::MAX);
        if self.links.is_empty() {
            self.links.push(Vec::new());
        }
        self.links[0].clear();
        self.links[0].push(Link { parent: u32::MAX, input: STAY });
        self.store(0, 0, game, button, 0, safety(game, start), 0, 0);
        self.sizes = [1, 0];
        let mut scratch = self.scratch.take().unwrap_or_else(|| Probe { game: game.clone(), button, leg: 0, safety: 0, moves: 0, effort: 0 });
        let mut current = 0;
        let mut depth = 0;
        let mut goal = None;
        'layers: for t in 0..bound {
            let next = 1 - current;
            self.sizes[next] = 0;
            if self.links.len() <= t + 1 {
                self.links.push(Vec::new());
            }
            self.links[t + 1].clear();
            for i in 0..self.sizes[current] {
                let Some(cell) = self.layers[current][i].game.player() else { continue };
                let leg = usize::from(self.layers[current][i].leg);
                for input in 0..=STAY {
                    let d = (input < STAY).then(|| DIRECTIONS[usize::from(input)]);
                    let now = if d.is_some() {
                        let Some(n) = step(cell, usize::from(input)) else { continue };
                        let pushing = target.is_some()
                            && self.legs[leg].landing != NONE
                            && self.legs[leg].dir == input
                            && usize::from(self.legs[leg].waypoint) == cell;
                        let planned = target.is_some() && self.legs[leg].dir == STAY && usize::from(self.legs[leg].landing) == n;
                        match self.layers[current][i].game.cells[n].tile {
                            // Un marqueur s’efface avant le pas de Berti.
                            0 | 4 | 25 | 26 => {}
                            13..=18 if planned || !self.danger[n] => {}
                            5 | 6 if pushing => {}
                            _ => continue,
                        }
                        n
                    } else {
                        cell
                    };
                    let probe = &self.layers[current][i];
                    let (moves, remaining, effort) = (probe.moves + u16::from(d.is_some()), probe.game.remaining, probe.effort);
                    // Un geste retenu déplace Berti de zéro (attente) ou une case.
                    // Compter aussi les simulations évitées pour préserver le budget du guide.
                    self.solver.clock.spend(PLAY_WORK);
                    let mut seg = leg;
                    if target.is_some() {
                        let l = &self.legs[leg];
                        if l.landing != NONE && usize::from(l.landing) == now && (l.dir == STAY || (cell == usize::from(l.waypoint) && l.dir == input)) {
                            seg += 1;
                        }
                    }
                    let mut effort = effort.saturating_add(u32::from(d.is_some()));
                    let key = seg * CELLS + now;
                    let slot = self.slots[key];
                    let arrived = seg + 1 == legs && target == Some(now);
                    let last_peel = target.is_some() && remaining == 1 && probe.game.cells[now].tile == 4;
                    // Une arrivée ou la dernière peau peut mettre fin à la recherche
                    // même hors de la marge. Toujours les jouer, dans l’ordre prévu.
                    if !arrived && !last_peel {
                        if target.is_some() {
                            let h = self.remaining(seg, now);
                            if h == usize::MAX || (prune && t + 1 + h > bound) {
                                continue;
                            }
                            effort = effort - u32::from(d.is_some()) + h as u32;
                        }
                        if slot != u32::MAX {
                            let old = &self.layers[next][slot as usize];
                            // Au-delà de ROOM, même la meilleure distance possible
                            // ne départage plus les deux chemins.
                            if old.safety >= ROOM && (old.moves, old.effort) <= (moves, effort) {
                                continue;
                            }
                        }
                    }
                    scratch.game.copy_from(&probe.game);
                    scratch.button = probe.button;
                    play(&mut scratch.game, &mut scratch.button, d);
                    if scratch.game.player() != Some(now) || scratch.game.threatened() {
                        continue;
                    }
                    if last_peel || arrived {
                        // La dernière peau termine l’étage au tour suivant. Toute
                        // autre arrivée doit laisser à Berti de quoi tenir sur place.
                        let won = scratch.game.remaining == 0 && remaining != 0;
                        if won || (arrived && self.arrival_safe(&scratch.game, scratch.button, prune)) {
                            let j = self.sizes[next];
                            self.links[t + 1].push(Link { parent: rank(i), input });
                            self.store(next, j, &scratch.game, scratch.button, seg, 0, moves, effort);
                            self.sizes[next] += 1;
                            goal = Some((t + 1, rank(j)));
                            break 'layers;
                        }
                        continue;
                    }
                    let room = safety(&scratch.game, now);
                    let slot = self.slots[key];
                    if slot != u32::MAX {
                        let old = &self.layers[next][slot as usize];
                        // À la même case, la partie où les monstres sont le plus loin, jusqu’à
                        // `ROOM` cases, puis celle où Berti a fait le moins de pas, enfin celle
                        // où il s’est approché le plus tôt.
                        if (room.min(ROOM), Reverse(moves), Reverse(effort)) <= (old.safety.min(ROOM), Reverse(old.moves), Reverse(old.effort)) {
                            continue;
                        }
                        self.links[t + 1][slot as usize] = Link { parent: rank(i), input };
                        self.store(next, slot as usize, &scratch.game, scratch.button, seg, room, moves, effort);
                    } else {
                        let j = self.sizes[next];
                        self.slots[key] = rank(j);
                        self.touched.push(key);
                        self.links[t + 1].push(Link { parent: rank(i), input });
                        self.store(next, j, &scratch.game, scratch.button, seg, room, moves, effort);
                        self.sizes[next] += 1;
                    }
                }
            }
            for key in self.touched.drain(..) {
                self.slots[key] = u32::MAX;
            }
            if self.sizes[next] == 0 {
                break;
            }
            current = next;
            depth = t + 1;
        }
        self.touched.clear();
        self.scratch = Some(scratch);
        if let Some((depth, index)) = goal {
            return (End { depth, index, arrived: true }, None);
        }
        // Sans arrivée : dans la dernière couche, la partie la plus avancée, puis la plus
        // éloignée des monstres, puis celle où Berti a le moins bougé.
        let layer = &self.layers[current][..self.sizes[current]];
        let best = (0..layer.len())
            .min_by_key(|&j| {
                let p = &layer[j];
                let cell = p.game.player().unwrap_or(start);
                let ahead = match target {
                    Some(_) => self.remaining(usize::from(p.leg), cell),
                    None => usize::from(manhattan(cell, start)),
                };
                (ahead, Reverse(p.safety.min(ROOM)), p.moves, p.effort)
            })
            .unwrap_or(0);
        let reach = layer.get(best).and_then(|p| Some(Reach { cell: p.game.player()?, leg: usize::from(p.leg) }));
        (End { depth, index: rank(best), arrived: false }, reach)
    }

    #[allow(clippy::too_many_arguments)]
    fn store(&mut self, layer: usize, index: usize, game: &Game, button: bool, leg: usize, safety: u8, moves: u16, effort: u32) {
        let probes = &mut self.layers[layer];
        if index < probes.len() {
            let probe = &mut probes[index];
            probe.game.copy_from(game);
            (probe.button, probe.leg, probe.safety, probe.moves, probe.effort) = (button, small(leg), safety, moves, effort);
        } else {
            probes.push(Probe { game: game.clone(), button, leg: small(leg), safety, moves, effort });
        }
    }

    /// Même filtre pour le témoin et la recherche en largeur.
    #[inline]
    fn survival_destination(game: &Game, danger: &[bool; CELLS], cell: usize, input: u8) -> Option<usize> {
        if input == STAY {
            return Some(cell);
        }
        let n = step(cell, usize::from(input))?;
        match game.cells[n].tile {
            0 | 4 | 25 | 26 => Some(n),
            13..=18 if !danger[n] => Some(n),
            _ => None,
        }
    }

    /// La première partie viable engendrée par le premier parent est forcément
    /// la première de la couche suivante. Aucune case n’y est encore réservée.
    /// Par récurrence, une chaîne complète de ces premiers enfants suffit.
    /// Son interruption ne prouve rien sur les autres parents ou leurs enfants.
    fn first_survival(&mut self, game: &Game, mut button: bool) -> Option<u64> {
        let [a, b] = &mut self.spare;
        if a.is_empty() {
            a.push(game.clone());
        } else {
            a[0].copy_from(game);
        }
        if b.is_empty() {
            b.push(game.clone());
        }
        let (mut probe, mut next) = (&mut a[0], &mut b[0]);
        let mut work = 0;
        'turns: for _ in 0..AFTERMATH {
            let cell = probe.player()?;
            for input in 0..=STAY {
                let Some(now) = Self::survival_destination(probe, &self.danger, cell, input) else { continue };
                let d = (input < STAY).then(|| DIRECTIONS[usize::from(input)]);
                work += PLAY_WORK;
                next.copy_from(probe);
                let mut blink = button;
                play(next, &mut blink, d);
                if next.player() != Some(now) || next.threatened() || next.status != Status::Playing {
                    continue;
                }
                button = blink;
                std::mem::swap(&mut probe, &mut next);
                continue 'turns;
            }
            return None;
        }
        Some(work)
    }

    /// Réservé à la validation terminale d’une arrivée. Une réussite rend
    /// immédiatement une marche complète, y compris au cours d’un détour.
    /// Le total public de travail diminue, mais aucune décision de cette
    /// recherche ne consulte à nouveau le budget après la réussite.
    fn arrival_safe(&mut self, game: &Game, button: bool, terminal: bool) -> bool {
        if terminal && let Some(work) = self.first_survival(game, button) {
            self.solver.clock.spend(work);
            return true;
        }
        // Débiter seulement la recherche normale pour préserver le budget
        // exact des échecs et de tous les détours qui restent à essayer.
        self.survives(game, button, AFTERMATH) == AFTERMATH
    }

    /// Combien de tours, jusqu’à `horizon`, Berti peut-il rester en vie depuis cette
    /// partie ? Une partie par case et par tour, la première trouvée, les pas essayés avant
    /// l’attente : la vérification est grossière mais ne dit jamais oui à tort, et ses liens
    /// permettent de rejouer la marche trouvée. La dernière couche atteinte reste dans
    /// `spare[0]`.
    fn survives(&mut self, game: &Game, button: bool, horizon: usize) -> usize {
        let [mut current, mut next] = std::mem::take(&mut self.spare);
        let mut buttons = (vec![button], Vec::new());
        current.clear();
        current.push(game.clone());
        let mut seen = [u16::MAX; CELLS];
        let mut depth = 0;
        while self.spare_links.len() <= horizon {
            self.spare_links.push(Vec::new());
        }
        for t in 0..horizon {
            let mut count = 0;
            buttons.1.clear();
            self.spare_links[t + 1].clear();
            for (k, probe) in current.iter().enumerate() {
                let Some(cell) = probe.player() else { continue };
                for input in 0..=STAY {
                    let d = (input < STAY).then(|| DIRECTIONS[usize::from(input)]);
                    let Some(now) = Self::survival_destination(probe, &self.danger, cell, input) else { continue };
                    // Seule la première partie viable par case et par tour compte.
                    // Les autres consomment le même budget, sans copie ni simulation.
                    self.solver.clock.spend(PLAY_WORK);
                    if seen[now] == t as u16 {
                        continue;
                    }
                    if count == next.len() {
                        next.push(probe.clone());
                    } else {
                        next[count].copy_from(probe);
                    }
                    let mut blink = buttons.0[k];
                    play(&mut next[count], &mut blink, d);
                    if next[count].player() != Some(now) || next[count].threatened() {
                        continue;
                    }
                    if next[count].status != Status::Playing {
                        continue;
                    }
                    seen[now] = t as u16;
                    buttons.1.push(blink);
                    self.spare_links[t + 1].push(Link { parent: rank(k), input });
                    count += 1;
                }
            }
            if count == 0 {
                break;
            }
            next.truncate(count);
            std::mem::swap(&mut current, &mut next);
            std::mem::swap(&mut buttons.0, &mut buttons.1);
            depth = t + 1;
        }
        self.spare = [current, next];
        depth
    }

    /// Marche de la vérification : quand la recherche dans le temps, qui garde à chaque case
    /// la partie la plus calme, perd Berti en route, une partie plus agitée peut tenir plus
    /// longtemps. C’est elle que la vérification d’une arrivée a trouvée : la suivre tient
    /// la promesse faite en acceptant l’arrivée.
    pub(super) fn endure(&mut self, game: &Game, button: bool, start: usize, target: usize, toward: bool, horizon: usize) -> Option<Course> {
        let depth = self.survives(game, button, horizon);
        if depth == 0 {
            return None;
        }
        let layer = &self.spare[0];
        let best = (0..layer.len())
            .min_by_key(|&j| {
                let cell = layer[j].player().unwrap_or(start);
                let ahead = if toward { self.remaining(0, cell) } else { usize::from(manhattan(cell, start)) };
                (ahead, Reverse(safety(&layer[j], cell).min(ROOM)))
            })
            .unwrap_or(0);
        let mut index = rank(best);
        let mut inputs = Vec::with_capacity(depth);
        for t in (1..=depth).rev() {
            let link = self.spare_links[t][index as usize];
            inputs.push((link.input < STAY).then(|| DIRECTIONS[usize::from(link.input)]));
            index = link.parent;
        }
        inputs.reverse();
        self.course_of(game, button, inputs, target, toward, false)
    }

    /// Relit la marche menant à la partie `end` de la recherche, puis la rejoue depuis
    /// `game` pour noter l’empreinte attendue avant chaque geste.
    pub(super) fn course_to(&mut self, game: &Game, button: bool, end: End, target: usize, toward: bool) -> Option<Course> {
        if end.depth == 0 {
            return None;
        }
        let mut index = end.index;
        let mut inputs = Vec::with_capacity(end.depth);
        for t in (1..=end.depth).rev() {
            let link = self.links[t][index as usize];
            inputs.push((link.input < STAY).then(|| DIRECTIONS[usize::from(link.input)]));
            index = link.parent;
        }
        inputs.reverse();
        self.course_of(game, button, inputs, target, toward, end.arrived)
    }
    /// Rejoue `inputs` depuis `game` pour noter l’empreinte attendue avant chaque geste.
    fn course_of(&mut self, game: &Game, button: bool, inputs: Vec<Option<Direction>>, target: usize, toward: bool, complete: bool) -> Option<Course> {
        self.solver.clock.spend(PLAY_WORK * inputs.len() as u64);
        let mut expected = Vec::with_capacity(inputs.len());
        let mut holding = Vec::with_capacity(inputs.len());
        let mut replay = game.clone();
        let mut blink = button;
        let mut leg = 0;
        for &input in &inputs {
            expected.push(fingerprint(&replay, blink));
            let cell = replay.player()?;
            let before = self.remaining(leg, cell);
            play(&mut replay, &mut blink, input);
            let now = replay.player()?;
            if toward {
                if self.legs.get(leg).is_some_and(|l| l.landing != NONE && usize::from(l.landing) == now) {
                    leg += 1;
                }
                holding.push(self.remaining(leg, now) >= before);
            } else {
                holding.push(true);
            }
        }
        Some(Course { target, inputs, expected, holding, next: 0, since: 0, complete })
    }
}

#[cfg(test)]
mod tests_arrivee {
    use super::*;

    #[test]
    fn le_temoin_court_accepte_seulement_des_arrivees_verifiees() {
        let mut rapide = Guide::new();
        let mut complet = Guide::new();
        let (mut oui, mut repli) = (0, 0);
        for etage in 1..=crate::LAST_LEVEL {
            let mut jeu = Game::new(etage).unwrap();
            let mut bouton = false;
            for _ in 0..6 {
                if jeu.status != Status::Playing { break; }
                rapide.assess(&jeu);
                complet.assess(&jeu);
                let attendu = complet.survives(&jeu, bouton, AFTERMATH) == AFTERMATH;
                if rapide.first_survival(&jeu, bouton).is_some() {
                    assert!(attendu);
                    oui += 1;
                } else {
                    repli += 1;
                    let avant = rapide.work();
                    let complet_avant = complet.work();
                    complet.survives(&jeu, bouton, AFTERMATH);
                    assert_eq!(rapide.arrival_safe(&jeu, bouton, true), attendu);
                    assert_eq!(rapide.work() - avant, complet.work() - complet_avant);
                }
                assert_eq!(rapide.arrival_safe(&jeu, bouton, true), attendu);
                play(&mut jeu, &mut bouton, None);
            }
        }
        assert!(oui > 0 && repli > 0, "{oui} témoins et {repli} replis");
    }
}
