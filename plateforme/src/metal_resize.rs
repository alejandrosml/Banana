use sdl3::{render::WindowCanvas, video::Window};
use std::ffi::CStr;

/// Cocoa exposes the title bar separately from the drawable content. SDL's
/// border-size query is unavailable on this backend before the window is shown.
#[cfg(target_os = "macos")]
pub fn constrain_game_window(window: &Window, width: u32, height: u32) -> Result<u32, Box<dyn std::error::Error>> {
    use sdl3::sys::{properties::SDL_GetPointerProperty, video::*};
    unsafe extern "C" { fn banana_window_title_height(window: *mut std::ffi::c_void) -> i32; }
    let ratio = width as f32 / height as f32;
    // Called on the SDL main thread with a live Cocoa window.
    unsafe {
        if !SDL_SetWindowAspectRatio(window.raw(), ratio, ratio) { return Err(sdl3::get_error().into()); }
        let native_window = SDL_GetPointerProperty(SDL_GetWindowProperties(window.raw()),
            SDL_PROP_WINDOW_COCOA_WINDOW_POINTER, std::ptr::null_mut());
        if native_window.is_null() { return Err("Fenêtre Cocoa introuvable".into()); }
        Ok(banana_window_title_height(native_window).max(0) as u32)
    }
}

/// Keep the Metal drawable usable while AppKit changes the window around it.
pub struct MetalResize {
    #[cfg(target_os = "macos")]
    context: std::ptr::NonNull<std::ffi::c_void>,
    #[cfg(target_os = "macos")]
    main_thread: std::marker::PhantomData<std::rc::Rc<()>>,
}

#[cfg(target_os = "macos")]
mod cocoa {
    use super::*;
    use sdl3::sys::{events::*, render, video::SDL_WindowID};
    use std::{ffi::c_void, ptr::NonNull};

    unsafe extern "C" {
        fn banana_metal_resize_attach(
            layer: *mut c_void, width: i32, height: i32, id: u32, wake: extern "C" fn(u32),
        ) -> *mut c_void;
        pub(super) fn banana_metal_resize_changed(context: *mut c_void) -> bool;
        pub(super) fn banana_metal_resize_detach(context: *mut c_void);
    }

    extern "C" fn wake(id: u32) {
        let mut event = SDL_Event::default();
        event.window = SDL_WindowEvent {
            r#type: SDL_EVENT_WINDOW_EXPOSED,
            windowID: SDL_WindowID(id),
            ..Default::default()
        };
        // SDL copies the event, including its non-live expose flag.
        unsafe { SDL_PushEvent(&mut event) };
    }

    pub(super) fn attach(canvas: &WindowCanvas, width: u32, height: u32) -> Option<MetalResize> {
        // Called on the SDL main thread. The observer retains its native
        // objects and detach removes it before the canvas is destroyed.
        let layer = unsafe { render::SDL_GetRenderMetalLayer(canvas.raw()) };
        if layer.is_null() { return None; }
        let context = unsafe {
            banana_metal_resize_attach(layer, width as i32, height as i32, canvas.window().id(), wake)
        };
        NonNull::new(context).map(|context| MetalResize { context, main_thread: Default::default() })
    }
}

#[cfg(target_os = "macos")]
impl Drop for MetalResize {
    fn drop(&mut self) {
        unsafe { cocoa::banana_metal_resize_detach(self.context.as_ptr()) };
    }
}

impl MetalResize {
    pub fn presentation_changed(&self) -> bool {
        #[cfg(target_os = "macos")]
        return unsafe { cocoa::banana_metal_resize_changed(self.context.as_ptr()) };
        #[cfg(not(target_os = "macos"))]
        false
    }
}

pub fn game_renderer(
    window: Window, driver: Option<&CStr>, interactive: bool, width: u32, height: u32,
) -> Result<(WindowCanvas, Option<MetalResize>), Box<dyn std::error::Error>> {
    #[cfg(target_os = "macos")]
    {
        // SDL reads this hint when creating its Metal view. Other renderers
        // own their usual sizing, as do the fixed-size capture diagnostics.
        const AUTO_SIZE: &str = "SDL_VIDEO_METAL_AUTO_RESIZE_DRAWABLE";
        let manage_size = interactive && sdl3::hint::set(AUTO_SIZE, "0");
        let canvas = sdl3::render::create_renderer(window, driver)?;
        if manage_size && canvas.renderer_name == "metal" {
            if let Some(resize) = cocoa::attach(&canvas, width, height) {
                return Ok((canvas, Some(resize)));
            }
            sdl3::hint::set(AUTO_SIZE, "1");
            let canvas = sdl3::render::create_renderer(canvas.into_window(), driver)?;
            return Ok((canvas, None));
        }
        Ok((canvas, None))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (interactive, width, height);
        Ok((sdl3::render::create_renderer(window, driver)?, None))
    }
}
