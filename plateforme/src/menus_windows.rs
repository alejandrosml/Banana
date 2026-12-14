//! A Win32 menubar attached to the game's SDL window on its owning thread.
use sdl3::{
    sys::{events::*, properties::SDL_GetPointerProperty, video::*},
    video::Window,
};
use std::{
    io, ptr,
    sync::atomic::{AtomicBool, Ordering},
};
// Déclarations générées par Microsoft à partir de ses métadonnées : signatures et
// constantes exactes, au lieu de copies écrites à la main.
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    System::{
        Power::{
            HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification,
            UnregisterPowerSettingNotification,
        },
        SystemServices::GUID_CONSOLE_DISPLAY_STATE,
    },
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            AppendMenuW, CheckMenuItem, CreateMenu, CreatePopupMenu, DEVICE_NOTIFY_WINDOW_HANDLE,
            DestroyMenu, DrawMenuBar, EnableMenuItem, GetClientRect, GetWindowRect, HMENU,
            MENU_ITEM_FLAGS, MF_CHECKED, MF_ENABLED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
            MF_UNCHECKED, PBT_POWERSETTINGCHANGE, SWP_NOACTIVATE, SWP_NOZORDER, SetMenu,
            SetWindowPos, WM_COMMAND, WM_POWERBROADCAST, WM_SIZING, WM_SYSCHAR, WMSZ_BOTTOMLEFT,
            WMSZ_BOTTOMRIGHT, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOPLEFT, WMSZ_TOPRIGHT,
        },
    },
};

const COMMAND_BASE: u32 = 0x3000;
/// Dernier état annoncé par Windows : sans notification, l’écran passe pour allumé.
static SCREENS_ASLEEP: AtomicBool = AtomicBool::new(false);

pub fn screens_asleep() -> bool {
    SCREENS_ASLEEP.load(Ordering::Relaxed)
}

/// GUID_CONSOLE_DISPLAY_STATE : écran éteint (0), allumé (1) ou atténué (2).
fn ecran_annonce(guid: &windows_sys::core::GUID) -> bool {
    let attendu = GUID_CONSOLE_DISPLAY_STATE;
    (guid.data1, guid.data2, guid.data3, guid.data4)
        == (attendu.data1, attendu.data2, attendu.data3, attendu.data4)
}

struct WindowInfo {
    event_type: u32,
    logical: (u32, u32),
}

fn frame_extent(hwnd: HWND) -> Result<(i32, i32), String> {
    let mut outer = RECT::default();
    let mut client = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut outer) } == 0
        || unsafe { GetClientRect(hwnd, &mut client) } == 0
    {
        return Err(win_error("GetWindowRect/GetClientRect"));
    }
    Ok((
        (outer.right - outer.left - (client.right - client.left)).max(0),
        (outer.bottom - outer.top - (client.bottom - client.top)).max(0),
    ))
}

// The real non-client frame includes the menubar and the current monitor's DPI.
// AdjustWindowRectEx, used by SDL 3.4's WM_SIZING handler, uses the system DPI.
fn size_from_edge(rect: &mut RECT, edge: u32, logical: (u32, u32), frame: (i32, i32)) {
    if edge == WMSZ_LEFT || edge == WMSZ_RIGHT {
        let cw = (rect.right - rect.left - frame.0).max(1);
        let height =
            (f64::from(cw) * f64::from(logical.1) / f64::from(logical.0)).round() as i32 + frame.1;
        rect.top += (rect.bottom - rect.top - height) / 2;
        rect.bottom = rect.top + height;
    } else {
        let ch = (rect.bottom - rect.top - frame.1).max(1);
        let width =
            (f64::from(ch) * f64::from(logical.0) / f64::from(logical.1)).round() as i32 + frame.0;
        match edge {
            WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT => rect.left = rect.right - width,
            WMSZ_TOPRIGHT | WMSZ_BOTTOMRIGHT => rect.right = rect.left + width,
            _ => {
                // WMSZ_TOP, WMSZ_BOTTOM
                rect.left += (rect.right - rect.left - width) / 2;
                rect.right = rect.left + width;
            }
        }
    }
}

fn win_error(call: &str) -> String {
    format!("{call}: {}", io::Error::last_os_error())
}

unsafe extern "system" fn on_message(
    window: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // The box is immutable and remains live until RemoveWindowSubclass in Drop.
    let info = unsafe { &*(data as *const WindowInfo) };
    if msg == WM_SIZING
        && let Ok(edge) = u32::try_from(wparam)
        && (WMSZ_LEFT..=WMSZ_BOTTOMRIGHT).contains(&edge)
        && lparam != 0
        && let Ok(frame) = frame_extent(window)
    {
        size_from_edge(unsafe { &mut *(lparam as *mut RECT) }, edge, info.logical, frame);
        return 1;
    }
    if msg == WM_SYSCHAR && wparam == usize::from(b'\r') {
        return 0;
    } // Alt+Entrée appartient au jeu.

    if msg == WM_POWERBROADCAST && wparam == PBT_POWERSETTINGCHANGE as usize && lparam != 0 {
        // POWERBROADCAST_SETTING : GUID, longueur des données, puis les données.
        let setting = lparam as *const POWERBROADCAST_SETTING;
        // Windows garde la structure valide pendant le message.
        let (guid, length) = unsafe {
            (
                ptr::read_unaligned(&raw const (*setting).PowerSetting),
                ptr::read_unaligned(&raw const (*setting).DataLength),
            )
        };
        if ecran_annonce(&guid) && length >= 4 {
            let state = unsafe { ptr::read_unaligned((&raw const (*setting).Data).cast::<u32>()) };
            SCREENS_ASLEEP.store(state == 0, Ordering::Relaxed);
            // Un événement sans commande réveille la boucle du jeu, qui relit l’état.
            let mut event = SDL_Event {
                user: SDL_UserEvent {
                    r#type: info.event_type,
                    ..Default::default()
                },
            };
            unsafe {
                SDL_PushEvent(&mut event);
            }
        }
    }

    let id = (wparam & 0xffff) as u32;
    if msg == WM_COMMAND
        && lparam == 0
        && wparam >> 16 == 0
        && (COMMAND_BASE + 1..=COMMAND_BASE + 64).contains(&id)
    {
        let mut event = SDL_Event {
            user: SDL_UserEvent {
                r#type: info.event_type,
                code: (id - COMMAND_BASE) as i32,
                ..Default::default()
            },
        };
        // SDL copies this integer-only event. No game state is borrowed in a nested menu loop.
        unsafe {
            SDL_PushEvent(&mut event);
        }
        return 0;
    }
    unsafe { DefSubclassProc(window, msg, wparam, lparam) }
}

struct OwnedMenu(HMENU);
impl Drop for OwnedMenu {
    fn drop(&mut self) {
        unsafe {
            DestroyMenu(self.0);
        }
    }
}

fn append(menu: HMENU, flags: MENU_ITEM_FLAGS, id: usize, label: &str) -> Result<(), String> {
    let text: Vec<u16> = label.encode_utf16().chain([0]).collect();
    if unsafe { AppendMenuW(menu, flags, id, text.as_ptr()) } == 0 {
        return Err(win_error("AppendMenuW"));
    }
    Ok(())
}

pub struct GameMenus {
    // Retains the SDL_Window/HWND until after the subclass and HMENU have been detached.
    window: Window,
    hwnd: HWND,
    info: Box<WindowInfo>,
    bar: Option<OwnedMenu>,
    bar_visible: bool,
    items: Vec<(i32, HMENU)>,
    /// Abonnement à l’état de l’écran ; nul si Windows le refuse.
    power: HPOWERNOTIFY,
    pub event_type: u32,
}

impl GameMenus {
    pub fn new(window: &Window, logical: (u32, u32)) -> Result<Self, String> {
        let hwnd = unsafe {
            SDL_GetPointerProperty(
                SDL_GetWindowProperties(window.raw()),
                SDL_PROP_WINDOW_WIN32_HWND_POINTER,
                ptr::null_mut(),
            )
        };
        if hwnd.is_null() {
            return Err("Fenêtre Win32 introuvable".into());
        }
        let event_type = unsafe { SDL_RegisterEvents(1) };
        if event_type == 0 {
            return Err(sdl3::get_error().to_string());
        }
        let info = Box::new(WindowInfo {
            event_type,
            logical,
        });
        let data = (&*info as *const WindowInfo) as usize;
        if unsafe { SetWindowSubclass(hwnd, Some(on_message), event_type as usize, data) } == 0 {
            return Err(win_error("SetWindowSubclass"));
        }
        // Windows annonce aussitôt l’état courant, puis chaque extinction et chaque
        // rallumage. Sans abonnement, l’écran passe pour allumé.
        let power = unsafe {
            RegisterPowerSettingNotification(hwnd, &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE)
        };
        Ok(Self {
            window: window.clone(),
            hwnd,
            info,
            bar: None,
            bar_visible: true,
            items: Vec::new(),
            power,
            event_type,
        })
    }

    /// Build a complete replacement before detaching the previous language's menu.
    pub fn rebuild(&mut self, groups: &[(String, Vec<(i32, String)>)]) -> Result<(), String> {
        let bar = unsafe { CreateMenu() };
        if bar.is_null() {
            return Err(win_error("CreateMenu"));
        }
        let bar = OwnedMenu(bar);
        let mut items = Vec::new();
        for (name, commands) in groups {
            let popup = unsafe { CreatePopupMenu() };
            if popup.is_null() {
                return Err(win_error("CreatePopupMenu"));
            }
            let owner = OwnedMenu(popup);
            append(bar.0, MF_POPUP, popup as usize, name)?;
            std::mem::forget(owner); // DestroyMenu on the parent now destroys this submenu.
            for (code, title) in commands {
                if *code == 0 {
                    append(popup, MF_SEPARATOR, 0, "")?;
                } else {
                    append(popup, MF_STRING, (COMMAND_BASE + *code as u32) as usize, title)?;
                    items.push((*code, popup));
                }
            }
        }
        if self.bar_visible && unsafe { SetMenu(self.hwnd, bar.0) } == 0 {
            return Err(win_error("SetMenu"));
        }
        self.bar = Some(bar);
        self.items = items;
        if self.bar_visible && unsafe { DrawMenuBar(self.hwnd) } == 0 {
            return Err(win_error("DrawMenuBar"));
        }
        Ok(())
    }

    pub fn state(&self, code: i32, enabled: bool, checked: bool) -> Result<(), String> {
        // Some historical help topics are only present in German and English.
        if let Some(&(_, menu)) = self.items.iter().find(|&&(id, _)| id == code) {
            let id = COMMAND_BASE + code as u32;
            // Un élément introuvable donne -1 : l’ancien état sinon.
            if unsafe { EnableMenuItem(menu, id, if enabled { MF_ENABLED } else { MF_GRAYED }) } == -1 {
                return Err(win_error("EnableMenuItem"));
            }
            if unsafe { CheckMenuItem(menu, id, if checked { MF_CHECKED } else { MF_UNCHECKED }) } == u32::MAX
            {
                return Err(win_error("CheckMenuItem"));
            }
        }
        Ok(())
    }

    pub fn bar_visible(&self) -> bool {
        self.bar_visible
    }

    fn set_bar_visible(&mut self, visible: bool) -> Result<(), String> {
        let handle = self.bar.as_ref().map_or(ptr::null_mut(), |menu| menu.0);
        if unsafe { SetMenu(self.hwnd, if visible { handle } else { ptr::null_mut() }) } == 0 {
            return Err(win_error("SetMenu"));
        }
        self.bar_visible = visible;
        sdl3::hint::set(
            "SDL_WINDOWS_ENABLE_MENU_MNEMONICS",
            if visible { "1" } else { "0" },
        );
        if unsafe { DrawMenuBar(self.hwnd) } == 0 {
            return Err(win_error("DrawMenuBar"));
        }
        Ok(())
    }

    pub fn toggle_fullscreen(&mut self) -> Result<(), String> {
        use sdl3::video::WindowFlags;
        let fullscreen =
            WindowFlags::from(self.window.window_flags()).contains(WindowFlags::FULLSCREEN);
        if fullscreen {
            // SDL accounts for GetMenu(hwnd) when restoring the old windowed client size.
            self.set_bar_visible(true)?;
            if let Err(error) = self.window.set_fullscreen(false) {
                let _ = self.set_bar_visible(false);
                return Err(error.to_string());
            }
        } else {
            // Let SDL record the floating rectangle with its native menu still in place.
            self.window
                .set_fullscreen(true)
                .map_err(|e| e.to_string())?;
            if let Err(error) = self.set_bar_visible(false) {
                let _ = self.window.set_fullscreen(false);
                return Err(error);
            }
        }
        Ok(())
    }

    /// Center the whole window in this monitor's work area after attaching the native menu.
    pub fn fit_window(&self) -> Result<(), String> {
        let logical = self.info.logical;
        let ratio = logical.0 as f32 / logical.1 as f32;
        if !unsafe { SDL_SetWindowAspectRatio(self.window.raw(), ratio, ratio) } {
            return Err(sdl3::get_error().to_string());
        }
        let area = self
            .window
            .get_display()
            .and_then(|d| d.get_usable_bounds())
            .map_err(|e| e.to_string())?;
        let (border_w, border_h) = frame_extent(self.hwnd)?;
        // Windows reports both its work area and client rectangle in physical pixels.
        let w = f64::from(logical.0);
        let h = f64::from(logical.1);
        let scale =
            (2.0 * std::f64::consts::SQRT_2 * f64::from(self.window.display_scale().max(1.0)))
                .min(f64::from((area.width() as i32 - border_w).max(1)) / w)
                .min(f64::from((area.height() as i32 - border_h).max(1)) / h);
        let width = (w * scale).round() as i32 + border_w;
        let height = (h * scale).round() as i32 + border_h;
        let x = area.x() + (area.width() as i32 - width) / 2;
        let y = area.y() + (area.height() as i32 - height) / 2;
        // SDL receives the ordinary size/position messages.
        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        if unsafe { SetWindowPos(self.hwnd, ptr::null_mut(), x, y, width, height, flags) } == 0 {
            return Err(win_error("SetWindowPos"));
        }
        Ok(())
    }
}

impl Drop for GameMenus {
    fn drop(&mut self) {
        unsafe {
            if self.power != 0 {
                UnregisterPowerSettingNotification(self.power);
            }
            RemoveWindowSubclass(self.hwnd, Some(on_message), self.event_type as usize);
            if self.bar.is_some() {
                SetMenu(self.hwnd, ptr::null_mut());
            }
        }
    }
}
