//! Clavier et souris dans les menus et les dialogues.
use crate::px;
use super::*;

impl Session {
    pub fn modal_text(&mut self, text: &str) {
        if let Some(Dialog::Form(f)) = &mut self.ui.dialog {
            f.edit(text, false, false);
        }
    }
    pub fn selected_name(&self) -> Option<String> {
        let Dialog::Form(f) = self.ui.dialog.as_ref()? else {
            return None;
        };
        if f.field != 0 || f.kind == FormKind::Password {
            return None;
        }
        let (a, b) = f.range();
        (a < b).then(|| f.values[0].chars().skip(a).take(b - a).collect())
    }
    pub fn tab_focus(&mut self, back: bool) {
        if self.waiting_write() { return; }
        if let Some(Dialog::Form(f)) = &mut self.ui.dialog {
            f.set_field((f.field + if back { 3 } else { 1 }) % 4);
            self.ui.button = f.field.saturating_sub(2);
        } else {
            let count = self.buttons().len();
            self.ui.button = (self.ui.button + if back { count - 1 } else { 1 }) % count;
        }
    }
    pub fn select_text(&mut self) {
        if let Some(Dialog::Form(f)) = &mut self.ui.dialog
            && f.field < 2 {
            f.anchor = Some(0);
            f.cursor[f.field] = f.values[f.field].chars().count();
        }
    }
    pub fn move_text(&mut self, k: Keycode, extend: bool) -> bool {
        if let Some(Dialog::Form(f)) = &mut self.ui.dialog
            && f.field < 2 {
            f.move_cursor(k, extend);
            return true;
        }
        false
    }
    fn activate_button(&mut self, index: usize, a: Option<&Sounds>) {
        if self.waiting_write() { return; }
        let Some(d) = self.ui.dialog.take() else {
            return;
        };
        self.ui.pressed = None;
        match d {
            Dialog::Confirm(next) => match index {
                0 => self.save_profile(Some(next)),
                1 => self.perform(next, a),
                _ => {}
            },
            Dialog::Form(f) if index == 0 => self.submit(f, a),
            Dialog::Levels(n) if index == 0 => self.load(n, a),
            _ => {}
        }
    }
    pub(super) fn buttons(&self) -> &'static [u8] {
        match self.ui.dialog {
            Some(Dialog::Saving(_) | Dialog::Closing) => &[],
            Some(Dialog::Confirm(..)) => &[6, 7, 2],
            Some(Dialog::Form(_) | Dialog::Levels(_)) => &[1, 2],
            _ => &[1],
        }
    }
    pub fn open_menu(&mut self, n: usize) {
        if self.ui.dialog.is_none() {
            self.options = None;
            self.help = false;
            self.ui.menu = Some((n, 0));
            self.halt();
        }
    }
    fn select_name(f: &mut Form, d: i64) -> bool {
        if f.names.is_empty() {
            return false;
        }
        let n = f.names.len() as i64;
        let i =
            (f.pick.map_or(if d > 0 { -1 } else { 0 }, |i| i as i64) + d).rem_euclid(n) as usize;
        let cursor = f.names[i].chars().count();
        let name_changed = f.values[0] != f.names[i];
        let changed = name_changed || f.cursor[0] != cursor || f.error.is_some()
            || f.anchor.is_some_and(|a| a != f.cursor[0]);
        f.pick = Some(i);
        if name_changed { f.values[0].clone_from(&f.names[i]); }
        f.cursor[0] = cursor;
        f.anchor = None;
        f.error = None;
        changed
    }
    pub fn ui_key(&mut self, k: Keycode, a: Option<&Sounds>) -> bool {
        if self.waiting_write() { return true; }
        if self.ui.dialog.is_some() {
            let count = self.buttons().len();
            match (&mut self.ui.dialog, k) {
                (_, Keycode::Escape) => {
                    self.ui.dialog = None;
                    self.ui.pressed = None;
                }
                (_, Keycode::Tab) => self.tab_focus(false),
                (Some(Dialog::Form(f)), Keycode::Backspace) => {
                    f.edit("", true, false);
                }
                (Some(Dialog::Form(f)), Keycode::Delete) => f.edit("", false, true),
                (
                    Some(Dialog::Form(f)),
                    Keycode::Left | Keycode::Right | Keycode::Home | Keycode::End,
                ) if f.field < 2 => f.move_cursor(k, false),
                (Some(Dialog::Form(f)), Keycode::Down | Keycode::Up)
                    if f.kind == FormKind::Open && f.field == 0 =>
                {
                    Self::select_name(f, if k == Keycode::Down { 1 } else { -1 });
                }
                (
                    Some(Dialog::Levels(n)),
                    Keycode::Up
                    | Keycode::Down
                    | Keycode::PageUp
                    | Keycode::PageDown
                    | Keycode::Home
                    | Keycode::End,
                ) => {
                    let step = match k {
                        Keycode::Up => -1,
                        Keycode::Down => 1,
                        Keycode::PageUp => -7,
                        Keycode::PageDown => 7,
                        Keycode::Home => -50,
                        _ => 50,
                    };
                    *n = (i32::from(*n) + step).clamp(1, i32::from(self.profile.progress.reached)) as u8;
                    self.ui.level_first = self.ui.level_first.clamp(n.saturating_sub(6).max(1), *n);
                }
                (_, Keycode::Left | Keycode::Right) => {
                    self.ui.button =
                        (self.ui.button + if k == Keycode::Left { count - 1 } else { 1 }) % count;
                    if let Some(Dialog::Form(f)) = &mut self.ui.dialog {
                        f.set_field(2 + self.ui.button);
                    }
                }
                (Some(Dialog::Form(f)), Keycode::Space) if f.field < 2 => {}
                (_, Keycode::Return | Keycode::KpEnter | Keycode::Space) => {
                    self.activate_button(self.ui.button, a)
                }
                (Some(Dialog::Confirm(..)), Keycode::Y | Keycode::O | Keycode::J) => {
                    self.activate_button(0, a)
                }
                (Some(Dialog::Confirm(..)), Keycode::N) => self.activate_button(1, a),
                _ => {}
            }
            return true;
        }
        if let Some((m, row)) = self.ui.menu {
            let items = menu(self.language(), m);
            match k {
                Keycode::Escape | Keycode::F10 => self.ui.menu = None,
                Keycode::Left | Keycode::Right => {
                    self.open_menu((m + if k == Keycode::Left { 2 } else { 1 }) % 3)
                }
                Keycode::Down | Keycode::Up => {
                    self.ui.menu = Some((
                        m,
                        (row + if k == Keycode::Down {
                            1
                        } else {
                            items.len() - 1
                        }) % items.len(),
                    ))
                }
                Keycode::Return | Keycode::KpEnter | Keycode::Space => self.command(items[row], a),
                _ => {
                    let key = k.name().to_ascii_lowercase();
                    if key.len() == 1 {
                        let letter = char::from(key.as_bytes()[0]);
                        let l = self.language();
                        let mut matches = (1..=items.len())
                            .map(|n| (row + n) % items.len())
                            .filter(|&i| {
                                items[i].mnemonic(l) == letter && self.command_enabled(items[i])
                            });
                        if let Some(i) = matches.next() {
                            if matches.next().is_some() {
                                self.ui.menu = Some((m, i));
                            } else {
                                self.command(items[i], a);
                            }
                        }
                    }
                }
            }
            return true;
        }
        if k == Keycode::F10 {
            self.open_menu(0);
            true
        } else {
            false
        }
    }
    fn level_at(&self, x: i32, cy: i32) -> Option<u8> {
        if !RectSpec(126, 125, 280, 119).contains(x, cy) {
            return None;
        }
        let level = self.ui.level_first + ((cy - 125) / 17) as u8;
        (level <= self.profile.progress.reached).then_some(level)
    }
    pub fn window_down(&mut self, x: i32, y: i32, a: Option<&Sounds>) {
        if !(0..px::at(W)).contains(&x) || !(0..px::at(crate::screen::H + BAR)).contains(&y) { return; }
        let cy = y - BAR_Y;
        if self.ui.dialog.is_some() {
            let count = self.buttons().len();
            if let Some(i) = (0..count).find(|&i| box_rect(i, count).contains(x, cy)) {
                self.ui.button = i;
                if let Some(Dialog::Form(f)) = &mut self.ui.dialog {
                    f.set_field(2+i);
                }
                self.ui.pressed = Some(i);
                return;
            }
            if matches!(self.ui.dialog, Some(Dialog::Levels(_)))
                && let Some(level) = self.level_at(x, cy) {
                self.ui.dialog = Some(Dialog::Levels(level));
            }
            if let Some(Dialog::Form(f)) = &mut self.ui.dialog {
                for i in 0..2 {
                    if RectSpec(130, 131 + px::pos(i) * 47, 275, 22).contains(x, cy) {
                        f.set_field(i);
                        let value = f.display_value(i);
                        f.cursor[i] = crate::police::caret(&value, x - f.text_left(&value, i));
                        self.ui.button = 0;
                    }
                }
                if f.kind == FormKind::Open && RectSpec(407, 131, 29, 22).contains(x, cy) {
                    f.set_field(0);
                    self.ui.button = 0;
                    Self::select_name(f, 1);
                }
            }
            return;
        }
        if (0..BAR_Y).contains(&y) {
            if let Some(i) = MENU_X
                .iter()
                .enumerate()
                .find(|(i, left)| x >= **left && x < if *i == 2 { 225 } else { MENU_X[i + 1] })
                .map(|(i, _)| i)
            {
                if self.ui.menu.is_some_and(|(m, _)| m == i) {
                    self.ui.menu = None;
                } else {
                    self.open_menu(i);
                }
            } else {
                self.ui.menu = None;
            }
            return;
        }
        if let Some((m, _)) = self.ui.menu.take() {
            if x >= MENU_X[m] && x < MENU_X[m] + px::at(POP_W) && cy >= 2
                && let Some(&cmd) = menu(self.language(), m).get(((cy - 2) / 18) as usize) {
                self.command(cmd, a);
            }
            return;
        }
        if self.help || self.options.is_some() {
            self.click(x, cy, a);
            return;
        }
        if let Some(col) = Self::hud_column(x, cy) {
            let enabled = match col {
                1 => self.game.level > 1,
                2 => self.page == Page::Game && self.game.level < self.profile.progress.reached,
                _ => true,
            };
            if enabled {
                self.ui.hud_pressed = Some(col);
            }
            return;
        }
        self.click(x, cy, a);
    }
    fn hud_column(x: i32, y: i32) -> Option<usize> {
        if !(12..42).contains(&y) {
            return None;
        }
        match x {
            219..249 => Some(1),
            253..283 => Some(0),
            287..317 => Some(2),
            _ => None,
        }
    }
    pub fn window_up(&mut self, x: i32, y: i32, a: Option<&Sounds>) {
        if let Some(col) = self.ui.hud_pressed.take() {
            let cy = y - BAR_Y;
            if Self::hud_column(x, cy) == Some(col) {
                self.click(x, cy, a);
            }
            return;
        }
        if let Some(i) = self.ui.pressed.take()
            && box_rect(i, self.buttons().len()).contains(x, y - BAR_Y) {
            self.activate_button(i, a);
        }
    }
    pub fn double_click(&mut self, x: i32, y: i32, a: Option<&Sounds>) {
        if matches!(self.ui.dialog, Some(Dialog::Levels(_)))
            && self.level_at(x, y - BAR_Y).is_some()
        {
            self.activate_button(0, a);
        }
    }
    pub fn roll(&mut self, y: f32) -> bool {
        if !y.is_finite() || y == 0.0 { return false; }
        if !matches!(&self.ui.dialog, Some(Dialog::Levels(_)))
            && !matches!(&self.ui.dialog, Some(Dialog::Form(f)) if f.kind == FormKind::Open && f.field == 0)
        {
            self.ui.wheel_remainder = 0.0;
            return false;
        }
        let total = self.ui.wheel_remainder + y;
        self.ui.wheel_remainder = total.fract();
        let steps = i64::from(total as i32);
        if steps == 0 { return false; }
        if let Some(Dialog::Levels(n)) = &mut self.ui.dialog {
            let level = (i64::from(*n) - steps).clamp(1, i64::from(self.profile.progress.reached)) as u8;
            if level == *n { return false; }
            *n = level;
            self.ui.level_first = self.ui.level_first.clamp(n.saturating_sub(6).max(1), *n);
            true
        } else if let Some(Dialog::Form(f)) = &mut self.ui.dialog {
            Self::select_name(f, -steps)
        } else {
            false
        }
    }
    pub fn about_tick(&mut self, dt: Duration) {
        if let Some(Dialog::About {
            eyes,
            previous,
            elapsed,
        }) = &mut self.ui.dialog
        {
            *elapsed += dt;
            while *elapsed >= crate::PULSE {
                self.dispatch_hook.notify(
                    || "about",
                    "about_tick",
                    crate::dispatch::Message::Timer,
                );
                *elapsed -= crate::PULSE;
                *previous = *eyes;
                *eyes = self.game.next_button_blink(*eyes);
                self.rejeux.decale = true;
            }
        }
    }
    pub fn wants_text(&self) -> bool {
        matches!(&self.ui.dialog, Some(Dialog::Form(f)) if f.field < 2)
    }
    pub fn pointer_over_menu(&mut self, x: i32, y: i32) {
        if let Some((m, _)) = self.ui.menu {
            if (0..BAR_Y).contains(&y) {
                if let Some(i) = (0..3).find(|&i| x >= MENU_X[i] && x < *MENU_X.get(i + 1).unwrap_or(&225))
                    && m != i {
                    self.open_menu(i);
                }
            } else if x >= MENU_X[m] && x < MENU_X[m] + px::at(POP_W) && y >= BAR_Y + 2 {
                let row = ((y - BAR_Y - 2) / 18) as usize;
                if row < menu(self.language(), m).len() {
                    self.ui.menu = Some((m, row));
                }
            }
        }
    }
}
