//! Checks the actual SDL window canvas, including both frames of the Win16 eye animation.
use crate::px;
use super::{Art, Command, Dialog, Keycode, Langue, Page, Session, Sounds, Texte, WindowCanvas, LANGUES, PULSE};
use crate::dispatch::{DispatchHook, EventResult};
use crate::profils::Failure;
use sdl3::{event::Event, keyboard::Mod, VideoSubsystem};
use sdl3::{pixels::PixelFormat, surface::Surface};
use std::path::Path;

fn key_event(canvas: &WindowCanvas, k: Keycode) -> Event {
    Event::KeyDown {
        timestamp: 0,
        window_id: canvas.window().id(),
        keycode: Some(k),
        scancode: None,
        keymod: Mod::NOMOD,
        repeat: false,
        which: 0,
        raw: 0,
    }
}

type Error = Box<dyn std::error::Error>;
pub(super) fn capture(
    canvas: &WindowCanvas,
    path: Option<&Path>,
    l: Langue,
    name: &str,
) -> Result<Surface<'static>, Error> {
    let surface = canvas
        .read_pixels(None)?
        .convert_format(PixelFormat::RGB24)?;
    if let Some(dir) = path {
        surface.save_bmp(dir.join(format!("{}-{name}.bmp", l.code())))?;
    }
    Ok(surface)
}
fn pixels(surface: &Surface) -> Vec<u8> {
    let stride = surface.pitch() as usize;
    let width = surface.width() as usize * 3;
    surface.with_lock(|b| {
        b.chunks_exact(stride)
            .flat_map(|row| &row[..width])
            .copied()
            .collect()
    })
}
pub fn blocks(
    canvas: &mut WindowCanvas,
    factory: &sdl3::render::TextureCreator<sdl3::video::WindowContext>,
    manifest: &Path,
    output: Option<&Path>,
) -> Result<(), Error> {
    use banana_fr::{Direction, Game, CELLS};
    use sdl3::rect::Rect;
    use std::fs;

    let base = manifest.parent().unwrap_or(Path::new("."));
    let mut total = 0;
    let mut different = 0;
    let mut scene_count = 0;
    println!("scene\ttour\tphase\tpixels_differents_plateau\tpixels_differents_zone");
    for line in fs::read_to_string(manifest)?.lines().skip(1) {
        let fields: Vec<_> = line.split('\t').collect();
        let [name, grid, keys, seed, x, y, width, height] = fields.as_slice() else {
            return Err(format!("Scène Win16 mal formée : {line}").into());
        };
        let tiles: [u8; CELLS] = fs::read(base.join(grid))?.try_into().map_err(|_| "Grille Win16 incorrecte")?;
        let mut game = Game::from_tiles(1, &tiles);
        game.set_seed(seed.parse()?);
        let zone = Rect::new(x.parse()?, y.parse()?, width.parse()?, height.parse()?);
        let mut art = Art::load(factory, true)?;
        let mut compare = |game: &Game, turn: usize, quarter: u8| -> Result<(), Error> {
            art.board(canvas, game, quarter % 4)?;
            let actual = canvas.read_pixels(Rect::new(16, 50, 504, 312))?.convert_format(PixelFormat::RGB24)?;
            let frame = format!("{turn:02}-{quarter}.png");
            let expected = Surface::load_png(base.join("images").join(name).join(&frame))?.convert_format(PixelFormat::RGB24)?;
            if (actual.width(), actual.height()) != (504, 312) || (expected.width(), expected.height()) != (504, 312) {
                return Err("Le contrôle Win16 demande un plateau de 504 × 312 pixels.".into());
            }
            if let Some(dir) = output {
                let path = dir.join(name);
                fs::create_dir_all(&path)?;
                actual.save_png(path.join(&frame))?;
            }
            let mut delta = 0;
            let mut local = 0;
            for (p, (a, b)) in pixels(&actual).as_chunks::<3>().0.iter().zip(pixels(&expected).as_chunks::<3>().0).enumerate() {
                if a != b {
                    delta += 1;
                    local += usize::from(zone.contains_point((px::pos(p % 504), px::pos(p / 504))));
                }
            }
            println!("{name}\t{turn}\t{quarter}\t{delta}\t{local}");
            total += 1;
            different += usize::from(delta != 0);
            Ok(())
        };
        compare(&game, 0, 0)?;
        for (i, key) in keys.bytes().enumerate() {
            let input = match key {
                b'L' => Some(Direction::Left), b'R' => Some(Direction::Right),
                b'U' => Some(Direction::Up), b'D' => Some(Direction::Down),
                b'.' => None, _ => return Err(format!("Commande inconnue : {key}").into()),
            };
            game.tick(input);
            for quarter in 1..=4 { compare(&game, i + 1, quarter)?; }
        }
        scene_count += 1;
    }
    if total == 0 { return Err("Manifeste Win16 vide.".into()); }
    eprintln!("{scene_count} scènes Win16, {total} images comparées, {different} images différentes.");
    if different > 0 { return Err("Le plateau classique présente des écarts avec le rendu Win16.".into()); }
    Ok(())
}
pub fn svg_junctions(
    canvas: &mut WindowCanvas,
    factory: &sdl3::render::TextureCreator<sdl3::video::WindowContext>,
    output: &Path,
) -> Result<(), Error> {
    use crate::screen::BoardFrame;
    use banana_fr::{position, Direction, Game, CELLS};
    use sdl3::rect::Rect;

    std::fs::create_dir_all(output)?;
    let mut art = Art::load(factory, false)?;
    let blank = Game::from_tiles(1, &[0; CELLS]);
    let board = Rect::new(16*4,50*4,504*4,312*4);
    let (width, height) = canvas.output_size()?;
    if (width, height) != (crate::screen::W*4, (crate::screen::H+crate::interface::BAR)*4) {
        return Err(format!("Capture à quatre pixels par unité impossible avec une surface de {width} × {height}.").into());
    }
    let mut level = Game::new(1).ok_or("Étage 1 manquant")?;
    level.set_seed(1234);
    art.board(canvas, &level, 0)?;
    canvas.read_pixels(board)?.save_png(output.join("etage-01-repos.png"))?;
    for key in "RUUUUUURRDDDDD".bytes() {
        level.tick(Some(match key { b'R' => Direction::Right, b'U' => Direction::Up, _ => Direction::Down }));
    }
    art.board(canvas, &level, 2)?;
    canvas.read_pixels(board)?.save_png(output.join("etage-01-poussee.png"))?;

    println!("caisse\tdirection\tcote\tseizieme_de_case\tpixels_controles\tpixels_differents");
    let mut total = 0;
    let mut different = 0;
    for kind in [5u8,6] {
        for direction in [Direction::Left,Direction::Right,Direction::Up,Direction::Down] {
            let (dx,dy) = direction.delta();
            for side in [-1,1] {
                let mut tiles = [0; CELLS];
                tiles[position(8,5).unwrap()] = kind;
                tiles[position(8-dx,5-dy).unwrap()] = 1;
                tiles[position(2,2).unwrap()] = 4;
                let mut walls = Vec::new();
                for step in 0..3 {
                    let (x,y) = (8+step*dx+side*dy, 5+step*dy-side*dx);
                    tiles[position(x,y).unwrap()] = 3;
                    walls.push(((x*24+16), (y*24+50)));
                }
                walls.sort();
                let mut game = Game::from_tiles(1, &tiles);
                game.set_seed(1234);
                game.tick(Some(direction));
                let wall_in_front = side*(dy-dx) > 0;
                for n in 0..=16 {
                    let frame = if n == 16 {
                        BoardFrame::key(0)
                    } else {
                        BoardFrame { phase: ((n/4+1)%4) as u8, fraction: Some(px::f(n%4)/4.0), retiring_door: None }
                    };
                    let bx = 4*(8*24+16) + n*6*dx;
                    let by = 4*(5*24+50) + n*6*dy;
                    let mut strips = Vec::new();
                    // Au centre d’un contact, seules la caisse et une face de mur se superposent.
                    // Les angles et les personnages au bout du couloir relèvent des scènes Win16.
                    for &(wx,wy) in &walls {
                        let (wx,wy) = (4*wx,4*wy);
                        let (mut x,mut y) = (bx.max(wx),by.max(wy));
                        let (mut right,mut bottom) = ((bx+112).min(wx+112),(by+112).min(wy+112));
                        if dx != 0 {
                            x += 16;
                            right -= 16;
                        } else {
                            y += 16;
                            bottom -= 16;
                        }
                        if right>x && bottom>y {
                            strips.push(Rect::new(x,y,px::len(right-x),px::len(bottom-y)));
                        }
                    }
                    art.board_at(canvas,&game,frame)?;
                    if kind == 5 && dy != 0 && side == 1 {
                        // Même cadrage que les scènes Win16 5-U-mur-a et 5-D-mur-a.
                        let vue = Rect::new((16+167)*4,(50+89)*4,80*4,88*4);
                        canvas.read_pixels(vue)?.save_png(output.join(format!("poussee-{direction:?}-{n:02}.png")))?;
                    }
                    let read = |c: &WindowCanvas, rect: Rect| -> Result<Vec<u8>, Error> {
                        Ok(pixels(&c.read_pixels(rect)?.convert_format(PixelFormat::RGB24)?))
                    };
                    let actual: Vec<_> = strips.iter().map(|&r| read(canvas,r)).collect::<Result<_,_>>()?;
                    art.board(canvas,&blank,0)?;
                    let draw_box = |c: &mut WindowCanvas| {
                        art.copy_at(c,"STONE",Rect::new((i32::from(kind)-4)*28,0,28,28),px::f(bx)/4.0,px::f(by)/4.0)
                    };
                    if wall_in_front { draw_box(canvas)?; }
                    for &(x,y) in &walls { art.copy(canvas,"STONE",Rect::new(0,0,28,28),x,y)?; }
                    if !wall_in_front { draw_box(canvas)?; }
                    let mut count = 0;
                    let mut delta = 0;
                    for (rect,observed) in strips.into_iter().zip(actual) {
                        let expected = read(canvas,rect)?;
                        count += observed.len()/3;
                        delta += observed.as_chunks::<3>().0.iter().zip(expected.as_chunks::<3>().0).filter(|(a,b)| a!=b).count();
                    }
                    if count == 0 { return Err("Jonction SVG sans pixel testable.".into()); }
                    println!("{kind}\t{direction:?}\t{side}\t{n}\t{count}\t{delta}");
                    total += count;
                    different += delta;
                }
            }
        }
    }
    eprintln!("272 états comparés à ×4, {different} pixels différents sur {total} pixels de jonction.");
    if different>0 { return Err("Le rendu SVG présente des écarts aux jonctions.".into()); }
    Ok(())
}
fn verifier_bouton_central(
    game: &mut Session,
    c: &mut WindowCanvas,
    art: &mut Art,
    video: &VideoSubsystem,
    dir: Option<&Path>,
    language: Langue,
) -> Result<(), Error> {
    use sdl3::{mouse::MouseButton, rect::Rect};

    // Remplacer uniquement le bouton par la cellule de référence ne doit
    // modifier aucun pixel de l’image effectivement rendue par la session.
    let check = |c: &mut WindowCanvas, art: &Art, name: &str, row| -> Result<(), Error> {
        let actual = capture(c, dir, language, name)?;
        art.copy(c, "USERBUTTON", Rect::new(0, row, 30, 30), 253, 12 + crate::interface::BAR_Y)?;
        let expected = capture(c, None, language, name)?;
        if pixels(&actual) != pixels(&expected) {
            return Err(format!("Le bouton central ne dessine pas la cellule {row} ({name}).").into());
        }
        Ok(())
    };
    check(c, art, "jeu", 0)?;
    game.game.set_seed(0);
    game.update(PULSE, None);
    if !game.turn.button_blink { return Err("Le minuteur du bouton n’a pas fermé les yeux.".into()); }
    game.draw(c, art)?;
    check(c, art, "bouton-clignement", 60)?;

    let window_id = c.window().id();
    let mouse_btn = MouseButton::Left;
    let down = Event::MouseButtonDown { timestamp: 0, window_id, which: 0, mouse_btn, clicks: 1, x: 268., y: 47. };
    if game.handle_event(down, c, video, None) != EventResult::Handled || game.ui.hud_pressed != Some(0) {
        return Err("Appui sur le bouton central non pris en compte.".into());
    }
    game.draw(c, art)?;
    check(c, art, "bouton-appuye", 30)?;
    // Relâcher hors du bouton annule le clic. Le battement suivant doit
    // retrouver la pose ouverte, même après un appui pendant le clignement.
    let up = Event::MouseButtonUp { timestamp: 0, window_id, which: 0, mouse_btn, clicks: 1, x: 90., y: 180. };
    game.handle_event(up, c, video, None);
    game.update(PULSE, None);
    if game.ui.hud_pressed.is_some() || game.turn.button_blink || game.paused {
        return Err("Le bouton central ne retrouve pas son état initial.".into());
    }
    game.draw(c, art)?;
    check(c, art, "bouton-retour", 0)
}
// Passe par les événements SDL de la fenêtre, à la taille logique de cette sonde.
fn verifier_pilotage(c: &WindowCanvas, video: &VideoSubsystem, language: Langue, enhanced: bool) -> Result<(), Error> {
    use crate::{interface::BAR_Y, screen::{BOARD_X, BOARD_Y}};
    use banana_fr::{coords, position, DIRECTIONS};

    for single in [true, false] {
        for direction in DIRECTIONS {
            let mut session = Session::new(language);
            session.load(1, None);
            session.settings.enhanced = enhanced;
            session.settings.single = single;
            session.turn.delay = 0;
            let (x, y) = coords(session.game.player().unwrap());
            let (dx, dy) = direction.delta();
            let start_x = px::f(BOARD_X) + 12. + px::f(24 * x);
            let start_y = px::f(BAR_Y + BOARD_Y) + 12. + px::f(24 * y);
            mouse_click(&mut session, c, video, start_x + px::f(24 * dx), start_y + px::f(24 * dy));
            session.update(PULSE, None);
            let expected = position(x + dx, y + dy);
            if session.game.player() != expected || session.game.steps != 1 {
                return Err(format!("Premier pas au clic incorrect : {direction:?}, pas à pas={single}").into());
            }
            if !single {
                // Le moteur est sur la destination, le dessin est toujours à son point de départ.
                mouse_click(&mut session, c, video, start_x, start_y);
            }
            session.update(PULSE * 8, None);
            if session.game.player() != expected || session.game.steps != 1 {
                return Err(format!("Berti ne s’arrête pas sur la case attendue : {direction:?}").into());
            }
        }
    }
    Ok(())
}

struct CheckDir(std::path::PathBuf);
impl Drop for CheckDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn check_dir() -> Result<CheckDir, Error> {
    let test_dir = std::env::temp_dir().join(format!(
        "banana-sdl-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    std::fs::create_dir(&test_dir)?;
    Ok(CheckDir(test_dir))
}

pub fn interface(
    c: &mut WindowCanvas,
    art: &mut Art,
    sounds: Option<&Sounds>,
    video: &VideoSubsystem,
    hook: &DispatchHook,
    dir: Option<&Path>,
) -> Result<(), Error> {
    // Exercise the same profile commands as the interactive game in an isolated INI.
    let test_dir = check_dir()?;
    let store = super::Store::directory(&test_dir.0);
    let mut progress = super::Progress::default();
    progress.clear(1, 54);
    store
        .create("Berti", "", &progress)
        .map_err(|e| format!("Création du profil de contrôle ({e:?})"))?;
    if let Some(d) = dir {
        std::fs::create_dir_all(d)?;
    }
    for l in LANGUES {
        let mut game = Session::new(l);
        game.settings.enhanced = art.smooth();
        game.profile.store = Some(store.clone());
        game.dispatch_hook = hook.clone();
        let press = |game: &mut Session, canvas: &WindowCanvas, k| -> Result<(), Error> {
            if game.handle_event(key_event(canvas, k), canvas, video, None) == EventResult::Handled
            {
                Ok(())
            } else {
                Err(format!("Touche de contrôle non traitée : {k:?}").into())
            }
        };
        // Record the same window and input handlers used when launched from Finder.
        game.draw(c, art)?;
        capture(c, dir, l, "titre")?;
        press(&mut game, c, Keycode::Return)?;
        game.draw(c, art)?;
        verifier_bouton_central(&mut game, c, art, video, dir, l)?;
        verifier_pilotage(c, video, l, art.smooth())?;
        press(&mut game, c, Keycode::F4)?;
        game.draw(c, art)?;
        capture(c, dir, l, "langue")?;
        press(&mut game, c, Keycode::Return)?;
        game.draw(c, art)?;
        capture(c, dir, l, "langues")?;
        press(&mut game, c, Keycode::Escape)?;
        press(&mut game, c, Keycode::Escape)?;
        press(&mut game, c, Keycode::F1)?;
        game.draw(c, art)?;
        capture(c, dir, l, "aide")?;
        press(&mut game, c, Keycode::Escape)?;
        game.profile.progress.clear(1, 54);
        game.profile.unsaved = true;
        let snap = |game: &Session,
                    name: &str,
                    c: &mut WindowCanvas,
                    art: &mut Art|
         -> Result<Surface<'static>, Error> {
            game.draw(c, art)?;
            capture(c, dir, l, name)
        };
        game.open_menu(0);
        snap(&game, "menu-jeu", c, art)?;
        game.open_menu(1);
        snap(&game,"options",c,art)?;
        game.open_menu(2);
        snap(&game, "menu", c, art)?;
        game.key(Keycode::Escape, None);
        // L’éditeur d’étages sur l’étage 5, sa palette, son curseur et son aide.
        game.ouvrir_editeur(banana_fr::grille::etage(5));
        snap(&game, "editeur", c, art)?;
        game.key(Keycode::F1, None);
        snap(&game, "editeur-aide", c, art)?;
        game.key(Keycode::F1, None);
        game.key(Keycode::Escape, None);
        if game.editeur.is_some() || game.page != Page::Game {
            return Err("Échap ne referme pas l’éditeur d’étages".into());
        }
        let about = key_event(c, Keycode::F12);
        if game.handle_event(about, c, video, sounds) != EventResult::Handled {
            return Err("Ouverture de la boîte À propos impossible".into());
        }
        let first = snap(&game, "a-propos", c, art)?;
        game.game.set_seed(0);
        game.update(PULSE + crate::interface::EYELID, None);
        let second = snap(&game, "a-propos-clignement", c, art)?;
        game.update(PULSE, None);
        let third = snap(&game, "a-propos-retour", c, art)?;
        let (base, blink) = (pixels(&first), pixels(&second));
        let w = first.width() as usize;
        if base != pixels(&third) {
            return Err("L’icône ne retrouve pas son image initiale".into());
        }
        let diff: Vec<_> = base
            .as_chunks::<3>()
            .0
            .iter()
            .zip(blink.as_chunks::<3>().0)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, _)| (i % w, i / w))
            .collect();
        let valid = if w != crate::screen::W as usize {
            !diff.is_empty()
        } else if art.smooth() {
            // Dans le portrait en cellulo, l’anticrénelage couvre le coin de chaque
            // pupille. Les sclères, les joues et le fond doivent rester immobiles.
            diff.contains(&(146, 148)) && diff.contains(&(152, 148))
                && diff.iter().all(|&(x,y)| (148..=150).contains(&y)
                    && ((146..=147).contains(&x) || (152..=153).contains(&x)))
        } else {
            diff == [(146, 148), (152, 148)]
        };
        if !valid {
            return Err(format!("Pixels du clignement incorrects ({diff:?})").into());
        }
        game.key(Keycode::Escape, None);
        game.command(Command::Floors, None);
        snap(&game, "etages", c, art)?;
        game.key(Keycode::Escape, None);
        game.command(Command::Save, None);
        game.modal_text("Berti");
        game.key(Keycode::Tab, None);
        game.modal_text("Banane");
        snap(&game, "enregistrer", c, art)?;
        game.key(Keycode::Escape, None);
        game.request(super::Next::Quit, None);
        snap(&game, "confirmation", c, art)?;
        game.key(Keycode::Escape, None);
        game.command(Command::Scores, sounds);
        snap(&game, "classement", c, art)?;
        game.key(Keycode::Escape, None);
        game.profile.unsaved = false;
        game.command(Command::Open, None);
        game.key(Keycode::Down, None);
        snap(&game, "ouvrir", c, art)?;
        game.key(Keycode::Return, None);
        if game.profile.player.as_ref().map(|p| p.name.as_str()) != Some("Berti") {
            return Err("Reprise du profil de contrôle impossible".into());
        }
        game.command(Command::Password, None);
        game.key(Keycode::Tab, None);
        game.modal_text("Banane");
        snap(&game, "mot-de-passe", c, art)?;
        game.key(Keycode::Escape, None);
        game.ui.dialog = Some(Dialog::Error(Failure::Name));
        snap(&game, "erreur", c, art)?;
    }
    Ok(())
}

/// Vérifie un vrai clic SDL, les pixels produits par les deux atlas, puis la relecture du même choix.
pub fn graphics_switch(
    c: &mut WindowCanvas,
    art: &mut Art,
    video: &VideoSubsystem,
) -> Result<(), Error> {
    let dir = std::env::temp_dir().join(format!(
        "banana-graphiques-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    std::fs::create_dir(&dir)?;
    let result = (|| -> Result<(), Error> {
        let mut game = Session::new(Langue::English);
        game.set_preferences(Some(dir.clone()));
        let start = art.smooth();
        game.settings.enhanced = start;
        game.load(1, None);
        let cells = game.game.cells;
        let mut other = art.alternate()?;
        let mut screens = Vec::new();
        for pass in 0..3 {
            if pass != 0 {
                mouse_click(&mut game,c,video,72.,8.);
                mouse_click(&mut game,c,video,82.,px::f(crate::interface::graphics_menu_y()));
                art.select(&mut other, game.settings.enhanced);
                game.finish_graphics(true);
                let mut reopened = Session::new(Langue::English);
                reopened.set_preferences(Some(dir.clone()));
                if reopened.settings.enhanced != art.smooth()
                    || reopened.settings.enhanced != (if pass == 1 { !start } else { start })
                {
                    return Err(
                        "Le choix graphique du clic SDL ne survit pas à la réouverture".into(),
                    );
                }
            }
            game.draw(c, art)?;
            let surf = c
                .read_pixels(sdl3::rect::Rect::new(16, 70, 504, 312))?
                .convert_format(PixelFormat::RGB24)?;
            screens.push(pixels(&surf));
        }
        if screens[0] != screens[2] || screens[0] == screens[1] || game.game.cells != cells {
            return Err("Bascule des deux rendus incorrecte".into());
        }
        // Carte graphique réinitialisée : toutes les textures se rechargent et l’écran revient
        // à l’identique. Cibles de rendu perdues : le fond du plateau se redessine.
        let board = |c: &mut WindowCanvas| -> Result<Vec<u8>, Error> {
            Ok(pixels(&c.read_pixels(sdl3::rect::Rect::new(16, 70, 504, 312))?.convert_format(PixelFormat::RGB24)?))
        };
        *art = art.reload()?;
        game.draw(c, art)?;
        let reloaded = board(c)?;
        art.forget_layer();
        game.draw(c, art)?;
        if reloaded != screens[2] || board(c)? != screens[2] {
            return Err("Rendu différent après une réinitialisation de la carte graphique".into());
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(dir);
    result
}

/// Produit des images du même plateau et de la même session pour les deux rendus.
pub fn walk(c: &mut WindowCanvas, art: &mut Art, dir: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(dir)?;
    let mut game = Session::new(Langue::Francais);
    game.settings.enhanced = art.smooth();
    game.game.set_seed(0);
    game.key(Keycode::Return, None);
    game.update(PULSE * u32::from(super::START_PULSES), None);
    let mut previous = std::time::Duration::ZERO;
    for frame in 0..=252 {
        let t = std::time::Duration::from_nanos(frame * 1_000_000_000 / 60);
        match frame {
            0 => game.key(Keycode::Right, None),
            24 => game.key(Keycode::Up, None),
            168 => game.key(Keycode::Right, None),
            216 => game.key(Keycode::Down, None),
            _ => false,
        };
        game.update(t - previous, None);
        previous = t;
        game.draw(c, art)?;
        c.read_pixels(None)?
            .save_bmp(dir.join(format!("{frame:04}.bmp")))?;
    }
    Ok(())
}

/// Suit les trois Berti depuis leur case initiale. Sans dossier, contrôle une minute de démonstration.
pub fn demo(c: &mut WindowCanvas, art: &mut Art, dir: Option<&Path>) -> Result<(), Error> {
    use std::io::{BufWriter, Write};
    use std::time::Duration;

    let mut session = Session::new(Langue::Francais);
    session.settings.enhanced = art.smooth();
    session.game.set_seed(0);
    let mut actors: [usize; 3] = session
        .game
        .cells
        .iter()
        .enumerate()
        .filter_map(|(at, cell)| (cell.tile == 2).then_some(at))
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "Trois Berti attendus au départ")?;
    let mut log = if let Some(path) = dir {
        std::fs::create_dir_all(path)?;
        let mut file = BufWriter::new(std::fs::File::create(path.join("berti.tsv"))?);
        writeln!(
            file,
            "image\tphase\treste_ns\tberti\tdepart\tarrivee\tcolonne\tclignement"
        )?;
        Some(file)
    } else {
        None
    };
    let first_frame = 6 * 60; // Le titre laisse naturellement place à la grille après six secondes.
    let end = if dir.is_some() {
        first_frame + 6 * 60
    } else {
        60 * 60
    };
    let mut previous = Duration::ZERO;
    let mut single_left = 0;
    for n in 0..end {
        let t = Duration::from_nanos(n * 1_000_000_000 / 60);
        let old_phase = session.turn.phase;
        session.update(t - previous, None);
        previous = t;
        if old_phase == 0 && session.turn.phase == 1 {
            for at in &mut actors {
                if let Some(m) = session.game.motions.iter().find(|m| m.from == *at) {
                    *at = m.to;
                }
            }
            if actors.iter().enumerate().any(|(index, at)| {
                session.game.cells[*at].tile != 2 || actors[..index].contains(at)
            }) {
                return Err("Le suivi des trois Berti a perdu un personnage".into());
            }
        }
        if n < first_frame {
            continue;
        }
        session.draw(c, art)?;
        if let Some(path) = dir {
            c.read_pixels(None)?
                .save_bmp(path.join(format!("{:04}.bmp", n - first_frame)))?;
        }
        let mut walking_left = 0;
        for (id, &at) in actors.iter().enumerate() {
            let cell = session.game.cells[at];
            let origin = session
                .game
                .motions
                .iter()
                .find(|m| m.to == at)
                .map_or(at, |m| m.from);
            let column = cell.facing.map_or(0, |d| d.column())
                + 4 * i32::from(cell.pushing())
                + 8 * i32::from(cell.collecting());
            walking_left += u8::from(column == 1 && origin != at);
            if let Some(file) = &mut log {
                writeln!(
                    file,
                    "{}\t{}\t{}\t{}\t{origin}\t{at}\t{column}\t{}",
                    n - first_frame,
                    session.turn.phase,
                    session.pacing.remainder.as_nanos(),
                    id + 1,
                    u8::from(cell.blink())
                )?;
            }
        }
        if walking_left == 1 {
            single_left += 1;
        }
    }
    if let Some(file) = &mut log {
        file.flush()?;
    }
    if single_left == 0 {
        return Err("Aucune marche isolée vers la gauche sur le parcours témoin".into());
    }
    println!(
        "{} images, trois Berti suivis, {} images avec un seul Berti marchant vers la gauche",
        end - first_frame,
        single_left
    );
    Ok(())
}

/// Chronomètre une session entière à cadence de simulation identique, après échauffement.
pub fn timing(c: &mut WindowCanvas, art: &mut Art) -> Result<(), Error> {
    use std::time::{Duration, Instant};
    let (w, h) = c.output_size()?;
    println!(
        "pilote={} pixels={}x{} mode={}",
        c.renderer_name,
        w,
        h,
        if art.smooth() {
            "ameliore"
        } else {
            "classique"
        }
    );
    for level in [1, 25, 50] {
        let mut game = Session::new(Langue::Francais);
        game.settings.enhanced = art.smooth();
        game.load(level, None);
        game.update(PULSE * u32::from(super::START_PULSES), None);
        let mut durations = Vec::new();
        for n in 0..=360 {
            if n % 60 == 0 {
                game.key(
                    [Keycode::Right, Keycode::Up, Keycode::Left, Keycode::Down][(n / 60) % 4],
                    None,
                );
            }
            let start = Instant::now();
            let dt = Duration::from_nanos(
                ((n + 1) * 1_000_000_000 / 60 - n * 1_000_000_000 / 60) as u64,
            );
            game.update(dt, None);
            game.draw(c, art)?;
            c.present();
            if n >= 61 {
                durations.push(start.elapsed().as_micros());
            }
        }
        durations.sort_unstable();
        println!(
            "etage={level} images={} mediane_us={} p95_us={} p99_us={}",
            durations.len(),
            durations[durations.len() / 2],
            durations[durations.len() * 95 / 100],
            durations[durations.len() * 99 / 100]
        );
    }
    Ok(())
}

/// Horloge de rendu réelle, scène déterministe et clics transmis au gestionnaire SDL.
pub fn switch_timing(
    c: &mut WindowCanvas,
    art: &mut Art,
    video: &VideoSubsystem,
) -> Result<(), Error> {
    use std::time::{Duration, Instant, SystemTime};
    let temp = std::env::temp_dir().join(format!("banana-bascule-{}-{}",
        std::process::id(), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_nanos()));
    std::fs::create_dir(&temp)?;
    let result = (|| -> Result<(), Error> {
        let mut game = Session::new(Langue::Francais);
        game.set_preferences(Some(temp.clone()));
        game.settings.enhanced = art.smooth();
        game.load(1, None);
        game.update(PULSE * u32::from(super::START_PULSES), None);
        game.key(Keycode::Up, None);
        let mut alternate = art.alternate()?;
        let mut previous = Instant::now();
        let size = c.output_size()?;
        println!("pilote={} pixels={}x{} depart={}", c.renderer_name, size.0, size.1, art.smooth());
        println!("essai\tcible\tcommande_us\tselection_us\tdessin_us\tclic_presentation_us\tintervalle_avant_us\tintervalle_bascule_us\tintervalle_suivant_us");
        let mut last_interval = 0;
        let mut pending = None;
        for i in 0..196 {
            let frame = Duration::from_nanos((i + 1) * 1_000_000_000 / 60 - i * 1_000_000_000 / 60);
            std::thread::sleep(frame.saturating_sub(previous.elapsed()));
            game.update(frame, None);
            if i % 16 == 4 {
                mouse_click(&mut game,c,video,72.,8.);
            }
            let start = Instant::now();
            let switch = i % 16 == 5;
            if switch {
                let (x, y) = (82., px::f(crate::interface::graphics_menu_y()));
                mouse_click(&mut game,c,video,x,y);
                if game.settings.enhanced == art.smooth() { return Err("Le clic de mesure a manqué la commande graphique".into()); }
            }
            let command = Instant::now();
            if switch { art.select(&mut alternate, game.settings.enhanced); }
            let selected = Instant::now();
            game.draw(c, art)?;
            c.present();
            let now = Instant::now();
            let interval = now.duration_since(previous).as_micros();
            if let Some(record) = pending.take() { println!("{record}\t{interval}"); }
            if switch {
                pending = Some(format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", i / 16 + 1,
                    if art.smooth() { "ameliore" } else { "classique" },
                    command.duration_since(start).as_micros(), selected.duration_since(command).as_micros(),
                    now.duration_since(selected).as_micros(), now.duration_since(start).as_micros(), last_interval, interval));
            }
            previous = now;
            last_interval = interval;
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(temp);
    result
}

/// Clics simulés dans la fenêtre redimensionnée, avec un fichier de langue jetable.
fn verifier_clics_langues(
    c: &mut WindowCanvas,
    art: &mut Art,
    click: impl Fn(&mut Session, &WindowCanvas, f32, f32),
) -> Result<(), Error> {
    use crate::{interface::BAR_Y, langues::ChoixLangue, screen, session::OptionFocus};

    let (ww, wh) = c.window().size();
    let dir = check_dir()?;
    let fichier = dir.0.join("langue.txt");
    // Commencer en anglais pour que le premier clic sur Français change aussi la langue.
    let mut jeu = Session::new(Langue::English);
    jeu.settings.enhanced = art.smooth();
    jeu.settings.language_file = Some(fichier.clone());
    jeu.load(1, None);
    let zones = [("libellé", 89, 143), ("nom", 120, 172), ("flèche", 232, 172)];
    for (zone, x, y) in zones {
        let ouvrir = |jeu: &mut Session, c: &WindowCanvas| -> Result<(), Error> {
            click(jeu, c, 350., px::f(BAR_Y + 26));
            click(jeu, c, px::f(x), px::f(BAR_Y + y));
            let liste = OptionFocus::Languages { row: jeu.language_row(), from_options: true };
            if jeu.options != Some(liste) {
                return Err(format!("Liste des langues absente ou mal positionnée à {ww}×{wh} ({zone})").into());
            }
            Ok(())
        };
        for (i, langue) in LANGUES.into_iter().enumerate() {
            ouvrir(&mut jeu, c)?;
            jeu.draw(c, art)?;
            let screen::RectSpec(x, y, _, h) = screen::option_row(i);
            click(&mut jeu, c, px::f(x + 32), px::f(BAR_Y + y + px::at(h) / 2));
            let relue = ChoixLangue::lire(&fichier);
            if jeu.options.is_some() || jeu.settings.language_choice != ChoixLangue::Fixe(langue)
                || relue != ChoixLangue::Fixe(langue)
            {
                return Err(format!(
                    "Sélection à {ww}×{wh} ({zone}) : {langue:?} attendue, choix {:?}, fichier {relue:?}, panneau {:?}",
                    jeu.settings.language_choice, jeu.options
                ).into());
            }
        }
        let avant = jeu.settings.language_choice;
        ouvrir(&mut jeu, c)?;
        jeu.key(Keycode::Down, None);
        let screen::RectSpec(x, y, w, h) = screen::CANCEL_LANGUAGE;
        click(&mut jeu, c, px::f(x + px::at(w) / 2), px::f(BAR_Y + y + px::at(h) / 2));
        if jeu.options != Some(OptionFocus::Language) || jeu.settings.language_choice != avant
            || ChoixLangue::lire(&fichier) != avant
        {
            return Err(format!("Annulation du choix de langue incorrecte à {ww}×{wh} ({zone})").into());
        }
        click(&mut jeu, c, 350., px::f(BAR_Y + 26));
    }
    println!("Langues à {ww}×{wh} : {} sélections et {} annulations conformes.", LANGUES.len() * zones.len(), zones.len());
    Ok(())
}

/// Vérifie au rendu réel la géométrie des contrôles, puis envoie des clics en points de fenêtre.
pub fn resize(c: &mut WindowCanvas, art: &mut Art, video: &VideoSubsystem, dir: Option<&Path>) -> Result<(), Error> {
    use crate::{interface::BAR, screen::{H,W}};
    if let Some(path) = dir { std::fs::create_dir_all(path)?; }
    let mut game = Session::new(Langue::Francais);
    game.load(1,None);
    for &(ww,wh) in &[(536,412), (1072,824), (1300,620), (610,900), (805,619), (401,307)] {
        c.window_mut().set_size(ww,wh)?;
        c.window().sync();
        c.set_viewport(None);
        let (ww,wh) = c.window().size();
        let physical = c.window().size_in_pixels();
        let k = (px::fs(physical.0)/px::fs(W)).min(px::fs(physical.1)/px::fs(H+BAR));
        let ox = (px::fs(physical.0)-px::fs(W)*k)/2.;
        let oy = (px::fs(physical.1)-px::fs(H+BAR)*k)/2.;
        let click = |game: &mut Session, c: &WindowCanvas, lx:f32, ly:f32| {
            let x=(ox+k*lx)*px::fs(ww)/px::fs(physical.0);
            let y=(oy+k*ly)*px::fs(wh)/px::fs(physical.1);
            mouse_click(game,c,video,x,y);
        };
        verifier_clics_langues(c, art, click)?;
        game.options = None;
        game.draw(c,art)?;
        click(&mut game,c,350., px::fs(BAR)+26.);
        if game.options.is_none() { return Err(format!("Le bouton Options est décalé à {ww}×{wh}").into()); }
        game.draw(c,art)?;
        // SDL limite ReadPixels au rectangle logique. Lire la cible entière, bandes comprises.
        c.set_logical_size(0,0,sdl3::sys::render::SDL_LOGICAL_PRESENTATION_DISABLED)?;
        let picture = c.read_pixels(None)?.convert_format(PixelFormat::RGB24)?;
        c.set_logical_size(W,H+BAR,sdl3::sys::render::SDL_LOGICAL_PRESENTATION_LETTERBOX)?;
        let actual = (picture.width(),picture.height());
        if actual != physical { return Err(format!("Surface lue {actual:?}, fenêtre physique {physical:?}").into()); }
        let rgb=pixels(&picture);
        let at=|x:usize,y:usize| { let n=(y*physical.0 as usize+x)*3; &rgb[n..n+3] };
        let expected = |v:f32, offset:f32| (v*k+offset).round() as i32;
        // La barre bleue du panneau Options sert de repère de taille et de position.
        let row=expected(104.+px::fs(BAR),oy) as usize;
        let inside_x=expected(462.,ox) as usize;
        let blue = [0,0,128];
        let xs:Vec<_>=(0..physical.0 as usize).filter(|&x| at(x,row)==blue).collect();
        let ys:Vec<_>=(0..physical.1 as usize).filter(|&y| at(inside_x,y)==blue).collect();
        let close=|measured:i32,goal:i32| (measured-goal).abs()<=2;
        if xs.is_empty() || ys.is_empty() || !close(px::pos(xs[0]),expected(64.,ox))
            || !close(px::pos(xs[xs.len()-1]+1-xs[0]), (408.*k).round() as i32)
            || !close(px::pos(ys[0]), expected(102.+px::fs(BAR),oy))
            || !close(px::pos(ys[ys.len()-1]+1-ys[0]), (px::fs(crate::screen::OPTIONS_TITLE_HEIGHT)*k).round() as i32) {
            return Err(format!("Rapport de dessin incorrect à {ww}×{wh}, x={:?}..{:?}, y={:?}..{:?}, k={k}",xs.first(),xs.last(),ys.first(),ys.last()).into());
        }
        if ox>2. || oy>2. {
            if at(0,0)!=[192,192,192] {return Err(format!("Le fond gris n’atteint pas le bord à {ww}×{wh}").into());}
            let choice=game.options;
            mouse_click(&mut game,c,video,0.,0.);
            if choice!=game.options {return Err("Un clic dans la marge a activé un contrôle".into());}
        }
        if let Some(path)=dir { picture.save_bmp(path.join(format!("{ww}x{wh}.bmp")))?; }
        let enabled=game.settings.enhanced;
        let r=crate::screen::setting_row(0);
        click(&mut game,c,px::f(r.0+10),px::f(r.1+8)+px::fs(BAR));
        if game.settings.enhanced==enabled {return Err("Case graphique décalée après redimensionnement".into());}
        game.options = None;
        game.load(1, None);
        game.turn.delay = 0;
        let (bx, by) = banana_fr::coords(game.game.player().unwrap());
        click(&mut game, c, px::f(crate::screen::BOARD_X + (24 * bx) + 12),
            px::f(crate::interface::BAR_Y + crate::screen::BOARD_Y + (24 * by) - 12));
        game.update(PULSE, None);
        if game.game.player() != banana_fr::position(bx, by - 1) {
            return Err(format!("Clic de déplacement décalé à {ww}×{wh}").into());
        }
        println!("fenetre={ww}x{wh} pixels={}x{} echelle={k:.4} geometrie_et_clics=ok",physical.0,physical.1);
        c.present();
    }
    Ok(())
}
/// Mode facile : de vrais clics SDL sur le plateau, puis le planificateur et le moteur.
/// Un clic sur la peau termine le premier étage. Devant un monstre qui garde le
/// passage, Berti s’arrête une case avant et le repère passe au blanc.
pub fn easy_mode(c: &mut WindowCanvas, art: &mut Art, video: &VideoSubsystem, sdl: &sdl3::Sdl, dir: Option<&Path>) -> Result<(), Error> {
    use crate::{interface::BAR_Y, screen::{BOARD_X, BOARD_Y}};
    use banana_fr::{coords, position, Game, Status, CELLS};
    if let Some(path) = dir { std::fs::create_dir_all(path)?; }
    let click_cell = |game: &mut Session, c: &WindowCanvas, cell: usize| {
        let (x, y) = coords(cell);
        mouse_click(game, c, video, px::f(BOARD_X + 24 * x + 12), px::f(BAR_Y + BOARD_Y + 24 * y + 12));
    };
    let mut game = Session::new(Langue::Francais);
    game.settings.enhanced = art.smooth();
    game.load(1, None);
    game.turn.delay = 0;
    game.settings.easy = true;
    let peel = game.game.cells.iter().position(|cell| cell.tile == 4).ok_or("Peau du premier étage introuvable")?;
    click_cell(&mut game, c, peel);
    if game.turn.destination != Some(peel) { return Err("Le clic du mode facile n’a pas retenu la case de la peau".into()); }
    let mut pulses = 0;
    while game.game.status == Status::Playing && pulses < 4 * 80 {
        game.update(PULSE, None);
        pulses += 1;
        if pulses % 56 == 2 {
            game.draw(c, art)?;
            capture(c, dir, Langue::Francais, &format!("mode-facile-{:02}", pulses / 56))?;
        }
    }
    if game.game.status != Status::Cleared || game.game.steps > 60 {
        return Err(format!("Premier étage non terminé d’un clic ({:?}, {} pas)", game.game.status, game.game.steps).into());
    }
    let steps = game.game.steps;

    // Le même étage, le guide sur son propre fil comme dans le jeu : chaque réponse réveille
    // la boucle par un événement SDL, et Berti fait exactement les mêmes pas.
    use crate::planificateur::{Planner, Wake};
    let wake_events = sdl.event()?;
    wake_events.register_custom_event::<Wake>()?;
    let sender = wake_events.event_sender();
    let mut pump = sdl.event_pump()?;
    let mut threaded = Session::new(Langue::Francais);
    threaded.turn.planner = Planner::threaded(Box::new(move || {
        let _ = sender.push_custom_event(Wake);
    }));
    threaded.settings.enhanced = game.settings.enhanced;
    threaded.load(1, None);
    threaded.turn.delay = 0;
    threaded.settings.easy = true;
    click_cell(&mut threaded, c, peel);
    let (mut pulses, mut woken) = (0, 0);
    while threaded.game.status == Status::Playing && pulses < 4 * 80 {
        threaded.update(PULSE, None);
        pulses += 1;
        while threaded.turn.waiting {
            match pump.wait_event_timeout_ms(2000) {
                Some(Event::User { .. }) => woken += 1,
                Some(_) => {}
                None => return Err("Le guide sur son fil ne répond pas".into()),
            }
            threaded.update(std::time::Duration::ZERO, None);
        }
    }
    if threaded.game.status != Status::Cleared || threaded.game.steps != steps || woken == 0 {
        return Err(format!("Guide sur son fil : {:?} en {} pas au lieu de {steps}, {woken} réveils", threaded.game.status, threaded.game.steps).into());
    }
    drop(pump);

    // Un monstre vert, enfermé au-dessus de la peau (4, 6) du couloir, prendrait Berti
    // dès qu’il la ramasserait. Sans autre chemin, Berti s’arrête devant, marqueur blanc,
    // puis renonce au bout d’un temps borné en le signalant.
    let corridor = |detour: bool| {
        let mut tiles = [3; CELLS];
        for x in 1..=8 { tiles[position(x, 6).unwrap()] = 0; }
        if detour {
            tiles[position(2, 7).unwrap()] = 0;
            tiles[position(8, 7).unwrap()] = 0;
            for x in 2..=8 { tiles[position(x, 8).unwrap()] = 0; }
        }
        tiles[position(2, 6).unwrap()] = 1;
        tiles[position(4, 5).unwrap()] = 10;
        tiles[position(4, 6).unwrap()] = 4;
        tiles[position(8, 6).unwrap()] = 4;
        Game::from_tiles(1, &tiles)
    };
    game.load(1, None);
    game.game = corridor(false);
    game.turn.delay = 0;
    click_cell(&mut game, c, position(8, 6).unwrap());
    game.update(PULSE * 4 * 6, None);
    game.draw(c, art)?;
    capture(c, dir, Langue::Francais, "mode-facile-attente")?;
    if game.game.status != Status::Playing || game.game.player() != position(3, 6) || !game.turn.holding {
        return Err(format!("Berti ne s’arrête pas devant le monstre ({:?}, case {:?})",
            game.game.status, game.game.player().map(coords)).into());
    }
    let mut waited = 6;
    while game.turn.destination.is_some() && waited < 150 {
        game.update(PULSE * 4, None);
        waited += 1;
    }
    game.draw(c, art)?;
    capture(c, dir, Langue::Francais, "mode-facile-renonce")?;
    if game.turn.destination.is_some() || game.game.status != Status::Playing || game.visible_notice() != Some(Texte::Garde) {
        return Err(format!("Berti ne renonce pas au passage gardé ({waited} tours, {:?})", game.game.status).into());
    }
    // Avec une boucle par la rangée 8, Berti contourne le monstre au lieu d’attendre.
    game.load(1, None);
    game.game = corridor(true);
    game.turn.delay = 0;
    click_cell(&mut game, c, position(8, 6).unwrap());
    let mut turns = 0;
    while game.turn.destination.is_some() && turns < 40 {
        game.update(PULSE * 4, None);
        turns += 1;
    }
    game.draw(c, art)?;
    capture(c, dir, Langue::Francais, "mode-facile-detour")?;
    if game.game.player() != position(8, 6) || game.game.status != Status::Playing || game.game.cells[position(4, 6).unwrap()].tile != 4 {
        return Err(format!("Berti ne contourne pas le passage gardé ({turns} tours, case {:?})", game.game.player().map(coords)).into());
    }
    println!("mode facile : étage 1 terminé en {steps} pas d’un seul clic, aussi avec le guide sur son fil ({woken} réveils), arrêt puis renoncement devant un monstre en {waited} tours, détour en {turns} tours");
    Ok(())
}
/// Une manette virtuelle de SDL suit le chemin d’une vraie : branchement, ouverture par le
/// jeu, boutons et stick jusqu’à la partie, puis débranchement.
pub fn gamepad(c: &WindowCanvas, video: &VideoSubsystem, sdl: &sdl3::Sdl) -> Result<(), Error> {
    use crate::manettes::Manettes;
    use banana_fr::{Direction, LAST_LEVEL};
    use sdl3::sys::gamepad as pad;
    /// Livre les événements en attente comme la boucle du jeu ; compte les branchements.
    fn suivre(pump: &mut sdl3::EventPump, game: &mut Session, manettes: &mut Manettes,
              c: &WindowCanvas, video: &VideoSubsystem) -> (u32, u32) {
        let (mut branchees, mut debranchees) = (0, 0);
        for event in pump.poll_iter() {
            match event {
                Event::GamepadAdded { which, .. } => {
                    manettes.brancher(which);
                    branchees += 1;
                }
                Event::GamepadRemoved { which, .. } => {
                    manettes.debrancher(which);
                    game.sticks.oublie(which);
                    debranchees += 1;
                }
                other => { game.handle_event(other, c, video, None); }
            }
        }
        (branchees, debranchees)
    }
    let mut manettes = Manettes::ouvrir(sdl).ok_or("Sous-système des manettes indisponible")?;
    let mut pump = sdl.event_pump()?;
    let mut game = Session::new(Langue::Francais);
    let manette = banana_sdl_platform::ManetteVirtuelle::brancher()?;
    if suivre(&mut pump, &mut game, &mut manettes, c, video).0 != 1 || manettes.nombre() != 1 {
        return Err("La manette branchée n’a pas été ouverte".into());
    }
    let mut appui = |game: &mut Session, bouton: pad::SDL_GamepadButton| -> Result<(), Error> {
        for appuye in [true, false] {
            manette.bouton(bouton.0, appuye)?;
            suivre(&mut pump, game, &mut manettes, c, video);
        }
        Ok(())
    };
    appui(&mut game, pad::SDL_GAMEPAD_BUTTON_START)?;
    if game.page != Page::Game || game.game.level != 1 { return Err("Start ne lance pas la partie".into()); }
    appui(&mut game, pad::SDL_GAMEPAD_BUTTON_DPAD_UP)?;
    if game.turn.pending.back() != Some(&Some(Direction::Up)) { return Err("La croix ne dirige pas Berti".into()); }
    appui(&mut game, pad::SDL_GAMEPAD_BUTTON_EAST)?;
    if game.turn.pending.back() != Some(&None) { return Err("B n’arrête pas Berti".into()); }
    appui(&mut game, pad::SDL_GAMEPAD_BUTTON_BACK)?;
    if !game.help { return Err("Select n’ouvre pas l’aide".into()); }
    appui(&mut game, pad::SDL_GAMEPAD_BUTTON_EAST)?;
    if game.help { return Err("B ne referme pas l’aide".into()); }
    game.profile.progress.reached = LAST_LEVEL;
    appui(&mut game, pad::SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER)?;
    if game.game.level != 2 { return Err("RB ne passe pas à l’étage suivant".into()); }
    for (axe, valeur) in [(pad::SDL_GAMEPAD_AXIS_LEFTX, -32_768), (pad::SDL_GAMEPAD_AXIS_LEFTX, 0)] {
        manette.axe(axe.0, valeur)?;
        suivre(&mut pump, &mut game, &mut manettes, c, video);
    }
    if game.turn.pending.back() != Some(&Some(Direction::Left)) { return Err("Le stick ne dirige pas Berti".into()); }
    drop(manette);
    if suivre(&mut pump, &mut game, &mut manettes, c, video).1 != 1 || manettes.nombre() != 0 {
        return Err("La manette débranchée reste ouverte".into());
    }
    println!("Manette virtuelle : ouverte au branchement, Start, croix, B, Select, RB et stick suivis, fermée au débranchement.");
    Ok(())
}

fn mouse_click(game: &mut Session, c: &WindowCanvas, video: &VideoSubsystem, x:f32, y:f32) {
    let common = sdl3::mouse::MouseButton::Left;
    let id = c.window().id();
    for event in [
        Event::MouseButtonDown { timestamp:0, window_id:id, which:0, mouse_btn:common, clicks:1, x, y },
        Event::MouseButtonUp { timestamp:0, window_id:id, which:0, mouse_btn:common, clicks:1, x, y }
    ] { game.handle_event(event,c,video,None); }
}

/// Confronte chaque image du plateau au placement attendu de chaque acteur et de chaque action.
pub fn actors(c: &mut WindowCanvas, art: &mut Art, dir: Option<&Path>) -> Result<(), Error> {
    use crate::screen::BoardFrame;
    use banana_fr::{position, Direction, Game, Motion};
    use sdl3::rect::Rect;
    if let Some(path) = dir { std::fs::create_dir_all(path)?; }
    let mut scene = Game::new(1).unwrap();
    let blank = *scene.cells.iter().find(|c| c.tile == 0).unwrap();
    scene.cells.fill(blank);
    let mut background = Game::new(1).unwrap();
    background.cells.fill(blank);
    let figures = [
        (1, "PLAYER", 3), (2, "PLAYER", 7), (7, "MONSTER1", 11), (10, "MONSTER2", 15),
    ];
    let (pw, _) = c.window().size_in_pixels();
    let zoom = px::at(pw / crate::screen::W);
    let region = Rect::new((16+2*24)*zoom, (50+5*24)*zoom,  // entoure la rangée testée
                           px::len(17*24*zoom), px::len(3*24*zoom+4*zoom));
    let read = |c: &WindowCanvas| -> Result<Surface<'static>, Error> {
        Ok(c.read_pixels(region)?.convert_format(PixelFormat::RGB24)?)
    };
    let mut count = 0;
    for (d, direction) in [Direction::Left, Direction::Right, Direction::Up, Direction::Down].into_iter().enumerate() {
        let (dx,dy) = direction.delta();
        for action in 0..3 {
            scene.cells.fill(blank);
            scene.motions.clear();
            for &(id, _, x) in &figures {
                let from = position(x, 6).unwrap();
                let to = position(x+dx, 6+dy).unwrap();
                let cell = &mut scene.cells[to];
                cell.tile = id;
                cell.facing = Some(direction);
                cell.set_pushing(action == 1 && id != 10);
                cell.set_collecting(action == 2 && id <= 2);
                scene.motions.push(Motion { from, to });
            }
            // À 60 Hz le déplacement historique de 24 px / 400 ms donne un pixel par image.
            for n in 0..24 {
                let row = n / 6;
                let frame = BoardFrame {
                    phase: ((row+1)%4) as u8,
                    fraction: Some((n%6) as f32 / 6.0),
                    retiring_door: None,
                };
                art.board_at(c, &scene, frame)?;
                let actual = read(c)?;
                if action == 0
                    && let Some(path) = dir {
                    actual.save_bmp(path.join(format!("{:03}.bmp", d*24+n)))?;
                }
                art.board(c, &background, 0)?;
                for &(id, sheet, x) in &figures {
                    let col = direction.column() + match (action,id) {
                        (1, 1|2|7) => 4,
                        (2, 1|2) => 8,
                        _ => 0,
                    };
                    // Cet oracle utilise le déplacement total à 60 Hz. Il reste
                    // indépendant du quart de case et de sa fraction côté rendu.
                    let (sheet, source) = if art.smooth() && id <= 2 && d < 2 {
                        let band = 4*i32::from(action==1) + 2*px::pos(d) + px::pos(n/12);
                        ("GAMBADE", Rect::new(px::pos(n%12)*28, band*28, 28, 28))
                    } else {
                        (sheet, Rect::new(col*29, px::pos(row)*28, 28, 28))
                    };
                    art.copy(c, sheet, source,
                             16+x*24+dx*px::pos(n), 50+6*24+dy*px::pos(n))?;
                }
                if pixels(&actual) != pixels(&read(c)?) {
                    return Err(format!("Pose ou coordonnée incorrecte, direction={direction:?} action={action} image={n}").into());
                }
                count += figures.len();
            }
        }
    }
    println!("{count} placements et poses conformes au pixel, joueur, démonstration et deux monstres.");
    Ok(())
}
