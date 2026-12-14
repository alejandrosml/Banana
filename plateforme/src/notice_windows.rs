//! Ouvre un document local par son association Windows, en UTF-16.
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

/// L'association de l'extension .html peut fonctionner sans gestionnaire du protocole file:.
pub fn open_html_document(path: &Path) -> Result<(), String> {
    let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let verb: Vec<u16> = OsStr::new("open").encode_wide().chain([0]).collect();
    // Les chaînes restent vivantes pendant l'appel. SW_SHOWNORMAL laisse Windows afficher le document.
    let result = unsafe {
        ShellExecuteW(ptr::null_mut(), verb.as_ptr(), file.as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL)
    };
    // Windows rend un code supérieur à 32 en cas de succès, déguisé en HINSTANCE.
    let code = result.addr();
    if code > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW ({}), code {code}", path.display()))
    }
}
