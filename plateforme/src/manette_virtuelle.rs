//! Manette virtuelle de SDL : un contrôle sans fenêtre vérifie avec elle, sans matériel,
//! que le jeu ouvre les manettes et suit leurs boutons et leur stick.
use sdl3::sys;
use std::ptr::NonNull;

/// Manette au format courant (quatre boutons, croix, Start, Select, gâchettes, deux sticks),
/// branchée tant que la valeur vit. Ses boutons portent les numéros de `SDL_GamepadButton`.
pub struct ManetteVirtuelle {
    id: sys::joystick::SDL_JoystickID,
    joystick: NonNull<sys::joystick::SDL_Joystick>,
}

impl ManetteVirtuelle {
    /// Branche la manette. Le sous-système des manettes de SDL doit être ouvert.
    pub fn brancher() -> Result<Self, String> {
        let erreur = || sdl3::get_error().to_string();
        let desc = sys::joystick::SDL_VirtualJoystickDesc {
            r#type: sys::joystick::SDL_JOYSTICK_TYPE_GAMEPAD.0 as u16,
            naxes: sys::gamepad::SDL_GAMEPAD_AXIS_COUNT.0 as u16,
            nbuttons: sys::gamepad::SDL_GAMEPAD_BUTTON_COUNT.0 as u16,
            name: c"Banana : manette virtuelle".as_ptr(),
            ..Default::default()
        };
        // SAFETY: la description est initialisée par SDL_INIT_INTERFACE (Default) et vit
        // pendant l’appel ; SDL en recopie le nom.
        let id = unsafe { sys::joystick::SDL_AttachVirtualJoystick(&desc) };
        if id.0 == 0 {
            return Err(erreur());
        }
        // SAFETY: `id` vient d’être attaché.
        match NonNull::new(unsafe { sys::joystick::SDL_OpenJoystick(id) }) {
            Some(joystick) => Ok(Self { id, joystick }),
            None => {
                let message = erreur();
                // SAFETY: détache la manette attachée ci-dessus, jamais ouverte.
                unsafe { sys::joystick::SDL_DetachVirtualJoystick(id) };
                Err(message)
            }
        }
    }
    /// Numéro de la manette dans les événements de SDL.
    pub fn id(&self) -> u32 {
        self.id.0
    }
    /// Appuie sur le bouton `bouton` de `SDL_GamepadButton`, ou le relâche, puis laisse SDL
    /// en tirer les événements.
    pub fn bouton(&self, bouton: i32, appuye: bool) -> Result<(), String> {
        // SAFETY: `joystick` reste ouvert tant que `self` vit.
        let ok = unsafe { sys::joystick::SDL_SetJoystickVirtualButton(self.joystick.as_ptr(), bouton, appuye) };
        // SAFETY: met à jour les manettes depuis le fil principal, comme la boucle d’événements.
        unsafe { sys::joystick::SDL_UpdateJoysticks() };
        if ok { Ok(()) } else { Err(sdl3::get_error().to_string()) }
    }
    /// Place l’axe `axe` de `SDL_GamepadAxis` à `valeur`.
    pub fn axe(&self, axe: i32, valeur: i16) -> Result<(), String> {
        // SAFETY: comme `bouton`.
        let ok = unsafe { sys::joystick::SDL_SetJoystickVirtualAxis(self.joystick.as_ptr(), axe, valeur) };
        // SAFETY: comme `bouton`.
        unsafe { sys::joystick::SDL_UpdateJoysticks() };
        if ok { Ok(()) } else { Err(sdl3::get_error().to_string()) }
    }
}

impl Drop for ManetteVirtuelle {
    fn drop(&mut self) {
        // SAFETY: ferme la manette ouverte par `brancher`, puis la débranche.
        unsafe {
            sys::joystick::SDL_CloseJoystick(self.joystick.as_ptr());
            sys::joystick::SDL_DetachVirtualJoystick(self.id);
        }
    }
}
