use super::*;

impl Session {
    pub fn animated(&self) -> bool {
        !self.window.minimized
            && self.ui.menu.is_none()
            && self.ui.dialog.is_none()
            && !self.paused
            && !self.help
            && self.options.is_none()
            && self.page != Page::End
            && !self.editeur_visible()
    }
    /// Cadence de l’animation sur l’écran de la fenêtre. Au-delà de `MAX_ANIMATION_HZ`, une
    /// image tous les deux ou trois rafraîchissements : une case se franchit en 400 ms et
    /// n’y perd rien, la carte graphique travaille deux ou trois fois moins. Renvoie la
    /// fréquence de l’écran et l’intervalle voulu, en rafraîchissements par image.
    pub fn set_refresh(&mut self, window: &sdl3::video::Window) -> (f64, i32) {
        let hz = window
                .get_display()
                .and_then(|d| d.get_mode())
                .ok()
                .map(|m| m.refresh_rate)
                .filter(|hz| hz.is_finite() && *hz >= 24.0)
                .unwrap_or(60.0)
                .min(240.0);
        let hz = f64::from(hz);
        let interval = animation_interval(hz);
        self.pacing.frame_period = Duration::from_secs_f64(f64::from(interval) / hz);
        (hz, interval)
    }
    /// Règle la cadence et la synchronisation verticale pour l’écran de la fenêtre. Un
    /// renderer qui n’accepte qu’un rafraîchissement par image suit l’écran.
    pub fn synchronize(&mut self, canvas: &WindowCanvas) {
        let (hz, wanted) = self.set_refresh(canvas.window());
        let accepted = banana_sdl_platform::synchroniser_animation(canvas, wanted);
        self.pacing.synchronized_present = accepted > 0;
        if accepted > 0 && accepted != wanted {
            self.pacing.frame_period = Duration::from_secs_f64(f64::from(accepted) / hz);
        }
    }
    pub fn animation_clock(&self) -> Option<Duration> {
        if self.animated() && self.solution.active() {
            return self.solution.lecture().and_then(Session::animation_clock);
        }
        match self.ui.dialog {
            Some(Dialog::About {
                eyes,
                previous,
                elapsed,
            }) if self.settings.enhanced && eyes != previous && elapsed < interface::EYELID => Some(elapsed),
            _ if self.animated()
                && self.game.status == Status::Playing
                && self.turn.delay == 0
                && !self.turn.waiting
                && !self.shows_heading()
                // Les poses à l'arrêt changent sur l'impulsion de 100 ms.
                // Seuls un déplacement ou un fondu varient entre deux impulsions.
                && (!self.game.motions.is_empty()
                    || (self.settings.enhanced && self.turn.phase != 0
                        && (self.turn.retiring_door.is_some() || self.game.opening_door.is_some()))) =>
            {
                Some(self.pacing.remainder)
            }
            _ => None,
        }
    }
    pub fn next_redraw(&self) -> Option<Duration> {
        if self.window.minimized {
            return Some(PULSE.saturating_sub(self.window.icon_time));
        }
        // Un tour qui attend le guide ne redemande qu’à l’occasion : sa réponse réveillera la
        // boucle.
        let pulse = (self.animated() && !self.demo_waits()).then(|| {
            if self.solution.active() && self.solution.lecture().is_none() {
                return WAIT_RECHECK;
            }
            let vue = self.solution.lecture().unwrap_or(self);
            if vue.turn.waiting { WAIT_RECHECK } else { PULSE.saturating_sub(vue.pacing.remainder) }
        });
        let writing = (self.waiting_write() || self.profile.options_writer.as_ref().is_some_and(OptionsWriter::busy))
            .then_some(Duration::from_millis(25));
        let notice = (!self.notice_time.is_zero()).then_some(self.notice_time);
        // Le solveur de l’éditeur cherche sur son fil : son avis est guetté.
        let verification = self.editeur.as_ref().is_some_and(crate::editeur::Editeur::verifie).then_some(Duration::from_millis(50));
        let about = match self.ui.dialog {
            Some(Dialog::About { elapsed, .. }) => Some(PULSE.saturating_sub(elapsed)),
            _ => None,
        };
        let render = self.animation_clock().filter(|_| !self.hidden())
            .map(|elapsed| {
                // Pendant le mouvement, SDL attend le prochain rafraîchissement.
                // Une seconde attente dans la pompe d'événements saute des images.
                if self.pacing.synchronized_present && self.pacing.fast_presents < 4 {
                    return Duration::ZERO;
                }
                let ns = self.pacing.frame_period.as_nanos() as u64;
                let next = Duration::from_nanos(ns - elapsed.as_nanos() as u64 % ns);
                if matches!(self.ui.dialog, Some(Dialog::About { .. })) {
                    next.min(interface::EYELID.saturating_sub(elapsed))
                } else {
                    next
                }
            });
        pulse
            .into_iter()
            .chain(notice)
            .chain(verification)
            .chain(about)
            .chain(writing)
            .chain(render)
            .min()
    }
    /// Une attente au minuteur rythme-t-elle l’animation ? Sans synchronisation verticale,
    /// ou quand les présentations n’attendent plus l’écran.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn timer_paced(&self) -> bool {
        self.animation_clock().is_some() && !self.hidden() && !(self.pacing.synchronized_present && self.pacing.fast_presents < 4)
    }
    /// Un étage se joue dans une fenêtre visible : l’écran reste allumé et la sortie son
    /// ouverte. Titre, pause, dialogues, menus et fin les rendent au système.
    pub fn playing(&self) -> bool {
        self.page == Page::Game && self.animated() && !self.hidden()
    }
    /// Fenêtre cachée ou écrans éteints : personne ne voit le jeu.
    pub fn hidden(&self) -> bool {
        self.window.occluded || self.window.screens_asleep
    }
    /// La démo du titre ne tourne que sous les yeux du joueur : cachée, elle se tait et
    /// n’occupe plus le processeur.
    pub fn demo_waits(&self) -> bool {
        self.page == Page::Title && self.hidden()
    }
    pub fn observe_present(&mut self, elapsed: Duration) {
        // Un pilote virtualisé peut accepter le vsync tout en retournant tout
        // de suite. Tolérer la mise en file initiale, puis utiliser le minuteur
        // si aucune des quatre dernières présentations n’a rythmé la boucle.
        self.pacing.fast_presents = if self.pacing.synchronized_present && !self.hidden()
            && self.animation_clock().is_some() && elapsed < self.pacing.frame_period / 2 {
            (self.pacing.fast_presents + 1).min(4)
        } else {
            0
        };
    }
    pub fn update(&mut self, dt: Duration, a: Option<&Sounds>) {
        if !self.solution.active() { self.apply_planner(); }
        self.recevoir_avis();
        self.tick_write(dt);
        self.finish_graphics(false);
        self.finish_profile(false, a);
        if matches!(self.ui.dialog, Some(Dialog::Closing)) { self.finish_quit(); }
        if self.window.minimized {
            self.window.icon_time += dt;
            while self.window.icon_time >= PULSE {
                self.dispatch_hook
                    .notify(|| "icon", "icon_tick", dispatch::Message::Timer);
                self.window.icon_time -= PULSE;
                self.window.icon_blink = self.game.next_button_blink(self.window.icon_blink);
                self.rejeux.decale = true;
            }
            return;
        }
        self.about_tick(dt);
        self.notice_time = self.notice_time.saturating_sub(dt);
        if !self.animated() || self.demo_waits() {
            return;
        }
        if self.solution.active() {
            self.actualiser_solution(dt, a);
            return;
        }
        self.pacing.page_time += dt;
        self.pacing.remainder += dt;
        while self.pacing.remainder >= PULSE {
            self.pacing.remainder -= PULSE;
            if !self.pulse(a) {
                // Le tour attend la réponse du guide : le temps du jeu s’arrête avec lui.
                self.pacing.remainder = PULSE;
                break;
            }
        }
    }
    // Au titre la démo continue derrière l'illustration. Seuls les compteurs
    // et le bouton peuvent alors changer à l'écran lors d'une impulsion.
    pub fn static_frame(&self) -> Option<(bool, bool, u8, u32, bool)> {
        let heading = self.shows_heading();
        if matches!(self.ui.dialog, Some(Dialog::About { .. })) || (self.animated() && !heading) {
            return None;
        }
        Some((heading, self.page == Page::End, self.game.level, self.turn.displayed_steps, self.turn.button_blink))
    }
    pub fn timer_update(&mut self, dt: Duration, due: bool, sounds: Option<&Sounds>) -> bool {
        let frame = self.static_frame();
        let notice = self.visible_notice();
        let saving = (self.waiting_write(), self.write_panel_visible());
        let simulation_dt = simulation_elapsed(dt);
        self.tick_write(dt - simulation_dt);
        self.notice_time = self.notice_time.saturating_sub(dt - simulation_dt);
        self.update(simulation_dt, sounds);
        saving != (self.waiting_write(), self.write_panel_visible()) || self.visible_notice() != notice
            || (due && (frame.is_none() || self.static_frame() != frame))
    }
}
