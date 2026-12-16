use crate::px;
use super::*;
use crate::police;
use crate::tests::dossier_test;

#[test]
fn la_gambade_parcourt_ses_vingt_quatre_poses_en_quatre_cents_ms() {
    for ms in 0..400u32 {
        let frame = screen::BoardFrame {
            phase: ((ms/100+1)%4) as u8,
            fraction: Some(px::fs(ms%100) / 100.0),
            retiring_door: None,
        };
        assert_eq!(frame.gambade_phase(), (ms*24/400) as u8, "t={ms} ms");
    }
    for phase in 0..4 {
        let exact = screen::BoardFrame { phase, fraction: Some(1.0), retiring_door: None };
        assert_eq!(exact.gambade_phase(), phase*6);
        assert_eq!(screen::BoardFrame::key(phase).gambade_phase(), phase*6);
    }
}
#[test]
fn les_options_suspendent_et_reprennent_la_gambade_a_la_meme_pose() {
    let mut game = Session::new(Langue::Francais);
    let prefs = dossier_test("gambade-options");
    game.set_preferences(Some(prefs.clone()));
    game.load(1,None);
    let mut tiles = [0; banana_fr::CELLS];
    tiles[banana_fr::position(9,6).unwrap()] = 1;
    tiles[banana_fr::position(1,1).unwrap()] = 4;
    game.game = Game::from_tiles(1,&tiles);
    game.turn.delay = 0;
    game.settings.single = true;
    game.key(Keycode::Right,None);
    game.update(PULSE + Duration::from_millis(75),None);
    assert_eq!((game.turn.phase,game.pacing.remainder,game.game.steps),(1,Duration::from_millis(75),1));
    game.key(Keycode::F4,None);
    game.update(PULSE*3,None);
    assert!(game.options.is_some());
    game.key(Keycode::F4,None);
    game.key(Keycode::G,None);
    assert!(!game.settings.enhanced);
    assert_eq!((game.turn.phase,game.pacing.remainder,game.game.steps),(1,Duration::from_millis(75),1));
    game.update(Duration::from_millis(25),None);
    game.key(Keycode::G,None);
    assert!(game.settings.enhanced);
    assert_eq!((game.turn.phase,game.pacing.remainder,game.game.steps),(2,Duration::ZERO,1));
    game.update(PULSE*3,None);
    assert_eq!(game.game.steps,1);
    assert!(game.game.motions.is_empty());
    game.finish_graphics(true);
    drop(game);
    std::fs::remove_dir_all(prefs).unwrap();
}
#[test]
fn la_marche_garde_ses_quatre_appuis_a_toutes_les_cadences() {
    for hz in [30u32, 60, 75, 120, 144, 240] {
        let mut seen = [false; 4];
        let mut previous = 24.0;
        for n in 0..((hz*4).div_ceil(10)) {
            let elapsed = f64::from(n) / f64::from(hz);
            let quarters = elapsed * 10.0;
            let row = quarters.floor() as u8;
            let frame = screen::BoardFrame { phase: (row+1)%4,
                fraction: Some(quarters.fract() as f32), retiring_door: None };
            let distance = frame.remaining();
            assert!(distance <= previous+0.001);
            assert!((24.0-distance - (elapsed*60.) as f32).abs()<0.001);
            assert_eq!(frame.actor_phase(),row);
            seen[usize::from(row)] = true;
            previous = distance;
        }
        assert!(seen.into_iter().all(|v| v));
    }
    assert_eq!(simulation_elapsed(Duration::from_millis(142)), Duration::from_millis(142));
    assert_eq!(simulation_elapsed(Duration::from_secs(60)), PULSE);
}

#[test]
fn les_echeances_suivent_les_images_intermediaires_visibles() {
    let mut s = Session::new(Langue::Francais);
    s.load(1, None);
    s.turn.delay = 0;
    let mut tiles = [0; banana_fr::CELLS];
    tiles[0] = 1;
    tiles[4] = 7;
    tiles[9] = 10;
    s.game = Game::from_tiles(1, &tiles);
    for enhanced in [false, true] {
        s.settings.enhanced = enhanced;
        s.turn.phase = 1;
        assert_eq!(s.next_redraw(), Some(PULSE));
        s.game.motions.push(banana_fr::Motion { from: 0, to: 1 });
        assert_eq!(s.next_redraw(), Some(s.pacing.frame_period));
        s.pacing.synchronized_present = true;
        assert_eq!(s.next_redraw(), Some(Duration::ZERO));
        for _ in 0..4 {
            s.observe_present(Duration::from_micros(50));
        }
        assert_eq!(s.next_redraw(), Some(s.pacing.frame_period));
        // Seule une animation rythmée au minuteur demande sa précision à Windows.
        assert!(s.timer_paced());
        s.observe_present(s.pacing.frame_period);
        assert_eq!(s.next_redraw(), Some(Duration::ZERO));
        assert!(!s.timer_paced());
        s.window.occluded = true;
        assert_eq!(s.next_redraw(), Some(PULSE));
        s.window.occluded = false;
        s.options = Some(OptionFocus::Language);
        assert_eq!(s.next_redraw(), None);
        s.options = None;
        s.paused = true;
        assert_eq!(s.next_redraw(), None);
        s.paused = false;
        s.ui.dialog = Some(Dialog::About { eyes: false, previous: false, elapsed: Duration::ZERO });
        assert_eq!(s.next_redraw(), Some(PULSE));
        s.ui.dialog = None;
        s.pacing.synchronized_present = false;
        s.window.occluded = true;
        assert_eq!(s.next_redraw(), Some(PULSE));
        s.window.occluded = false;
        s.game.motions.clear();
        s.turn.retiring_door = Some((15, 19));
        assert_eq!(s.next_redraw(), Some(if enhanced { s.pacing.frame_period } else { PULSE }));
        s.turn.retiring_door = None;
    }
    s.command(Command::About, None);
    s.ui.dialog = Some(Dialog::About { eyes: true, previous: false, elapsed: interface::EYELID - Duration::from_millis(1) });
    assert_eq!(s.next_redraw(), Some(Duration::from_millis(1)));
}

#[test]
fn le_titre_change_a_la_transition_et_la_reprise_evite_un_saut_de_plusieurs_poses() {
    let mut s = Session::new(Langue::Francais);
    s.pacing.page_time = Duration::from_millis(5900);
    assert!(s.timer_update(PULSE, true, None));
    s.load(1, None);
    s.turn.delay = 0;
    s.key(Keycode::Right, None);
    s.timer_update(Duration::from_millis(650), true, None);
    assert_eq!(s.turn.phase, 1);
    assert_eq!(s.pacing.remainder, Duration::ZERO);
    s.paused = true;
    s.mark(Texte::Echec);
    assert!(s.timer_update(Duration::from_secs(5), true, None));
    assert!(s.visible_notice().is_none());
}

#[test]
fn options_au_clavier_et_ecritures_rapides_survivent_a_la_fermeture() {
    let dir = dossier_test("options-clavier");
    let mut game = Session::new(Langue::Francais);
    game.set_preferences(Some(dir.clone()));
    game.key(Keycode::F4, None);
    game.key(Keycode::Right, None);
    assert_eq!(game.options, Some(OptionFocus::Setting(0)));
    for _ in 0..17 { game.key(Keycode::Space, None); }
    game.key(Keycode::Down, None);
    game.key(Keycode::Return, None);
    game.key(Keycode::Escape, None);
    drop(game);
    let mut resumed = Session::new(Langue::Francais);
    resumed.set_preferences(Some(dir.clone()));
    assert!(!resumed.settings.enhanced && resumed.settings.mute);
    drop(resumed);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn changer_de_langue_en_partie_suspend_puis_reprend_le_meme_tour() {
    let dir = dossier_test("options");
    let mut s = Session::new(Langue::Francais);
    s.set_preferences(Some(dir.clone()));
    s.key(Keycode::F2, None);
    s.key(Keycode::Up, None);
    s.update(PULSE * 16, None);
    let (cells, phase, level, steps) = (s.game.cells, s.turn.phase, s.game.level, s.game.steps);
    s.key(Keycode::F4, None);
    assert!(s.next_redraw().is_none());
    s.update(PULSE * 9, None);
    for _ in 0..LANGUES.iter().position(|&l| l == Langue::Deutsch).unwrap() {
        s.key(Keycode::Down, None);
    }
    s.key(Keycode::Return, None);
    assert_eq!(s.language(), Langue::Deutsch);
    assert_eq!(
        (s.game.cells, s.turn.phase, s.game.level, s.game.steps),
        (cells, phase, level, steps)
    );
    assert!(s.animated());
    let mut restarted = Session::new(Langue::Francais);
    restarted.set_preferences(Some(dir.clone()));
    assert_eq!(restarted.language(), Langue::Deutsch);
    s.key(Keycode::P, None);
    s.click(330, 20, None);
    s.click(82, 140, None);
    let english = LANGUES.iter().position(|&l| l == Langue::English).unwrap();
    let screen::RectSpec(x, y, _, _) = screen::option_row(english);
    s.click(x + 2, y + 2, None);
    assert_eq!(s.language(), Langue::English);
    assert!(s.paused && s.next_redraw().is_none());
    s.key(Keycode::F4, None);
    s.key(Keycode::Down, None);
    s.key(Keycode::Escape, None);
    assert_eq!(s.language(), Langue::English);
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn le_mode_systeme_reste_distinct_du_choix_manuel() {
    let dir = dossier_test("systeme");
    let p = dir.join("langue.txt");
    let mut s = Session::new(Langue::English);
    s.set_preferences(Some(dir.clone()));
    assert_eq!(s.language(), Langue::English);
    assert!(!p.exists());
    for (row, langue) in LANGUES.into_iter().enumerate() {
        s.settings.system_language = langue;
        s.key(Keycode::F4, None);
        assert_eq!(s.options, Some(OptionFocus::Language));
        s.key(Keycode::Return, None);
        assert_eq!(s.options, Some(OptionFocus::Languages { row, from_options: true }));
        s.key(Keycode::Escape, None);
        assert_eq!(s.options, Some(OptionFocus::Language));
        s.key(Keycode::Escape, None);
        assert!(!p.exists());
    }
    // Valider la langue déjà cochée la rend explicite, même si macOS change ensuite.
    s.settings.system_language = Langue::English;
    s.key(Keycode::F4, None);
    s.key(Keycode::Return, None);
    s.key(Keycode::Return, None);
    s.settings.system_language = Langue::Francais;
    assert_eq!(s.language(), Langue::English);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "en");
    for langue in LANGUES {
        std::fs::write(&p, langue.code()).unwrap();
        s.set_preferences(Some(dir.clone()));
        assert_eq!(s.settings.language_choice, ChoixLangue::Fixe(langue));
        s.settings.system_language = Langue::Deutsch;
        assert_eq!(s.language(), langue);
    }
    for valeur in ["auto", "inconnu"] {
        std::fs::write(&p, valeur).unwrap();
        let mut reprise = Session::new(Langue::English);
        reprise.set_preferences(Some(dir.clone()));
        assert_eq!(reprise.language(), Langue::English);
        reprise.settings.system_language = Langue::Francais;
        assert_eq!(reprise.language(), Langue::Francais);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn un_marque_page_existant_reste_lisible_apres_le_changement_de_langue() {
    let dir = dossier_test("sauvegarde");
    std::fs::write(dir.join("langue.txt"), "inconnu").unwrap();
    std::fs::write(dir.join("etage.txt"), "17\n").unwrap();
    let mut s = Session::new(Langue::Francais);
    s.set_preferences(Some(dir.clone()));
    assert_eq!(s.language(), Langue::Francais);
    s.key(Keycode::F9, None);
    assert_eq!(s.game.level, 17);
    s.choose_language(Langue::English);
    assert_eq!(
        std::fs::read_to_string(dir.join("etage.txt")).unwrap(),
        "17\n"
    );
    s.key(Keycode::PageDown, None);
    s.key(Keycode::F8, None);
    assert_eq!(
        std::fs::read_to_string(dir.join("etage.txt")).unwrap(),
        "18"
    );
    std::fs::write(dir.join("etage.txt"), "255").unwrap();
    s.key(Keycode::F9, None);
    assert_eq!(s.game.level, 18);
    assert!(matches!(s.notice, Some(Texte::Vide)));
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn echec_decriture_et_delai_de_notification() {
    let mut s = Session::new(Langue::Francais);
    s.choose_language(Langue::English);
    assert!(matches!(s.notice, Some(Texte::Echec)));
    s.paused = true;
    assert_eq!(s.next_redraw(), Some(Duration::from_secs(3)));
    s.update(Duration::from_secs(3), None);
    assert_eq!(s.next_redraw(), None);
    assert_eq!(s.language(), Langue::English);
}
#[test]
fn choix_par_la_souris_et_au_clavier_sur_toutes_les_lignes() {
    let dir = dossier_test("liste-langues");
    let mut s = Session::new(Langue::Francais);
    s.set_preferences(Some(dir.clone()));
    let file = dir.join("langue.txt");
    for (i, langue) in LANGUES.into_iter().enumerate() {
        s.window_down(331, BAR_Y + 24, None);
        assert_eq!(s.options, Some(OptionFocus::Language));
        // Le libellé, le nom et la flèche ouvrent la même liste.
        let (x, y) = [(82, 140), (125, 172), (233, 172)][i % 3];
        s.window_down(x, BAR_Y + y, None);
        assert_eq!(s.options, Some(OptionFocus::Languages { row: s.language_row(), from_options: true }));
        let screen::RectSpec(x, y, w, h) = screen::option_row(i);
        assert!(screen::LANGUAGE_PANEL.contains(x + px::at(w) - 1, y + px::at(h) - 1));
        s.window_down(x + 5, BAR_Y + y + 9, None);
        assert_eq!(s.settings.language_choice, ChoixLangue::Fixe(langue));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), langue.code());
        assert!(s.options.is_none());
        s.key(Keycode::F4, None);
        s.key(Keycode::Return, None);
        s.key(Keycode::Down, None);
        s.key(Keycode::Return, None);
        assert_eq!(s.language(), LANGUES[(i + 1) % LANGUES.len()]);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn menu_langue_et_annulation_ne_modifient_pas_les_reglages() {
    use crate::manettes::touche;
    use sdl3::gamepad::Button;
    let mut s = Session::new(Langue::Francais);
    let pad = |s: &mut Session, button| {
        s.key(touche(button, s.contexte_manette()).unwrap(), None);
    };
    s.window_down(72, 8, None);
    let row = interface::menu(s.language(), 1).iter().position(|c| *c == Command::Language).unwrap();
    s.window_down(86, BAR_Y + 10 + 18 * px::pos(row), None);
    assert_eq!(s.options, Some(OptionFocus::Languages { row: 0, from_options: false }));
    pad(&mut s, Button::DPadUp);
    assert_eq!(s.options, Some(OptionFocus::Languages { row: LANGUES.len()-1, from_options: false }));
    pad(&mut s, Button::East);
    assert!(s.options.is_none());
    s.key(Keycode::F4, None);
    pad(&mut s, Button::South);
    pad(&mut s, Button::DPadDown);
    let screen::RectSpec(x, y, _, _) = screen::CANCEL_LANGUAGE;
    s.window_down(x + 5, BAR_Y + y + 5, None);
    assert_eq!(s.options, Some(OptionFocus::Language));
    s.focus_option(-1);
    assert_eq!(s.options, Some(OptionFocus::Setting(screen::SETTINGS.len()-1)));
    s.key(Keycode::Tab, None);
    pad(&mut s, Button::South);
    s.focus_option(-1);
    // Le clic extérieur revient au panneau sans traverser vers le jeu.
    s.window_down(81, BAR_Y + 252, None);
    assert_eq!(s.options, Some(OptionFocus::Language));
    assert_eq!(s.settings.language_choice, ChoixLangue::Systeme);
    assert!(s.turn.pending.is_empty() && s.visible_notice().is_none());
    pad(&mut s, Button::South);
    pad(&mut s, Button::DPadDown);
    pad(&mut s, Button::South);
    assert_eq!(s.language(), LANGUES[1]);
    assert!(s.options.is_none());
}

#[test]
fn les_noms_de_langue_et_les_reglages_tiennent_dans_les_options() {
    let largeur = px::at(screen::LANGUAGE_CONTROL.2) - 23 - 12;
    for l in LANGUES {
        assert!(police::width(l.nom()) <= largeur, "{}", l.nom());
        assert!(police::width(l.texte(Texte::Langue)) * 2 <= 288, "{l:?}");
        assert!(police::width(l.texte(Texte::Choisir)) <= 380, "{l:?}");
        assert!(police::width(l.texte(Texte::Annuler)) <= px::at(screen::CANCEL_LANGUAGE.2) - 8);
        for commande in screen::SETTINGS {
            let label = commande.label(l);
            assert!(police::width(label) <= px::at(screen::setting_row(0).2) - 26, "{l:?} {label}");
        }
    }
}

#[test]
fn les_commandes_du_jeu_menent_du_titre_au_deuxieme_etage() {
    let mut s = Session::new(Langue::Francais);
    s.key(Keycode::Return, None);
    s.key(Keycode::F5, None);
    s.update(PULSE * u32::from(START_PULSES), None);
    for direction in "RUUUUUURRDDDDDDRRRRDDDDDDRRUUUUUURRRRUUUUUURRDDDDDDRRR".chars() {
        let key = match direction {
            'R' => Keycode::Right,
            'U' => Keycode::Up,
            'D' => Keycode::Down,
            _ => unreachable!(),
        };
        s.key(key, None);
        s.update(PULSE * 4, None);
    }
    assert_eq!(s.game.steps, 54);
    s.update(PULSE, None);
    assert_eq!(s.game.status, Status::Cleared);
    s.update(PULSE * u32::from(END_PULSES), None);
    assert_eq!(s.game.level, 1);
    s.update(PULSE, None);
    assert_eq!(s.game.level, 2);
    assert_eq!(s.game.steps, 0);
}

#[test]
fn la_pause_suspend_la_simulation() {
    let mut s = Session::new(Langue::Francais);
    s.key(Keycode::F2, None);
    s.key(Keycode::F3, None);
    let cells = s.game.cells;
    s.key(Keycode::Up, None);
    s.update(PULSE * u32::from(START_PULSES + 1), None);
    assert_eq!(s.game.cells, cells);
    s.key(Keycode::F3, None);
    s.key(Keycode::Up, None);
    s.update(PULSE * u32::from(START_PULSES + 1), None);
    assert_eq!(s.game.steps, 1);
}
#[test]
fn le_clic_graphismes_est_immediat_et_persiste_au_redemarrage() {
    let dir = dossier_test("graphismes");
    std::fs::write(
        dir.join("banana.ini"),
        "[ra banana 1.00]\r\nbeep=0\r\nsinglestep=1\r\n",
    )
    .unwrap();
    let launch = || {
        let mut s = Session::new(Langue::Francais);
        s.set_preferences(Some(dir.clone()));
        s
    };
    let mut game = launch();
    assert!(game.settings.enhanced && game.settings.mute && game.settings.single);
    game.key(Keycode::Return, None);
    game.key(Keycode::Right, None);
    game.update(PULSE * 16, None);
    let state = (game.game.cells, game.game.steps, game.turn.phase, game.pacing.remainder);
    game.window_down(420, 8, None);
    game.window_up(420, 8, None);
    assert!(game.settings.enhanced);
    game.window_down(72, 8, None);
    let y = interface::graphics_menu_y();
    game.window_down(82, y, None);
    game.window_up(82, y, None);
    assert!(!game.settings.enhanced);
    assert_eq!(
        state,
        (game.game.cells, game.game.steps, game.turn.phase, game.pacing.remainder)
    );
    drop(game);
    let mut resumed = launch();
    assert!(!resumed.settings.enhanced && resumed.settings.mute && resumed.settings.single);
    resumed.key(Keycode::F4, None);
    let screen::RectSpec(x, y, _, _) = screen::setting_row(0);
    resumed.click(x + 10, y + 8, None);
    assert!(resumed.options.is_some() && resumed.settings.enhanced);
    resumed.finish_graphics(true);
    assert!(launch().settings.enhanced);
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn chaque_image_intermediaire_conserve_le_tour_et_le_hasard() {
    let mut reference = Session::new(Langue::Francais);
    let mut fluide = Session::new(Langue::Francais);
    for session in [&mut reference, &mut fluide] {
        session.game.set_seed(107);
        session.load(1, None);
    }
    let route = [
        Keycode::Up,
        Keycode::Left,
        Keycode::Up,
        Keycode::Right,
        Keycode::Down,
    ];
    for pulse in 0..320 {
        if pulse % 8 == 0 {
            let key = route[pulse / 8 % route.len()];
            reference.key(key, None);
            fluide.key(key, None);
        }
        reference.update(PULSE, None);
        for ms in [8, 17, 9, 16, 7, 10, 15, 18] {
            fluide.update(Duration::from_millis(ms), None);
        }
        assert_eq!(reference.game.cells, fluide.game.cells);
        assert_eq!(
            (
                reference.turn.phase,
                reference.game.steps,
                reference.game.status,
                reference.game.opening_door,
                reference.game.remaining,
                reference.turn.button_blink
            ),
            (
                fluide.turn.phase,
                fluide.game.steps,
                fluide.game.status,
                fluide.game.opening_door,
                fluide.game.remaining,
                fluide.turn.button_blink
            )
        );
        assert_eq!(reference.game.sounds, fluide.game.sounds);
        assert!(reference
            .game
            .motions
            .iter()
            .map(|m| (m.from, m.to))
            .eq(fluide.game.motions.iter().map(|m| (m.from, m.to))));
    }
    for tick in 0..=48 {
        let frame = screen::BoardFrame {
            phase: ((tick / 12 + 1) % 4) as u8,
            fraction: Some(px::f(tick % 12) / 12.0),
            retiring_door: None,
        };
        if tick < 48 {
            assert!((24.0 - frame.remaining() - px::f(tick) / 2.0).abs() < 0.0001);
        }
    }
    let arrival = screen::BoardFrame {
        phase: 0,
        fraction: Some(1.0),
        retiring_door: None,
    };
    assert_eq!(arrival.remaining(), 0.0);
}
#[test]
fn clics_rapides_obstacles_et_changement_de_direction() {
    use screen::{BOARD_X, BOARD_Y};
    let mut s = Session::new(Langue::Francais);
    s.load(1, None);
    s.turn.delay = 0;
    s.settings.single = true;
    let start = s.game.player().unwrap();
    let (x,y) = banana_fr::coords(start);
    let (cx,cy) = (BOARD_X + (x*24) + 12, BOARD_Y + (y*24) + 12);
    s.click(cx, cy-24, None);
    s.click(cx, cy-24, None);
    s.update(PULSE*12, None);
    assert_eq!(s.game.player(), banana_fr::position(x, y-2));
    assert_eq!(s.game.steps, 2);
    s.load(1, None);
    s.settings.single = false;
    s.turn.delay = 0;
    // La colonne du mur est à deux cases sur la droite du point de départ.
    s.click(cx+72, cy, None);
    s.update(PULSE*12, None);
    assert_eq!(s.game.player(), banana_fr::position(x+1,y));
    assert_eq!(s.game.steps, 1);
    s.click(cx+24, cy-48, None);
    s.update(PULSE*5, None);
    assert_eq!(s.game.player(), banana_fr::position(x+1,y-2));
    s.load(1, None);
    s.turn.delay = 0;
    let box_cell = banana_fr::position(x+1, y).unwrap();
    s.game.cells[box_cell].tile = 5;
    let beyond = banana_fr::position(x+2, y).unwrap();
    s.game.cells[beyond].tile = 0;
    s.click(cx+42, cy, None);
    s.update(PULSE, None);
    assert_eq!(s.game.player(), Some(box_cell));
    assert!(s.game.cells[box_cell].pushing());
    assert_eq!(s.game.cells[beyond].tile, 5);
    // Changer de direction en pleine poussée utilise le même moteur.
    s.click(cx, cy+48, None);
    s.update(PULSE*4, None);
    assert_eq!(s.game.player(), banana_fr::position(x+1,y+1));
}

/// Centre d’une case du plateau, en coordonnées de la zone de jeu.
fn centre(x: i32, y: i32) -> (i32, i32) {
    (screen::BOARD_X + (x * 24) + 12, screen::BOARD_Y + (y * 24) + 12)
}
fn plateau(pieces: &[(i32, i32, u8)]) -> Game {
    let mut tiles = [0; banana_fr::CELLS];
    for &(x, y, tile) in pieces {
        tiles[banana_fr::position(x, y).unwrap()] = tile;
    }
    Game::from_tiles(1, &tiles)
}

#[test]
fn le_mode_facile_mene_berti_a_la_case_cliquee_en_contournant_un_mur() {
    let mut s = Session::new(Langue::Francais);
    s.load(1, None);
    // Un mur vertical sépare Berti de la case visée. Le passage est en haut.
    let mut pieces = vec![(2, 6, 1), (20, 12, 4)];
    pieces.extend((1..=12).map(|y| (5, y, 3)));
    s.game = plateau(&pieces);
    s.turn.delay = 0;
    s.settings.easy = true;
    let (x, y) = centre(8, 6);
    s.click(x, y, None);
    assert_eq!(s.turn.destination, banana_fr::position(8, 6));
    s.update(PULSE, None);
    assert_eq!(s.game.steps, 1);
    // 3 cases vers la droite auraient suffi sans le mur. Le détour par le haut en demande 18.
    s.update(PULSE * 4 * 17, None);
    assert_eq!(s.game.player(), banana_fr::position(8, 6));
    assert_eq!(s.game.steps, 18);
    assert!(s.turn.destination.is_none());
    // Arrivé, Berti s’arrête, même en marche continue.
    s.update(PULSE * 8, None);
    assert_eq!((s.game.steps, s.turn.last), (18, None));
}

#[test]
fn le_mode_facile_prevoit_exactement_les_tours_de_la_session() {
    // Couloir (1..=11, 6) croisé en (6, 6) par un couloir vertical où circule un monstre
    // vert. La marche calculée au premier conseil, attentes comprises, se suit jusqu’au
    // bout : la boucle des impulsions tire au sort exactement comme le planificateur.
    for seed in 0u32..24 {
        let mut s = Session::new(Langue::Francais);
        s.load(1, None);
        let mut pieces: Vec<(i32, i32, u8)> = (3..=9).filter(|&y| y != 6).map(|y| (6, y, 0)).collect();
        pieces.extend((2..=10).map(|x| (x, 6, 0)));
        pieces.extend([(1, 6, 1), (11, 6, 4), (6, 4, 10)]);
        let mut tiles = [3u8; banana_fr::CELLS];
        for &(x, y, t) in &pieces {
            tiles[banana_fr::position(x, y).unwrap()] = t;
        }
        s.game = Game::from_tiles(1, &tiles);
        s.game.set_seed(seed.wrapping_mul(0x9e37_79b9));
        s.turn.delay = 0;
        s.settings.easy = true;
        let (x, y) = centre(10, 6);
        s.click(x, y, None);
        assert_eq!(s.turn.destination, banana_fr::position(10, 6));
        for _ in 0..4 * 120 {
            s.update(PULSE, None);
            if s.turn.destination.is_none() {
                break;
            }
        }
        assert_eq!(s.game.status, Status::Playing, "graine {seed}");
        assert_eq!(s.game.player(), banana_fr::position(10, 6), "graine {seed}");
        assert_eq!(s.turn.planner.guide().searches, 1, "graine {seed} : la prévision a dévié");
    }
}

/// Sur son propre fil, le guide joue exactement comme sur celui du jeu : mêmes tours et
/// mêmes parties, à quelque moment que ses réponses arrivent.
#[test]
fn le_guide_sur_son_fil_joue_comme_sur_le_fil_du_jeu() {
    fn trace(mut s: Session, level: u8, turns: u64) -> Vec<u64> {
        s.load(level, None);
        s.game.set_seed(0x2545_f491 ^ u32::from(level));
        s.turn.delay = 0;
        s.settings.easy = true;
        let mut prints = Vec::new();
        let mut refused = 0;
        while s.turn.count < turns && s.game.status == Status::Playing {
            let turn = s.turn.count;
            s.update(PULSE, None);
            while s.turn.waiting {
                std::thread::sleep(Duration::from_millis(1));
                s.update(Duration::ZERO, None);
            }
            if s.turn.count == turn {
                continue;
            }
            prints.push(s.game.fingerprint() ^ u64::from(s.turn.holding));
            // Berti arrêté, le joueur clique une peau, la plus proche d’abord.
            if s.turn.destination.is_none() && s.game.status == Status::Playing {
                let Some(player) = s.game.player() else { break };
                let (bx, by) = banana_fr::coords(player);
                let mut peels: Vec<usize> = (0..banana_fr::CELLS).filter(|&i| s.game.cells[i].tile == 4).collect();
                peels.sort_by_key(|&i| {
                    let (x, y) = banana_fr::coords(i);
                    ((x - bx).abs() + (y - by).abs(), i)
                });
                if !peels.is_empty() {
                    let (x, y) = banana_fr::coords(peels[refused % peels.len()]);
                    let (cx, cy) = centre(x, y);
                    s.click(cx, cy, None);
                    refused += 1;
                }
            }
        }
        prints
    }
    let turns = if cfg!(debug_assertions) { 30 } else { 160 };
    for level in [2, 7, 12] {
        let inline = trace(Session::new(Langue::Francais), level, turns);
        let mut threaded = Session::new(Langue::Francais);
        threaded.turn.planner = Planner::threaded(Box::new(|| {}));
        assert_eq!(inline, trace(threaded, level, turns), "étage {level}");
        assert!(inline.len() as u64 >= turns.min(20), "étage {level} : {} tours", inline.len());
    }
}

#[test]
fn le_mode_facile_cede_au_clavier_au_clic_sur_berti_et_aux_cases_fermees() {
    let mut s = Session::new(Langue::Francais);
    s.load(1, None);
    let mut pieces = vec![(2, 6, 1), (20, 12, 4), (10, 2, 3), (9, 3, 3), (11, 3, 3), (10, 4, 3)];
    pieces.extend((0..=12).map(|y| (15, y, 3)));
    s.game = plateau(&pieces);
    s.turn.delay = 0;
    s.settings.easy = true;
    // Une case murée de tous côtés, puis une case derrière un mur sans passage.
    for (x, y) in [(10, 3), (18, 6)] {
        let (cx, cy) = centre(x, y);
        s.click(cx, cy, None);
        assert!(s.turn.destination.is_none());
        assert!(matches!(s.visible_notice(), Some(Texte::Inaccessible)));
        s.notice_time = Duration::ZERO;
    }
    let (cx, cy) = centre(12, 6);
    s.click(cx, cy, None);
    s.update(PULSE * 9, None);
    assert_eq!(s.game.steps, 3);
    // Une flèche reprend la main : un seul pas vers le haut, en pas à pas.
    s.settings.single = true;
    s.key(Keycode::Up, None);
    assert!(s.turn.destination.is_none());
    s.update(PULSE * 12, None);
    assert_eq!(s.game.player(), banana_fr::position(5, 5));
    // Un clic sur Berti annule le trajet en cours.
    s.click(cx, cy, None);
    assert!(s.turn.destination.is_some());
    let (bx, by) = centre(5, 5);
    s.click(bx, by, None);
    assert!(s.turn.destination.is_none());
    s.update(PULSE * 8, None);
    assert_eq!(s.game.player(), banana_fr::position(5, 5));
    // Hors du mode facile, le même clic redevient un choix de direction.
    s.settings.easy = false;
    s.click(cx, cy, None);
    assert!(s.turn.destination.is_none());
    assert_eq!(s.turn.pending, vec![Some(Direction::Right)]);
}

#[test]
fn le_mode_facile_se_coche_dans_les_options_et_survit_au_redemarrage() {
    let dir = dossier_test("mode-facile");
    let mut s = Session::new(Langue::Francais);
    s.set_preferences(Some(dir.clone()));
    assert!(!s.settings.easy, "le mode facile est décoché au premier lancement");
    s.key(Keycode::F4, None);
    let rang = screen::SETTINGS.iter().position(|c| *c == Command::Easy).unwrap();
    let screen::RectSpec(x, y, _, _) = screen::setting_row(rang);
    s.click(x + 10, y + 8, None);
    assert!(s.settings.easy && s.options.is_some());
    assert_eq!(s.command_checked(Command::Easy), Some(true));
    assert!(matches!(s.visible_notice(), Some(Texte::FacileOn)));
    s.finish_graphics(true);
    drop(s);
    let mut relance = Session::new(Langue::Deutsch);
    relance.set_preferences(Some(dir.clone()));
    assert!(relance.settings.easy);
    // Le menu Options porte la même case dans toutes les langues.
    for langue in LANGUES {
        assert!(interface::menu(langue, 1).contains(&Command::Easy));
    }
    relance.command(Command::Easy, None);
    assert!(!relance.settings.easy);
    relance.finish_graphics(true);
    drop(relance);
    let mut encore = Session::new(Langue::English);
    encore.set_preferences(Some(dir.clone()));
    assert!(!encore.settings.easy);
    drop(encore);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn les_textes_du_mode_facile_tiennent_dans_leurs_cadres() {
    for langue in LANGUES {
        // Case à cocher du panneau F4 : 200 de large, le libellé commence à 22.
        assert!(police::width(Command::Easy.label(langue)) <= 200 - 22 - 4, "{langue:?}");
        // Légende sous le plateau et bandeaux : toute la largeur de la fenêtre.
        for texte in [Texte::EnJeuFacile, Texte::FacileOn, Texte::FacileOff, Texte::Inaccessible, Texte::Garde,
                      Texte::CalculSolution, Texte::Solution, Texte::SolutionMinimale,
                      Texte::SolutionIntrouvable, Texte::SolutionIndisponible,
                      Texte::RejeuEnCours, Texte::AucunRejeu, Texte::RejeuIllisible, Texte::FinRejeu,
                      Texte::EditeurAide, Texte::EssaiPerso, Texte::EtageTermine, Texte::Verification, Texte::Soluble,
                      Texte::Insoluble, Texte::Indecis, Texte::SansBerti, Texte::PlusieursBerti, Texte::SansPeau,
                      Texte::EtageEnregistre, Texte::EtageIllisible] {
            assert!(police::width(langue.texte(texte)) <= px::at(W) - 16, "{langue:?} : {}", langue.texte(texte));
        }
        // Panneau d’aide F1 : 392 de large, le texte commence à 16 du bord.
        for ligne in langue.aide().iter().chain(langue.aide_editeur()) {
            assert!(police::width(ligne) <= 392 - 16 - 8, "{langue:?} : {ligne} ({})", police::width(ligne));
        }
        assert!(langue.aide().len() <= 20 && langue.aide_editeur().len() <= 20);
        // Menus : les nouvelles commandes tiennent dans le menu déroulant.
        for commande in [Command::Replay, Command::Editor] {
            assert!(police::width(commande.label(langue)) + police::width(commande.shortcut()) <= 251 - 40, "{langue:?}");
        }
    }
}

#[test]
fn clics_du_plateau_ignores_derriere_les_commandes() {
    let mut s = Session::new(Langue::Francais);
    let (x,y) = (380, 260+BAR_Y);
    s.window_down(x,y,None);
    assert!(s.turn.pending.is_empty());
    s.load(1,None);
    s.paused = true;
    s.window_down(x,y,None);
    s.paused = false;
    s.help = true;
    s.window_down(x,y,None);
    s.help = false;
    s.options = Some(OptionFocus::Language);
    s.window_down(x,350+BAR_Y,None);
    s.options = None;
    s.ui.menu = Some((0,0));
    s.window_down(x,y,None);
    s.window_down(3,y,None);
    s.window_down(x,380+BAR_Y,None);
    s.game.status = Status::Caught;
    s.window_down(x,y,None);
    assert!(s.turn.pending.is_empty());
}

#[test]
fn la_derniere_touche_passe_en_premier() {
    let mut s = Session::new(Langue::Francais);
    s.key(Keycode::F2, None);
    let start = s.game.player().unwrap();
    s.key(Keycode::Right, None);
    s.key(Keycode::Up, None);
    s.key(Keycode::Up, None);
    s.update(PULSE * u32::from(START_PULSES), None);
    assert_eq!(s.game.player(), Some(start));
    s.update(PULSE, None);
    assert_eq!(s.game.player(), Some(start - 1));
    assert_eq!(s.turn.phase, 1);
    assert_eq!(s.turn.pending, vec![Some(Direction::Right)]);
    s.update(PULSE * 3, None);
    assert_eq!(s.turn.phase, 0);
    assert_eq!(s.game.steps, 1);
    s.update(PULSE, None);
    assert!(s.turn.pending.is_empty());
    assert_eq!(s.turn.displayed_steps, 1);

    s.key(Keycode::F5, None);
    s.key(Keycode::Down, None);
    s.key(Keycode::Left, None);
    assert_eq!(s.turn.pending, vec![Some(Direction::Left)]);
}

#[test]
fn l_animation_ne_depasse_pas_cent_vingt_images_par_seconde() {
    for (hz, interval) in [(60.0, 1), (75.0, 1), (120.0, 1), (144.0, 2), (165.0, 2), (240.0, 2)] {
        assert_eq!(animation_interval(hz), interval, "{hz} Hz");
        assert!(hz / f64::from(interval) <= MAX_ANIMATION_HZ);
    }
}

#[test]
fn ecran_et_son_ne_sont_retenus_que_pendant_une_partie() {
    let mut s = Session::new(Langue::Francais);
    assert!(!s.playing(), "titre");
    s.load(1, None);
    assert!(s.playing(), "étage en cours");
    s.paused = true;
    assert!(!s.playing(), "pause");
    s.paused = false;
    s.window.occluded = true;
    assert!(!s.playing(), "fenêtre cachée");
    s.window.occluded = false;
    s.window.screens_asleep = true;
    assert!(!s.playing(), "écrans éteints");
    s.window.screens_asleep = false;
    s.window.minimized = true;
    assert!(!s.playing(), "fenêtre réduite");
    s.window.minimized = false;
    s.help = true;
    assert!(!s.playing(), "aide");
    s.help = false;
    s.page = Page::End;
    assert!(!s.playing(), "fin");
}

#[test]
fn la_demo_du_titre_attend_tant_que_personne_ne_la_voit() {
    let mut s = Session::new(Langue::Francais);
    assert!(s.page == Page::Title);
    assert!(s.next_redraw().is_some());
    let hides: [fn(&mut Session); 2] = [|s| s.window.occluded = true, |s| s.window.screens_asleep = true];
    for hide in hides {
        let mut hidden = Session::new(Langue::Francais);
        hide(&mut hidden);
        assert_eq!(hidden.next_redraw(), None, "aucun réveil pour une démo cachée");
        hidden.update(PULSE * 30, None);
        assert_eq!((hidden.pacing.page_time, hidden.pacing.remainder), (Duration::ZERO, Duration::ZERO), "démo arrêtée");
    }
    // Une partie cachée continue, comme avant.
    s.load(1, None);
    s.window.occluded = true;
    assert!(s.next_redraw().is_some());
    s.update(PULSE * 3, None);
    assert!(s.pacing.page_time > Duration::ZERO);
}

#[test]
fn la_manette_joue_comme_le_clavier() {
    use crate::manettes::{touche, Contexte};
    use sdl3::gamepad::Button;
    fn appui(s: &mut Session, bouton: Button) {
        if let Some(k) = touche(bouton, s.contexte_manette()) {
            s.key(k, None);
        }
    }
    let mut s = Session::new(Langue::Francais);
    // À l’accueil, B ne propose pas de quitter ; Start lance la partie.
    appui(&mut s, Button::East);
    assert!(s.ui.dialog.is_none() && !s.exit);
    appui(&mut s, Button::Start);
    assert_eq!((s.page == Page::Game, s.game.level), (true, 1));
    assert_eq!(s.contexte_manette(), Contexte::Partie);
    appui(&mut s, Button::DPadUp);
    assert_eq!(s.turn.pending.back(), Some(&Some(Direction::Up)));
    // B arrête Berti, comme Espace.
    appui(&mut s, Button::East);
    assert_eq!(s.turn.pending.back(), Some(&None));
    appui(&mut s, Button::Start);
    assert!(s.paused && s.turn.pending.is_empty());
    appui(&mut s, Button::Start);
    assert!(!s.paused);
    // Select ouvre l’aide, B la referme.
    appui(&mut s, Button::Back);
    assert!(s.help);
    assert_eq!(s.contexte_manette(), Contexte::Superpose);
    appui(&mut s, Button::East);
    assert!(!s.help);
    // Le stick passe par les mêmes flèches.
    let direction = s.sticks.bouge(sdl3::joystick::JoystickId::new(7), sdl3::gamepad::Axis::LeftX, -32_768);
    s.key(crate::manettes::fleche(direction.unwrap()), None);
    assert_eq!(s.turn.pending.back(), Some(&Some(Direction::Left)));
}

/// Joue un étage à monstres au hasard, fenêtre réduite, boîte À propos et pause comprises :
/// chacune tire au sort ou suspend le jeu. Renvoie la partie juste après le dernier tour.
fn essai_au_hasard(s: &mut Session, etage: u8, impulsions: u32) -> Game {
    s.game.set_seed(0x5eed_1234);
    s.load(etage, None);
    let mut tirage = 0x1234_5678u32;
    let mut apres = s.game.clone();
    for impulsion in 0..impulsions {
        tirage = tirage.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let touche = match tirage >> 28 {
            0 => Some(Keycode::Left),
            1 => Some(Keycode::Right),
            2 => Some(Keycode::Up),
            3 => Some(Keycode::Down),
            4 => Some(Keycode::Space),
            _ => None,
        };
        if let Some(k) = touche {
            s.key(k, None);
        }
        match impulsion {
            // Fenêtre réduite une seconde : l’icône clignote en tirant au sort.
            40 | 300 => {
                s.window.minimized = true;
                s.update(PULSE * 10, None);
                s.window.minimized = false;
            }
            // La boîte À propos cligne des yeux de la même façon.
            150 => {
                s.command(Command::About, None);
                s.update(PULSE * 7, None);
                s.key(Keycode::Escape, None);
            }
            500 => {
                s.key(Keycode::P, None);
                s.update(PULSE * 5, None);
                s.key(Keycode::P, None);
            }
            _ => {}
        }
        let tours = s.turn.count;
        s.update(PULSE, None);
        if s.turn.count != tours {
            apres = s.game.clone();
        }
        if s.game.status != Status::Playing {
            break;
        }
    }
    apres
}

fn rejouer(rejeu: crate::rejeu::Rejeu) -> Session {
    let mut t = Session::new(Langue::Francais);
    t.lancer_lecture(rejeu, None);
    for _ in 0..20_000 {
        if t.rejeux.lecture.as_ref().is_none_or(|l| l.arrivee.is_some()) {
            break;
        }
        t.update(PULSE, None);
    }
    t
}

#[test]
fn un_essai_se_rejoue_case_pour_case_meme_apres_des_tirages_hors_du_jeu() {
    use crate::rejeu::{Geste, Issue};
    let dir = dossier_test("rejeu-essai");
    let mut s = Session::new(Langue::Francais);
    s.set_preferences(Some(dir.clone()));
    assert!(!s.rejeu_disponible());
    let apres = essai_au_hasard(&mut s, 9, 1200);
    assert!(apres.cells.iter().any(|c| matches!(c.tile, 7 | 10)), "étage à monstres");
    if s.game.status == Status::Playing {
        // Étage quitté : l’essai est clos et rangé au chargement suivant.
        s.load(2, None);
    }
    let rejeu = s.rejeux.dernier.clone().expect("essai rangé");
    assert!(s.rejeu_disponible());
    assert!(rejeu.gestes.iter().filter(|g| matches!(g, Geste::Recale { .. })).count() >= 2, "tirages hors du jeu notés");
    assert!(rejeu.tours() > 100, "{} tours", rejeu.tours());
    let fichier = dir.join("rejeux").join("dernier-essai.txt");
    let relu = crate::rejeu::lire_fichier(&fichier).unwrap();
    assert_eq!(relu, rejeu);
    let fin = rejeu.fin.unwrap();
    assert_eq!((fin.pas, fin.issue == Issue::de(&apres)), (apres.steps, true));
    // Rejoué dans une autre session : la même partie, case pour case, tirage compris.
    let t = rejouer(relu);
    assert_eq!(t.rejeux.lecture.as_ref().unwrap().arrivee, rejeu.fin);
    assert_eq!(t.game.fingerprint(), apres.fingerprint());
    assert!(super::rejeux::verifier(&fichier).unwrap().starts_with("Rejeu conforme : étage 9"));
    // Une graine changée dans le fichier ne retombe plus sur la même fin.
    let faux = dir.join("faux.txt");
    std::fs::write(&faux, rejeu.ecrire().replace(&format!("graine {:08x}", rejeu.graine), "graine 00000001")).unwrap();
    assert!(super::rejeux::verifier(&faux).is_err());
}

#[test]
fn une_reussite_rejouee_ne_compte_ni_pour_la_progression_ni_pour_le_classement() {
    use crate::rejeu::Issue;
    let dir = dossier_test("rejeu-reussite");
    let mut s = Session::new(Langue::Francais);
    s.set_preferences(Some(dir.clone()));
    s.settings.easy = true;
    s.load(1, None);
    let peau = s.game.cells.iter().position(|c| c.tile == 4).unwrap();
    let depart = s.game.clone();
    s.turn.planner.ask_click(&depart, peau);
    s.apply_planner();
    for _ in 0..1000 {
        s.update(PULSE, None);
        if s.game.status != Status::Playing {
            break;
        }
    }
    assert_eq!(s.game.status, Status::Cleared);
    let rejeu = s.rejeux.dernier.clone().unwrap();
    assert_eq!(rejeu.fin.unwrap().issue, Issue::Reussi);
    let fichier = dir.join("rejeux").join("etage-01.txt");
    assert_eq!(crate::rejeu::lire_fichier(&fichier).unwrap(), rejeu);
    assert!(super::rejeux::verifier(&fichier).unwrap().contains("réussi en"));
    // Le rejeu va au bout, puis rend l’accueil sans rien changer à la progression.
    let mut t = rejouer(rejeu);
    let avant = t.profile.progress.reached;
    assert_eq!(t.game.status, Status::Cleared);
    for _ in 0..40 {
        t.update(PULSE, None);
    }
    assert_eq!((t.page, t.profile.progress.reached, t.profile.unsaved), (Page::Title, avant, false));
    assert!(t.rejeux.lecture.is_none() && t.rejeux.essai.is_none());
}

#[test]
fn pendant_un_rejeu_berti_n_obeit_qu_au_rejeu() {
    let dir = dossier_test("rejeu-touches");
    let mut s = Session::new(Langue::Francais);
    s.set_preferences(Some(dir));
    // Rien à revoir au départ.
    s.key(Keycode::V, None);
    assert_eq!((s.page, s.visible_notice()), (Page::Title, Some(Texte::AucunRejeu)));
    essai_au_hasard(&mut s, 4, 200);
    s.load(6, None);
    s.update(PULSE * 3, None);
    // V depuis l’étage 6 : l’essai de l’étage 4, puis retour au début de l’étage 6.
    s.key(Keycode::V, None);
    assert_eq!((s.page, s.game.level), (Page::Game, 4));
    assert!(s.rejeux.lecture.is_some());
    s.key(Keycode::Left, None);
    s.key(Keycode::R, None);
    s.key(Keycode::PageDown, None);
    assert!(s.turn.pending.is_empty() && s.game.level == 4);
    let cible = s.game.cells.iter().position(|c| c.tile == 0).unwrap();
    let (x, y) = banana_fr::coords(cible);
    s.click(screen::BOARD_X + 24 * x + 12, screen::BOARD_Y + 24 * y + 12, None);
    assert!(s.turn.pending.is_empty());
    s.update(PULSE * 30, None);
    s.key(Keycode::Escape, None);
    assert_eq!((s.page, s.game.level, s.game.steps), (Page::Game, 6, 0));
    assert!(s.rejeux.lecture.is_none() && s.rejeux.essai.is_some());
}

#[test]
fn les_rejeux_de_reference_retombent_sur_leur_fin() {
    // Notés par la 1.5.8 : un changement du moteur ou du tour de jeu qui les fausserait
    // rendrait illisibles les rejeux des joueurs.
    for (nom, debut) in [
        ("etage-01-mode-facile.txt", "Rejeu conforme : étage 1, réussi en 54 pas"),
        ("etage-09-au-hasard.txt", "Rejeu conforme : étage 9, Berti pris en 111 pas"),
    ] {
        let chemin = crate::tests::dossier_analyse().join("rejeux").join(nom);
        let bilan = super::rejeux::verifier(&chemin).unwrap();
        assert!(bilan.starts_with(debut), "{bilan}");
    }
}


#[test]
fn un_glissement_ne_peint_pas_sous_un_panneau() {
    let dir = dossier_test("editeur-panneau");
    let mut s = Session::new(Langue::Francais);
    s.set_preferences(Some(dir.clone()));
    s.key(Keycode::E, None);
    let (x, y) = centre(5, 5);
    for touche in [Keycode::F4, Keycode::F1] {
        s.editeur_appui(x, y, false);
        assert!(s.editeur_glisse(x + 24, y));
        let e = s.editeur.as_ref().unwrap();
        let (cases, curseur) = (e.cases, e.curseur);
        s.key(touche, None);
        assert!(!s.editeur_capte_souris());
        assert!(!s.editeur_glisse(x + 48, y));
        if touche == Keycode::F4 {
            s.key(Keycode::Return, None);
            assert!(matches!(s.options, Some(OptionFocus::Languages { .. })));
            assert!(!s.editeur_glisse(x + 72, y));
            s.key(Keycode::Escape, None);
        }
        s.editeur_relache();
        s.key(Keycode::Escape, None);
        assert!(s.editeur_capte_souris());
        assert!(!s.editeur_glisse(x + 96, y));
        let e = s.editeur.as_ref().unwrap();
        assert_eq!((e.cases, e.curseur), (cases, curseur));
        assert_eq!(crate::editeur::lire_fichier(&dir.join("etages/brouillon.txt")).unwrap(), cases);
    }
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn le_clic_droit_n_efface_pas_sous_un_menu_ou_un_dialogue() {
    let dir = dossier_test("editeur-effacement");
    let (x, y) = centre(5, 5);
    for touche in [Keycode::F10, Keycode::F12] {
        let mut s = Session::new(Langue::Francais);
        s.set_preferences(Some(dir.clone()));
        let mut grille = crate::editeur::Editeur::vierge();
        for colonne in 5..=7 {
            grille[banana_fr::position(colonne, 5).unwrap()] = 3;
        }
        s.ouvrir_editeur(Some(grille));
        s.editeur_appui(x, y, true);
        assert!(s.editeur_glisse(x + 24, y));
        s.key(touche, None);
        assert!(!s.editeur_capte_souris());
        assert!(!s.editeur_glisse(x + 48, y));
        s.editeur_relache();
        s.key(Keycode::Escape, None);
        assert!(s.editeur_capte_souris());
        assert!(!s.editeur_glisse(x + 48, y));

        let mut attendu = grille;
        attendu[banana_fr::position(5, 5).unwrap()] = 0;
        attendu[banana_fr::position(6, 5).unwrap()] = 0;
        assert_eq!(s.editeur.as_ref().unwrap().cases, attendu);
        let brouillon = dir.join("etages/brouillon.txt");
        assert_eq!(crate::editeur::lire_fichier(&brouillon).unwrap(), attendu);

        // Tout le trait s’annule en une fois, même après l’ouverture du panneau.
        s.key(Keycode::Z, None);
        assert_eq!(s.editeur.as_ref().unwrap().cases, grille);
        assert_eq!(crate::editeur::lire_fichier(&brouillon).unwrap(), grille);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn l_editeur_pose_efface_annule_et_garde_son_brouillon() {
    use crate::editeur::{PALETTE, PAL_PAS, PAL_X, PAL_Y};
    let dir = dossier_test("editeur-brouillon");
    let mut s = Session::new(Langue::Francais);
    s.set_preferences(Some(dir.clone()));
    s.key(Keycode::E, None);
    assert!(s.editeur_visible() && !s.animated());
    assert_eq!(s.contexte_manette(), crate::manettes::Contexte::Editeur);
    assert_eq!(s.editeur.as_ref().unwrap().cases, crate::editeur::Editeur::vierge());
    // Choisir la peau dans la palette, puis peindre trois cases en glissant.
    let peau = PALETTE.iter().position(|&p| p == 4).unwrap();
    s.editeur_appui(PAL_X + PAL_PAS * px::pos(peau) + 10, PAL_Y + 10, false);
    let (x, y) = centre(5, 5);
    s.editeur_appui(x, y, false);
    assert!(s.editeur_glisse(x + 24, y));
    assert!(s.editeur_glisse(x + 48, y));
    s.editeur_relache();
    let cases = s.editeur.as_ref().unwrap().cases;
    for cx in 5..8 {
        assert_eq!(cases[cx * 13 + 5], 4);
    }
    // Clic droit : efface. Z : annule l’effacement.
    let (x, y) = centre(6, 5);
    s.editeur_appui(x, y, true);
    s.editeur_relache();
    assert_eq!(s.editeur.as_ref().unwrap().cases[6 * 13 + 5], 0);
    s.key(Keycode::Z, None);
    assert_eq!(s.editeur.as_ref().unwrap().cases[6 * 13 + 5], 4);
    // Flèches, Tab et Entrée : un mur sous le curseur.
    s.key(Keycode::Down, None);
    while s.editeur.as_ref().unwrap().piece() != 3 {
        s.key(Keycode::Tab, None);
    }
    s.key(Keycode::Return, None);
    let e = s.editeur.as_ref().unwrap();
    assert_eq!(e.cases[e.curseur], 3);
    assert_eq!(banana_fr::coords(e.curseur), (6, 6));
    let cases = e.cases;
    // Les touches de la partie n’agissent pas derrière l’éditeur.
    s.key(Keycode::R, None);
    s.key(Keycode::P, None);
    assert!(s.editeur_visible() && !s.paused);
    // Échap : retour à l’accueil ; le brouillon attend la prochaine ouverture.
    s.key(Keycode::Escape, None);
    assert!(s.editeur.is_none() && s.page == Page::Title);
    assert!(dir.join("etages").join("brouillon.txt").is_file());
    s.command(Command::Editor, None);
    assert_eq!(s.editeur.as_ref().unwrap().cases, cases);
    // S range des copies numérotées.
    s.key(Keycode::S, None);
    s.key(Keycode::S, None);
    assert_eq!(s.visible_notice(), Some(Texte::EtageEnregistre));
    let copie = dir.join("etages").join("etage-perso-02.txt");
    assert_eq!(crate::editeur::lire_fichier(&copie).unwrap(), cases);
    // Un étage déposé s’ouvre dans l’éditeur ; Z revient à l’étage d’avant.
    let etage = dir.join("depose.txt");
    let neuf = crate::editeur::Editeur::nouveau(banana_fr::grille::etage(12).unwrap(), 0);
    std::fs::write(&etage, neuf.texte()).unwrap();
    assert!(crate::editeur::est_un_etage(&etage) && !crate::rejeu::est_un_rejeu(&etage));
    s.ouvrir_etage(&etage);
    assert_eq!(s.editeur.as_ref().unwrap().cases, banana_fr::grille::etage(12).unwrap());
    s.key(Keycode::Z, None);
    assert_eq!(s.editeur.as_ref().unwrap().cases, cases);
    std::fs::write(&etage, "BANANA-ETAGE 1\nplateau\n###\n").unwrap();
    s.ouvrir_etage(&etage);
    assert_eq!(s.visible_notice(), Some(Texte::EtageIllisible));
}

#[test]
fn l_etage_edite_s_essaie_sans_toucher_a_la_progression() {
    use banana_fr::Status;
    let dir = dossier_test("editeur-essai");
    let mut s = Session::new(Langue::Francais);
    s.set_preferences(Some(dir));
    s.load(3, None);
    let avant = s.profile.progress.clone();
    s.key(Keycode::E, None);
    // Un couloir : Berti, puis la peau trois cases plus loin.
    {
        let e = s.editeur.as_mut().unwrap();
        e.cases = [3; banana_fr::CELLS];
        for x in 1..5 {
            e.cases[x * 13 + 6] = 0;
        }
        e.cases[13 + 6] = 1;
        e.cases[4 * 13 + 6] = 4;
    }
    // Sans peau, l’essai est refusé.
    s.editeur.as_mut().unwrap().cases[4 * 13 + 6] = 0;
    s.key(Keycode::T, None);
    assert!(s.editeur_visible() && s.visible_notice() == Some(Texte::SansPeau));
    s.editeur.as_mut().unwrap().cases[4 * 13 + 6] = 4;
    // V : le solveur répond sur son fil.
    s.key(Keycode::V, None);
    assert_eq!(s.visible_notice(), Some(Texte::Verification));
    for _ in 0..500 {
        s.update(PULSE / 10, None);
        if s.visible_notice() != Some(Texte::Verification) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(s.visible_notice(), Some(Texte::Soluble));
    s.key(Keycode::T, None);
    assert!(s.essai_perso() && s.page == Page::Game && s.animated());
    assert_eq!(s.contexte_manette(), crate::manettes::Contexte::Essai);
    assert_eq!(s.game.cells[13 + 6].tile, 1);
    // Les touches qui changeraient d’étage sont sans effet pendant l’essai.
    s.key(Keycode::PageDown, None);
    s.key(Keycode::V, None);
    assert!(s.essai_perso() && s.rejeux.lecture.is_none());
    s.key(Keycode::Right, None);
    for _ in 0..200 {
        s.update(PULSE, None);
        if s.editeur_visible() {
            break;
        }
    }
    // Étage fini : retour à l’éditeur, progression intacte, essai rangé avec sa grille.
    assert!(s.editeur_visible());
    assert_eq!(s.visible_notice(), Some(Texte::EtageTermine));
    assert_eq!(s.profile.progress.reached, avant.reached);
    assert!(!s.profile.unsaved);
    let rejeu = s.rejeux.dernier.clone().unwrap();
    assert!(rejeu.plateau.is_some() && rejeu.fin.unwrap().issue == crate::rejeu::Issue::Reussi);
    let fichier = dossier_test("editeur-essai").join("rejeux").join("dernier-essai.txt");
    assert!(super::rejeux::verifier(&fichier).unwrap().starts_with("Rejeu conforme : étage personnel, réussi en 3 pas"));
    // R recommence l’essai ; E revient à l’éditeur ; Échap ramène à l’étage 3.
    s.key(Keycode::T, None);
    s.key(Keycode::Right, None);
    s.update(PULSE * 20, None);
    s.key(Keycode::R, None);
    assert!(s.essai_perso() && s.game.steps == 0 && s.game.status == Status::Playing);
    s.key(Keycode::E, None);
    assert!(s.editeur_visible());
    s.key(Keycode::Escape, None);
    assert_eq!((s.page, s.game.level, s.editeur.is_none()), (Page::Game, 3, true));
}
