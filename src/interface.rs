use super::{Page, Session, Sounds};
use crate::langues::{Langue, Texte};
use crate::legacy::{self, Progress, Rank};
use crate::profils::{Failure, OptionsWriter, Player, Preferences, Setting, Store};
use crate::screen::{self, Art, RectSpec, WindowCanvas, W};
use sdl3::{keyboard::Keycode, pixels::Color, rect::Rect, render::FRect};
use std::{path::PathBuf, time::Duration};

mod dessin;
mod formulaire;
mod menus;
mod profil;
mod saisie;
use dessin::box_rect;
pub use formulaire::{Form, FormKind};
pub(crate) use menus::{graphics_menu_y, menu, menu_name, menu_for_key};
pub use menus::Command;
use menus::{MENU_X, POP_W};
use profil::error;
pub use profil::Saving;

type Resultat = Result<(), Box<dyn std::error::Error>>;
pub const EYELID: Duration = Duration::from_millis(35);
/// Hauteur de la barre des menus, comme ordonnée : la scène commence juste dessous.
pub const BAR_Y: i32 = 20;
/// La même hauteur, comme taille.
pub const BAR: u32 = BAR_Y.unsigned_abs();
#[derive(Clone, Debug)]
pub enum Next {
    New,
    Open,
    Quit,
    Practice(u8),
    Ini(PathBuf),
}
#[derive(Debug)]
pub enum Dialog {
    Confirm(Next),
    Form(Form),
    Saving(Saving),
    Closing,
    Levels(u8),
    Ranks(Vec<Rank>),
    About {
        eyes: bool,
        previous: bool,
        elapsed: Duration,
    },
    Error(Failure),
}
#[derive(Default)]
pub struct Ui {
    pub hud_pressed: Option<usize>,
    pub menu: Option<(usize, usize)>,
    pub dialog: Option<Dialog>,
    pressed: Option<usize>,
    button: usize,
    level_first: u8,
    wheel_remainder: f32,
    write_elapsed: Duration,
}


#[cfg(test)]
mod tests {
    use super::*;
    use banana_fr::{Direction, Status};
    fn make(name: &str) -> (Session, PathBuf) {
        let dir = crate::tests::dossier_test(name);
        let mut s = Session::new(Langue::English);
        s.set_preferences(Some(dir.clone()));
        (s, dir)
    }
    fn win(s: &mut Session, n: u8, steps: u32) {
        assert_eq!(s.game.level, n);
        s.game.steps = steps;
        s.game.status = Status::Cleared;
        s.advance(None);
    }
    fn input(s: &mut Session, a: &str, b: &str) {
        s.modal_text(a);
        s.key(Keycode::Tab, None);
        s.modal_text(b);
        s.key(Keycode::Return, None);
        s.finish_profile(true, None);
    }
    #[test]
    fn enregistrer_avant_importer_ou_quitter_respecte_le_resultat() {
        let (mut s, dir) = make("transactions-import");
        let db = s.db().unwrap().clone();
        let autre = dir.join("copie.ini");
        let destination = Store::path(autre.clone());
        destination.create("Invité", "", &Progress::default()).unwrap();
        s.profile.player = Some(db.create("Éloïse", "été", &s.profile.progress).unwrap());
        s.profile.progress.clear(1, 73);
        s.profile.unsaved = true;
        s.request(Next::Ini(autre.clone()), None);
        s.key(Keycode::Return, None);
        assert!(s.waiting_write() && !s.write_panel_visible());
        assert_eq!(s.db().unwrap(), &db);
        s.finish_profile(true, None);
        assert!(matches!(s.ui.dialog, Some(Dialog::Form(ref f)) if f.kind == FormKind::Open));
        assert_eq!(s.db().unwrap(), &destination);
        assert_eq!(db.load("ÉLOÏSE", "été").unwrap().1.score(), (1, 73));

        input(&mut s, "Invité", "");
        let current = s.profile.player.clone().unwrap();
        destination.change_password(&current, "", "neuf", &s.profile.progress).unwrap();
        s.profile.progress.clear(1, 51);
        s.profile.unsaved = true;
        s.request(Next::Ini(dir.join("banana.ini")), None);
        s.key(Keycode::Return, None);
        s.request(Next::Quit, None);
        s.finish_profile(true, None);
        assert!(matches!(s.ui.dialog, Some(Dialog::Error(Failure::Password))));
        assert!(!s.exit && s.profile.unsaved && s.profile.progress.score() == (1, 51));
        assert_eq!(s.db().unwrap(), &destination);
        assert_eq!(s.profile.player.as_ref().unwrap().name, "Invité");
        assert_eq!(destination.load("Invité", "neuf").unwrap().1.score(), (0, 0));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn echec_de_creation_ou_de_mot_de_passe_conserve_les_champs() {
        let (mut s, dir) = make("transactions-formulaires");
        let db = s.db().unwrap().clone();
        let player = db.create("Éloïse", "été", &s.profile.progress).unwrap();
        s.profile.unsaved = true;
        s.command(Command::Save, None);
        input(&mut s, "ÉLOÏSE", "automne");
        assert!(matches!(&s.ui.dialog, Some(Dialog::Form(f))
            if f.error == Some(Failure::Exists) && f.field == 0 && f.values == ["ÉLOÏSE", "automne"]));
        assert!(s.profile.unsaved && s.profile.player.is_none());
        s.key(Keycode::Escape, None);
        s.profile.player = Some(player);
        s.command(Command::Password, None);
        input(&mut s, "erreur", "hiver");
        assert!(matches!(&s.ui.dialog, Some(Dialog::Form(f))
            if f.error == Some(Failure::Password) && f.field == 0 && f.values == ["erreur", "hiver"]));
        assert!(s.profile.unsaved && db.load("Éloïse", "été").is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn quitter_pendant_la_creation_reste_prioritaire_apres_correction_du_nom() {
        let (mut s, dir) = make("transactions-correction-quitter");
        let db = s.db().unwrap().clone();
        db.create("Éloïse", "", &s.profile.progress).unwrap();
        s.profile.unsaved = true;
        s.request(Next::Ini(dir.join("autre.ini")), None);
        s.key(Keycode::Return, None);
        s.modal_text("ÉLOÏSE");
        s.key(Keycode::Return, None);
        s.request(Next::Quit, None);
        s.request(Next::Ini(dir.join("autre.ini")), None);
        s.finish_profile(true, None);
        assert!(matches!(&s.ui.dialog, Some(Dialog::Form(f))
            if f.error == Some(Failure::Exists) && matches!(f.follow, Some(Next::Quit))));
        assert!(s.profile.unsaved && !s.exit);
        s.select_text();
        s.modal_text("Chloé");
        s.key(Keycode::Return, None);
        s.finish_profile(true, None);
        assert!(s.exit && !s.profile.unsaved);
        assert_eq!(s.db().unwrap(), &db);
        assert!(db.load("Chloé", "").is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn erreur_d_option_en_quittant_garde_la_fenetre_ouverte() {
        let (mut s, dir) = make("transactions-sortie-options");
        let lock = dir.join("banana.ini.lock");
        std::fs::create_dir(&lock).unwrap();
        s.command(Command::Step, None);
        s.request(Next::Quit, None);
        assert!(matches!(s.ui.dialog, Some(Dialog::Closing)) && !s.exit);
        s.finish_graphics(true);
        s.update(Duration::ZERO, None);
        assert!(matches!(s.ui.dialog, Some(Dialog::Error(Failure::Storage))) && !s.exit);
        assert!(s.settings.single);
        std::fs::remove_dir(lock).unwrap();
        s.key(Keycode::Return, None);
        s.command(Command::Step, None);
        s.command(Command::Step, None);
        s.request(Next::Quit, None);
        s.finish_graphics(true);
        s.update(Duration::ZERO, None);
        assert!(s.exit && s.db().unwrap().options().unwrap().single);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn molette_precise_et_double_clic_hors_des_etages() {
        let mut s = Session::new(Langue::Francais);
        s.profile.progress.reached = 3;
        s.dialog(Dialog::Levels(2));
        assert!(!s.roll(0.0));
        assert!(matches!(s.ui.dialog, Some(Dialog::Levels(2))));
        for _ in 0..3 {
            assert!(!s.roll(-0.25));
            assert!(matches!(s.ui.dialog, Some(Dialog::Levels(2))));
        }
        assert!(s.roll(-0.25));
        assert!(matches!(s.ui.dialog, Some(Dialog::Levels(3))));
        assert!(!s.roll(-1.));
        assert!(s.roll(2.));
        assert!(matches!(s.ui.dialog, Some(Dialog::Levels(1))));
        let (x, y) = (135, BAR_Y + 125 + 4*17 + 3);
        s.window_down(x, y, None);
        s.double_click(x, y, None);
        assert!(matches!(s.ui.dialog, Some(Dialog::Levels(1))));
        s.profile.progress.reached = 50;
        s.dialog(Dialog::Levels(4));
        let last_row = BAR_Y + 125 + 6*17 + 3;
        s.window_down(x, last_row, None);
        assert!(matches!(s.ui.dialog, Some(Dialog::Levels(7))));
        s.window_down(x, last_row, None);
        s.double_click(x, last_row, None);
        assert_eq!(s.game.level, 7);
    }

    #[test]
    fn saisie_ignoree_et_focus_des_boutons_preservent_le_joueur() {
        let (mut s, dir) = make("focus-profil");
        for nom in ["Alice", "Berti"] {
            s.db().unwrap().create(nom, "", &Progress::default()).unwrap();
        }
        s.command(Command::Open, None);
        s.key(Keycode::Down, None);
        s.select_text();
        s.modal_text("🍌");
        assert_eq!(s.selected_name().as_deref(), Some("Alice"));
        s.tab_focus(false);
        s.modal_text("secret");
        s.key(Keycode::Down, None);
        assert!(matches!(&s.ui.dialog, Some(Dialog::Form(f)) if f.values[0]=="Alice"));
        s.tab_focus(false);
        assert!(!s.wants_text());
        s.key(Keycode::Right, None);
        s.tab_focus(false);
        assert!(matches!(&s.ui.dialog, Some(Dialog::Form(f)) if f.field==0));
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn les_accents_decomposes_survivent_a_la_saisie_au_classement_et_a_la_reprise() {
        let (mut game, dir) = make("accents-decomposes");
        game.key(Keycode::F2, None);
        win(&mut game, 1, 54);
        game.command(Command::Save, None);
        game.modal_text("Chloe");
        game.modal_text("\u{301} Mu\u{308}ller");
        game.select_text();
        assert_eq!(game.selected_name().as_deref(), Some("Chloé Müller"));
        game.key(Keycode::Tab, None);
        game.modal_text("e\u{301}te\u{301}");
        game.key(Keycode::Return, None);
        drop(game);
        let mut reopened = Session::new(Langue::Deutsch);
        reopened.set_preferences(Some(dir.clone()));
        reopened.command(Command::Open, None);
        input(&mut reopened, "Chloé Müller", "été");
        assert_eq!(reopened.profile.player.as_ref().unwrap().name, "Chloé Müller");
        reopened.key(Keycode::F11, None);
        assert!(matches!(reopened.ui.dialog.as_ref(), Some(Dialog::Ranks(rows))
            if rows.len() == 1 && rows[0].name == "Chloé Müller" && rows[0].steps == 54));
        drop(reopened);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn campagne_du_premier_au_cinquantieme_reprise_et_records() {
        let (mut s, d) = make("campagne");
        s.key(Keycode::F2, None);
        s.key(Keycode::PageDown, None);
        assert_eq!(s.game.level, 1);
        for n in 1..=49 {
            win(&mut s, n, 100 + u32::from(n));
            assert_eq!(s.profile.progress.reached, n + 1);
            assert!(s.profile.unsaved);
        }
        s.key(Keycode::F7, None);
        s.key(Keycode::Home, None);
        s.key(Keycode::Return, None);
        assert_eq!(s.game.level, 1);
        win(&mut s, 1, 120);
        assert_eq!(s.profile.progress.best[0], 101);
        s.key(Keycode::PageUp, None);
        win(&mut s, 1, 60);
        assert_eq!(s.profile.progress.best[0], 60);
        s.command(Command::Save, None);
        input(&mut s, "Berti", "Banane");
        assert!(!s.profile.unsaved && s.profile.player.is_some());
        s.command(Command::New, None);
        assert_eq!(s.profile.progress.reached, 1);
        s.command(Command::Open, None);
        input(&mut s, "Berti", "non");
        assert!(
            matches!(s.ui.dialog,Some(Dialog::Form(ref f)) if f.error==Some(Failure::Password))
        );
        s.select_text();
        s.modal_text("Banane");
        s.key(Keycode::Return, None);
        assert_eq!(s.game.level, 50);
        win(&mut s, 50, 73);
        assert!(s.page == Page::End);
        s.request(Next::Quit, None);
        s.key(Keycode::Escape, None);
        assert!(!s.exit && s.profile.unsaved);
        s.request(Next::Quit, None);
        s.key(Keycode::Return, None);
        s.finish_profile(true, None);
        assert!(s.exit && !s.profile.unsaved);
        let store = Store::directory(&d);
        let (_, p) = store.load("Berti", "Banane").unwrap();
        assert_eq!(p.score().0, 50);
        assert_eq!(store.ranks().unwrap()[0].floors, 50);
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn raccourcis_des_menus_et_selection_des_champs() {
        let mut session = Session::new(Langue::English);
        session.open_menu(2);
        session.key(Keycode::A, None);
        assert!(matches!(session.ui.dialog, Some(Dialog::About { .. })));
        session.key(Keycode::Escape, None);
        session.form(FormKind::Create, None);
        session.modal_text("Chloé");
        session.select_text();
        assert_eq!(session.selected_name().as_deref(), Some("Chloé"));
        session.tab_focus(false);
        session.modal_text("été");
        session.select_text();
        assert!(session.selected_name().is_none());
        session.tab_focus(true);
        assert!(matches!(&session.ui.dialog,Some(Dialog::Form(f)) if f.field==0));
    }
    #[test]
    fn confirmation_annulation_de_la_saisie_et_reprise_sans_sauver() {
        let (mut s, d) = make("confirmation");
        s.command(Command::New, None);
        win(&mut s, 1, 54);
        s.command(Command::Open, None);
        s.key(Keycode::Return, None);
        s.key(Keycode::Escape, None);
        assert!(s.ui.dialog.is_none() && s.profile.unsaved && s.game.level == 2);
        s.command(Command::New, None);
        s.key(Keycode::Right, None);
        s.key(Keycode::Return, None);
        assert!(s.game.level == 1 && !s.profile.unsaved);
        assert!(Store::directory(&d).names().unwrap().is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn les_options_en_attente_suivent_leur_ini_et_survivent_a_une_ecriture_concurrente() {
        use std::fs::{self, OpenOptions};
        let (mut s, dir) = make("ini-en-attente");
        let global = dir.join("banana.ini");
        let importe = dir.join("autre.ini");
        fs::write(&global, "[ra banana 1.00]\nbeep=1\nsinglestep=0\nenhancedgraphics=1\n").unwrap();
        fs::write(&importe, "[ra banana 1.00]\nbeep=1\nsinglestep=0\nenhancedgraphics=1\n").unwrap();
        let verrou = OpenOptions::new().create(true).truncate(false).write(true)
            .open(global.with_extension("ini.lock")).unwrap();
        verrou.lock().unwrap();
        s.command(Command::Sound, None);
        s.command(Command::Step, None);
        assert!(s.settings.mute && s.settings.single);
        s.perform(Next::Ini(importe.clone()), None);
        assert!(!s.settings.mute && !s.settings.single);
        s.command(Command::Sound, None);
        s.command(Command::Step, None);
        s.command(Command::Graphics, None);
        s.perform(Next::Ini(global.clone()), None);
        assert!(s.settings.mute && s.settings.single && !s.settings.enhanced);
        s.perform(Next::Ini(importe.clone()), None);
        assert!(s.settings.mute && s.settings.single && !s.settings.enhanced);
        for _ in 0..3 { s.command(Command::Sound,None); }
        assert!(!s.settings.mute);
        // Un autre utilisateur du verrou modifie le fichier avant de le libérer.
        fs::write(&global, "[ra banana 1.00]\nbeep=1\nsinglestep=0\nenhancedgraphics=1\n[personnel]\ncouleur=bleu\n").unwrap();
        drop(verrou);
        let import_store = Store::path(importe.clone());
        std::thread::scope(|scope| {
            scope.spawn(|| import_store.create("Ève", "", &Progress::default()).unwrap());
            s.finish_graphics(true);
        });
        assert_eq!(Store::path(global.clone()).options().unwrap(), Preferences {enhanced:false,sound:false,single:true,easy:false});
        assert_eq!(import_store.options().unwrap(), Preferences {enhanced:true,sound:true,single:true,easy:false});
        assert_eq!(import_store.names().unwrap(), ["Ève"]);
        assert!(fs::read_to_string(global).unwrap().contains("[personnel]\r\ncouleur=bleu"));
        drop(s);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn une_erreur_differee_des_options_est_visible() {
        let (mut s, dir) = make("ini-inaccessible");
        std::fs::create_dir(dir.join("banana.ini.lock")).unwrap();
        s.command(Command::Sound, None);
        assert!(s.settings.mute);
        s.finish_graphics(true);
        assert!(matches!(s.visible_notice(), Some(Texte::Echec)));
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reglages_menus_boutons_et_yeux() {
        let (mut s, d) = make("menu");
        s.key(Keycode::F10, None);
        s.key(Keycode::Right, None);
        s.key(Keycode::Return, None);
        assert!(s.settings.single);
        s.key(Keycode::M, None);
        // Le prochain processus lit la version durable de l’INI.
        s.finish_graphics(true);
        let mut loaded = Session::new(Langue::English);
        loaded.set_preferences(Some(d.clone()));
        assert!(loaded.settings.single && loaded.settings.mute);
        s.game.set_seed(0);
        s.window_down(165, 7, None);
        s.key(Keycode::Up, None);
        s.key(Keycode::Return, None);
        assert!(matches!(
            s.ui.dialog,
            Some(Dialog::About { eyes: false, .. })
        ));
        let board = s.game.cells;
        s.update(super::super::PULSE, None);
        assert!(matches!(
            s.ui.dialog,
            Some(Dialog::About { eyes: true, .. })
        ));
        s.update(super::super::PULSE, None);
        assert!(matches!(
            s.ui.dialog,
            Some(Dialog::About { eyes: false, .. })
        ));
        assert_eq!(board, s.game.cells);
        let r = box_rect(0, 1);
        s.window_down(r.0 + 2, r.1 + BAR_Y + 3, None);
        s.window_up(0, 0, None);
        assert!(s.ui.dialog.is_some());
        s.window_down(r.0 + 2, r.1 + BAR_Y + 3, None);
        s.window_up(r.0 + 2, r.1 + BAR_Y + 3, None);
        assert!(s.ui.dialog.is_none());
        s.command(Command::New, None);
        s.turn.pending.push_back(Some(Direction::Down));
        s.open_menu(1);
        assert!(s.turn.pending.is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }
}
