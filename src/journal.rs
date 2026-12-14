//! Journal du jeu : quelques lignes dans le dossier des préférences, pour comprendre après
//! coup un plantage ou une erreur restée invisible (son indisponible, carte graphique
//! réinitialisée, guide arrêté…). Il ne s’écrit qu’en cas de problème et ne dépasse pas
//! 64 Ko : au-delà, il repart d’un fichier neuf et garde le précédent à côté.
use std::fmt::Display;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const NAME: &str = "journal.txt";
const PREVIOUS: &str = "journal-precedent.txt";
const LIMIT: u64 = 64 * 1024;

struct Journal {
    path: PathBuf,
    /// Pilote vidéo et rendu, notés avec la version en tête de la session.
    context: String,
    started: bool,
}
static JOURNAL: Mutex<Option<Journal>> = Mutex::new(None);
/// Vrai quand le jeu s’ouvre pour un joueur, et non pour un contrôle sans fenêtre : seul
/// celui-là reçoit un message à l’écran.
static PLAYER: OnceLock<bool> = OnceLock::new();

/// Le journal s’écrira dans `directory`, le dossier des préférences.
pub fn open(directory: PathBuf) {
    let mut journal = JOURNAL.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    *journal = Some(Journal { path: directory.join(NAME), context: String::new(), started: false });
}
/// Pilote vidéo et rendu, pour situer les lignes suivantes.
pub fn set_context(video: &str, renderer: &str) {
    if let Some(journal) = JOURNAL.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).as_mut() {
        journal.context = format!(", {video} / {renderer}");
    }
}
/// Chemin du journal, s’il en a un.
pub fn path() -> Option<PathBuf> {
    JOURNAL.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).as_ref().map(|j| j.path.clone())
}
thread_local! {
    static WRITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Ajoute une ligne datée. Une erreur d’écriture est ignorée : le journal ne doit pas en
/// causer d’autres.
pub fn note(message: impl Display) {
    // Un plantage survenu pendant une écriture de ce même fil ne l’attend pas.
    if WRITING.with(|writing| writing.replace(true)) {
        return;
    }
    let message = message.to_string();
    if let Some(journal) = JOURNAL.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).as_mut() {
        let _ = write(journal, &message);
    }
    WRITING.with(|writing| writing.set(false));
}
fn write(journal: &mut Journal, message: &str) -> std::io::Result<()> {
    if std::fs::metadata(&journal.path).is_ok_and(|m| m.len() > LIMIT) {
        std::fs::rename(&journal.path, journal.path.with_file_name(PREVIOUS))?;
    }
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&journal.path)?;
    let now = banana_sdl_platform::horodatage().unwrap_or_default();
    if !journal.started {
        journal.started = true;
        writeln!(
            file,
            "{now}  Banana {} (compilation {}), {} {}{}",
            env!("CARGO_PKG_VERSION"),
            include_str!("../ressources/compilation.txt").trim(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            journal.context
        )?;
    }
    writeln!(file, "{now}  {message}")
}

/// Le jeu s’ouvre pour un joueur, sans option de contrôle : les erreurs graves s’affichent.
pub fn set_player(player: bool) {
    let _ = PLAYER.set(player);
}
/// Message d’erreur grave à l’écran, quand un joueur est là pour le lire.
pub fn show(message: &str) {
    if PLAYER.get().copied().unwrap_or(false) {
        let text = match path() {
            Some(path) => format!("{message}\n\nLe détail est noté dans :\n{}", path.display()),
            None => message.to_owned(),
        };
        let _ = sdl3::messagebox::show_simple_message_box(sdl3::messagebox::MessageBoxFlag::ERROR, "Banana", &text, None);
    }
}
/// Un plantage laisse une trace dans le journal et, sur le fil du jeu, un message à l’écran.
/// Les autres fils, comme celui du guide, ne peuvent pas ouvrir de fenêtre partout.
pub fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("sans nom").to_owned();
        let payload = info.payload();
        let reason = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "cause inconnue".to_owned());
        let place = info.location().map(|l| format!(" ({}:{})", l.file(), l.line())).unwrap_or_default();
        note(format!("Plantage sur le fil « {name} » : {reason}{place}"));
        default(info);
        if name == "main" {
            show(&format!("Banana s’est arrêté à cause d’une erreur interne : {reason}"));
        }
    }));
}

#[cfg(test)]
mod tests {
    #[test]
    fn un_plantage_laisse_une_trace_datee_et_le_journal_reste_court() {
        let dir = std::env::temp_dir().join(format!("banana-journal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        super::open(dir.clone());
        super::set_context("dummy", "software");
        super::install_panic_hook();
        let crashed = std::thread::Builder::new().name("essai".into()).spawn(|| panic!("plantage d’essai")).unwrap().join();
        drop(std::panic::take_hook());
        assert!(crashed.is_err());
        let text = std::fs::read_to_string(dir.join(super::NAME)).unwrap();
        let mut lines = text.lines();
        let header = lines.next().unwrap();
        assert!(header.contains(concat!("Banana ", env!("CARGO_PKG_VERSION"))) && header.ends_with("dummy / software"), "{header}");
        let trace = lines.next().unwrap();
        assert!(trace.contains(concat!("Plantage sur le fil « essai » : plantage d’essai (", file!(), ":")), "{trace}");
        // Au-delà de 64 Ko, le journal repart d’un fichier neuf et garde le précédent.
        for i in 0..2000 {
            super::note(format!("ligne {i} : {}", "x".repeat(40)));
        }
        let kept = std::fs::metadata(dir.join(super::NAME)).unwrap().len();
        let previous = std::fs::metadata(dir.join(super::PREVIOUS)).unwrap().len();
        assert!(kept <= super::LIMIT + 200 && previous > super::LIMIT, "{kept} {previous}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
