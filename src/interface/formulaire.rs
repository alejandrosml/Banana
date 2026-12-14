//! Champs de saisie des dialogues : nom et mot de passe, curseur, sélection et accents.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormKind {
    Create,
    Open,
    Password,
}

#[derive(Debug)]
pub struct Form {
    pub(super) kind: FormKind,
    pub(super) values: [String; 2],
    pub(super) field: usize,
    pub(super) cursor: [usize; 2],
    pub(super) anchor: Option<usize>,
    pub(super) error: Option<Failure>,
    pub(super) names: Vec<String>,
    pub(super) pick: Option<usize>,
    pub(super) follow: Option<Next>,
}

impl Form {
    pub(super) fn display_value(&self, i: usize) -> String {
        if self.kind == FormKind::Password || i == 1 { "•".repeat(self.values[i].chars().count()) }
        else { self.values[i].clone() }
    }
    pub(super) fn text_left(&self, value: &str, field: usize) -> i32 {
        // La fin d'un nom de 24 caractères larges reste visible au curseur.
        136 - (crate::police::prefix(value,self.cursor[field]) - 261).max(0)
    }
    pub(super) fn set_field(&mut self, field: usize) {
        self.field = field;
        self.anchor = None;
    }
    pub(super) fn range(&self) -> (usize, usize) {
        let end = self.cursor[self.field];
        let begin = self.anchor.unwrap_or(end);
        (begin.min(end), begin.max(end))
    }
    pub(super) fn edit(&mut self, text: &str, backspace: bool, delete: bool) {
        if self.field >= 2 {
            return;
        }
        let (mut a, mut b) = self.range();
        let mut chars: Vec<_> = self.values[self.field].chars().collect();
        if a == b && backspace {
            a = a.saturating_sub(1);
        } else if a == b && delete {
            b = (b + 1).min(chars.len());
        }
        chars.drain(a..b);
        let mut cursor = a;
        let mut accepted = false;
        for ch in text.chars() {
            if let Some(i) = cursor.checked_sub(1)
                && let Some(composed) = legacy::compose_accent(chars[i], ch) {
                chars[i] = composed;
                accepted = true;
                continue;
            }
            if !ch.is_control() && legacy::encode(&ch.to_string()).is_some() {
                if chars.len() == 24 {
                    break;
                }
                chars.insert(cursor, ch);
                cursor += 1;
                accepted = true;
            }
        }
        if !text.is_empty() && !accepted {
            return;
        }
        self.values[self.field] = chars.into_iter().collect();
        self.cursor[self.field] = cursor;
        self.anchor = None;
        self.error = None;
    }
    pub(super) fn move_cursor(&mut self, k: Keycode, extend: bool) {
        if self.field >= 2 {
            return;
        }
        let old = self.cursor[self.field];
        let len = self.values[self.field].chars().count();
        let (a, b) = self.range();
        if extend {
            self.anchor.get_or_insert(old);
        } else {
            self.anchor = None;
        }
        self.cursor[self.field] = match k {
            Keycode::Left if !extend && a < b => a,
            Keycode::Right if !extend && a < b => b,
            Keycode::Left => old.saturating_sub(1),
            Keycode::Right => (old + 1).min(len),
            Keycode::Home => 0,
            _ => len,
        };
    }
}
