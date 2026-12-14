//! La session : une partie en cours, le joueur, ses réglages et le rythme de l’affichage.
//! Le tour de jeu, l’horloge, les entrées et le dessin sont rangés dans les modules voisins.
use crate::px;
use crate::audio::Sounds;
use crate::dispatch;
use crate::interface::{self, Command, Dialog, Next, Ui, BAR_Y};
use crate::langues::{ChoixLangue, Langue, Texte, LANGUES};
use crate::legacy::Progress;
use crate::planificateur::{Answer, Planner, Question};
use crate::profils::{OptionsWriter, Player, Store};
use crate::screen::{self, Art, WindowCanvas, H, W};
use banana_fr::guide::Advice;
use banana_fr::{Direction, Game, Sound, Status, LAST_LEVEL};
use sdl3::keyboard::Keycode;
use sdl3::rect::Rect;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Duration;

pub const PULSE: Duration = Duration::from_millis(100);
/// Images par seconde au plus pendant l’animation, quand le pilote sait espacer les
/// présentations : un écran à 144 Hz anime ainsi à 72 Hz, un écran à 240 Hz à 120 Hz.
pub const MAX_ANIMATION_HZ: f64 = 120.0;
/// Rafraîchissements de l’écran par image animée, pour ne pas dépasser `MAX_ANIMATION_HZ`.
pub fn animation_interval(hz: f64) -> i32 {
    (hz / MAX_ANIMATION_HZ).ceil().max(1.0) as i32
}
/// Tour en attente du guide : nouvel essai au cas où l’événement de sa réponse se perdrait.
pub const WAIT_RECHECK: Duration = Duration::from_millis(50);
/// Hors partie, intervalle entre deux questions au système sur la veille des écrans.
pub const SCREENS_CHECK: Duration = Duration::from_secs(1);
pub const START_PULSES: u8 = 15;
pub const DEMO_PULSES: u8 = 10;
pub const END_PULSES: u8 = 25;
pub fn simulation_elapsed(dt: Duration) -> Duration {
    // Au-delà de deux poses manquées, reprendre sur une seule impulsion.
    // Les petites variations de cadence conservent leur temps réel.
    if dt > 2 * PULSE { PULSE } else { dt }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Title,
    Game,
    End,
}
/// Élément au clavier dans le panneau F4 ou dans sa liste des langues.
/// Une liste ouverte par le menu Options se ferme directement sur le jeu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OptionFocus {
    Language,
    Setting(usize),
    Languages { row: usize, from_options: bool },
}

pub struct Session {
    pub dispatch_hook: dispatch::DispatchHook,
    pub game: Game,
    /// Fenêtre et écrans, tels que le système les signale.
    pub window: WindowState,
    /// Joueur, progression et fichiers où ils sont rangés.
    pub profile: Profile,
    /// Réglages choisis dans les menus.
    pub settings: Settings,
    /// Temps de jeu en réserve et rythme des présentations.
    pub pacing: Pacing,
    /// Tour de jeu : impulsions, entrées en attente et guide du mode facile.
    pub turn: Turn,
    pub exit: bool,
    pub ui: Ui,
    pub page: Page,
    pub paused: bool,
    pub help: bool,
    pub options: Option<OptionFocus>,
    pub notice: Option<Texte>,
    pub notice_time: Duration,
    /// Stick gauche de chaque manette branchée.
    pub sticks: crate::manettes::Sticks,
    /// Essai enregistré, rejeu en lecture et dernier essai fini.
    pub rejeux: rejeux::Rejeux,
    /// Éditeur d’étages, ouvert ou en train de faire essayer son étage.
    pub editeur: Option<crate::editeur::Editeur>,
    solution: solution::Solution,
}
#[derive(Default)]
pub struct WindowState {
    pub minimized: bool,
    pub occluded: bool,
    /// Écrans éteints par le système : rien n’est dessiné, et la démo du titre attend.
    pub screens_asleep: bool,
    pub icon_blink: bool,
    pub icon_time: Duration,
}
#[derive(Default)]
pub struct Profile {
    pub progress: Progress,
    pub player: Option<Player>,
    pub store: Option<Store>,
    pub settings_store: Option<Store>,
    pub options_writer: Option<OptionsWriter>,
    pub options_failed: bool,
    pub unsaved: bool,
    pub practice: bool,
}
pub struct Settings {
    pub enhanced: bool,
    pub single: bool,
    pub mute: bool,
    /// Mode facile : un clic sur le plateau désigne la case que Berti rejoint seul.
    pub easy: bool,
    pub system_language: Langue,
    pub language_choice: ChoixLangue,
    pub language_file: Option<PathBuf>,
}
pub struct Pacing {
    pub remainder: Duration,
    pub frame_period: Duration,
    pub synchronized_present: bool,
    pub fast_presents: u8,
    pub page_time: Duration,
}
pub struct Turn {
    /// Tours joués : le guide prépare la réponse du suivant.
    pub count: u64,
    /// Le tour a tiré son clignement mais attend la réponse du guide.
    pub waiting: bool,
    pub phase: u8,
    pub delay: u8,
    pub button_blink: bool,
    pub retiring_door: Option<(usize, u8)>,
    pub displayed_steps: u32,
    pub pending: VecDeque<Option<Direction>>,
    pub last: Option<Direction>,
    pub destination: Option<usize>,
    /// Guide du mode facile, sur son propre fil dans le jeu.
    pub planner: Planner,
    /// Le dernier conseil fait patienter Berti ou l’écarte à cause d’un monstre.
    pub holding: bool,
}
impl Session {
    pub fn new(system_language: Langue) -> Self {
        Self {
            dispatch_hook: dispatch::DispatchHook::default(),
            game: Game::new(0).unwrap(),
            window: WindowState::default(),
            profile: Profile::default(),
            settings: Settings {
                enhanced: true,
                single: false,
                mute: false,
                easy: false,
                system_language,
                language_choice: ChoixLangue::Systeme,
                language_file: None,
            },
            pacing: Pacing {
                remainder: Duration::ZERO,
                frame_period: Duration::from_secs_f64(1.0 / 60.0),
                synchronized_present: false,
                fast_presents: 0,
                page_time: Duration::ZERO,
            },
            turn: Turn {
                count: 0,
                waiting: false,
                phase: 0,
                delay: DEMO_PULSES,
                button_blink: false,
                retiring_door: None,
                displayed_steps: 0,
                pending: VecDeque::with_capacity(10),
                last: None,
                destination: None,
                planner: Planner::inline(),
                holding: false,
            },
            exit: false,
            ui: Ui::default(),
            page: Page::Title,
            paused: false,
            help: false,
            options: None,
            notice: None,
            notice_time: Duration::ZERO,
            sticks: crate::manettes::Sticks::default(),
            rejeux: rejeux::Rejeux::default(),
            editeur: None,
            solution: solution::Solution::default(),
        }
    }
    pub fn play(&self, a: Option<&Sounds>, name: &str) {
        if !self.settings.mute
            && let Some(a) = a {
            a.play(name);
        }
    }
    /// Charge un étage du jeu, 0 pour l’accueil et sa démonstration. L’essai en cours est
    /// clos et rangé, un rejeu en lecture s’arrête, et l’essai du nouvel étage commence.
    pub fn load(&mut self, level: u8, a: Option<&Sounds>) {
        self.clore_essai(crate::rejeu::Issue::Abandon);
        self.rejeux.lecture = None;
        self.editeur = None;
        self.game = self.game.change_level(level).expect("étage interne valide");
        self.commencer_etage(if level == 0 { Page::Title } else { Page::Game }, a);
        if level != 0 {
            self.demarrer_essai(None);
        }
    }
    /// Remet le tour, la pause et l’horloge au départ de l’étage déjà posé dans `game`.
    fn commencer_etage(&mut self, page: Page, a: Option<&Sounds>) {
        self.page = page;
        self.paused = false;
        self.help = false;
        self.pacing.remainder = Duration::ZERO;
        self.turn.phase = 0;
        self.turn.waiting = false;
        self.turn.retiring_door = None;
        self.turn.delay = if page == Page::Title {
            DEMO_PULSES
        } else {
            START_PULSES
        };
        self.turn.displayed_steps = 0;
        self.halt();
        self.pacing.page_time = Duration::ZERO;
        self.notice_time = Duration::ZERO;
        if page != Page::Title {
            self.play(a, "NEWPLANE");
        }
    }
    pub fn mark(&mut self, msg: Texte) {
        self.notice = Some(msg);
        self.notice_time = Duration::from_secs(3);
    }
    pub fn language(&self) -> Langue {
        self.settings.language_choice.effective(self.settings.system_language)
    }
    pub fn set_preferences(&mut self, directory: Option<PathBuf>) {
        self.profile.store = directory.as_deref().map(Store::directory);
        self.profile.settings_store = self.profile.store.clone();
        self.finish_graphics(false);
        if self.profile.options_writer.is_none() && self.profile.settings_store.is_some() {
            self.profile.options_writer = OptionsWriter::new().ok();
        }
        if let Some(prefs) = self.profile.store.as_ref().and_then(|store| self.read_options(store).ok()) {
            self.settings.single = prefs.single;
            self.settings.mute = !prefs.sound;
            self.settings.enhanced = prefs.enhanced;
            self.settings.easy = prefs.easy;
        }
        self.settings.language_file = directory.map(|p| p.join("langue.txt"));
        self.settings.language_choice = self.settings.language_file.as_deref().map(ChoixLangue::lire).unwrap_or_default();
        self.chercher_dernier_essai();
    }
    pub fn finish_graphics(&mut self, wait: bool) {
        if self.profile.options_writer.as_mut().is_some_and(|writer| writer.complete(wait).is_err()) {
            self.profile.options_failed = true;
            self.mark(Texte::Echec);
        }
    }
    pub fn savefile(&self) -> Result<PathBuf, String> {
        self.settings.language_file
            .as_ref()
            .map(|p| p.with_file_name("etage.txt"))
            .ok_or_else(|| String::from("Dossier des préférences indisponible"))
    }
    pub fn focus_option(&mut self, step: i32) {
        let Some(focus) = self.options else { return };
        let next = |i, n| (px::pos(i) + step).rem_euclid(px::pos(n)) as usize;
        self.options = Some(match focus {
            OptionFocus::Languages { row, from_options } => OptionFocus::Languages {
                row: next(row, LANGUES.len()),
                from_options,
            },
            OptionFocus::Language | OptionFocus::Setting(_) => {
                let i = if let OptionFocus::Setting(i) = focus { i + 1 } else { 0 };
                match next(i, 1 + screen::SETTINGS.len()) {
                    0 => OptionFocus::Language,
                    n => OptionFocus::Setting(n - 1),
                }
            }
        });
    }
    pub fn open_languages(&mut self, from_options: bool) {
        self.options = Some(OptionFocus::Languages { row: self.language_row(), from_options });
    }
    pub fn language_row(&self) -> usize {
        LANGUES.iter().position(|v| *v == self.language()).unwrap()
    }
    pub fn choose_language(&mut self, language: Langue) {
        self.settings.language_choice = ChoixLangue::Fixe(language);
        self.options = None;
        if !self.settings.language_file
            .as_ref()
            .is_some_and(|p| self.settings.language_choice.ecrire(p).is_ok())
        {
            self.mark(Texte::Echec);
        }
    }
    pub fn shows_heading(&self) -> bool {
        self.page == Page::End || (self.page == Page::Title && self.pacing.page_time.as_secs() % 20 < 6)
    }
    pub fn visible_notice(&self) -> Option<Texte> {
        self.notice.filter(|_| !self.notice_time.is_zero())
    }
}

mod dessin;
mod edition;
mod entrees;
mod horloge;
pub mod rejeux;
mod solution;
mod tour;
#[cfg(test)]
mod tests;
