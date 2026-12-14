//! Conversions des positions et des tailles de l’écran. L’écran logique mesure 536 × 412
//! pixels, une fenêtre quelques milliers au plus, et les listes affichées quelques dizaines
//! d’éléments : ces nombres tiennent sans perte dans chacun des types que demande SDL, `i32`
//! pour les positions, `u32` pour les tailles et `f32` pour le dessin flottant. Le dessin et
//! la saisie passent par ces fonctions plutôt que de convertir avec `as` à chaque usage.
#![allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap, clippy::cast_precision_loss, clippy::cast_sign_loss)]

/// Rang ou nombre d’éléments, comme position.
pub const fn pos(n: usize) -> i32 {
    n as i32
}
/// Rang ou nombre d’éléments, comme taille.
pub const fn size(n: usize) -> u32 {
    n as u32
}
/// Taille, comme position.
pub const fn at(v: u32) -> i32 {
    v as i32
}
/// Position positive, comme taille.
pub const fn len(v: i32) -> u32 {
    debug_assert!(v >= 0);
    v as u32
}
/// Position, pour le dessin flottant.
pub const fn f(v: i32) -> f32 {
    v as f32
}
/// Taille, pour le dessin flottant.
pub const fn fs(v: u32) -> f32 {
    v as f32
}
