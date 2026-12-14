//! Main-thread AppKit menu; Cocoa actions enter the ordinary SDL event queue.
use sdl3::sys::events::{SDL_Event, SDL_PushEvent, SDL_RegisterEvents, SDL_UserEvent};
use std::{ffi::c_void, marker::PhantomData, ptr::NonNull, rc::Rc};
unsafe extern "C" {
    fn banana_menus_attach(kind: u32, post: extern "C" fn(u32, i32)) -> *mut c_void;
    fn banana_menus_clear(ctx: *mut c_void, language: *const u8, len: usize);
    fn banana_menus_group(ctx: *mut c_void, group: i32, title: *const u8, len: usize);
    fn banana_menus_add(
        ctx: *mut c_void,
        group: i32,
        code: i32,
        title: *const u8,
        len: usize,
        key: u16,
        modifiers: u32,
    );
    fn banana_menus_state(ctx: *mut c_void, code: i32, enabled: bool, checked: bool);
    fn banana_menus_aliases(ctx: *mut c_void, quit: i32, about: i32, settings: i32);
    fn banana_menus_detach(ctx: *mut c_void);
}
extern "C" fn send(kind: u32, code: i32) {
    let mut event = SDL_Event {
        user: SDL_UserEvent {
            r#type: kind,
            code,
            ..Default::default()
        },
    };
    // No Rust reference or Objective-C object crosses the queue.
    unsafe {
        SDL_PushEvent(&mut event);
    }
}
pub struct GameMenus {
    ctx: NonNull<c_void>,
    pub event_type: u32,
    _main: PhantomData<Rc<()>>,
}
impl GameMenus {
    pub fn new() -> Result<Self, String> {
        let kind = unsafe { SDL_RegisterEvents(1) };
        if kind == 0 {
            return Err(sdl3::get_error().to_string());
        }
        let ctx = NonNull::new(unsafe { banana_menus_attach(kind, send) })
            .ok_or("Barre des menus macOS indisponible")?;
        Ok(Self {
            ctx,
            event_type: kind,
            _main: PhantomData,
        })
    }
    pub fn rebuild(&self, language: &str) {
        unsafe {
            banana_menus_clear(self.ctx.as_ptr(), language.as_ptr(), language.len());
        }
    }
    pub fn group(&self, index: i32, title: &str) {
        unsafe {
            banana_menus_group(self.ctx.as_ptr(), index, title.as_ptr(), title.len());
        }
    }
    pub fn item(&self, group: i32, code: i32, title: &str, key: u16, modifiers: u32) {
        unsafe {
            banana_menus_add(
                self.ctx.as_ptr(),
                group,
                code,
                title.as_ptr(),
                title.len(),
                key,
                modifiers,
            );
        }
    }
    pub fn state(&self, code: i32, enabled: bool, checked: bool) {
        unsafe {
            banana_menus_state(self.ctx.as_ptr(), code, enabled, checked);
        }
    }
    pub fn application_items(&self, quit: i32, about: i32, settings: i32) {
        unsafe {
            banana_menus_aliases(self.ctx.as_ptr(), quit, about, settings);
        }
    }
}
impl Drop for GameMenus {
    fn drop(&mut self) {
        unsafe {
            banana_menus_detach(self.ctx.as_ptr());
        }
    }
}
