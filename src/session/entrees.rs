use crate::px;
use super::*;
use crate::{journal, manuel};

impl Session {
    /// Où arrive un bouton de manette : ce qui est ouvert par-dessus la page, sinon la page.
    pub fn contexte_manette(&self) -> crate::manettes::Contexte {
        use crate::manettes::Contexte;
        if self.ui.dialog.is_some() || self.ui.menu.is_some() || self.options.is_some() || self.help {
            Contexte::Superpose
        } else if self.editeur_visible() {
            Contexte::Editeur
        } else if self.essai_perso() {
            Contexte::Essai
        } else if self.page == Page::Game {
            Contexte::Partie
        } else {
            Contexte::Accueil
        }
    }
    pub fn key(&mut self, key: Keycode, a: Option<&Sounds>) -> bool {
        if key == Keycode::F6 && !self.waiting_write() {
            if let Err(message) = manuel::ouvrir(self.language(), self.settings.enhanced) {
                eprintln!("{message}");
                journal::note(format!("Manuel indisponible : {message}"));
                self.mark(Texte::ManuelIndisponible);
            }
            return true;
        }
        if self.ui_key(key, a) {
            return !self.exit;
        }
        if key == Keycode::G {
            self.command(Command::Graphics, a);
            return true;
        }
        if key == Keycode::F4 {
            self.options = self.options.is_none().then_some(OptionFocus::Language);
            return true;
        }
        if let Some(focus) = self.options {
            self.option_key(focus, key, a);
            return true;
        }
        if key == Keycode::F1 {
            self.help = !self.help;
            return true;
        }
        if self.help {
            if matches!(key, Keycode::Escape | Keycode::Return) {
                self.help = false;
            }
            return true;
        }
        if self.editeur_visible() && self.editeur_touche(key, a) {
            return !self.exit;
        }
        if self.solution.active() {
            match key {
                Keycode::S | Keycode::Space | Keycode::Escape => {
                    self.solution.arreter();
                    return true;
                }
                Keycode::Left | Keycode::Right | Keycode::Up | Keycode::Down => self.solution.arreter(),
                _ => {}
            }
        }
        if self.essai_perso() && self.page == Page::Game {
            match key {
                Keycode::R => {
                    self.essayer(a);
                    return true;
                }
                Keycode::E => {
                    self.ouvrir_editeur(None);
                    return true;
                }
                // L’étage personnel n’a ni voisins, ni repère, ni rejeu à revoir d’ici.
                Keycode::PageUp | Keycode::PageDown | Keycode::F8 | Keycode::F9 | Keycode::V => return true,
                _ => {}
            }
        }
        if self.rejeux.lecture.is_some() && self.page == Page::Game {
            match key {
                // Le rejeu s’arrête. V, plus bas, le reprend du début.
                Keycode::Escape | Keycode::Space => {
                    self.fin_lecture(a);
                    return true;
                }
                // Le rejeu garde la main sur Berti et sur l’étage.
                Keycode::Left | Keycode::Right | Keycode::Up | Keycode::Down | Keycode::R
                | Keycode::PageUp | Keycode::PageDown | Keycode::F8 | Keycode::F9 => return true,
                _ => {}
            }
        }
        match key {
            Keycode::S => self.demander_solution(),
            Keycode::V => self.revoir(a),
            Keycode::E => self.ouvrir_editeur(None),
            Keycode::Escape => {
                if self.page != Page::Game {
                    self.request(Next::Quit, a);
                    return !self.exit;
                }
                self.paused = !self.paused;
            }
            Keycode::F2 => self.command(Command::New, a),
            Keycode::F7 => self.command(Command::Floors, a),
            Keycode::F11 => self.command(Command::Scores, a),
            Keycode::F12 => self.command(Command::About, a),
            Keycode::Return | Keycode::KpEnter => match self.page {
                Page::Title | Page::End => self.command(Command::New, a),
                Page::Game => {
                    if self.game.status != Status::Playing {
                        self.advance(a);
                    } else {
                        self.paused = !self.paused;
                    }
                }
            },
            Keycode::P | Keycode::F3 if self.page == Page::Game => self.command(Command::Pause, a),
            Keycode::R if self.page == Page::Game => self.load(self.game.level, a),
            Keycode::PageDown
                if self.page == Page::Game && self.game.level < self.profile.progress.reached =>
            {
                self.load(self.game.level + 1, a)
            }
            Keycode::PageUp if self.page == Page::Game => {
                self.load(self.game.level.saturating_sub(1).max(1), a)
            }
            Keycode::M => self.command(Command::Sound, a),
            Keycode::Tab | Keycode::F5 => self.command(Command::Step, a),
            Keycode::F8 if self.page == Page::Game => {
                let result = self.savefile().and_then(|p| {
                    std::fs::write(p, self.game.level.to_string()).map_err(|e| e.to_string())
                });
                self.mark(if result.is_ok() {
                    Texte::Sauve
                } else {
                    Texte::Echec
                });
            }
            Keycode::F9 => {
                let n = self
                    .savefile()
                    .ok()
                    .and_then(|p| std::fs::read_to_string(p).ok())
                    .and_then(|s| s.trim().parse::<u8>().ok())
                    .filter(|n| (1..=LAST_LEVEL).contains(n));
                if let Some(n) = n {
                    if n <= self.profile.progress.reached {
                        self.load(n, a);
                    } else {
                        self.request(Next::Practice(n), a);
                    }
                } else {
                    self.mark(Texte::Vide);
                }
            }
            k if self.page == Page::Game && !self.paused && self.game.status == Status::Playing => {
                let d = match k {
                    Keycode::Left => Some(Direction::Left),
                    Keycode::Right => Some(Direction::Right),
                    Keycode::Up => Some(Direction::Up),
                    Keycode::Down => Some(Direction::Down),
                    Keycode::Space if !self.settings.single => None,
                    _ => return true,
                };
                // Le clavier reprend la main sur le trajet du mode facile.
                self.turn.destination = None;
                self.forget_route();
                if self.settings.single {
                    self.turn.pending.clear();
                }
                if self.turn.pending.len() < 10 {
                    self.turn.pending.push_back(d);
                }
            }
            _ => {}
        }
        true
    }
    fn option_key(&mut self, focus: OptionFocus, key: Keycode, a: Option<&Sounds>) {
        use OptionFocus::{Language, Languages, Setting};
        match (focus, key) {
            (_, Keycode::Tab) => self.focus_option(1),
            (Languages { from_options, .. }, Keycode::Escape | Keycode::Left) => {
                self.options = from_options.then_some(Language);
            }
            (_, Keycode::Escape) => self.options = None,
            (Languages { from_options, .. }, Keycode::Home | Keycode::End) => {
                let row = if key == Keycode::Home { 0 } else { LANGUES.len() - 1 };
                self.options = Some(Languages {row, from_options});
            }
            (Language | Languages { .. }, Keycode::Down | Keycode::Up) => {
                if focus == Language { self.open_languages(true); }
                self.focus_option(if key == Keycode::Down { 1 } else { -1 });
            }
            (Setting(i), Keycode::Down | Keycode::Up) => {
                let count = screen::SETTINGS.len();
                let delta = if key == Keycode::Down { 1 } else { count - 1 };
                self.options = Some(Setting((i + delta) % count));
            }
            (Setting(_), Keycode::Left) => self.options = Some(Language),
            (Language, Keycode::Right) => self.options = Some(Setting(0)),
            (_, Keycode::Return | Keycode::KpEnter | Keycode::Space) => match focus {
                Language => self.open_languages(true),
                Languages {row, ..} => self.choose_language(LANGUES[row]),
                Setting(i) => self.command(screen::SETTINGS[i], a),
            },
            _ => {}
        }
    }

    pub fn click(&mut self, x: i32, y: i32, a: Option<&Sounds>) {
        if let Some(focus) = self.options {
            if let OptionFocus::Languages { from_options, .. } = focus {
                if let Some(i) = (0..LANGUES.len()).find(|&i| screen::option_row(i).contains(x, y)) {
                    self.choose_language(LANGUES[i]);
                } else if screen::CANCEL_LANGUAGE.contains(x, y) || !screen::LANGUAGE_PANEL.contains(x, y) {
                    self.options = from_options.then_some(OptionFocus::Language);
                }
            } else if screen::LANGUAGE_CONTROL.contains(x, y) {
                self.open_languages(true);
            } else if let Some(i) = (0..screen::SETTINGS.len()).find(|&i| screen::setting_row(i).contains(x, y)) {
                self.options = Some(OptionFocus::Setting(i));
                self.command(screen::SETTINGS[i], a);
            } else if screen::OPTIONS_BUTTON.contains(x, y) {
                self.options = None;
            }
            return;
        }
        if screen::OPTIONS_BUTTON.contains(x, y) {
            self.key(Keycode::F4, a);
            return;
        }
        if (screen::BOARD_X..screen::BOARD_X + 24 * px::pos(banana_fr::WIDTH)).contains(&x)
            && (screen::BOARD_Y..screen::BOARD_Y + 24 * px::pos(banana_fr::HEIGHT)).contains(&y)
        {
            if self.page == Page::Game && self.animated() && self.game.status == Status::Playing
                && self.rejeux.lecture.is_none()
                && let Some(player) = self.game.player() {
                self.solution.arreter();
                let direction = self.board_frame().pointer_direction(&self.game, player, x, y);
                if self.settings.easy {
                    self.halt();
                    // Un clic sur Berti l’arrête, comme en marche continue.
                    let cell = banana_fr::position((x - screen::BOARD_X) / 24, (y - screen::BOARD_Y) / 24);
                    if let Some(cell) = cell.filter(|_| direction.is_some()) {
                        self.turn.planner.ask_click(&self.game, cell);
                        self.apply_planner();
                    }
                    return;
                }
                if self.settings.single && direction.is_some() {
                    // Les clics pas à pas sont consommés dans leur ordre d'arrivée.
                    self.turn.pending.push_front(direction);
                } else {
                    self.turn.pending.clear();
                    self.turn.pending.push_back(direction);
                }
            }
            return;
        }
        if self.help || !(12..42).contains(&y) {
            return;
        }
        let k = match x {
            219..249 => Keycode::PageUp,
            253..283 if self.page == Page::Game => Keycode::R,
            253..283 => Keycode::Return,
            287..317 => Keycode::PageDown,
            _ => return,
        };
        self.key(k, a);
    }
}
