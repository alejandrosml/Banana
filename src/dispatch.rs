//! Native counterpart of the optional ObjectWindows pre-dispatch callback, Code17:00f9.
use super::{Command, Dialog, Langue, Next, Page, Session, Sounds, WindowCanvas};
use crate::interface::BAR_Y;
use crate::manettes;
use sdl3::{
    event::{Event, WindowEvent},
    keyboard::{Keycode, Mod},
    mouse::MouseButton,
    VideoSubsystem,
};
use std::fmt;
use std::io::{self, Write};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

pub(super) enum Message<'a> {
    Sdl(&'a Event),
    Command(Command),
    Timer,
}

pub(super) struct Delivery<'a> {
    pub receiver: &'static str,
    pub method: &'static str,
    pub message: Message<'a>,
}

impl fmt::Display for Delivery<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.message {
            Message::Command(cmd) => write!(out, "Command({cmd:?})")?,
            Message::Timer => out.write_str("Timer")?,
            Message::Sdl(event) => match event {
                Event::KeyDown {
                    keycode: Some(k), ..
                } if self.receiver != "profile" => write!(out, "KeyDown({k:?})")?,
                // Do not write typed names, passwords, clipboard contents or file paths.
                Event::KeyDown { .. } => out.write_str("KeyDown")?,
                Event::TextInput { .. } => out.write_str("TextInput")?,
                Event::MouseButtonDown { x, y, .. } => write!(out, "MouseDown({x},{y})")?,
                Event::MouseButtonUp { x, y, .. } => write!(out, "MouseUp({x},{y})")?,
                Event::MouseMotion { x, y, .. } => write!(out, "MouseMotion({x},{y})")?,
                Event::MouseWheel { y, .. } => write!(out, "MouseWheel({y})")?,
                Event::Window { win_event, .. } => write!(out, "Window({win_event:?})")?,
                Event::Quit { .. } => out.write_str("Quit")?,
                Event::DropFile { .. } => out.write_str("DropFile")?,
                Event::GamepadButtonDown { button, .. } => write!(out, "GamepadDown({button:?})")?,
                Event::GamepadAxisMotion { axis, value, .. } => write!(out, "GamepadAxis({axis:?},{value})")?,
                Event::Unknown { type_, .. } => write!(out, "SDL({type_})")?,
                _ => out.write_str("SDL")?,
            },
        }
        write!(out, " -> {}.{}", self.receiver, self.method)
    }
}

/// Observateur des livraisons, pour les contrôles.
type Observer = Rc<dyn Fn(Delivery<'_>)>;

#[derive(Clone, Default)]
pub(super) struct DispatchHook(Option<Observer>);

impl DispatchHook {
    pub fn install(observer: impl Fn(Delivery<'_>) + 'static) -> Self {
        Self(Some(Rc::new(observer)))
    }

    pub fn notify(
        &self,
        receiver: impl FnOnce() -> &'static str,
        method: &'static str,
        message: Message<'_>,
    ) {
        if let Some(observer) = &self.0 {
            observer(Delivery {
                receiver: receiver(),
                method,
                message,
            });
        }
    }

    pub fn stderr() -> Self {
        Self::install(|delivery| {
            let _ = writeln!(io::stderr().lock(), "{delivery}");
        })
    }
}

impl Session {
    pub(super) fn observe(&self, message: Message<'_>, method: &'static str) {
        self.dispatch_hook
            .notify(|| self.receiver(), method, message);
    }

    fn receiver(&self) -> &'static str {
        match &self.ui.dialog {
            Some(Dialog::About { .. }) => "about",
            Some(Dialog::Confirm(_)) => "confirmation",
            Some(Dialog::Form(_) | Dialog::Saving(_)) => "profile",
            Some(Dialog::Closing) => "quit",
            Some(Dialog::Levels(_)) => "floors",
            Some(Dialog::Ranks(_)) => "scores",
            Some(Dialog::Error(_)) => "error",
            None if self.ui.menu.is_some() => "menu",
            None if self.options.is_some() => "language",
            None if self.help => "help",
            None => match self.page {
                Page::Title => "title",
                Page::Game => "game",
                Page::End => "ending",
            },
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum EventResult {
    Handled,
    Ignored,
    Exit,
}

impl Session {
    fn minimize(&mut self) {
        self.window.minimized = true;
        self.halt();
        self.window.icon_time = Duration::ZERO;
    }

    fn restore(&mut self) {
        self.window.minimized = false;
        self.window.icon_blink = false;
        self.window.icon_time = Duration::ZERO;
    }

    fn refresh_language(&mut self) {
        self.settings.system_language = Langue::du_systeme();
    }

    fn pause_on_focus_loss(&mut self) {
        self.paused = true;
        self.halt();
    }

    fn edit_clipboard(&mut self, k: Keycode, video: &VideoSubsystem) {
        match k {
            Keycode::A => self.select_text(),
            Keycode::V => {
                if let Ok(text) = video.clipboard().clipboard_text() {
                    self.modal_text(&text);
                }
            }
            _ => {
                if let Some(name) = self.selected_name()
                    && video.clipboard().set_clipboard_text(&name).is_ok() && k == Keycode::X {
                    self.modal_text("");
                }
            }
        }
    }

    pub(super) fn handle_event(
        &mut self,
        event: Event,
        canvas: &WindowCanvas,
        video: &VideoSubsystem,
        sounds: Option<&Sounds>,
    ) -> EventResult {
        // Use the very handler selected below. The observer cannot consume a message.
        macro_rules! route {
            ($method:ident($($arg:expr),* $(,)?)) => {{
                self.observe(Message::Sdl(&event), stringify!($method));
                self.$method($($arg),*)
            }};
        }
        match event {
            Event::Window {
                win_event: WindowEvent::Minimized,
                ..
            } => {
                route!(minimize());
            }
            Event::Window {
                win_event: WindowEvent::Restored | WindowEvent::Maximized,
                ..
            } => {
                route!(restore());
            }
            Event::Quit { .. }
            | Event::Window {
                win_event: WindowEvent::CloseRequested,
                ..
            } => {
                route!(request(Next::Quit, sounds));
            }
            Event::Window {
                win_event: WindowEvent::FocusGained,
                ..
            } => {
                route!(refresh_language());
            }
            // La crate expose ce signal SDL3 dans la variante Unknown.
            Event::Unknown { type_, .. }
                if type_ == sdl3::sys::events::SDL_EVENT_LOCALE_CHANGED.0 =>
            {
                route!(refresh_language());
            }
            Event::KeyDown {
                keycode: Some(Keycode::Q),
                keymod,
                repeat: false,
                ..
            } if keymod.intersects(Mod::LGUIMOD | Mod::RGUIMOD | Mod::LCTRLMOD | Mod::RCTRLMOD) => {
                route!(request(Next::Quit, sounds));
            }
            Event::KeyDown {
                keycode: Some(k),
                keymod,
                repeat: false,
                ..
            } if keymod.intersects(Mod::LALTMOD | Mod::RALTMOD) && k == Keycode::F4 => {
                route!(request(Next::Quit, sounds));
            }
            Event::KeyDown {
                keycode: Some(k),
                keymod,
                repeat: false,
                ..
            } if self.ui.dialog.is_none()
                && keymod.intersects(Mod::LALTMOD | Mod::RALTMOD)
                && let Some(group) = crate::interface::menu_for_key(self.language(), k) =>
            {
                route!(open_menu(group));
            }
            Event::KeyDown {
                keycode: Some(k),
                keymod,
                repeat: false,
                ..
            } if self.ui.dialog.is_none()
                && !self.editeur_visible()
                && keymod
                    .intersects(Mod::LGUIMOD | Mod::RGUIMOD | Mod::LCTRLMOD | Mod::RCTRLMOD)
                && matches!(k, Keycode::S | Keycode::O | Keycode::N) =>
            {
                route!(command(
                    match k {
                        Keycode::S => Command::Save,
                        Keycode::O => Command::Open,
                        _ => Command::New,
                    },
                    sounds,
                ));
            }
            Event::KeyDown {
                keycode: Some(k),
                keymod,
                ..
            } if self.wants_text()
                && keymod
                    .intersects(Mod::LGUIMOD | Mod::RGUIMOD | Mod::LCTRLMOD | Mod::RCTRLMOD)
                && matches!(k, Keycode::V | Keycode::A | Keycode::C | Keycode::X) =>
            {
                route!(edit_clipboard(k, video));
            }
            Event::KeyDown {
                keycode: Some(Keycode::Tab),
                keymod,
                ..
            } if (self.options.is_some() || self.ui.dialog.is_some()) && keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD) => {
                if self.ui.dialog.is_some() { route!(tab_focus(true)); } else { route!(focus_option(-1)); }
            }
            Event::KeyDown {
                keycode: Some(k),
                keymod,
                ..
            } if self.wants_text()
                && matches!(
                    k,
                    Keycode::Left | Keycode::Right | Keycode::Home | Keycode::End
                )
                && keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD) =>
            {
                route!(move_text(k, true));
            }
            Event::TextInput { ref text, .. } => {
                route!(modal_text(text));
            }
            // Éditeur d’étages : clic pour poser, clic droit pour effacer, bouton tenu pour peindre.
            Event::MouseButtonDown { mouse_btn: bouton @ (MouseButton::Left | MouseButton::Right), x, y, .. }
                if self.editeur_capte_souris() =>
            {
                match banana_sdl_platform::logical_point(canvas, x, y) {
                    Some((x, y)) if y >= BAR_Y => {
                        route!(editeur_appui(x, y - BAR_Y, bouton == MouseButton::Right));
                    }
                    Some((x, y)) if bouton == MouseButton::Left => {
                        route!(window_down(x, y, sounds));
                    }
                    _ => return EventResult::Ignored,
                }
            }
            Event::MouseMotion { x, y, .. } if self.editeur.as_ref().is_some_and(|e| e.trace.is_some()) => {
                let Some((x, y)) = banana_sdl_platform::logical_point(canvas, x, y) else {
                    return EventResult::Ignored;
                };
                if !route!(editeur_glisse(x, y - BAR_Y)) {
                    return EventResult::Ignored;
                }
            }
            Event::MouseButtonUp { .. } if self.editeur.as_ref().is_some_and(|e| e.trace.is_some()) => {
                route!(editeur_relache());
            }
            Event::MouseButtonUp {
                mouse_btn: MouseButton::Left,
                x,
                y,
                ..
            } => {
                if let Some((x, y)) = banana_sdl_platform::logical_point(canvas, x, y) {
                    route!(window_up(x, y, sounds));
                }
            }
            Event::MouseMotion { x, y, .. } if self.ui.menu.is_some() => {
                let previous = self.ui.menu;
                if let Some((x, y)) = banana_sdl_platform::logical_point(canvas, x, y) {
                    route!(pointer_over_menu(x, y));
                }
                if self.ui.menu == previous {
                    return EventResult::Ignored;
                }
            }
            Event::MouseWheel { y, .. } if self.ui.dialog.is_some() => {
                if !route!(roll(y)) {
                    return EventResult::Ignored;
                }
            }
            Event::DropFile { ref filename, .. } => {
                let path = PathBuf::from(filename);
                if path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("ini"))
                    && path.is_file()
                {
                    route!(request(Next::Ini(path), sounds));
                } else if self.ui.dialog.is_none() && crate::rejeu::est_un_rejeu(&path) {
                    route!(ouvrir_rejeu(&path, sounds));
                } else if self.ui.dialog.is_none() && crate::editeur::est_un_etage(&path) {
                    route!(ouvrir_etage(&path));
                } else {
                    return EventResult::Ignored;
                }
            }
            Event::KeyDown {
                keycode: Some(k),
                repeat,
                ..
            } if !repeat
                || (self.wants_text()
                    && matches!(
                        k,
                        Keycode::Backspace | Keycode::Delete | Keycode::Left | Keycode::Right
                    ))
                || ((self.settings.single || self.ui.dialog.is_some() || self.ui.menu.is_some() || self.options.is_some())
                    && matches!(
                        k,
                        Keycode::Left | Keycode::Right | Keycode::Up | Keycode::Down
                    )) =>
            {
                if !route!(key(k, sounds)) {
                    return EventResult::Exit;
                }
            }
            Event::MouseButtonDown {
                mouse_btn: MouseButton::Left,
                clicks,
                x,
                y,
                ..
            } => {
                if let Some((x, y)) = banana_sdl_platform::logical_point(canvas, x, y) {
                    route!(window_down(x, y, sounds));
                    if clicks >= 2 {
                        route!(double_click(x, y, sounds));
                    }
                }
            }
            Event::GamepadButtonDown { button, .. } => {
                let Some(k) = manettes::touche(button, self.contexte_manette()) else {
                    return EventResult::Ignored;
                };
                if !route!(key(k, sounds)) {
                    return EventResult::Exit;
                }
            }
            Event::GamepadAxisMotion { which, axis, value, .. } => {
                let Some(direction) = self.sticks.bouge(which, axis, value) else {
                    return EventResult::Ignored;
                };
                if !route!(key(manettes::fleche(direction), sounds)) {
                    return EventResult::Exit;
                }
            }
            Event::Window {
                win_event: WindowEvent::FocusLost,
                ..
            } if self.page == Page::Game => {
                route!(pause_on_focus_loss());
            }
            Event::Window {
                win_event:
                    WindowEvent::Exposed
                    | WindowEvent::Resized(..)
                    | WindowEvent::PixelSizeChanged(..)
                    | WindowEvent::Shown,
                ..
            } => self.observe(Message::Sdl(&event), "request_redraw"),
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn le_rappel_precede_la_commande_et_suit_les_impulsions_reelles() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut observed = Session::new(Langue::Francais);
        let mut plain = Session::new(Langue::Francais);
        observed.dispatch_hook = DispatchHook::install({
            let sink = Rc::clone(&log);
            move |delivery| sink.borrow_mut().push(delivery.to_string())
        });
        for game in [&mut observed, &mut plain] {
            game.game.set_seed(0);
            game.command(Command::About, None);
            game.update(super::super::PULSE * 2, None);
        }
        assert_eq!(
            *log.borrow(),
            [
                "Command(About) -> title.command",
                "Timer -> about.about_tick",
                "Timer -> about.about_tick",
            ]
        );
        assert_eq!(observed.game.cells, plain.game.cells);
        assert!(matches!(
            observed.ui.dialog,
            Some(Dialog::About { eyes: false, .. })
        ));
        assert!(matches!(
            plain.ui.dialog,
            Some(Dialog::About { eyes: false, .. })
        ));
        for _ in 0..32 {
            assert_eq!(
                observed.game.next_button_blink(false),
                plain.game.next_button_blink(false)
            );
        }
    }

    #[test]
    fn le_journal_ne_reproduit_pas_la_saisie_des_profils() {
        let text = Event::TextInput {
            timestamp: 0,
            window_id: 1,
            text: "Berti-secret".into(),
        };
        let key = Event::KeyDown {
            timestamp: 0,
            window_id: 1,
            keycode: Some(Keycode::B),
            scancode: None,
            keymod: Mod::NOMOD,
            repeat: false,
            which: 0,
            raw: 0,
        };
        for (event, expected) in [(text, "TextInput"), (key, "KeyDown")] {
            let item = Delivery {
                receiver: "profile",
                method: "edit",
                message: Message::Sdl(&event),
            };
            assert_eq!(item.to_string(), format!("{expected} -> profile.edit"));
        }
    }
}
