use super::*;

impl Session {
    /// Arrête Berti : ni touche en attente, ni marche continue, ni case à rejoindre.
    pub fn halt(&mut self) {
        self.solution.arreter();
        self.turn.pending.clear();
        self.turn.last = None;
        self.turn.destination = None;
        self.forget_route();
    }
    /// Le guide oublie le chemin en cours, et les réponses aux questions posées avant.
    pub fn forget_route(&mut self) {
        self.turn.planner.reset();
        self.turn.holding = false;
    }
    /// Applique les réponses arrivées aux clics : case à rejoindre ou refus.
    pub fn apply_planner(&mut self) {
        self.turn.planner.poll();
        while let Some((cell, reachable)) = self.turn.planner.take_click() {
            if reachable {
                self.turn.destination = Some(cell);
            } else {
                self.mark(Texte::Inaccessible);
            }
        }
    }
    /// Question que le prochain tour posera au guide, s’il en pose une.
    pub fn turn_question(&self) -> Option<Question> {
        if !self.turn.pending.is_empty() {
            return None;
        }
        if self.rejeux.lecture.is_some() {
            return None;
        }
        match self.turn.destination {
            Some(target) => Some(Question::Advise { target }),
            None => (self.settings.easy && (self.settings.single || self.turn.last.is_none())).then_some(Question::Guard),
        }
    }
    /// Juste après un tour, le guide prépare la réponse du suivant sur la partie telle qu’il
    /// la trouvera.
    pub fn prepare_next_turn(&mut self) {
        if self.game.status != Status::Playing {
            return;
        }
        let Some(question) = self.turn_question() else { return };
        let mut game = self.game.clone();
        let mut button = self.turn.button_blink;
        banana_fr::guide::between_turns(&mut game, &mut button);
        self.turn.planner.prepare(self.turn.count, question, game, button);
    }
    pub fn advance(&mut self, a: Option<&Sounds>) {
        if self.rejeux.lecture.is_some() {
            self.fin_lecture(a);
            return;
        }
        if self.essai_perso() {
            self.fin_essai_perso(a);
            return;
        }
        self.record_clear();
        match self.game.status {
            Status::Caught => self.load(self.game.level, a),
            Status::Cleared if self.game.level == LAST_LEVEL => {
                self.page = Page::End;
                self.play(a, "GAMEEND");
            }
            Status::Cleared => self.load(self.game.level + 1, a),
            Status::Playing => {}
        }
    }
    pub fn record_clear(&mut self) {
        if self.page == Page::Game
            && self.rejeux.lecture.is_none()
            && self.editeur.is_none()
            && self.game.status == Status::Cleared
            && self.profile.progress.clear(self.game.level, self.game.steps)
            && !self.profile.practice
        {
            self.profile.unsaved = true;
        }
    }
    /// Une impulsion de 100 ms. Faux si le tour attend encore la réponse du guide : il
    /// reprendra à l’impulsion suivante, sans tirer de nouveau le clignement.
    pub fn pulse(&mut self, a: Option<&Sounds>) -> bool {
        if !self.turn.waiting {
            self.observe(dispatch::Message::Timer, "pulse");
            if self.page == Page::End {
                return true;
            }
            if self.game.status == Status::Playing {
                self.turn.button_blink = self.game.next_button_blink(self.turn.button_blink);
            }
            if self.turn.delay > 0 {
                self.turn.delay -= 1;
                return true;
            }
            if self.game.status != Status::Playing {
                let carry = self.pacing.remainder;
                self.advance(a);
                self.pacing.remainder = carry;
                return true;
            }
        }
        if self.turn.phase == 0 {
            // Les réponses aux clics d’abord : elles fixent la case à rejoindre.
            self.apply_planner();
            let answer = if self.turn.planner.clicks_pending() {
                None
            } else {
                match self.turn_question() {
                    None => Some(Answer::Done),
                    Some(question) => self.turn.planner.answer_for_turn(self.turn.count, question, &self.game, self.turn.button_blink),
                }
            };
            let Some(answer) = answer else {
                self.turn.waiting = true;
                return false;
            };
            self.turn.waiting = false;
            let guided = matches!(answer, Answer::Advice(..));
            let mut guarded = false;
            let input = if self.rejeux.lecture.is_some() {
                let Some(input) = self.geste_lu() else {
                    // Essai quitté en cours de route : le rejeu s’arrête après son dernier geste.
                    self.fin_lecture(a);
                    self.mark(Texte::FinRejeu);
                    return true;
                };
                input
            } else {
                match self.turn.pending.pop_back() {
                    Some(key) => {
                        while !self.settings.single && self.turn.pending.back() == Some(&key) {
                            self.turn.pending.pop_back();
                        }
                        key
                    }
                    None => match answer {
                        Answer::Advice(advice, holding) => {
                            self.turn.holding = holding;
                            self.follow_advice(advice)
                        }
                        // À l’arrêt en mode facile, Berti s’écarte seul d’un monstre qui le prendrait.
                        Answer::Guard(step) => {
                            guarded = true;
                            step
                        }
                        _ if self.settings.single => None,
                        _ => self.turn.last,
                    },
                }
            };
            self.noter_tour(input);
            self.turn.displayed_steps = self.game.steps;
            self.game.tick(input);
            self.record_clear();
            // Arrivé à la case cliquée, Berti s’arrête même en marche continue.
            self.turn.last = if guided || guarded { None } else { self.game.player().and_then(|i| self.game.cells[i].facing) };
            if self.game.status != Status::Playing || self.game.player() == self.turn.destination {
                self.turn.destination = None;
            }
            if self.game.status != Status::Playing {
                self.turn.delay = END_PULSES;
                self.game.select_end_bubble();
            }
            self.apres_tour();
            self.turn.count += 1;
            self.prepare_next_turn();
            for &sound in &self.game.sounds {
                self.play(
                    a,
                    match sound {
                        Sound::Peel => "GETPOINT",
                        Sound::Door => "OPENDOOR",
                        Sound::Block => "CLICK",
                        Sound::Win if self.game.wow => "WOW",
                        Sound::Win => "YEAH",
                        Sound::Caught => "ARGL",
                        Sound::AttackPurple => "ATTACK1",
                        Sound::AttackGreen => "ATTACK2",
                    },
                );
            }
        }
        self.turn.retiring_door = None;
        self.turn.phase = (self.turn.phase + 1) % 4;
        if self.turn.phase == 3 {
            self.turn.retiring_door = self.game.opening_door.map(|i| (i, self.game.cells[i].tile));
            self.game.finish_door_animation();
        }
        true
    }
    /// Suit le conseil du guide pour ce tour.
    pub fn follow_advice(&mut self, advice: Advice) -> Option<Direction> {
        match advice {
            Advice::Step(direction) => Some(direction),
            Advice::Wait => None,
            Advice::Arrived => {
                self.turn.destination = None;
                None
            }
            Advice::Unreachable => {
                self.turn.destination = None;
                self.mark(Texte::Inaccessible);
                None
            }
            Advice::Guarded => {
                self.turn.destination = None;
                self.mark(Texte::Garde);
                None
            }
        }
    }
}
