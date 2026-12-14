//! Commandes du jeu et suite des dialogues : joueur créé, ouvert ou enregistré, réglages
//! mémorisés, et écritures menées en arrière-plan.
use super::*;

#[derive(Debug)]
pub struct Saving {
    worker: Option<std::thread::JoinHandle<Result<(Player, Progress), Failure>>>,
    form: Option<Form>,
    pub(super) follow: Option<Next>,
}

impl Saving {
    pub(crate) fn is_finished(&self) -> bool {
        self.worker.as_ref().is_none_or(|worker| worker.is_finished())
    }
    pub(crate) fn wait_result(&mut self) -> Result<(Player, Progress), Failure> {
        self.worker.take().ok_or(Failure::Storage)?.join().map_err(|_| Failure::Storage)?
    }
}

impl Drop for Saving {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(super) fn error(l: Langue, e: Failure) -> &'static str {
    match e {
        Failure::Name => l.texte(Texte::NomIncorrect),
        Failure::Password => l.texte(Texte::PasseIncorrect),
        Failure::Exists => l.texte(Texte::Existe),
        Failure::Missing => l.texte(Texte::Introuvable),
        Failure::Damaged => l.texte(Texte::Illisible),
        Failure::Storage => l.texte(Texte::Indisponible),
    }
}

impl Session {
    pub fn command_enabled(&self, cmd: Command) -> bool {
        use Command::*;
        match cmd {
            Save => self.profile.unsaved && !self.profile.practice,
            Pause => self.page == Page::Game,
            Replay => self.rejeu_disponible(),
            Floors => self.profile.progress.reached > 1,
            Password => self.profile.player.is_some() && !self.profile.practice,
            _ => true,
        }
    }
    pub(crate) fn command_checked(&self, cmd: Command) -> Option<bool> {
        match cmd {
            Command::Step => Some(self.settings.single),
            Command::Graphics => Some(self.settings.enhanced),
            Command::Easy => Some(self.settings.easy),
            Command::Sound => Some(!self.settings.mute),
            Command::Pause => Some(self.paused),
            _ => None,
        }
    }
    pub(super) fn db(&self) -> Result<&Store, Failure> {
        self.profile.store.as_ref().ok_or(Failure::Storage)
    }
    pub(super) fn dialog(&mut self, dlg: Dialog) {
        if let Dialog::Levels(selected) = &dlg {
            self.ui.level_first = selected.saturating_sub(3).max(1)
                .min(self.profile.progress.reached.saturating_sub(6).max(1));
        }
        self.ui.wheel_remainder = 0.0;
        self.ui.menu = None;
        self.ui.dialog = Some(dlg);
        self.ui.pressed = None;
        self.ui.button = 0;
        self.halt();
    }
    pub(super) fn form(&mut self, kind: FormKind, follow: Option<Next>) {
        let names = if kind == FormKind::Open {
            match self.db().and_then(Store::names) {
                Ok(n) => n,
                Err(e) => {
                    self.dialog(Dialog::Error(e));
                    return;
                }
            }
        } else {
            Vec::new()
        };
        self.dialog(Dialog::Form(Form {
            kind,
            values: Default::default(),
            field: 0,
            cursor: [0; 2],
            anchor: None,
            error: None,
            names,
            pick: None,
            follow,
        }));
    }
    fn after_save(&mut self, follow: Option<Next>, a: Option<&Sounds>) {
        self.profile.unsaved = false;
        self.ui.dialog = None;
        self.mark(Texte::ProfilSauve);
        if let Some(action) = follow {
            self.perform(action, a);
        }
    }
    pub(crate) fn waiting_write(&self) -> bool {
        matches!(self.ui.dialog, Some(Dialog::Saving(_) | Dialog::Closing))
    }
    pub(crate) fn write_panel_visible(&self) -> bool {
        self.waiting_write() && self.ui.write_elapsed >= Duration::from_millis(150)
    }
    pub(crate) fn tick_write(&mut self, dt: Duration) {
        if self.waiting_write() { self.ui.write_elapsed = self.ui.write_elapsed.saturating_add(dt); }
    }
    pub(crate) fn finish_quit(&mut self) {
        if self.profile.options_writer.as_ref().is_some_and(OptionsWriter::busy) {
            if !matches!(self.ui.dialog, Some(Dialog::Closing)) { self.ui.write_elapsed = Duration::ZERO; }
            self.ui.hud_pressed = None;
            self.ui.pressed = None;
            self.ui.dialog = Some(Dialog::Closing);
        } else if std::mem::take(&mut self.profile.options_failed) {
            self.dialog(Dialog::Error(Failure::Storage));
        } else {
            self.exit = true;
        }
    }
    fn profile_error(&mut self, form: Option<Form>, error: Failure) {
        if let Some(mut f) = form {
            f.set_field(usize::from(error == Failure::Password && f.kind != FormKind::Password));
            f.error = Some(error);
            self.dialog(Dialog::Form(f));
        } else {
            self.dialog(Dialog::Error(error));
        }
    }
    fn start_profile(&mut self, form: Option<Form>, follow: Option<Next>,
        operation: impl FnOnce(Store, Progress) -> Result<(Player, Progress), Failure> + Send + 'static) {
        let worker = self.db().cloned().and_then(|store| {
            let progress = self.profile.progress.clone();
            std::thread::Builder::new().name("Banana-profil".into())
                .spawn(move || operation(store, progress)).map_err(|_| Failure::Storage)
        });
        match worker {
            Ok(worker) => {
                self.ui.write_elapsed = Duration::ZERO;
                self.ui.hud_pressed = None;
                self.ui.pressed = None;
                self.ui.dialog = Some(Dialog::Saving(Saving { worker: Some(worker), form, follow }));
            }
            Err(error) => self.profile_error(form, error),
        }
    }
    pub(crate) fn finish_profile(&mut self, wait: bool, a: Option<&Sounds>) {
        let Some(Dialog::Saving(saving)) = &self.ui.dialog else { return };
        if !wait && !saving.is_finished() { return; }
        let Some(Dialog::Saving(mut saving)) = self.ui.dialog.take() else { unreachable!() };
        match saving.wait_result() {
            Ok((player, progress)) => {
                self.profile.player = Some(player);
                self.profile.progress = progress;
                self.after_save(saving.follow.take(), a);
            }
            Err(error) => {
                let mut form = saving.form.take();
                if let Some(f) = &mut form { f.follow = saving.follow.take(); }
                self.profile_error(form, error);
            }
        }
    }
    pub(super) fn save_profile(&mut self, follow: Option<Next>) {
        if let Some(player) = self.profile.player.clone() {
            self.start_profile(None, follow, move |store, progress| {
                let merged = store.save(&player, &progress)?;
                Ok((player, merged))
            });
        } else {
            self.form(FormKind::Create, follow);
        }
    }
    pub fn request(&mut self, n: Next, a: Option<&Sounds>) {
        self.ui.menu = None;
        if let Some(Dialog::Saving(saving)) = &mut self.ui.dialog {
            if saving.follow.is_none() || matches!(n, Next::Quit) {
                saving.follow = Some(n);
            }
            return;
        }
        if matches!(self.ui.dialog, Some(Dialog::Closing)) { return; }
        if self.profile.unsaved && !self.profile.practice {
            self.dialog(Dialog::Confirm(n));
        } else {
            self.perform(n, a);
        }
    }
    pub(super) fn perform(&mut self, n: Next, a: Option<&Sounds>) {
        self.ui.dialog = None;
        match n {
            Next::New => {
                self.profile.progress = Progress::default();
                self.profile.player = None;
                self.profile.practice = false;
                self.profile.unsaved = false;
                self.load(1, a);
            }
            Next::Open => self.form(FormKind::Open, None),
            Next::Quit => self.finish_quit(),
            Next::Practice(level) => {
                self.profile.progress = Progress {
                    reached: 50,
                    ..Default::default()
                };
                self.profile.player = None;
                self.profile.practice = true;
                self.profile.unsaved = false;
                self.load(level, a);
            }
            Next::Ini(path) => {
                let db = Store::path(path);
                let pending = self.profile.options_writer.as_mut().map_or(Ok(()), |writer| writer.complete(false));
                match pending.and_then(|_| self.read_options(&db)) {
                    Ok(prefs) => {
                        self.profile.store = Some(db);
                        self.settings.single = prefs.single;
                        self.set_muted(!prefs.sound, a);
                        self.profile.progress = Progress::default();
                        self.profile.player = None;
                        self.profile.practice = false;
                        self.profile.unsaved = false;
                        self.load(0, a);
                        self.form(FormKind::Open, None);
                    }
                    Err(e) => self.dialog(Dialog::Error(e)),
                }
            }
        }
    }
    pub fn command(&mut self, cmd: Command, a: Option<&Sounds>) {
        self.observe(crate::dispatch::Message::Command(cmd), "command");
        use Command::*;
        self.ui.menu = None;
        if self.waiting_write() {
            if cmd == Quit { self.request(Next::Quit, a); }
            return;
        }
        if !self.command_enabled(cmd) {
            return;
        }
        match cmd {
            New => self.request(Next::New, a),
            Open => self.request(Next::Open, a),
            Quit => self.request(Next::Quit, a),
            Save => self.save_profile(None),
            Pause => {
                self.paused = !self.paused;
                self.halt();
            }
            Replay => self.revoir(a),
            Editor => self.ouvrir_editeur(None),
            Graphics => {
                self.settings.enhanced = !self.settings.enhanced;
                self.save_setting(Setting::Graphics, self.settings.enhanced);
            }
            Easy => {
                self.settings.easy = !self.settings.easy;
                self.halt();
                self.mark(if self.settings.easy {
                    Texte::FacileOn
                } else {
                    Texte::FacileOff
                });
                self.save_setting(Setting::Easy, self.settings.easy);
            }
            Step => {
                self.settings.single = !self.settings.single;
                self.halt();
                self.mark(if self.settings.single {
                    Texte::Pas
                } else {
                    Texte::Continu
                });
                self.save_setting(Setting::Step, self.settings.single);
            }
            Sound => {
                self.set_muted(!self.settings.mute, a);
                self.mark(if self.settings.mute {
                    Texte::SonOff
                } else {
                    Texte::SonOn
                });
                self.save_setting(Setting::Sound, !self.settings.mute);
            }
            Floors => self.dialog(Dialog::Levels(
                self.game.level.clamp(1, self.profile.progress.reached),
            )),
            Password => self.form(FormKind::Password, None),
            Scores => match self.db().and_then(Store::ranks) {
                Ok(r) => {
                    self.play(a, "CHART");
                    self.dialog(Dialog::Ranks(r));
                }
                Err(e) => self.dialog(Dialog::Error(e)),
            },
            Language => self.open_languages(false),
            Help(i) => {
                if crate::manuel::rubrique(self.language(), self.settings.enhanced, Some(i)).is_err() {
                    self.mark(Texte::ManuelIndisponible);
                }
            }
            About => {
                self.play(a, "ABOUT");
                self.dialog(Dialog::About {
                    eyes: false,
                    previous: false,
                    elapsed: Duration::ZERO,
                });
            }
        }
    }
    pub(crate) fn read_options(&self, store: &Store) -> Result<Preferences, Failure> {
        match &self.profile.options_writer {
            Some(writer) => writer.options(store),
            None => store.options(),
        }
    }
    fn save_setting(&mut self, setting: Setting, value: bool) {
        // Les deux réglages propres à ce portage restent dans les préférences du jeu,
        // même quand un fichier INI de 1992 est ouvert pour les profils.
        let store = match setting {
            Setting::Graphics | Setting::Easy => self.profile.settings_store.as_ref(),
            _ => self.profile.store.as_ref(),
        };
        let Some(store) = store else {
            self.profile.options_failed = true;
            self.mark(Texte::Echec);
            return;
        };
        if self.profile.options_writer.is_none() {
            self.profile.options_writer = OptionsWriter::new().ok();
        }
        if self.profile.options_writer.as_mut().is_none_or(|writer| writer.save(store, setting, value).is_err()) {
            self.profile.options_failed = true;
            self.mark(Texte::Echec);
        }
    }
    fn set_muted(&mut self, muted: bool, sounds: Option<&Sounds>) {
        self.settings.mute = muted;
        if muted && let Some(sounds) = sounds { sounds.stop(); }
    }
    pub(super) fn submit(&mut self, f: Form, a: Option<&Sounds>) {
        match f.kind {
            FormKind::Open => match self.db().and_then(|db| db.load(&f.values[0], &f.values[1])) {
                Ok((player, progress)) => {
                    self.profile.player = Some(player);
                    self.profile.progress = progress;
                    self.profile.unsaved = false;
                    self.profile.practice = false;
                    self.load(self.profile.progress.reached, a);
                }
                Err(error) => self.profile_error(Some(f), error),
            },
            FormKind::Create => {
                let [name, password] = f.values.clone();
                let follow = f.follow.clone();
                self.start_profile(Some(f), follow, move |store, progress| {
                    let player = store.create(&name, &password, &progress)?;
                    Ok((player, progress))
                });
            }
            FormKind::Password => {
                let [old, new] = f.values.clone();
                let current = self.profile.player.clone();
                let follow = f.follow.clone();
                self.start_profile(Some(f), follow, move |store, progress| {
                    store.change_password(&current.ok_or(Failure::Missing)?, &old, &new, &progress)
                });
            }
        }
    }
}
