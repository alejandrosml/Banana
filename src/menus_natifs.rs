//! Native desktop menus share the game’s localized commands, availability and checkmarks.
use crate::px;
use crate::{
    interface::{menu, menu_name, Command},
    langues::{Langue, LANGUES},
    Session, Sounds,
};
use banana_sdl_platform::menus::GameMenus;
use sdl3::event::Event;
#[cfg(target_os = "macos")]
use sdl3::keyboard::{Keycode, Mod};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Game(Command),
    Language(Langue),
}
impl Action {
    fn enabled(self, s: &Session) -> bool {
        if s.ui.dialog.is_some() {
            return self == Self::Game(Command::Quit);
        }
        match self {
            Self::Game(command) => s.command_enabled(command),
            Self::Language(_) => true,
        }
    }
    fn checked(self, s: &Session) -> bool {
        match self {
            Self::Game(command) => s.command_checked(command).unwrap_or(false),
            Self::Language(language) => s.language() == language,
        }
    }
}
#[cfg(target_os = "macos")]
fn shortcut(command: Command) -> (u16, u32) {
    // AppKit function key equivalents start with NSF1FunctionKey (U+F704).
    const F1: u16 = 0xf704;
    const CMD: u32 = 1 << 20;
    const OPT: u32 = 1 << 19;
    match command {
        Command::New => ('n' as u16, CMD),
        Command::Open => ('o' as u16, CMD),
        Command::Save => ('s' as u16, CMD),
        Command::Quit => (F1 + 3, OPT),
        Command::Pause => (F1 + 2, 0),
        Command::Step => (F1 + 4, 0),
        Command::Floors => (F1 + 6, 0),
        Command::Scores => (F1 + 10, 0),
        Command::About => (F1 + 11, 0),
        Command::Sound => ('m' as u16, 0),
        Command::Replay => ('v' as u16, 0),
        Command::Editor => ('e' as u16, 0),
        Command::Graphics => ('g' as u16, 0),
        _ => (0, 0),
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct State {
    language: Langue,
    enabled: u64,
    checked: u64,
}
pub(super) struct Menus {
    native: GameMenus,
    actions: Vec<Action>,
    last: Option<State>,
}
impl Menus {
    #[cfg(target_os = "macos")]
    pub fn new() -> Result<Self, String> {
        Ok(Self::with_native(GameMenus::new()?))
    }
    #[cfg(target_os = "windows")]
    pub fn new_for_window(window: &sdl3::video::Window, logical: (u32, u32)) -> Result<Self, String> {
        Ok(Self::with_native(GameMenus::new(window, logical)?))
    }
    fn with_native(native: GameMenus) -> Self {
        // English includes all WinHelp topics. Tags remain stable when changing language.
        let actions = (0..3)
            .flat_map(|group| {
                menu(Langue::English, group)
                    .iter()
                    .copied()
                    .map(Action::Game)
            })
            .chain(LANGUES.map(Action::Language))
            .collect::<Vec<_>>();
        assert!(actions.len() <= u64::BITS as usize);
        let result = Self {
            native,
            actions,
            last: None,
        };
        #[cfg(target_os = "macos")]
        result.native.application_items(
            result.code(Action::Game(Command::Quit)),
            result.code(Action::Game(Command::About)),
            result.code(Action::Game(Command::Language)),
        );
        result
    }
    fn code(&self, action: Action) -> i32 {
        px::pos(self.actions
            .iter()
            .position(|a| *a == action)
            .expect("entrée du menu du jeu"))
            + 1
    }
    fn state(&self, s: &Session) -> State {
        let language = s.language();
        let mut state = State {
            language,
            enabled: 0,
            checked: 0,
        };
        for (i, &action) in self.actions.iter().enumerate() {
            state.enabled |= u64::from(action.enabled(s)) << i;
            state.checked |= u64::from(action.checked(s)) << i;
        }
        state
    }

    #[cfg(target_os = "macos")]
    pub fn update(&mut self, s: &Session) {
        let state = self.state(s);
        let language = state.language;
        if self.last == Some(state) {
            return;
        }
        let rebuild = self.last.is_none_or(|old| old.language != language);
        if rebuild {
            self.native.rebuild(language.code());
            for group in 0..3 {
                self.native.group(px::pos(group), menu_name(language, group));
                for &cmd in menu(language, group) {
                    let (key, modifiers) = shortcut(cmd);
                    self.native.item(
                        px::pos(group),
                        self.code(Action::Game(cmd)),
                        cmd.label(language),
                        key,
                        modifiers,
                    );
                }
                if group == 1 {
                    self.native.item(1, 0, "", 0, 0);
                    for l in LANGUES {
                        self.native
                            .item(1, self.code(Action::Language(l)), l.nom(), 0, 0);
                    }
                }
            }
        }
        for i in 0..self.actions.len() {
            let bit = 1u64 << i;
            if rebuild
                || self.last.is_none_or(|old| {
                    ((old.enabled ^ state.enabled) | (old.checked ^ state.checked)) & bit != 0
                })
            {
                self.native.state(
                    px::pos(i) + 1,
                    state.enabled & bit != 0,
                    state.checked & bit != 0,
                );
            }
        }
        self.last = Some(state);
    }
    #[cfg(target_os = "windows")]
    pub fn toggle_fullscreen(&mut self) -> Result<(), String> {
        self.native.toggle_fullscreen()
    }

    #[cfg(target_os = "windows")]
    pub fn fit_window(&self) -> Result<(), String> {
        self.native.fit_window()
    }

    #[cfg(target_os = "windows")]
    pub fn update(&mut self, s: &Session) -> Result<(), String> {
        let state = self.state(s);
        if self.last == Some(state) { return Ok(()); }
        let language = state.language;
        let rebuild = self.last.is_none_or(|old| old.language != language);
        if rebuild {
            let mut groups = Vec::new();
            for index in 0..3 {
                let mut items = Vec::new();
                for &cmd in menu(language, index) {
                    let mut label = cmd.label(language).replace('&', "&&");
                    if !cmd.shortcut().is_empty() {
                        label.push('\t');
                        label.push_str(cmd.shortcut());
                    }
                    items.push((self.code(Action::Game(cmd)), label));
                }
                if index == 1 {
                    items.push((0, String::new()));
                    items.extend(LANGUES.map(|l| (self.code(Action::Language(l)), l.nom().to_owned())));
                }
                let title = menu_name(language, index);
                let label = if title.starts_with(|c: char| c.is_ascii_alphabetic()) {
                    format!("&{title}")
                } else {
                    format!("{title} (&{})", ["G", "O", "H"][index])
                };
                groups.push((label, items));
            }
            self.native.rebuild(&groups)?;
        }
        for i in 0..self.actions.len() {
            let bit = 1u64 << i;
            if rebuild || self.last.is_none_or(|old| {
                ((old.enabled ^ state.enabled) | (old.checked ^ state.checked)) & bit != 0
            }) {
                self.native.state(px::pos(i) + 1, state.enabled & bit != 0, state.checked & bit != 0)?;
            }
        }
        self.last = Some(state);
        Ok(())
    }

    pub fn dispatch(&self, event: &Event, s: &mut Session, sounds: Option<&Sounds>) -> bool {
        // AppKit runs Command key equivalents, including the application menu's Quit.
        // Control shortcuts remain available to the SDL dispatcher on every platform.
        #[cfg(target_os = "macos")]
        if let Event::KeyDown {
            keycode: Some(Keycode::N | Keycode::O | Keycode::S | Keycode::Q),
            keymod,
            ..
        } = event
            && keymod.intersects(Mod::LGUIMOD | Mod::RGUIMOD)
            && !keymod.intersects(
                Mod::LCTRLMOD
                    | Mod::RCTRLMOD
                    | Mod::LALTMOD
                    | Mod::RALTMOD
                    | Mod::LSHIFTMOD
                    | Mod::RSHIFTMOD,
            )
        {
            return true;
        }
        #[cfg(target_os = "windows")]
        if let Event::KeyDown { keycode: Some(key), keymod, .. } = event {
            use sdl3::keyboard::Mod;
            // Win32 opens the localized menu for Alt+its heading.
            // Suppress its queued SDL duplicate, preserving shortcuts in the retro menu.
            let alt = keymod.intersects(Mod::LALTMOD | Mod::RALTMOD);
            let heading = crate::interface::menu_for_key(s.language(), *key).is_some();
            if self.native.bar_visible() && s.ui.menu.is_none() && alt && heading {
                return true;
            }
        }
        let Event::User { type_, code, .. } = event else {
            return false;
        };
        if *type_ != self.native.event_type {
            return false;
        }
        if let Some(action) = usize::try_from(*code)
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| self.actions.get(i))
            .copied()
        {
            // Validate again if another queued input opened a modal in the meantime.
            if action.enabled(s) {
                match action {
                    Action::Game(cmd) => s.command(cmd, sounds),
                    Action::Language(l) => {
                        s.ui.menu = None;
                        s.choose_language(l);
                    }
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{profils::Store, Progress};
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn profil_progression_entrainement_et_dialogue_regissent_les_entrees_natives() {
        use Command::*;
        let path = std::env::temp_dir().join(format!(
            "banana-menu-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        let db = Store::directory(&path);
        let mut s = Session::new(Langue::Francais);
        s.profile.player = Some(db.create("Éloïse", "", &Progress::default()).unwrap());
        s.load(1, None);
        s.profile.progress.clear(1, 23);
        s.profile.unsaved = true;
        for cmd in [Pause, Save, Password, Floors] {
            assert!(Action::Game(cmd).enabled(&s), "{cmd:?}");
        }
        s.profile.practice = true;
        assert!(!Action::Game(Save).enabled(&s));
        assert!(!Action::Game(Password).enabled(&s));
        assert!(Action::Game(Floors).enabled(&s));
        s.command(About, None);
        for group in 0..3 {
            for &cmd in menu(Langue::English, group) {
                assert_eq!(Action::Game(cmd).enabled(&s), cmd == Quit);
            }
        }
        for lang in LANGUES {
            assert!(!Action::Language(lang).enabled(&s));
        }
        fs::remove_dir_all(path).unwrap();
    }
}
