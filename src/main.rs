#![forbid(unsafe_code)]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod audio;
mod dispatch;
mod editeur;
mod illustrations;
mod interface;
mod journal;
mod langues;
mod legacy;
mod manettes;
mod manuel;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod menus_natifs;
mod mesures;
mod profils;
mod px;
mod rejeu;
mod planificateur;
mod police;
mod screen;
mod session;
mod solution;
mod validation;

use audio::Sounds;
use banana_fr::Game;
use interface::{Command, Dialog, Next, BAR};
use langues::{Langue, Texte, LANGUES};
use legacy::Progress;
use planificateur::Planner;
use profils::{OptionsWriter, Store};
use screen::{Art, WindowCanvas, H, W};
use sdl3::keyboard::Keycode;
use session::{Page, Session, PULSE, SCREENS_CHECK, START_PULSES};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[cfg(any(test, target_os = "macos"))]
fn opening_size(logical: (u32, u32), available: (u32, u32)) -> (u32, u32) {
    let (w, h) = logical;
    // The original window opened at 2× logical size. Scale each side by √2 to double its area.
    let target_scale = 2.0 * std::f64::consts::SQRT_2;
    let scale = target_scale
        .min(f64::from(available.0) / f64::from(w))
        .min(f64::from(available.1) / f64::from(h));
    (
        (f64::from(w) * scale).round().max(1.0) as u32,
        (f64::from(h) * scale).round().max(1.0) as u32,
    )
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let sdl = sdl3::init()?;
    let video = sdl.video()?;
    let mut args: Vec<_> = std::env::args_os().collect();
    let classic = args.iter().any(|a| a == "--classique");
    args.retain(|a| a != "--classique");
    let demo = args.get(1).is_some_and(|s| s == "--capturer-demo");
    let recording = demo || args.get(1).is_some_and(|s| s == "--capturer-marche");
    let trace = args.get(1).is_some_and(|s| s == "--trace-messages");
    if trace {
        args.remove(1);
    }
    let actors = args.get(1).is_some_and(|s| s == "--verifier-acteurs");
    let blocks = args.get(1).is_some_and(|s| s == "--comparer-blocs");
    let junctions = args.get(1).is_some_and(|s| s == "--capturer-jonctions-svg");
    let resize = args.get(1).is_some_and(|s| s == "--verifier-fenetre");
    let easy = args.get(1).is_some_and(|s| s == "--verifier-mode-facile");
    let gamepad = args.get(1).is_some_and(|s| s == "--verifier-manette");
    let switch_timing = args.get(1).is_some_and(|s| s == "--mesurer-bascule");
    let timing = args.get(1).is_some_and(|a| a == "--mesurer-animation");
    let gallery = args.get(1).is_some_and(|s| s == "--verifier-interface");
    let check = gallery || args.get(1).is_some_and(|s| s == "--verifier");
    let benchmark = args
        .get(1)
        .is_some_and(|s| s == "--mesurer" || s == "--verifier-plateaux");
    let scale = if junctions { 4 } else if check || benchmark || switch_timing || resize || blocks || easy || gamepad { 1 } else { 2 };
    // The benchmark uses the same canvas dimensions as the earlier renderer.
    let height = if benchmark { H } else { H + BAR };
    let diagnostic = check || benchmark || recording || switch_timing || resize || actors || blocks || junctions || easy || gamepad;
    let interactive = !(diagnostic || timing);
    let fit_cocoa = cfg!(target_os = "macos") && interactive && video.current_video_driver() == "cocoa";
    let fit_windows = cfg!(target_os = "windows") && interactive && video.current_video_driver() == "windows";
    let mut initial = (W * scale, height * scale);
    // La capture demande quatre pixels physiques par unité. Cocoa mesure la fenêtre en points.
    let capture_cocoa = junctions && video.current_video_driver() == "cocoa";
    if capture_cocoa {
        let density = video.get_primary_display()?.get_mode()?.pixel_density.max(1.0);
        initial = ((px::fs(initial.0) / density).round() as u32, (px::fs(initial.1) / density).round() as u32);
    }
    if interactive && !fit_cocoa && !fit_windows
        && let Ok(bounds) = video.get_primary_display().and_then(|d| d.get_usable_bounds()) {
        let k = (px::fs(bounds.width().saturating_sub(12)) / px::fs(W))
            .min(px::fs(bounds.height().saturating_sub(32)) / px::fs(height))
            .clamp(0.25, 2.0);
        initial = ((px::fs(W) * k).floor() as u32, (px::fs(height) * k).floor() as u32);
    }
    let mut builder = video.window("Banana", initial.0, initial.1);
    builder.position_centered().resizable();
    if fit_cocoa || fit_windows { builder.hidden(); }
    if !(blocks || junctions) || capture_cocoa { builder.high_pixel_density(); }
    let w = builder.build().map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    let mut w = w;
    #[cfg(target_os = "macos")]
    if fit_cocoa {
        let title = banana_sdl_platform::constrain_game_window(&w, W, height)?;
        if let Ok(bounds) = w.get_display().and_then(|d| d.get_usable_bounds()) {
            let available = (bounds.width(), bounds.height().saturating_sub(title));
            let (width, content_height) = opening_size((W, height), available);
            w.set_size(width, content_height)?;
            let x = bounds.x() + px::at(available.0.saturating_sub(width) / 2);
            let y = bounds.y() + px::at(title) + px::at(available.1.saturating_sub(content_height) / 2);
            if !w.set_position(x.into(), y.into()) { return Err(sdl3::get_error().into()); }
        }
        if !w.show() { return Err(sdl3::get_error().into()); }
    }
    let driver = if diagnostic && std::env::var_os("SDL_RENDER_DRIVER").is_none() {
        Some(c"software")
    } else {
        None
    };
    let (mut canvas, metal_resize) =
        banana_sdl_platform::game_renderer(w, driver, interactive, W, height)?;
    canvas.set_logical_size(
        W,
        height,
        sdl3::sys::render::SDL_LOGICAL_PRESENTATION_LETTERBOX,
    )?;
    let factory = canvas.texture_creator();
    if blocks {
        let manifest = args.get(2).ok_or("--comparer-blocs <scenes.tsv> [captures]")?;
        return validation::blocks(&mut canvas, &factory, Path::new(manifest), args.get(3).map(Path::new));
    }
    if junctions {
        let output = args.get(2).ok_or("--capturer-jonctions-svg <dossier>")?;
        return validation::svg_junctions(&mut canvas, &factory, Path::new(output));
    }
    let mut sess = Session::new(Langue::du_systeme());
    if !(check || benchmark || recording || timing || switch_timing || resize || actors || easy || gamepad) {
        let preferences = sdl3::filesystem::get_pref_path("Banana", "BananaFR").ok();
        if let Some(directory) = &preferences {
            journal::open(PathBuf::from(directory));
            journal::set_context(video.current_video_driver(), &canvas.renderer_name);
        }
        sess.set_preferences(preferences);
    }
    if classic {
        sess.settings.enhanced = false;
    }
    sess.set_refresh(canvas.window());
    if trace {
        sess.dispatch_hook = dispatch::DispatchHook::stderr();
    }
    let mut art = Art::load(&factory, !sess.settings.enhanced)?;
    if actors { return validation::actors(&mut canvas, &mut art, args.get(2).map(Path::new)); }
    if resize { return validation::resize(&mut canvas, &mut art, &video, args.get(2).map(Path::new)); }
    if easy { return validation::easy_mode(&mut canvas, &mut art, &video, &sdl, args.get(2).map(Path::new)); }
    if gamepad { return validation::gamepad(&canvas, &video, &sdl); }
    if switch_timing { return validation::switch_timing(&mut canvas, &mut art, &video); }
    if timing {
        return validation::timing(&mut canvas, &mut art);
    }
    if demo {
        return validation::demo(&mut canvas, &mut art, args.get(2).map(Path::new));
    }
    if recording {
        let target = args.get(2).ok_or("--capturer-marche <dossier>")?;
        return validation::walk(&mut canvas, &mut art, Path::new(target));
    }
    if benchmark {
        return mesures::run(&mut canvas, &mut art, args[1] == "--verifier-plateaux");
    }
    let sounds = match Sounds::open(&sdl) {
        Ok(s) => Some(s),
        Err(e) if check => return Err(e),
        Err(e) => {
            eprintln!("Audio indisponible : {e}");
            journal::note(format!("Son indisponible : {e}"));
            None
        }
    };
    if !check {
        sess.game
            .set_seed(banana_sdl_platform::local_dos_seed().unwrap_or_default());
    }
    let mut events = sdl.event_pump()?;
    if check {
        validation::graphics_switch(&mut canvas, &mut art, &video)?;
        validation::interface(
            &mut canvas,
            &mut art,
            sounds.as_ref(),
            &video,
            &sess.dispatch_hook,
            if gallery {
                args.get(2).map(Path::new)
            } else {
                None
            },
        )?;
        sess.draw(&mut canvas, &mut art)?;
        canvas.present();
        sess.key(Keycode::Return, sounds.as_ref());
        sess.key(Keycode::Up, sounds.as_ref());
        sess.update(PULSE * u32::from(START_PULSES + 1), sounds.as_ref());
        if sess.game.level != 1 || sess.game.steps != 1 {
            return Err("Échec du premier déplacement".into());
        }
        sess.update(PULSE * 3, sounds.as_ref());
        // Vérifie chaque langue dans les écrans qui ont du texte et leurs graphismes natifs.
        for lang in LANGUES {
            manuel::chemin(lang, true)?;
            manuel::chemin(lang, false)?;
            let mut labels = Session::new(lang);
            labels.settings.enhanced = art.smooth();
            labels.draw(&mut canvas, &mut art)?;
            labels.key(Keycode::F4, None);
            labels.draw(&mut canvas, &mut art)?;
            labels.key(Keycode::Return, None);
            labels.draw(&mut canvas, &mut art)?;
            labels.key(Keycode::Escape, None);
            labels.draw(&mut canvas, &mut art)?;
            labels.key(Keycode::Escape, None);
            labels.key(Keycode::F1, None);
            labels.draw(&mut canvas, &mut art)?;
            labels.key(Keycode::F1, None);
            labels.key(Keycode::F2, None);
            labels.key(Keycode::P, None);
            labels.draw(&mut canvas, &mut art)?;
            labels.page = Page::End;
            labels.paused = false;
            labels.draw(&mut canvas, &mut art)?;
            if gallery {
                validation::capture(&canvas, args.get(2).map(Path::new), lang, "fin")?;
            }
        }
        for n in 0..=50 {
            let g = Game::new(n).unwrap();
            art.board(&mut canvas, &g, 0)?;
        }
        sess.draw(&mut canvas, &mut art)?;
        if let Some(file) = args.get(2).filter(|_| !gallery) {
            canvas.read_pixels(None)?.save_bmp(Path::new(file))?;
        }
        canvas.present();
        // La sortie son se referme, puis se rouvre au son suivant.
        if let Some(sounds) = &sounds {
            sounds.release();
            if sounds.idle_deadline().is_some() {
                return Err("La sortie son reste ouverte".into());
            }
            sounds.play("CLICK");
            if sounds.idle_deadline().is_none() {
                return Err("La sortie son ne se rouvre pas".into());
            }
        }
        println!(
            "SDL {} / {}. Langue système = {}. Treize langues, menus et dialogues, clignement vérifié, titre, aide, options, pause, fin, 51 grilles, déplacement, 12 WAV et sortie son rouverte.",
            video.current_video_driver(),
            canvas.renderer_name,
            sess.settings.system_language.code()
        );
        return Ok(());
    }
    sess.synchronize(&canvas);
    // Le guide du mode facile cherche sur son propre fil ; chaque réponse réveille la boucle.
    let event_subsystem = sdl.event()?;
    event_subsystem.register_custom_event::<planificateur::Wake>()?;
    let wake = event_subsystem.event_sender();
    sess.turn.planner = Planner::threaded(Box::new(move || {
        let _ = wake.push_custom_event(planificateur::Wake);
    }));
    if args.get(1).is_some_and(|v| v == "--ini") {
        if let Some(p) = args.get(2) {
            sess.request(Next::Ini(PathBuf::from(p)), sounds.as_ref());
        } else {
            return Err("--ini <file.ini>".into());
        }
    }
    let window_id = canvas.window().id();
    let frame = std::cell::RefCell::new(PlayFrame {
        sess: &mut sess, canvas: &mut canvas, art, sounds: sounds.as_ref(), last: Instant::now(), metal_resize,
    });
    let failure = std::cell::RefCell::new(None);
    let playing = banana_sdl_platform::with_live_resize(window_id, || {
        // An expose generated recursively by SDL while painting needs no second draw.
        if let Ok(mut frame) = frame.try_borrow_mut()
            && failure.borrow().is_none() && !frame.sess.window.minimized {
            frame.advance_clock(None);
            *failure.borrow_mut() = frame.present().err();
        }
    }, || interactive_loop(&frame, &sdl, &video, &mut events, &failure));
    drop(frame);
    if let Err(error) = playing.unwrap_or_else(|e| Err(e.into())) {
        let mut profile = match sess.ui.dialog.take() {
            Some(Dialog::Saving(profile)) => Some(profile),
            _ => None,
        };
        if profile.is_none() && !sess.profile.options_writer.as_ref().is_some_and(OptionsWriter::busy) {
            return Err(error);
        }
        eprintln!("Banana : {error}. Les écritures en cours se terminent.");
        journal::note(format!("Arrêt sur erreur : {error} ; les écritures en cours se terminent."));
        if !canvas.window_mut().hide() {
            // La destruction retire également la fenêtre si SDL ne peut plus la masquer.
            drop(factory);
            drop(canvas);
        }
        loop {
            if profile.as_ref().is_some_and(interface::Saving::is_finished)
                && profile.take().is_some_and(|mut saving| saving.wait_result().is_err())
            {
                eprintln!("Banana : impossible d’enregistrer le profil.");
                journal::note("Profil non enregistré à l’arrêt.");
            }
            let options_busy = sess.profile.options_writer.as_mut().is_some_and(|writer| {
                if writer.complete(false).is_err() {
                    eprintln!("Banana : impossible d’enregistrer les options.");
                    journal::note("Options non enregistrées à l’arrêt.");
                }
                writer.busy()
            });
            if !options_busy && profile.is_none() { break; }
            // Traiter les rappels natifs sans rejouer les commandes d'une fenêtre fermée.
            events.wait_event_timeout_ms(25);
        }
        return Err("arrêt après traitement des écritures en cours".into());
    }
    if let Some(writer) = sess.profile.options_writer.as_mut() {
        writer.complete(true).map_err(|_| "Impossible d’enregistrer les options du jeu")?;
    }
    Ok(())
}

struct PlayFrame<'a, 'tex> {
    sess: &'a mut Session,
    canvas: &'a mut WindowCanvas,
    art: Art<'tex>,
    sounds: Option<&'a Sounds>,
    last: Instant,
    metal_resize: Option<banana_sdl_platform::MetalResize>,
}
impl PlayFrame<'_, '_> {
    fn advance_clock(&mut self, deadline: Option<Duration>) -> bool {
        let now = Instant::now();
        let dt = now.duration_since(self.last);
        self.last = now;
        self.sess.timer_update(dt, deadline.is_some_and(|d| dt >= d), self.sounds)
    }
    fn sync_presentation(&mut self) -> Result<(), screen::Error> {
        if self.metal_resize.as_ref().is_some_and(|resize| resize.presentation_changed()) {
            self.canvas.set_logical_size(0, 0, sdl3::sys::render::SDL_LOGICAL_PRESENTATION_DISABLED)?;
            self.canvas.set_logical_size(W, H + BAR, sdl3::sys::render::SDL_LOGICAL_PRESENTATION_LETTERBOX)?;
        }
        Ok(())
    }
    fn present(&mut self) -> Result<(), screen::Error> {
        self.sync_presentation()?;
        let started = Instant::now();
        if self.sess.pacing.synchronized_present && self.sess.animation_clock().is_some()
            && banana_sdl_platform::acquerir_image_metal(self.canvas) {
            self.advance_clock(None);
        }
        self.sess.draw(self.canvas, &mut self.art)?;
        if !self.canvas.present() { return Err(sdl3::get_error().into()); }
        self.sess.observe_present(started.elapsed());
        Ok(())
    }
}

fn interactive_loop<'tex>(
    frame: &std::cell::RefCell<PlayFrame<'_, 'tex>>,
    sdl: &sdl3::Sdl,
    video: &sdl3::VideoSubsystem,
    events: &mut sdl3::EventPump,
    failure: &std::cell::RefCell<Option<screen::Error>>,
) -> Result<(), screen::Error> {
    use sdl3::event::{Event, WindowEvent};
    use sdl3::video::WindowFlags;
    let mut dirty = true;
    // L’autre mode graphique n’est chargé qu’au premier changement, puis gardé : les
    // changements suivants restent immédiats.
    let mut alternate: Option<Art<'tex>> = None;
    // SDL demande d’emblée la précision d’une milliseconde au minuteur de Windows.
    #[cfg(target_os = "windows")]
    let mut timer_precise = true;
    // SDL empêche dès son initialisation la mise en veille de l’écran, même jeu en arrière-plan.
    let mut screen_held = true;
    let mut sound_held = false;
    let mut screens_checked: Option<Instant> = None;
    let mut title_lang = None;
    let mut icon_shown = None;
    let mut text_active = false;
    // Les manettes s’ouvrent après la première image : leur recherche ne retarde pas
    // l’apparition de la fenêtre.
    let mut gamepads: Option<Option<manettes::Manettes>> = None;
    #[cfg(target_os = "macos")]
    let mut system_menus = if video.current_video_driver() == "cocoa" { Some(menus_natifs::Menus::new()?) } else { None };
    #[cfg(target_os = "windows")]
    let mut system_menus = if video.current_video_driver() == "windows" {
        let mut active = frame.borrow_mut();
        let PlayFrame { sess, canvas, .. } = &mut *active;
        sdl3::hint::set("SDL_WINDOWS_ENABLE_MENU_MNEMONICS", "1");
        let mut menus = menus_natifs::Menus::new_for_window(canvas.window(), (W, H + BAR))?;
        menus.update(sess)?;
        menus.fit_window()?;
        if !canvas.window_mut().show() { return Err(sdl3::get_error().into()); }
        Some(menus)
    } else { None };
    'running: loop {
        let (deadline, wait) = {
            let mut active = frame.borrow_mut();
            let PlayFrame { sess, canvas, art, sounds, .. } = &mut *active;
            if sess.exit { break; }
            #[cfg(target_os = "macos")]
            if let Some(menus) = &mut system_menus { menus.update(sess); }
            #[cfg(target_os = "windows")]
            if let Some(menus) = &mut system_menus { menus.update(sess)?; }
            if art.smooth() != sess.settings.enhanced {
                if alternate.is_none() {
                    alternate = Some(art.alternate()?);
                }
                if let Some(other) = alternate.as_mut() {
                    art.select(other, sess.settings.enhanced);
                }
                dirty = true;
            }
            if text_active != sess.wants_text() {
                text_active = sess.wants_text();
                let input = video.text_input();
                if text_active { input.start(canvas.window()); } else { input.stop(canvas.window()); }
            }
            if icon_shown != Some(sess.window.icon_blink) {
                let _ = canvas.window_mut().set_icon(art.icon(sess.window.icon_blink));
                icon_shown = Some(sess.window.icon_blink);
            }
            let language = sess.language();
            if title_lang != Some(language) {
                canvas.window_mut().set_title(language.texte(Texte::Titre)).map_err(|e| e.to_string())?;
                title_lang = Some(language);
            }
            // Pendant une partie au premier plan, l’écran reste allumé et la sortie son ouverte.
            // Le reste du temps, l’écran s’éteint selon les réglages du système, et la sortie se
            // referme après un silence, ce qui laisse l’ordinateur se mettre en veille.
            let focused = WindowFlags::from(canvas.window().window_flags()).contains(WindowFlags::INPUT_FOCUS);
            if !(focused && sess.playing()) && screens_checked.is_none_or(|at| at.elapsed() >= SCREENS_CHECK) {
                screens_checked = Some(Instant::now());
                let asleep = banana_sdl_platform::ecrans_en_veille();
                dirty |= sess.window.screens_asleep && !asleep;
                sess.window.screens_asleep = asleep;
            }
            let playing = focused && sess.playing();
            if playing != screen_held {
                let _ = if playing { video.disable_screen_saver() } else { video.enable_screen_saver() };
                screen_held = playing;
            }
            let mut release = None;
            if let Some(sounds) = *sounds {
                let hold = playing && !sess.settings.mute;
                if hold != sound_held {
                    // Rouverte dès la reprise, la sortie est prête pour le son suivant ; à la
                    // sortie de la partie, le silence ne compte qu’à partir de maintenant.
                    if hold { let _ = sounds.wake(); } else { sounds.extend(); }
                    sound_held = hold;
                }
                if let Some(at) = sounds.idle_deadline().filter(|_| !hold) {
                    release = Some(at.saturating_duration_since(Instant::now())).filter(|left| !left.is_zero());
                    if release.is_none() { sounds.release(); }
                }
            }
            if dirty && !sess.window.minimized && !sess.hidden() { active.present()?; }
            if gamepads.is_none() { gamepads = Some(manettes::Manettes::ouvrir(sdl)); }
            let deadline = active.sess.next_redraw();
            #[cfg(target_os = "windows")]
            {
                // SDL règle par défaut le minuteur de Windows à la milliseconde, ce qui coûte de
                // l’énergie tant que le jeu tourne. Il n’en a besoin que si une attente doit
                // rythmer l’animation, sans synchronisation verticale.
                let precise = active.sess.timer_paced();
                if precise != timer_precise {
                    sdl3::hint::set("SDL_TIMER_RESOLUTION", if precise { "1" } else { "0" });
                    timer_precise = precise;
                }
            }
            let wait = deadline.map(|d| d.saturating_sub(active.last.elapsed()));
            // Écrans éteints, un coup d’œil par seconde suffit pour reprendre à leur réveil.
            let recheck = active.sess.window.screens_asleep.then_some(SCREENS_CHECK);
            (deadline, [wait, release, recheck].into_iter().flatten().min())
        };
        // The frame is available during both native event pumps, including when
        // Cocoa stays inside one of them until the mouse button is released.
        let event = match wait {
            None => Some(events.wait_event()),
            Some(left) => events.wait_event_timeout_ms(left.as_nanos().div_ceil(1_000_000) as u32),
        };
        dirty = frame.borrow_mut().advance_clock(deadline);
        for event in event.into_iter().chain(events.poll_iter()) {
            let mut active = frame.borrow_mut();
            if active.sess.exit { break 'running; }
            // Carte graphique réinitialisée (pilote mis à jour, processeur graphique relancé) :
            // toutes les textures sont à recréer. Des cibles de rendu perdues ne demandent que
            // de redessiner le fond du plateau. Une carte perdue pour de bon arrête le jeu.
            match &event {
                Event::RenderDeviceReset { .. } => {
                    journal::note("Carte graphique réinitialisée : textures rechargées.");
                    active.art = active.art.reload()?;
                    alternate = None;
                    dirty = true;
                    continue;
                }
                Event::RenderTargetsReset { .. } => {
                    active.art.forget_layer();
                    dirty = true;
                    continue;
                }
                Event::Unknown { type_, .. } if *type_ == sdl3::sys::events::SDL_EVENT_RENDER_DEVICE_LOST.0 => {
                    journal::note("Carte graphique perdue.");
                    return Err("La carte graphique ne répond plus : relance Banana.".into());
                }
                _ => {}
            }
            if matches!(event, Event::MouseButtonDown { .. } | Event::MouseButtonUp { .. } | Event::MouseMotion { .. }) {
                active.sync_presentation()?;
            }
            match &event {
                Event::GamepadAdded { which, .. } => {
                    if let Some(Some(pads)) = &mut gamepads { pads.brancher(*which); }
                    continue;
                }
                Event::GamepadRemoved { which, .. } => {
                    if let Some(Some(pads)) = &mut gamepads { pads.debrancher(*which); }
                    active.sess.sticks.oublie(*which);
                    continue;
                }
                _ => {}
            }
            let PlayFrame { sess, canvas, sounds, .. } = &mut *active;
            #[cfg(target_os = "windows")]
            if let Event::KeyDown { keycode: Some(Keycode::Return), keymod, repeat: false, .. } = &event
                && keymod.intersects(sdl3::keyboard::Mod::LALTMOD | sdl3::keyboard::Mod::RALTMOD)
                && let Some(menus) = &mut system_menus {
                menus.toggle_fullscreen()?;
                dirty = true;
                continue;
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            if system_menus.as_ref().is_some_and(|menus| menus.dispatch(&event,sess,*sounds)) {
                dirty = true;
                continue;
            }
            if let Event::Window { win_event, .. } = &event {
                let flags = WindowFlags::from(canvas.window().window_flags());
                let hidden = flags.intersects(WindowFlags::OCCLUDED | WindowFlags::HIDDEN);
                dirty |= sess.window.occluded && !hidden;
                sess.window.occluded = hidden;
                if matches!(win_event, WindowEvent::DisplayChanged(_)) {
                    sess.synchronize(canvas);
                    dirty = true;
                }
            }
            match sess.handle_event(event, canvas, video, *sounds) {
                dispatch::EventResult::Handled => dirty = true,
                dispatch::EventResult::Ignored => (),
                dispatch::EventResult::Exit => break 'running,
            }
        }
        if let Some(error) = failure.take() { return Err(error); }
    }
    Ok(())
}
/// Contrôle un fichier d’étage sans fenêtre : 0 s’il peut se terminer, 1 s’il est illisible,
/// injouable ou insoluble, 2 si le solveur n’a pas pu conclure.
fn verifier_etage(chemin: &Path) -> i32 {
    use editeur::Avis;
    let cases = match editeur::lire_fichier(chemin) {
        Ok(cases) => cases,
        Err(e) => {
            eprintln!("Banana : {e}");
            return 1;
        }
    };
    if let Some(defaut) = banana_fr::grille::defaut(&cases) {
        eprintln!("Banana : étage injouable ({defaut:?})");
        return 1;
    }
    match editeur::verifier(&cases) {
        Avis::Soluble(n) => {
            println!("Étage jouable : le solveur le termine en {n} poussées, monstres à part.");
            0
        }
        Avis::Insoluble => {
            println!("Étage insoluble : aucune suite de poussées ne ramasse toutes les peaux.");
            1
        }
        Avis::Indecis => {
            println!("Vérification sans conclusion : le solveur a épuisé son budget.");
            2
        }
    }
}

fn main() {
    // Seul un joueur, et non un contrôle sans fenêtre, reçoit les erreurs graves à l’écran.
    journal::set_player(std::env::args_os().skip(1).all(|a| !a.to_string_lossy().starts_with("--")
        || matches!(a.to_str(), Some("--ini" | "--classique"))));
    journal::install_panic_hook();
    // Le mode graphique n’a pas d’effet sur un rejeu : `--classique` est ignoré ici.
    let options: Vec<_> = std::env::args_os().skip(1).filter(|a| a != "--classique").collect();
    if options.first().is_some_and(|a| a == "--resoudre") {
        if let Err(message) = solution::exporter(&options[1..]) {
            eprintln!("Banana : {message}");
            std::process::exit(1);
        }
        return;
    }
    if options.first().is_some_and(|a| a == "--verifier-rejeu") {
        let resultat = options
            .get(1)
            .ok_or_else(|| String::from("--verifier-rejeu <fichier>"))
            .and_then(|chemin| session::rejeux::verifier(Path::new(&chemin)));
        match resultat {
            Ok(message) => println!("{message}"),
            Err(e) => {
                eprintln!("Banana : {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if options.first().is_some_and(|a| a == "--verifier-etage") {
        let Some(chemin) = options.get(1) else {
            eprintln!("Banana : --verifier-etage <fichier>");
            std::process::exit(1);
        };
        std::process::exit(verifier_etage(Path::new(chemin)));
    }
    if let Err(err) = run() {
        eprintln!("Banana : {err}");
        journal::note(format!("Arrêt sur erreur : {err}"));
        journal::show(&err.to_string());
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Les exécutables de test peuvent être transférés sur un autre ordinateur.
    pub(super) fn dossier_analyse() -> PathBuf {
        std::env::var_os("BANANA_ANALYSE")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                // Le dossier de compilation du Mac ne doit pas figurer dans le binaire du kit.
                let root = std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default();
                PathBuf::from(root).join("analyse")
            })
    }

    pub(super) fn dossier_test(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("banana-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }
    #[test]
    fn la_surface_initiale_double_dans_la_limite_de_lecran() {
        let scene = (W, H + BAR);
        assert_eq!(opening_size(scene, (3840, 2110)), (1516, 1165));
        assert_eq!(opening_size(scene, (2056, 1198)), (1516, 1165));
        assert_eq!(opening_size(scene, (1024, 674)), (877, 674));
        assert_eq!(opening_size(scene, (640, 800)), (640, 492));
    }
}
