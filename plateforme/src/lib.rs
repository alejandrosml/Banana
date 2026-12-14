//! Safe operations for SDL3 APIs not exposed by the high-level Rust crate.
//!
//! Tout le code `unsafe` du jeu est ici : appels SDL sans équivalent sûr dans `sdl3` 0.23,
//! AppKit et Win32. Le crate principal l’interdit (`unsafe_code = "forbid"`).
#![deny(unsafe_op_in_unsafe_fn)]
use sdl3::{render::WindowCanvas, sys};
use std::ffi::CStr;
use std::ptr::NonNull;

/// L'animation continue ne peut suivre l'écran que si le renderer confirme
/// une présentation par rafraîchissement. Le pilote logiciel garde sa minuterie.
/// `interval` : rafraîchissements par image voulus. Direct3D en accepte plusieurs,
/// Metal un seul ; à défaut, un par image. Renvoie l'intervalle obtenu, 0 sans
/// synchronisation.
pub fn synchroniser_animation(canvas: &WindowCanvas, interval: i32) -> i32 {
    if canvas.renderer_name == "software" {
        return 0;
    }
    let accepted = [interval, 1].into_iter().find(|&wanted| {
        let mut got = 0;
        // Fenêtre et renderer vivants sur le thread SDL. SDL écrit un seul int.
        unsafe {
            sys::render::SDL_SetRenderVSync(canvas.raw(), wanted)
                && sys::render::SDL_GetRenderVSync(canvas.raw(), &mut got)
                && got == wanted
        }
    });
    #[cfg(target_os = "macos")]
    if accepted.is_some() && canvas.renderer_name == "metal" {
        unsafe extern "C" { fn banana_metal_double_buffer(layer: *mut std::ffi::c_void); }
        // SDL conserve sa couche pendant toute la durée de vie du renderer.
        unsafe { banana_metal_double_buffer(sys::render::SDL_GetRenderMetalLayer(canvas.raw())); }
    }
    accepted.unwrap_or(0)
}

/// L’acquisition d’une surface Metal peut attendre un rafraîchissement. Le
/// jeu prélève sa position après cette attente, juste avant le dessin.
pub fn acquerir_image_metal(canvas: &WindowCanvas) -> bool {
    #[cfg(target_os = "macos")]
    {
        canvas.renderer_name == "metal"
            && unsafe { !sys::render::SDL_GetRenderMetalCommandEncoder(canvas.raw()).is_null() }
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = canvas; false }
}

/// Le système a-t-il éteint les écrans ? macOS répond sur demande ; Windows le notifie à la
/// fenêtre du jeu, une fois ses menus attachés. Ailleurs, les écrans passent pour allumés.
pub fn ecrans_en_veille() -> bool {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGMainDisplayID() -> u32;
            fn CGDisplayIsAsleep(display: u32) -> i32;
        }
        // Simple lecture d’état. L’écran principal porte la barre des menus, et la veille
        // automatique éteint tous les écrans ensemble.
        unsafe { CGDisplayIsAsleep(CGMainDisplayID()) != 0 }
    }
    #[cfg(target_os = "windows")]
    {
        menus::screens_asleep()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

#[cfg(target_os = "macos")]
pub mod menus;
#[cfg(target_os = "windows")]
mod notice_windows;
#[cfg(target_os = "windows")]
pub use notice_windows::open_html_document;

#[cfg(target_os = "windows")]
#[path = "menus_windows.rs"]
pub mod menus;
mod metal_resize;
pub use metal_resize::{game_renderer, MetalResize};
mod manette_virtuelle;
pub use manette_virtuelle::ManetteVirtuelle;
#[cfg(target_os = "macos")]
pub use metal_resize::constrain_game_window;

pub fn preferred_languages() -> Vec<String> {
    struct Locales(NonNull<*mut sys::locale::SDL_Locale>);
    impl Drop for Locales {
        fn drop(&mut self) {
            // SDL owns all nested strings in this single, caller-freed allocation.
            unsafe { sys::stdinc::SDL_free(self.0.as_ptr().cast()) };
        }
    }
    let mut count = 0;
    // SDL writes the number of array entries to count. Null is a supported result.
    let Some(pointer) = NonNull::new(unsafe { sys::locale::SDL_GetPreferredLocales(&mut count) })
    else {
        return Vec::new();
    };
    let owner = Locales(pointer);
    // Only the initialized count entries are read while owner is live.
    let entries = unsafe { std::slice::from_raw_parts(owner.0.as_ptr(), count.max(0) as usize) };
    entries
        .iter()
        .filter_map(|&p| {
            // Every non-null SDL_Locale points to an SDL-owned, NUL-terminated language.
            let locale = unsafe { p.as_ref() }?;
            if locale.language.is_null() {
                return None;
            }
            // Both strings belong to this SDL_Locale. Keep the optional region
            // to distinguish Portuguese and Chinese variants before freeing it.
            let mut tag = unsafe { CStr::from_ptr(locale.language) }.to_string_lossy().into_owned();
            if !locale.country.is_null() {
                let region = unsafe { CStr::from_ptr(locale.country) }.to_string_lossy();
                if !region.is_empty() {
                    tag.push('-');
                    tag.push_str(&region);
                }
            }
            Some(tag)
        })
        .collect()
}
/// The CX and DX words produced by DOS INT 21h/2Ch, in Borland's seed order.
pub fn local_dos_seed() -> Option<u32> {
    let mut ticks = 0;
    let mut dt = sys::time::SDL_DateTime::default();
    // Both output arguments are writable and initialized. The request uses local time.
    if !(unsafe {
        sys::time::SDL_GetCurrentTime(&mut ticks)
            && sys::time::SDL_TimeToDateTime(ticks, &mut dt, true)
    }) {
        return None;
    }
    Some(u32::from_le_bytes([
        dt.minute as u8,
        dt.hour as u8,
        (dt.nanosecond / 10_000_000) as u8,
        dt.second as u8,
    ]))
}
/// Date et heure locales, « AAAA-MM-JJ hh:mm:ss », pour le journal du jeu.
pub fn horodatage() -> Option<String> {
    let mut ticks = 0;
    let mut dt = sys::time::SDL_DateTime::default();
    // Les deux arguments de sortie sont initialisés et modifiables ; l’heure demandée est
    // locale.
    if !(unsafe {
        sys::time::SDL_GetCurrentTime(&mut ticks)
            && sys::time::SDL_TimeToDateTime(ticks, &mut dt, true)
    }) {
        return None;
    }
    Some(format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second))
}
/// SDL accounts for Retina, window resizing and logical letterboxing in one conversion.
pub fn logical_point(canvas: &WindowCanvas, x: f32, y: f32) -> Option<(i32, i32)> {
    #[cfg(target_os = "macos")]
    if canvas.renderer_name == "metal" {
        let window = canvas.window();
        let (pw, ph) = window.size_in_pixels();
        let (lw, lh, mode) = canvas.logical_size();
        // Core Animation fits our fixed logical-aspect drawable inside the
        // changing window. Its new outer bars aren't part of SDL's viewport.
        if mode == sys::render::SDL_LOGICAL_PRESENTATION_LETTERBOX
            && drawable_size(canvas).ok().is_some_and(|size| size != (pw, ph))
        {
            let (ww, wh) = window.size();
            if [pw, ph, lw, lh, ww, wh].contains(&0) { return None; }
            let k = (pw as f64 / lw as f64).min(ph as f64 / lh as f64);
            let px = f64::from(x) * pw as f64 / ww as f64;
            let py = f64::from(y) * ph as f64 / wh as f64;
            let left = (pw as f64 - lw as f64 * k) * 0.5;
            let top = (ph as f64 - lh as f64 * k) * 0.5;
            return Some((((px - left) / k).floor() as i32, ((py - top) / k).floor() as i32));
        }
    }
    let (mut rx, mut ry) = (0., 0.);
    // Canvas keeps the renderer alive and the two outputs are valid for the call.
    unsafe { sys::render::SDL_RenderCoordinatesFromWindow(canvas.raw(), x, y, &mut rx, &mut ry) }
        .then(|| (rx.floor() as i32, ry.floor() as i32))
}

/// Physical render pixels, including when a live-resize drawable and its
/// enclosing Retina window temporarily have different sizes.
pub fn drawable_size(canvas: &WindowCanvas) -> Result<(u32, u32), sdl3::Error> {
    let (mut width, mut height) = (0, 0);
    if unsafe { sys::render::SDL_GetRenderOutputSize(canvas.raw(), &mut width, &mut height) } {
        Ok((width as u32, height as u32))
    } else {
        Err(sdl3::get_error())
    }
}

/// Cocoa can run a nested event loop during a drag. SDL permits painting from
/// the live expose callback on the main thread while its normal pump is blocked.
pub fn with_live_resize<T>(
    window_id: u32,
    redraw: impl Fn(),
    run: impl FnOnce() -> T,
) -> Result<T, String> {
    use std::ffi::c_void;
    use sys::events::*;

    struct Context<'a> {
        window_id: u32,
        redraw: &'a dyn Fn(),
    }
    unsafe extern "C" fn expose(data: *mut c_void, event: *mut SDL_Event) -> bool {
        // The event belongs to SDL for the callback. Other threads must never
        // dereference the main-thread context, including for user-pushed events.
        if unsafe { (*event).r#type } == SDL_EVENT_WINDOW_EXPOSED.0
            && unsafe { sys::init::SDL_IsMainThread() }
        {
            let window = unsafe { (*event).window };
            if window.data1 == 1 {
                let context = unsafe { &*data.cast::<Context<'_>>() };
                if u32::from(window.windowID) == context.window_id {
                    (context.redraw)();
                }
            }
        }
        true
    }
    struct Watch(*mut c_void);
    impl Drop for Watch {
        fn drop(&mut self) {
            unsafe { SDL_RemoveEventWatch(Some(expose), self.0) };
        }
    }
    if !unsafe { sys::init::SDL_IsMainThread() } {
        return Err("Le rendu de la fenêtre exige le thread principal".into());
    }
    let mut context = Context { window_id, redraw: &redraw };
    let data = (&raw mut context).cast();
    if !unsafe { SDL_AddEventWatch(Some(expose), data) } {
        return Err(sdl3::get_error().to_string());
    }
    // Both the callback and its context outlive this non-escaping registration.
    let _watch = Watch(data);
    Ok(run())
}
