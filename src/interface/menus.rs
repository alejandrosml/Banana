//! Commandes des trois menus du jeu, leurs intitulés dans chaque langue, leurs lettres
//! soulignées et leurs raccourcis.
use crate::px;
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    New,
    Open,
    Save,
    Pause,
    Replay,
    Quit,
    Step,
    Sound,
    Graphics,
    Easy,
    Floors,
    Editor,
    Password,
    Scores,
    Language,
    Help(u8),
    About,
}

impl Command {
    pub(crate) fn label(self, l: Langue) -> &'static str {
        use Command::*;
        match self {
            New => l.texte(Texte::NouvellePartie),
            Open => l.texte(Texte::OuvrirPartie),
            Save => l.texte(Texte::EnregistrerPartie),
            Pause => l.texte(Texte::PauseMenu),
            Replay => l.texte(Texte::DernierEssai),
            Quit => l.texte(Texte::Quitter),
            Step => l.texte(Texte::PasMenu),
            Sound => l.texte(Texte::SonMenu),
            Graphics => l.texte(Texte::Graphismes),
            Easy => l.texte(Texte::FacileMenu),
            Floors => l.texte(Texte::RejouerEtage),
            Editor => l.texte(Texte::EditerEtage),
            Password => l.texte(Texte::MotDePasseMenu),
            Scores => l.texte(Texte::Classement),
            Language => l.texte(Texte::LangueMenu),
            About => l.texte(Texte::APropos),
            Help(17) => l.texte(Texte::Regles),
            Help(1) => l.texte(Texte::Index),
            Help(2) => l.texte(Texte::Clavier),
            Help(4) => l.texte(Texte::Commandes),
            Help(3) => l.texte(Texte::Emploi),
            Help(_) => l.texte(Texte::UtiliserAide),
        }
    }
    pub(super) fn mnemonic(self, l: Langue) -> char {
        use Command::*;
        let (french, german, english) = match self {
            New => ('n', 'n', 'n'),
            Open => ('o', 'l', 'l'),
            Save => ('e', 's', 's'),
            Pause => ('p', 'p', 'p'),
            Replay => ('v', 'v', 'w'),
            Quit => ('q', 'b', 'q'),
            Step => ('p', 'e', 's'),
            Sound => ('s', 't', 's'),
            Graphics => ('g', 'g', 'g'),
            Easy => ('f', 'm', 'e'),
            Floors => ('c', 'b', 'r'),
            Editor => ('d', 'd', 'f'),
            Password => ('m', 'k', 'c'),
            Scores => ('s', 'c', 'h'),
            Language => ('l', 's', 'l'),
            Help(17) => ('s', 's', 'g'),
            Help(1) => ('i', 'i', 'i'),
            Help(2) => ('c', 't', 'k'),
            Help(4) => ('c', 'b', 'c'),
            Help(3) => ('m', 'v', 'h'),
            Help(_) => ('u', 'h', 'u'),
            About => ('a', 'r', 'a'),
        };
        match l {
            Langue::Francais => french,
            Langue::Deutsch => german,
            Langue::English => english,
            _ => self.label(l).chars().find(char::is_ascii_alphabetic).map_or(english, |c| c.to_ascii_lowercase()),
        }
    }
    pub(crate) fn shortcut(self) -> &'static str {
        use Command::*;
        match self {
            New => "F2",
            Open => "Ctrl+O",
            Save => "Ctrl+S",
            Pause => "F3",
            Replay => "V",
            Quit => "Alt+F4",
            Step => "F5",
            Sound => "M",
            Graphics => "G",
            Floors => "F7",
            Editor => "E",
            Scores => "F11",
            About => "F12",
            _ => "",
        }
    }
}

const GAME: &[Command] = &[
    Command::New,
    Command::Open,
    Command::Save,
    Command::Pause,
    Command::Replay,
    Command::Quit,
];

const OPTIONS: &[Command] = &[
    Command::Step,
    Command::Sound,
    Command::Graphics,
    Command::Easy,
    Command::Floors,
    Command::Editor,
    Command::Password,
    Command::Scores,
    Command::Language,
];

pub(crate) fn graphics_menu_y() -> i32 {
    let row = OPTIONS.iter().position(|c| *c == Command::Graphics).unwrap();
    BAR_Y + 2 + 18 * px::pos(row) + 8
}

const WINHELP: &[Command] = &[
    Command::Help(17),
    Command::Help(1),
    Command::Help(2),
    Command::Help(4),
    Command::Help(3),
    Command::Help(0),
    Command::About,
];

pub(crate) fn menu(l: Langue, n: usize) -> &'static [Command] {
    match n {
        0 => GAME,
        1 => OPTIONS,
        _ if l == Langue::Francais => &[Command::About],
        _ => WINHELP,
    }
}

pub(crate) fn menu_name(l: Langue, n: usize) -> &'static str {
    match n {
        0 => l.texte(Texte::JeuMenu),
        1 => l.texte(Texte::OptionsMenu),
        _ => l.texte(Texte::InfoMenu),
    }
}

pub(super) const MENU_X: [i32; 3] = [4, 66, 156];
pub(super) const POP_W: u32 = 251;

/// Utiliser les initiales de la barre visible. Pour les écritures sans
/// initiale latine, les raccourcis G, O et H restent accessibles.
pub(crate) fn menu_for_key(l: Langue, k: Keycode) -> Option<usize> {
    let name = k.name();
    let [key] = name.as_bytes() else { return None };
    (0..3).find(|&index| {
        let first = menu_name(l, index).as_bytes()[0];
        let shortcut = if first.is_ascii_alphabetic() { first } else { b"GOH"[index] };
        key.eq_ignore_ascii_case(&shortcut)
    })
}
