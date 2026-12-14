//! Manettes : toute manette que SDL 3 reconnaît pilote le jeu sans réglage. Chaque bouton
//! vaut une touche du clavier, si bien que menus, dialogues et partie réagissent à la
//! manette exactement comme au clavier.
use banana_fr::Direction;
use sdl3::gamepad::{Axis, Button, Gamepad};
use sdl3::joystick::JoystickId;
use sdl3::keyboard::Keycode;

/// Où arrive l’appui : un menu, un dialogue, l’aide ou un panneau ouvert, sinon la page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Contexte {
    /// Menu, dialogue, aide, options ou éditeur : la manette y navigue comme le clavier.
    Superpose,
    /// Partie en cours, en pause ou terminée.
    Partie,
    /// Écran titre ou fin du jeu.
    Accueil,
    /// Éditeur d’étages.
    Editeur,
    /// Essai d’un étage de l’éditeur : comme une partie, Select ramenant à l’éditeur.
    Essai,
}

/// Touche équivalente à un bouton. Les boutons sont désignés par leur place, comme SDL :
/// « bas » est A sur une manette Xbox, croix sur une manette PlayStation.
pub fn touche(button: Button, contexte: Contexte) -> Option<Keycode> {
    use Contexte::*;
    Some(match (button, contexte) {
        (Button::DPadUp, _) => Keycode::Up,
        (Button::DPadDown, _) => Keycode::Down,
        (Button::DPadLeft, _) => Keycode::Left,
        (Button::DPadRight, _) => Keycode::Right,
        // A : valider, comme Entrée ; dans l’éditeur, poser la pièce choisie.
        (Button::South, _) => Keycode::Return,
        // Éditeur : B quitte, X efface, Y essaie l’étage, Start le fait vérifier.
        (Button::East, Editeur) => Keycode::Escape,
        (Button::West, Editeur) => Keycode::Delete,
        (Button::North, Editeur) => Keycode::T,
        (Button::Start, Editeur) => Keycode::V,
        // B : revenir en arrière dans un menu ; en partie, arrêter Berti comme X.
        (Button::East, Superpose) => Keycode::Escape,
        (Button::East | Button::West, Partie | Essai) => Keycode::Space,
        // Y : recommencer l’étage.
        (Button::North, Partie | Essai) => Keycode::R,
        // Start : pause en partie, nouvelle partie à l’accueil.
        (Button::Start, Partie | Essai) => Keycode::P,
        (Button::Start, Accueil) => Keycode::Return,
        // Select : l’aide, qui liste aussi les boutons ; pendant un essai, retour à l’éditeur.
        (Button::Back, Essai) => Keycode::E,
        (Button::Back, _) => Keycode::F1,
        // Gâchettes hautes : étage débloqué précédent ou suivant.
        (Button::LeftShoulder, _) => Keycode::PageUp,
        (Button::RightShoulder, _) => Keycode::PageDown,
        _ => return None,
    })
}

/// Touche d’une direction.
pub fn fleche(direction: Direction) -> Keycode {
    match direction {
        Direction::Left => Keycode::Left,
        Direction::Right => Keycode::Right,
        Direction::Up => Keycode::Up,
        Direction::Down => Keycode::Down,
    }
}

/// Le stick gauche franchit la moitié de sa course : il compte comme une flèche.
const APPUI: i32 = 16_384;
/// Il revient sous le quart de sa course sur les deux axes : la flèche est relâchée. L’écart
/// entre les deux seuils évite qu’un stick tenu près du seuil répète la flèche.
const RELACHE: i32 = 8_192;

#[derive(Clone, Copy, Default)]
struct Stick {
    x: i16,
    y: i16,
    tenu: Option<Direction>,
}

/// Position du stick gauche de chaque manette branchée.
#[derive(Default)]
pub struct Sticks(Vec<(JoystickId, Stick)>);

impl Sticks {
    /// Un axe a bougé : renvoie la direction où le stick vient d’entrer, s’il y en a une.
    pub fn bouge(&mut self, manette: JoystickId, axe: Axis, valeur: i16) -> Option<Direction> {
        if !matches!(axe, Axis::LeftX | Axis::LeftY) {
            return None;
        }
        let rang = match self.0.iter().position(|(id, _)| *id == manette) {
            Some(rang) => rang,
            None => {
                self.0.push((manette, Stick::default()));
                self.0.len() - 1
            }
        };
        let stick = &mut self.0[rang].1;
        if axe == Axis::LeftX { stick.x = valeur } else { stick.y = valeur }
        let (x, y) = (i32::from(stick.x), i32::from(stick.y));
        let direction = if x.abs() >= y.abs() {
            (x.abs() >= APPUI).then_some(if x < 0 { Direction::Left } else { Direction::Right })
        } else {
            (y.abs() >= APPUI).then_some(if y < 0 { Direction::Up } else { Direction::Down })
        };
        match direction {
            Some(d) if stick.tenu != Some(d) => {
                stick.tenu = Some(d);
                Some(d)
            }
            Some(_) => None,
            None => {
                if x.abs() < RELACHE && y.abs() < RELACHE {
                    stick.tenu = None;
                }
                None
            }
        }
    }
    /// La manette est débranchée : son stick est oublié.
    pub fn oublie(&mut self, manette: JoystickId) {
        self.0.retain(|(id, _)| *id != manette);
    }
}

/// Manettes ouvertes : SDL n’envoie les boutons que des manettes ouvertes.
pub struct Manettes {
    systeme: sdl3::GamepadSubsystem,
    ouvertes: Vec<Gamepad>,
}

impl Manettes {
    /// Ouvre le sous-système des manettes et celles déjà branchées. `None` si SDL ne le
    /// fournit pas : le jeu se joue alors au clavier et à la souris, comme avant.
    pub fn ouvrir(sdl: &sdl3::Sdl) -> Option<Self> {
        let systeme = sdl.gamepad().ok()?;
        let mut manettes = Self { systeme, ouvertes: Vec::new() };
        for id in manettes.systeme.gamepads().unwrap_or_default() {
            manettes.brancher(id);
        }
        Some(manettes)
    }
    pub fn brancher(&mut self, id: JoystickId) {
        if self.ouvertes.iter().any(|m| m.id().ok() == Some(id)) {
            return;
        }
        match self.systeme.open(id) {
            Ok(manette) => {
                crate::journal::note(format!("Manette branchée : {}", manette.name().unwrap_or_default()));
                self.ouvertes.push(manette);
            }
            Err(e) => crate::journal::note(format!("Manette inutilisable : {e}")),
        }
    }
    pub fn debrancher(&mut self, id: JoystickId) {
        self.ouvertes.retain(|m| m.id().ok() != Some(id));
    }
    /// Manettes ouvertes.
    pub fn nombre(&self) -> usize {
        self.ouvertes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_bouton_vaut_la_touche_de_son_role() {
        use Contexte::*;
        for contexte in [Superpose, Partie, Accueil, Editeur, Essai] {
            assert_eq!(touche(Button::DPadLeft, contexte), Some(Keycode::Left));
            assert_eq!(touche(Button::South, contexte), Some(Keycode::Return));
            assert_eq!(touche(Button::Back, contexte), Some(if contexte == Essai { Keycode::E } else { Keycode::F1 }));
            assert_eq!(touche(Button::Guide, contexte), None);
        }
        for bouton in [Button::East, Button::West, Button::North, Button::Start] {
            assert_eq!(touche(bouton, Essai), touche(bouton, Partie));
        }
        assert_eq!(touche(Button::East, Superpose), Some(Keycode::Escape));
        assert_eq!(touche(Button::East, Partie), Some(Keycode::Space));
        assert_eq!(touche(Button::West, Partie), Some(Keycode::Space));
        // À l’accueil, B ne demande pas à quitter comme le ferait Échap.
        assert_eq!(touche(Button::East, Accueil), None);
        assert_eq!(touche(Button::North, Partie), Some(Keycode::R));
        assert_eq!(touche(Button::North, Accueil), None);
        assert_eq!(touche(Button::Start, Partie), Some(Keycode::P));
        assert_eq!(touche(Button::Start, Accueil), Some(Keycode::Return));
        assert_eq!(touche(Button::Start, Superpose), None);
        assert_eq!(touche(Button::RightShoulder, Partie), Some(Keycode::PageDown));
        assert_eq!(touche(Button::East, Editeur), Some(Keycode::Escape));
        assert_eq!(touche(Button::West, Editeur), Some(Keycode::Delete));
        assert_eq!(touche(Button::North, Editeur), Some(Keycode::T));
        assert_eq!(touche(Button::Start, Editeur), Some(Keycode::V));
        assert_eq!(touche(Button::LeftShoulder, Editeur), Some(Keycode::PageUp));
    }

    #[test]
    fn le_stick_donne_une_fleche_par_entree_dans_une_direction() {
        let mut sticks = Sticks::default();
        let (a, b) = (JoystickId::new(1), JoystickId::new(2));
        assert_eq!(sticks.bouge(a, Axis::LeftX, 10_000), None);
        assert_eq!(sticks.bouge(a, Axis::LeftX, 20_000), Some(Direction::Right));
        // Tenu, puis légèrement relâché au-dessus du seuil bas : pas de répétition.
        assert_eq!(sticks.bouge(a, Axis::LeftX, 32_767), None);
        assert_eq!(sticks.bouge(a, Axis::LeftX, 12_000), None);
        assert_eq!(sticks.bouge(a, Axis::LeftX, 20_000), None);
        // Glissé vers le haut sans repasser par le centre : nouvelle direction.
        assert_eq!(sticks.bouge(a, Axis::LeftY, -30_000), Some(Direction::Up));
        // Une autre manette a son propre stick.
        assert_eq!(sticks.bouge(b, Axis::LeftY, 30_000), Some(Direction::Down));
        // Retour au centre, puis de nouveau en haut : la flèche revient.
        assert_eq!(sticks.bouge(a, Axis::LeftX, 0), None);
        assert_eq!(sticks.bouge(a, Axis::LeftY, 0), None);
        assert_eq!(sticks.bouge(a, Axis::LeftY, -30_000), Some(Direction::Up));
        // Le stick droit et les gâchettes ne dirigent pas Berti.
        assert_eq!(sticks.bouge(a, Axis::RightX, 30_000), None);
        assert_eq!(sticks.bouge(a, Axis::TriggerLeft, 30_000), None);
        sticks.oublie(a);
        assert_eq!(sticks.bouge(a, Axis::LeftY, -30_000), Some(Direction::Up));
        assert_eq!(fleche(Direction::Down), Keycode::Down);
    }
}
