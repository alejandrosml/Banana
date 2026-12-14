use crate::langues::Langue;
use std::fmt::Write;
use std::path::{Path, PathBuf};

pub fn chemin(langue: Langue, ameliore: bool) -> Result<PathBuf, String> {
    let fichier = langue.fichier_manuel();
    // Dans le paquet Mac, SDL renvoie Contents/Resources. Pour une distribution
    // Windows ou Linux, le dossier documentation se place à côté de l’exécutable.
    let paquet = sdl3::filesystem::get_base_path().ok().map(PathBuf::from);
    paquet
        .into_iter()
        .chain(std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from))
        .map(|racine| {
            let folder = racine.join("documentation");
            if ameliore {
                folder.join(fichier)
            } else {
                folder.join("classique").join(fichier)
            }
        })
        .find(|chemin| chemin.is_file())
        .ok_or_else(|| format!("Notice introuvable ({fichier})"))
}

pub(crate) fn url_fichier(chemin: &Path) -> String {
    #[cfg(windows)]
    let normalise = {
        let path = chemin.to_string_lossy().replace('\\', "/");
        if let Some(share) = path.strip_prefix("//?/UNC/") {
            format!("//{share}")
        } else if let Some(disk) = path.strip_prefix("//?/").filter(|p| p.as_bytes().get(1) == Some(&b':')) {
            disk.to_owned()
        } else {
            path
        }
    };
    #[cfg(windows)]
    let octets = normalise.as_bytes();
    #[cfg(not(windows))]
    let octets = chemin.as_os_str().as_encoded_bytes();
    // SDL attend une URL. Les deux barres d’un partage Windows désignent l’hôte.
    let mut url = if cfg!(windows) && octets.starts_with(b"//") {
        String::from("file:")
    } else if octets.starts_with(b"/") {
        String::from("file://")
    } else {
        String::from("file:///")
    };
    for &b in octets {
        if b.is_ascii_alphanumeric() || b"/:-._~".contains(&b) {
            url.push(char::from(b));
        } else {
            write!(url, "%{b:02X}").unwrap();
        }
    }
    url
}

pub fn ouvrir(langue: Langue, ameliore: bool) -> Result<(), String> {
    rubrique(langue, ameliore, None)
}

pub fn rubrique(langue: Langue, ameliore: bool, sujet: Option<u8>) -> Result<(), String> {
    let document = chemin(langue, ameliore)?;
    #[cfg(windows)]
    {
        if let Some(id) = sujet {
            let fragment = if id == 0 { "using-help".to_owned() } else { format!("s{id}") };
            if let Some(stem) = document.file_stem().and_then(|s| s.to_str()) {
                let topic = document.with_file_name(format!("{stem}-{fragment}.html"));
                if topic.is_file() {
                    return banana_sdl_platform::open_html_document(&topic);
                }
            }
        }
        // Le document principal dispose d'une association .html sur Windows,
        // y compris lorsque son protocole file: n'a pas d'application enregistrée.
        if sujet.is_none() {
            return banana_sdl_platform::open_html_document(&document);
        }
    }
    // macOS et Linux ouvrent directement la rubrique dans le document principal.
    // Ce chemin reste disponible pour une autre rubrique d'une notice ajoutée à Windows.
    let mut url = url_fichier(&document);
    if sujet == Some(0) {
        url.push_str("#using-help");
    }
    if let Some(id) = sujet.filter(|id| (1..=18).contains(id)) {
        write!(url, "#s{id}").unwrap();
    }
    sdl3::url::open_url(&url).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn le_chemin_reste_un_fichier_local_avec_espaces_accents_et_diese() {
        let chemin = if cfg!(windows) {
            "C:/Jeux d’été/#1/a%.html"
        } else {
            "/Jeux d’été/#1/a%.html"
        };
        let url = url_fichier(Path::new(chemin));
        assert!(url.starts_with("file:///"));
        assert!(url.ends_with("/Jeux%20d%E2%80%99%C3%A9t%C3%A9/%231/a%25.html"));
    }
    #[cfg(windows)]
    #[test]
    fn les_chemins_longs_et_les_partages_ouvrent_la_meme_notice() {
        for (normal, long, url) in [
            (r"C:\Mes jeux\a#.html", r"\\?\C:\Mes jeux\a#.html", "file:///C:/Mes%20jeux/a%23.html"),
            (r"\\serveur\Jeux à deux\a.html", r"\\?\UNC\serveur\Jeux à deux\a.html",
             "file://serveur/Jeux%20%C3%A0%20deux/a.html"),
        ] {
            assert_eq!(url_fichier(Path::new(normal)), url);
            assert_eq!(url_fichier(Path::new(long)), url);
        }
    }

}
