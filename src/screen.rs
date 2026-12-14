use crate::px;
use banana_fr::{coords, Direction, Game, Status, CELLS, HEIGHT, WIDTH};
use sdl3::pixels::{Color, PixelFormat};
use sdl3::rect::Rect;
use sdl3::render::{
    BlendMode, Canvas, FRect, ScaleMode, Texture, TextureCreator,
};
use sdl3::video::{Window, WindowContext};
use std::collections::BTreeMap;
use std::rc::Rc;
use crate::{langues::Langue, police};

pub const W: u32 = 536;
pub const H: u32 = 392;
pub const BOARD_X: i32 = 16;
pub const BOARD_Y: i32 = 50;
pub type WindowCanvas = Canvas<Window>;
pub struct Hud {
    pub steps: u32,
    pub paused: bool,
    pub blink: bool,
    pub reached: u8,
    pub pressed: Option<usize>,
}
pub(crate) type Error = Box<dyn std::error::Error>;

/// Le moteur a déjà choisi la destination. Seul le dessin parcourt la case.
#[derive(Clone, Copy)]
pub struct BoardFrame {
    pub phase: u8,
    pub fraction: Option<f32>,
    pub retiring_door: Option<(usize, u8)>,
}
impl BoardFrame {
    pub fn key(phase: u8) -> Self {
        Self {
            phase,
            fraction: None,
            retiring_door: None,
        }
    }
    /// Un dessin entier pour chaque quart de case parcouru (6 pixels).
    pub fn actor_phase(self) -> u8 {
        if self.fraction.is_some_and(|t| t < 1.0) { (self.phase + 3) % 4 } else { self.phase }
    }
    /// Une pose par pixel logique parcouru, soit 24 appuis intermédiaires par case. Au raccord des cycles,
    /// la position d’arrivée rejoint la pose de départ de la case suivante.
    pub fn gambade_phase(self) -> u8 {
        match self.fraction {
            Some(t) => (6 * ((self.phase + 3) % 4) + (6.0 * t.clamp(0., 1.)) as u8) % 24,
            None => 6 * (self.phase % 4),
        }
    }
    pub fn remaining(self) -> f32 {
        match self.fraction {
            Some(t) => 24.0 - 6.0 * (f32::from((self.phase + 3) % 4) + t),
            None => f32::from((4 - self.phase) % 4) * 6.0,
        }
    }
    fn cell_origin(self, to: usize, from: Option<usize>) -> (f32, f32) {
        let (x, y) = coords(to);
        let (sx, sy) = from.map(coords).unwrap_or((x, y));
        let remaining = self.remaining();
        (px::f(24 * x) + px::f(sx - x) * remaining,
         px::f(24 * y) + px::f(sy - y) * remaining)
    }
    pub fn pointer_direction(self, game: &Game, player: usize, x: i32, y: i32) -> Option<Direction> {
        let from = game.motions.iter().find(|m| m.to == player).map(|m| m.from);
        let (ox, oy) = self.cell_origin(player, from);
        let dx = px::f(x - BOARD_X) - ox - 12.;
        let dy = px::f(y - BOARD_Y) - oy - 12.;
        if (-12.0..12.0).contains(&dx) && (-12.0..12.0).contains(&dy) {
            None
        } else if dx.abs() >= dy.abs() {
            Some(if dx < 0. { Direction::Left } else { Direction::Right })
        } else {
            Some(if dy < 0. { Direction::Up } else { Direction::Down })
        }
    }
}

#[derive(Clone, Copy)]
struct BoardSprite {
    cell: usize,
    id: u8,
    x: f32,
    y: f32,
}

// Ordre des cases immobiles : même profondeur x+y et même départage par colonne
// que le tri des sprites en mouvement.
const BOARD_ORDER: [usize; CELLS] = {
    let mut order = [0; CELLS];
    let mut n = 0;
    let mut depth = 0;
    while depth < WIDTH + HEIGHT - 1 {
        let mut x = 0;
        while x < WIDTH && x <= depth {
            let y = depth - x;
            if y < HEIGHT {
                order[n] = x * HEIGHT + y;
                n += 1;
            }
            x += 1;
        }
        depth += 1;
    }
    order
};

struct BoardLayer<'a> {
    texture: Option<Texture<'a>>,
    density: u32,
    topology: [u8; CELLS],
    baked: [u8; CELLS],
}

impl BoardLayer<'_> {
    const MOVING: u8 = 0x80;

    fn topology(game: &Game, frame: BoardFrame) -> [u8; CELLS] {
        let mut tiles = std::array::from_fn(|i| match game.cells[i].tile {
            1 | 2 | 7 | 10 => Self::MOVING,
            id @ (3..=6 | 13..=24) => id,
            _ => 0,
        });
        for cell in [game.opening_door, frame.retiring_door.map(|(i, _)| i)].into_iter().flatten() {
            tiles[cell] |= Self::MOVING;
        }
        for motion in &game.motions {
            let (x0, y0) = coords(motion.from);
            let (x1, y1) = coords(motion.to);
            for x in x0.min(x1)..=x0.max(x1) {
                for y in y0.min(y1)..=y0.max(y1) {
                    tiles[x as usize * HEIGHT + y as usize] |= Self::MOVING;
                }
            }
        }
        tiles
    }

    fn static_tiles(topology: &[u8; CELLS]) -> [u8; CELLS] {
        let mut live = [false; CELLS];
        let mut baked = [0; CELLS];
        // Un sprite peut déborder de 4 px sur les cases voisines. Un objet
        // situé devant un sprite non mis en cache et qui le touche doit rester
        // dans le même ordre de dessin, même si cet objet est lui-même immobile.
        fn mark_neighbors(live: &mut [bool; CELLS], i: usize) {
            let (x, y) = (i / HEIGHT, i % HEIGHT);
            for nx in x.saturating_sub(1)..=(x + 1).min(WIDTH - 1) {
                let a = nx * HEIGHT + y.saturating_sub(1);
                let b = nx * HEIGHT + (y + 1).min(HEIGHT - 1);
                live[a..=b].fill(true);
            }
        }
        for (i, &id) in topology.iter().enumerate() {
            if id & Self::MOVING != 0 { mark_neighbors(&mut live, i); }
        }
        for i in BOARD_ORDER {
            let id = topology[i];
            if id == 0 || id & Self::MOVING != 0 { continue; }
            if live[i] { mark_neighbors(&mut live, i); } else { baked[i] = id; }
        }
        baked
    }
}

fn stationary_sprite(id: u8) -> (&'static str, i32, u32, i32, f32) {
    match id {
        3 => ("STONE", 0, 28, 28, 0.0),
        5 | 6 => ("STONE", i32::from(id) - 4, 28, 28, 0.0),
        19..=24 => ("STONE", i32::from(id) - 16, 28, 28, 0.0),
        4 => ("GARBAGE", 0, 20, 21, 4.0),
        13..=18 => ("GARBAGE", i32::from(id) - 12, 20, 21, 4.0),
        _ => unreachable!("objet fixe invalide"),
    }
}

struct Common<'a> {
    font: police::Font<'a>,
    icons: [sdl3::surface::Surface<'static>; 2],
}
struct BertiLevel<'a> {
    density: u32,
    player: Texture<'a>,
    stride: Texture<'a>,
}

/// Planches compressées de Berti, de face et de profil, à la définition `density` (1, 2 ou
/// 8). La définition ×4 est celle de l’atlas.
fn berti_sheets(density: u32) -> Option<(&'static [u8], &'static [u8])> {
    macro_rules! level {
        ($d:literal) => {(
            include_bytes!(concat!("../ressources/berti-densites/PLAYER-", $d, ".lz4")).as_slice(),
            include_bytes!(concat!("../ressources/berti-densites/GAMBADE-", $d, ".lz4")).as_slice(),
        )};
    }
    match density {
        1 => Some(level!(1)),
        2 => Some(level!(2)),
        8 => Some(level!(8)),
        _ => None,
    }
}
/// Dimensions à ×1 des planches de Berti, de face et de profil.
const PLAYER_SHEET: (u32, u32) = (13 * 29 - 1, 4 * 28);
const STRIDE_SHEET: (u32, u32) = (13 * 28, 8 * 28);

impl<'a> BertiLevel<'a> {
    /// Planches de Berti à la définition `density` (1, 2 ou 8). `None` si le pilote refuse
    /// leur taille : le plateau garde alors sa texture ×4, celle de l’atlas.
    fn load(factory: &'a TextureCreator<WindowContext>, density: u32) -> Result<Option<Self>, Error> {
        let Some((player, stride)) = berti_sheets(density) else { return Ok(None) };
        let texture = |data: &[u8], (width, height): (u32, u32)| -> Result<Option<Texture<'a>>, Error> {
            let surface = crate::illustrations::decode_surface(data)?;
            if (surface.width(), surface.height()) != (width * density, height * density) {
                return Err("Dimensions de la texture de Berti incorrectes".into());
            }
            let Ok(mut tex) = factory.create_texture_from_surface(&surface) else { return Ok(None); };
            tex.set_blend_mode(BlendMode::Blend);
            tex.set_scale_mode(ScaleMode::Linear);
            Ok(Some(tex))
        };
        let Some(player) = texture(player, PLAYER_SHEET)? else { return Ok(None) };
        let Some(stride) = texture(stride, STRIDE_SHEET)? else { return Ok(None) };
        Ok(Some(Self { density, player, stride }))
    }
}

pub struct Art<'a> {
    textures: BTreeMap<String, Texture<'a>>,
    door_frames: Vec<Texture<'a>>,
    /// Planches de Berti à la définition de la fenêtre, chargées à la demande : une seule à
    /// la fois. Aucune quand l’atlas ×4 convient, ou en mode classique.
    berti: Option<BertiLevel<'a>>,
    /// Définitions que le pilote a refusées, une par bit.
    refused_densities: u32,
    illustrations: crate::illustrations::Illustrations<'a>,
    common: Rc<Common<'a>>,
    scale: u32,
    sprites: Vec<BoardSprite>,
    backdrop: Texture<'a>,
    factory: &'a TextureCreator<WindowContext>,
    layer: BoardLayer<'a>,
}

fn take<'b>(input: &mut &'b [u8], count: usize) -> Result<&'b [u8], Error> {
    let (value, rest) = input.split_at_checked(count).ok_or("Atlas incomplet")?;
    *input = rest;
    Ok(value)
}
fn word(input: &mut &[u8]) -> Result<u16, Error> {
    Ok(u16::from_le_bytes(take(input, 2)?.try_into()?))
}

struct AtlasSheet<'a> {
    name: &'a str,
    w: u32,
    h: u32,
    bytes: &'a [u8],
}

fn read_sheet<'a>(input: &mut &'a [u8], scale: u32) -> Result<AtlasSheet<'a>, Error> {
    let len = usize::from(take(input, 1)?[0]);
    let name = std::str::from_utf8(take(input, len)?)?;
    let w = u32::from(word(input)?) * scale;
    let h = u32::from(word(input)?) * scale;
    let size = u32::from_le_bytes(take(input, 4)?.try_into()?);
    let bytes = take(input, size as usize)?;
    Ok(AtlasSheet { name, w, h, bytes })
}

pub(crate) fn png(bytes: &[u8]) -> Result<sdl3::surface::Surface<'static>, Error> {
    let mut stream = sdl3::iostream::IOStream::from_bytes(bytes)?;
    Ok(sdl3::surface::Surface::load_png_io(&mut stream)?)
}

impl<'a> Art<'a> {
    pub fn load(factory: &'a TextureCreator<WindowContext>, classic: bool) -> Result<Self, Error> {
        let common = Rc::new(Common {
            font: police::Font::load(factory)?,
            icons: [png(include_bytes!("../ressources/icone/lanceur.png"))?,
                    png(include_bytes!("../ressources/icone/lanceur-cligne.png"))?],
        });
        Self::load_mode(factory, classic, common)
    }
    fn load_mode(factory: &'a TextureCreator<WindowContext>, classic: bool, common: Rc<Common<'a>>) -> Result<Self, Error> {
        let mut input = if classic {
            include_bytes!("../ressources/atlas.bin").as_slice()
        } else {
            include_bytes!("../ressources/atlas-svg.bin").as_slice()
        };
        // Le mode classique et les anciens atlas améliorés utilisent encore des PNG.
        let packed = match take(&mut input, 4)? {
            b"BNS2" => false,
            b"BNS3" if !classic => true,
            _ => return Err("Atlas illisible".into()),
        };
        let scale = u32::from(take(&mut input, 1)?[0]);
        if scale != if classic { 1 } else { 4 } { return Err("Échelle de l’atlas incorrecte".into()); }
        let mut textures = BTreeMap::new();
        let mut door_frames = Vec::new();
        let mut floor = Vec::new();
        let tile = 24 * scale as usize;
        for _ in 0..word(&mut input)? {
            let AtlasSheet { name, w, h, bytes } = read_sheet(&mut input, scale)?;
            // En amélioré ces trois illustrations sont chargées à leur résolution d'affichage.
            if !classic && matches!(name, "ENTRY" | "ENTRY_DE" | "EXIT") { continue; }
            let surface = if packed { crate::illustrations::decode_surface(bytes)? } else { png(bytes)? };
            if (surface.width(), surface.height()) != (w, h) {
                return Err(format!("Dimensions de {name}").into());
            }
            if name == "GAMBADE" && (w, h) != (13 * 28 * scale, 8 * 28 * scale) {
                return Err("Dimensions de la planche de marche latérale".into());
            }
            if name == "BACKGROUND" {
                if w < 48 * scale || h < 48 * scale {
                    return Err("Planche BACKGROUND trop petite".into());
                }
                let surface = surface.convert_format(PixelFormat::RGBA32)?;
                let pitch = surface.pitch() as usize;
                floor.reserve_exact(WIDTH * 2 * tile * tile * 4);
                surface.with_lock(|pixels| {
                    for row in pixels.chunks_exact(pitch).take(2 * tile) {
                        floor.extend_from_slice(&row[..tile * 4]);
                        for _ in 1..WIDTH { floor.extend_from_slice(&row[tile*4..tile*8]); }
                    }
                });
                continue;
            }
            let masked = !matches!(name, "DIGITS" | "USERBUTTON" | "ENTRY" | "ENTRY_DE" | "EXIT");
            let mut tex = factory.create_texture_from_surface(&surface)?;
            tex.set_scale_mode(if classic { ScaleMode::Nearest } else { ScaleMode::Linear });
            tex.set_blend_mode(if masked { BlendMode::Blend } else { BlendMode::None });
            if let Some(index) = name.strip_prefix("DOOR~") {
                if index.parse::<usize>()? != door_frames.len()+1 { return Err(format!("Pose hors séquence {name}").into()); }
                door_frames.push(tex);
            } else {
                textures.insert(name.to_owned(), tex);
            }
        }
        let missing_icons = !textures.contains_key("XICON") || !textures.contains_key("XICON2");
        if !input.is_empty() || !textures.contains_key("STONE") || missing_icons
            || (!classic && (!textures.contains_key("LISTE") || !textures.contains_key("GAMBADE")))
            || floor.len() != WIDTH * 2 * tile * tile * 4
        {
            return Err("Atlas incomplet".into());
        }
        // Le fond ne change plus : une texture fixe, sans copie de travail en mémoire.
        let mut surface = sdl3::surface::Surface::new(px::size(WIDTH * tile), px::size(HEIGHT * tile), PixelFormat::RGBA32)?;
        let pitch = surface.pitch() as usize;
        let row_bytes = WIDTH * tile * 4;
        surface.with_lock_mut(|pixels| {
            for (y, dst) in pixels.chunks_exact_mut(pitch).enumerate() {
                let row = if y < tile { y } else { tile + y % tile };
                dst[..row_bytes].copy_from_slice(&floor[row * row_bytes..(row + 1) * row_bytes]);
            }
        });
        drop(floor);
        let mut backdrop = factory.create_texture_from_surface(&surface)?;
        drop(surface);
        backdrop.set_blend_mode(BlendMode::None);
        backdrop.set_scale_mode(if classic {
            ScaleMode::Nearest
        } else {
            ScaleMode::Linear
        });
        Ok(Self {
            textures,
            door_frames,
            berti: None,
            refused_densities: 0,
            illustrations: Default::default(),
            common,
            scale,
            backdrop,
            factory,
            layer: BoardLayer { texture: None, density: 0, topology: [0; CELLS], baked: [0; CELLS] },
            sprites: Vec::with_capacity(CELLS),
        })
    }
    /// L’autre mode graphique, chargé à la demande.
    pub fn alternate(&self) -> Result<Self, Error> {
        Self::load_mode(self.factory, self.smooth(), self.common.clone())
    }
    /// Les mêmes graphismes sur des textures neuves : après une réinitialisation de la carte
    /// graphique, les anciennes ne valent plus rien, lettres comprises.
    pub fn reload(&self) -> Result<Self, Error> {
        Self::load(self.factory, !self.smooth())
    }
    /// Le contenu des cibles de rendu est perdu : le fond du plateau se redessinera.
    pub fn forget_layer(&mut self) {
        self.layer = BoardLayer { texture: None, density: 0, topology: [0; CELLS], baked: [0; CELLS] };
    }
    pub fn select(&mut self, alternate: &mut Self, enhanced: bool) {
        if self.smooth() != enhanced {
            self.illustrations.release();
            std::mem::swap(self, alternate);
        }
    }
    pub fn icon(&self, blink: bool) -> &sdl3::surface::Surface<'static> {
        &self.common.icons[usize::from(blink)]
    }
    /// Charge les planches de Berti à la définition de la fenêtre et libère les précédentes.
    /// À ×4, celles de l’atlas suffisent.
    fn adjust_berti_density(&mut self, w: u32, h: u32) -> Result<(), Error> {
        if !self.smooth() {
            return Ok(());
        }
        let factor = w.div_ceil(W).min(h.div_ceil(H + crate::interface::BAR));
        let density = match factor { 0 | 1 => 1, 2 => 2, 3 | 4 => 4, _ => 8 };
        if self.berti.as_ref().map(|level| level.density) == Some(density) {
            return Ok(());
        }
        self.berti = None;
        if density != 4 && self.refused_densities & density == 0 {
            self.berti = BertiLevel::load(self.factory, density)?;
            if self.berti.is_none() {
                self.refused_densities |= density;
                crate::journal::note(format!("Planches de Berti ×{density} refusées par la carte graphique : celles de l’atlas les remplacent."));
            }
        }
        Ok(())
    }
    pub fn set_language(&self, language: Langue) {
        self.common.font.set_language(language);
    }
    pub fn begin_frame(&mut self, c: &mut WindowCanvas) -> Result<(), Error> {
        let (w,h) = banana_sdl_platform::drawable_size(c)?;
        self.common.font.set_density((px::fs(w) / px::fs(W)).min(px::fs(h) / px::fs(H + crate::interface::BAR)));
        c.set_viewport(None);
        // A system-imposed aspect (e.g. fullscreen) extends the interface grey.
        c.set_draw_color(Color::RGB(192, 192, 192));
        c.clear();
        Ok(())
    }
    pub fn smooth(&self) -> bool {
        self.scale > 1
    }
    fn blit(
        &self,
        c: &mut WindowCanvas,
        tex: &Texture,
        density: u32,
        s: Rect,
        x: f32,
        y: f32,
    ) -> Result<(), Error> {
        let k = px::fs(density);
        // Les séparateurs rouges des planches de 1992 ne doivent pas entrer dans le filtre.
        let inset = if density > 1 { 0.5 } else { 0.0 };
        let source = FRect::new(
            px::f(s.x()) * k + inset,
            px::f(s.y()) * k + inset,
            px::fs(s.width()) * k - 2. * inset,
            px::fs(s.height()) * k - 2. * inset,
        );
        Ok(c.copy(
            tex,
            source,
            FRect::new(x, y, px::fs(s.width()), px::fs(s.height())),
        )?)
    }
    pub(crate) fn copy(
        &self,
        c: &mut WindowCanvas,
        n: &str,
        s: Rect,
        x: i32,
        y: i32,
    ) -> Result<(), Error> {
        self.copy_at(c, n, s, px::f(x), px::f(y))
    }
    pub(crate) fn copy_at(&self, c: &mut WindowCanvas, n: &str, s: Rect, x: f32, y: f32) -> Result<(), Error> {
        let (texture, density) = match (&self.berti, n) {
            (Some(level), "PLAYER") => (&level.player, level.density),
            (Some(level), "GAMBADE") => (&level.stride, level.density),
            _ => (&self.textures[n], self.scale),
        };
        self.blit(c, texture, density, s, x, y)
    }
    pub fn text(
        &self,
        c: &mut WindowCanvas,
        s: &str,
        x: i32,
        y: i32,
        scale: i32,
        color: Color,
    ) -> Result<(), Error> {
        self.common.font.draw(c, s, x, y, scale, color)
    }
    pub(crate) fn about_icon(&mut self, c: &mut WindowCanvas, x: i32, y: i32, closed: f32) -> Result<(), Error> {
        let all = Rect::new(0, 0, 32, 32);
        if closed >= 1.0 {
            return self.copy(c, "XICON2", all, x, y);
        }
        self.copy(c, "XICON", all, x, y)?;
        if closed > 0.0 {
            // Le fond est opaque aux deux yeux. Limiter le fondu à cette zone
            // évite de doubler le contour semi-transparent de l’icône.
            self.textures.get_mut("XICON2").expect("icône chargée").set_alpha_mod((closed * 255.0).round() as u8);
            let result = self.copy(c, "XICON2", Rect::new(11, 9, 10, 4), x + 11, y + 9);
            self.textures.get_mut("XICON2").expect("icône chargée").set_alpha_mod(255);
            result?;
        }
        Ok(())
    }
    /// Pièce `id` de l’éditeur d’étages, à l’arrêt, dans la case de 24 × 24 de coin `(x, y)`,
    /// telle que le plateau la dessine. Le sol est un carré de sa couleur.
    pub fn piece(&self, c: &mut WindowCanvas, id: u8, x: i32, y: i32) -> Result<(), Error> {
        match id {
            0 => {
                c.set_draw_color(Color::RGB(185, 1, 1));
                c.fill_rect(FRect::from(Rect::new(x, y, 24, 24)))?;
                Ok(())
            }
            1 | 7 | 10 => {
                let sheet = match id {
                    7 => "MONSTER1",
                    10 => "MONSTER2",
                    _ => "PLAYER",
                };
                self.copy(c, sheet, Rect::new(0, 0, 28, 28), x, y)
            }
            3..=6 | 13..=24 => {
                let (name, col, size, stride, inset) = stationary_sprite(id);
                self.copy_at(c, name, Rect::new(col * stride, 0, size, size), px::f(x) + inset, px::f(y) + inset)
            }
            _ => Ok(()),
        }
    }
    pub fn centered_label(&self, c: &mut WindowCanvas, label: &str, area: RectSpec, color: Color) -> Result<(), Error> {
        let (dx, dy) = police::centered_origin(label, area.2, area.3);
        self.text(c, label, area.0 + dx, area.1 + dy, 1, color)
    }
    /// Porte de couleur `col` entre ses poses `from` et `to`, à la fraction `t` de
    /// l’impulsion, dessinée en `at`.
    fn door(&self, c: &mut WindowCanvas, col: i32, (from, to): (u8, u8), t: f32, at: (f32, f32)) -> Result<(), Error> {
        let (x, y) = at;
        let count = self.door_frames.len() + 1;
        let sample = (t.clamp(0.0, 1.0) * count as f32).round() as usize;
        let (tex, row) = if sample == 0 {
            (&self.textures["DOOR"], from)
        } else if sample == count {
            if to == 3 { return Ok(()); }
            (&self.textures["DOOR"], to)
        } else {
            (&self.door_frames[sample-1], from)
        };
        self.blit(c, tex, self.scale, Rect::new(col * 28, i32::from(row)*28, 28, 28), x, y)
    }
    pub fn heading(
        &mut self,
        c: &mut WindowCanvas,
        end: bool,
        language: Langue,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if self.smooth() {
            self.illustrations.draw(c, self.factory, end, language)?;
            if !end && !matches!(language, Langue::Francais | Langue::English | Langue::Deutsch) {
                let line = language.texte(crate::langues::Texte::CreditMiseAJour);
                let x = 18 + 478 - police::width(line);
                self.text(c, line, x + 1, 52 + 292 + 1, 1, Color::RGB(14, 48, 53))?;
                self.text(c, line, x, 52 + 292, 1, Color::RGB(255, 255, 194))?;
            }
            return Ok(());
        }
        let name = if end { "EXIT" } else if language == Langue::Deutsch { "ENTRY_DE" } else { "ENTRY" };
        self.copy(c, name, Rect::new(0, 0, 500, 308), 18, 52)
    }
    pub fn hud(
        &self,
        c: &mut WindowCanvas,
        game: &Game,
        state: Hud,
    ) -> Result<(), Box<dyn std::error::Error>> {
        frame(c, 14, 48, 508, 316, true)?;
        self.copy(c, "GARBAGE", Rect::new(7 * 21, 0, 20, 20), 22, 17)?;
        self.copy(c, "GARBAGE", Rect::new(8 * 21, 0, 20, 20), 430, 17)?;
        for (v, x, n) in [(state.steps, 49, 6), (u32::from(game.level), 459, 3)] {
            let value = v.to_string();
            let blank = n - value.len().min(n);
            for j in 0..n {
                let digit = if j < blank {
                    10
                } else {
                    usize::from(value.as_bytes()[value.len() - (n - j)] - b'0')
                };
                self.copy(
                    c,
                    "DIGITS",
                    Rect::new(px::pos(digit * 13), 0, 13, 21),
                    x + px::pos(j * 13),
                    17,
                )?;
            }
        }
        for (col, x) in [(1, 219), (0, 253), (2, 287)] {
            self.copy(
                c,
                "USERBUTTON",
                Rect::new(
                    col * 30,
                    if (col == 1 && game.level <= 1)
                        || (col == 2 && (game.level == 0 || game.level >= state.reached))
                    {
                        60
                    } else if state.pressed == Some(col as usize) || (col == 0 && state.paused) {
                        30
                    } else if col == 0 && state.blink {
                        60
                    } else {
                        0
                    },
                    30,
                    30,
                ),
                x,
                12,
            )?;
        }
        Ok(())
    }
    fn prepare_board_layer(&mut self, c: &mut WindowCanvas, g: &Game, frame: BoardFrame) -> Result<bool, Error> {
        let (w, h) = banana_sdl_platform::drawable_size(c)?;
        // Le titre et la fin n’utilisent pas les planches de Berti. Les charger
        // seulement au premier plateau, après libération de l’illustration.
        self.illustrations.release();
        self.adjust_berti_density(w, h)?;
        let (lw, lh, _) = c.logical_size();
        // La copie finale est un transfert texel pour pixel. Une fenêtre à
        // échelle fractionnaire emprunte le dessin direct, sans rééchantillonnage.
        if lw == 0 || lh == 0 || w % lw != 0 || h % lh != 0 || w/lw != h/lh || c.scale() != (1.0,1.0) {
            return Ok(false);
        }
        let density = w/lw;
        if !(1..=4).contains(&density) { return Ok(false); }
        let topology = BoardLayer::topology(g, frame);
        if density == self.layer.density && topology == self.layer.topology {
            return Ok(self.layer.texture.is_some());
        }
        let baked = BoardLayer::static_tiles(&topology);
        self.layer.topology = topology;
        if self.layer.density == density && baked == self.layer.baked {
            return Ok(self.layer.texture.is_some());
        }
        let mut texture = if self.layer.density == density { self.layer.texture.take() } else { None };
        self.layer.density = density;
        self.layer.baked = baked;
        if !self.layer.baked.iter().any(|&id| id != 0) { return Ok(false); }
        if texture.is_none() {
            texture = self.factory.create_texture_target(self.factory.default_pixel_format(), 508*density, 316*density).ok();
        }
        let Some(mut target) = texture else { return Ok(false); };
        target.set_blend_mode(BlendMode::None);
        target.set_scale_mode(ScaleMode::Nearest);
        let mut draw = Ok(());
        c.with_texture_canvas(&mut target, |c| {
            draw = (|| -> Result<(), Error> {
                c.set_scale(px::fs(density), px::fs(density))?;
                c.set_clip_rect(Rect::new(0, 0, 504, 312));
                c.copy(&self.backdrop, None, Rect::new(0,0,504,312))?;
                for i in BOARD_ORDER {
                    let id = baked[i];
                    if id == 0 { continue; }
                    let (x,y) = coords(i);
                    let (name, col, side, stride, inset) = stationary_sprite(id);
                    self.blit(c, &self.textures[name], self.scale, Rect::new(col*stride, 0, side, side),
                              px::f(24*x) + inset, px::f(24*y) + inset)?;
                }
                Ok(())
            })();
        })?;
        draw?;
        self.layer.texture = Some(target);
        Ok(true)
    }
    pub fn board(
        &mut self,
        c: &mut WindowCanvas,
        g: &Game,
        phase: u8,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.board_at(c, g, BoardFrame::key(phase))
    }
    pub fn board_at(
        &mut self,
        c: &mut WindowCanvas,
        g: &Game,
        frame: BoardFrame,
    ) -> Result<(), Error> {
        let phase = frame.phase;
        let pose = frame.actor_phase();
        let cached = self.prepare_board_layer(c, g, frame)?;
        let dest = Rect::new(BOARD_X, BOARD_Y, 504, 312);
        if cached {
            let density = self.layer.density;
            c.copy(self.layer.texture.as_ref().unwrap(), Rect::new(0,0,504*density,312*density), dest)?;
        } else {
            c.copy(&self.backdrop, None, dest)?;
        }
        let mut origins = [None; CELLS];
        for m in &g.motions {
            origins[m.to].get_or_insert(m.from);
        }
        c.set_clip_rect(Rect::new(BOARD_X, BOARD_Y, 504, 312));
        self.sprites.clear();
        for (i, cell) in g.cells.iter().enumerate() {
            if cached && self.layer.baked[i] != 0 { continue; }
            let retiring = frame.retiring_door.filter(|&(at, _)| at == i);
            let id = retiring.map_or(cell.tile, |(_, tile)| tile);
            if !matches!(id, 1..=7 | 10 | 13..=24) {
                continue;
            }
            let (x, y) = frame.cell_origin(i, origins[i]);
            self.sprites.push(BoardSprite { cell: i, id, x, y });
        }
        // Les silhouettes débordent de 4 px à droite et en bas. La profondeur
        // suit la position dessinée entre deux cases, avec la colonne en départage.
        self.sprites.sort_unstable_by(|a, b| {
            (a.x + a.y).total_cmp(&(b.x + b.y))
                .then_with(|| a.x.total_cmp(&b.x))
                .then_with(|| a.cell.cmp(&b.cell))
        });
        for sprite in &self.sprites {
            let BoardSprite { cell: i, id, x, y } = *sprite;
            let cell = g.cells[i];
            let retiring = frame.retiring_door.is_some_and(|(at, _)| at == i);
            let (mut sx, mut sy) = (px::f(BOARD_X) + x, px::f(BOARD_Y) + y);
            let (sheet, col, row, size, stride) = match id {
                1 | 2 if self.smooth() && matches!(cell.facing, Some(Direction::Left | Direction::Right)) => {
                    let side = i32::from(cell.facing == Some(Direction::Right));
                    // Douze dessins par demi-cycle. La treizième colonne contient
                    // les deux pieds posés au sol à l’arrêt. La collecte réemploie la marche.
                    let (column, half) = if origins[i].is_some() {
                        let step = i32::from(frame.gambade_phase());
                        (step % 12, step / 12)
                    } else {
                        (12, 0)
                    };
                    let row = 4 * i32::from(cell.pushing()) + 2 * side + half;
                    ("GAMBADE", column, row, 28, 28)
                }
                1 | 2 | 7 | 10 => {
                    let sheet = match id {
                        7 => "MONSTER1",
                        10 => "MONSTER2",
                        _ => "PLAYER",
                    };
                    let col = cell.facing.map_or(0, |d| d.column())
                        + if cell.pushing() { 4 } else { 0 }
                        + if cell.collecting() { 8 } else { 0 };
                    let step = if id == 1 && g.status == Status::Caught {
                        3
                    } else if id == 1 && g.status == Status::Cleared {
                        2
                    } else if id <= 2 && cell.facing.is_none() {
                        i32::from(cell.blink() && pose == 2)
                    } else {
                        i32::from(pose)
                    };
                    (sheet, col, step, 28, 29)
                }
                19..=24 if g.opening_door == Some(i) || retiring => {
                    if let Some(t) = frame.fraction.filter(|_| self.smooth())
                        && phase > 0 {
                        self.door(c, i32::from(id) - 19, (phase - 1, phase), t, (sx, sy))?;
                        continue;
                    }
                    if phase == 3 {
                        continue;
                    }
                    ("DOOR", i32::from(id) - 19, i32::from(phase), 28, 28)
                }
                3..=6 | 13..=24 => {
                    let (name,col,size,stride,inset) = stationary_sprite(id);
                    sx += inset;
                    sy += inset;
                    (name,col,0,px::at(size),stride)
                }
                _ => continue,
            };
            self.copy_at(
                c,
                sheet,
                Rect::new(col * stride, row * size, px::len(size), px::len(size)),
                sx,
                sy,
            )?;
        }
        c.set_clip_rect(None);
        if g.status != Status::Playing
            && let Some(i) = g.player().filter(|&i| i < CELLS) {
            let (x, y) = coords(i);
            self.copy(
                c,
                if g.status == Status::Caught {
                    "ARGL"
                } else if g.wow {
                    "WOW"
                } else {
                    "YEAH"
                },
                Rect::new(0, 0, 71, 71),
                BOARD_X + x * 24 - 20,
                BOARD_Y + y * 24 - 44,
            )?;
        }
        Ok(())
    }
}
pub fn frame(
    c: &mut WindowCanvas,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    inset: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let light = Color::RGB(255, 255, 255);
    let dark = Color::RGB(73, 73, 73);
    for (i, color) in [
        if inset { dark } else { light },
        if inset { light } else { dark },
    ]
    .into_iter()
    .enumerate()
    {
        c.set_draw_color(color);
        if i == 0 {
            c.fill_rect(FRect::from(Rect::new(x, y, w, 2)))?;
            c.fill_rect(FRect::from(Rect::new(x, y, 2, h)))?;
        } else {
            c.fill_rect(FRect::from(Rect::new(x, y + px::at(h) - 2, w, 2)))?;
            c.fill_rect(FRect::from(Rect::new(x + px::at(w) - 2, y, 2, h)))?;
        }
    }
    Ok(())
}
pub fn caption(art: &Art, c: &mut WindowCanvas, s: &str) -> Result<(), Box<dyn std::error::Error>> {
    // Le cadre du plateau occupe les lignes 48 à 363 incluses.
    art.centered_label(c, s, RectSpec(0, 364, W, H - 364), Color::RGB(28, 34, 41))
}
pub fn panel(
    art: &Art,
    c: &mut WindowCanvas,
    title: &str,
    lines: &[&str],
) -> Result<(), Box<dyn std::error::Error>> {
    let h = 64 + 16 * px::pos(lines.len());
    let y = (px::at(H) - h) / 2;
    c.set_draw_color(Color::RGB(192, 192, 192));
    c.fill_rect(FRect::from(Rect::new(72, y, 392, px::len(h))))?;
    frame(c, 72, y, 392, px::len(h), false)?;
    c.set_draw_color(Color::RGB(0, 0, 128));
    c.fill_rect(FRect::from(Rect::new(76, y + 4, 384, 25)))?;
    art.text(c, title, 86, y + 8, 2, Color::RGB(255, 255, 255))?;
    for (i, s) in lines.iter().enumerate() {
        art.text(c, s, 88, y + 43 + px::pos(i) * 16, 1, Color::RGB(20, 20, 20))?;
    }
    Ok(())
}

/// Repère de la case visée en mode facile : quatre coins jaune banane cernés de sombre,
/// blancs quand Berti temporise à cause d’un monstre. Les deux teintes tranchent sur le
/// sol rouge.
pub fn destination(c: &mut WindowCanvas, cell: usize, holding: bool) -> Result<(), Error> {
    let (x, y) = coords(cell);
    let (left, top) = (BOARD_X + 24 * x, BOARD_Y + 24 * y);
    let mark = if holding { Color::RGB(255, 255, 255) } else { Color::RGB(255, 221, 51) };
    c.set_clip_rect(Rect::new(BOARD_X, BOARD_Y, 504, 312));
    for (color, edge) in [(Color::RGB(28, 34, 41), 1), (mark, 0)] {
        c.set_draw_color(color);
        for (right, bottom) in [(false, false), (true, false), (false, true), (true, true)] {
            // Deux bras de 8 × 2 par coin, élargis d’un pixel pour le cerne.
            let (long, thick) = (8 + 2 * edge, 2 + 2 * edge);
            let ax = if right { left + 24 - 8 - edge } else { left - edge };
            let ay = if bottom { top + 24 - 2 - edge } else { top - edge };
            c.fill_rect(Rect::new(ax, ay, px::len(long), px::len(thick)))?;
            let bx = if right { left + 24 - 2 - edge } else { left - edge };
            let by = if bottom { top + 24 - 8 - edge } else { top - edge };
            c.fill_rect(Rect::new(bx, by, px::len(thick), px::len(long)))?;
        }
    }
    c.set_clip_rect(None);
    Ok(())
}

pub const OPTIONS_BUTTON: RectSpec = RectSpec(325, 16, 95, 21);
#[derive(Clone, Copy)]
pub struct RectSpec(pub i32, pub i32, pub u32, pub u32);
impl RectSpec {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        Rect::new(self.0, self.1, self.2, self.3).contains_point((x, y))
    }
}
pub fn options_button(
    art: &Art,
    c: &mut WindowCanvas,
    title: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let RectSpec(x, y, w, h) = OPTIONS_BUTTON;
    frame(c, x, y, w, h, false)?;
    art.centered_label(c, &format!("F4 {title}"), OPTIONS_BUTTON, Color::RGB(20, 20, 20))
}

/// En double taille, les accents et la cédille de « OPÇÕES » occupent 30 pixels.
pub const OPTIONS_TITLE_HEIGHT: u32 = 34;
fn options_title(art: &Art, c: &mut WindowCanvas, label: &str, x: i32, y: i32, w: u32) -> Result<(), Error> {
    c.set_draw_color(Color::RGB(0, 0, 128));
    c.fill_rect(Rect::new(x, y, w, OPTIONS_TITLE_HEIGHT))?;
    let (_, dy) = police::centered_origin(label, w / 2, OPTIONS_TITLE_HEIGHT / 2);
    art.text(c, label, x + 14, y + 2 * dy, 2, Color::WHITE)
}

/// Le libellé et le nom de la langue sont tous deux cliquables.
pub const LANGUAGE_CONTROL: RectSpec = RectSpec(78, 136, 167, 50);
pub const LANGUAGE_PANEL: RectSpec = RectSpec(107, 22, 322, 348);
pub const CANCEL_LANGUAGE: RectSpec = RectSpec(212, 334, 112, 26);

pub fn option_row(i: usize) -> RectSpec {
    RectSpec(124, 64 + px::pos(i) * 20, 288, 20)
}

/// La coche marque la langue en cours, le surlignage la ligne au clavier.
/// Les treize lignes utilisent les mêmes rectangles au dessin et au clic.
fn languages(art: &Art, c: &mut WindowCanvas, lang: Langue, row: usize) -> Result<(), Error> {
    use crate::langues::{Texte, LANGUES};
    let RectSpec(x, y, w, h) = LANGUAGE_PANEL;
    let blue = Color::RGB(0, 0, 128);
    c.set_draw_color(Color::RGB(192, 192, 192));
    c.fill_rect(Rect::new(x, y, w, h))?;
    frame(c, x, y, w, h, false)?;
    options_title(art, c, lang.texte(Texte::Langue), x + 4, y + 4, w - 8)?;
    let RectSpec(left, top, width, height) = option_row(0);
    frame(c, left - 2, top - 2, width + 4, height * px::size(LANGUES.len()) + 4, true)?;
    for (i, language) in LANGUES.into_iter().enumerate() {
        let RectSpec(x, y, w, h) = option_row(i);
        let (bg, fg) = if row == i { (blue, Color::WHITE) } else { (Color::WHITE, Color::BLACK) };
        c.set_draw_color(bg);
        c.fill_rect(Rect::new(x, y, w, h))?;
        if language == lang { art.centered_label(c, "✓", RectSpec(x, y, 24, h), fg)?; }
        let name = language.nom();
        let (_, dy) = police::centered_origin(name, w, h);
        // Les noms chinois, coréen et japonais gardent leurs propres formes de glyphes.
        art.set_language(language);
        let result = art.text(c, name, x + 25, y + dy, 1, fg);
        art.set_language(lang);
        result?;
    }
    let RectSpec(x, y, w, h) = CANCEL_LANGUAGE;
    frame(c, x, y, w, h, false)?;
    art.centered_label(c, lang.texte(Texte::Annuler), CANCEL_LANGUAGE, Color::BLACK)
}

pub fn setting_row(i: usize) -> RectSpec { RectSpec(254, 159 + px::pos(i) * 25, 200, 23) }
pub(crate) const SETTINGS: [crate::interface::Command; 4] = [
    crate::interface::Command::Graphics, crate::interface::Command::Sound, crate::interface::Command::Step,
    crate::interface::Command::Easy,
];
pub fn options(art: &Art, c: &mut WindowCanvas, session: &crate::Session, selected: crate::session::OptionFocus) -> Result<(), Error> {
    use crate::langues::Texte;
    use crate::session::OptionFocus;
    let lang = session.language();
    if let OptionFocus::Languages { row, .. } = selected {
        return languages(art, c, lang, row);
    }
    let grey = Color::RGB(192, 192, 192);
    let blue = Color::RGB(0,0,128);
    c.set_draw_color(grey);
    c.fill_rect(Rect::new(60, 98, 416, 218))?;
    frame(c, 60, 98, 416, 218, false)?;
    options_title(art, c, lang.texte(Texte::Options), 64, 102, 408)?;
    art.text(c, lang.texte(Texte::Langue), 82, 143, 1, Color::BLACK)?;
    art.text(c, crate::interface::menu_name(lang, 0), 257, 143, 1, Color::BLACK)?;
    let RectSpec(x, top, w, h) = LANGUAGE_CONTROL;
    let y = top + px::at(h) - 27;
    let active = selected == OptionFocus::Language;
    c.set_draw_color(if active { blue } else { Color::WHITE });
    c.fill_rect(Rect::new(x, y, w - 23, 27))?;
    frame(c, x, y, w - 23, 27, true)?;
    let name = lang.nom();
    let (_, dy) = police::centered_origin(name, w - 23, 27);
    art.text(c, name, x + 6, y + dy, 1, if active { Color::WHITE } else { Color::BLACK })?;
    let arrow = x + px::at(w) - 23;
    frame(c, arrow, y, 23, 27, false)?;
    c.set_draw_color(Color::BLACK);
    for dy in 0..5 {
        c.fill_rect(Rect::new(arrow + 7 + dy, y + 11 + dy, px::len(9 - 2 * dy), 1))?;
    }
    for (i, (command, checked)) in SETTINGS.into_iter().zip([session.settings.enhanced, !session.settings.mute, session.settings.single, session.settings.easy]).enumerate() {
        let RectSpec(x,y,w,h) = setting_row(i);
        let active = selected == OptionFocus::Setting(i);
        if active { c.set_draw_color(blue); c.fill_rect(Rect::new(x,y,w,h))?; }
        c.set_draw_color(Color::WHITE);
        c.fill_rect(Rect::new(x+3,y+5,13,13))?;
        frame(c,x+3,y+5,13,13,true)?;
        if checked { art.text(c,"✓",x+5,y+6,1,Color::BLACK)?; }
        art.text(c, command.label(lang), x+22, y+5, 1, if active { Color::WHITE } else { Color::BLACK })?;
    }
    art.text(c, lang.texte(Texte::Choisir), 80, 286, 1, Color::BLACK)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Empreintes BGRA des PNG de la 1.5.8, y compris les couleurs des pixels transparents.
    #[test]
    fn les_planches_ameliorees_conservent_tous_les_pixels() -> Result<(), Error> {
        const EXPECTED: [(&str, u32, u32, u64); 27] = [
            ("ARGL", 284, 284, 0xaddbaf8dd66e6bb2),
            ("BACKGROUND", 192, 192, 0x0015531d513b17de),
            ("DIGITS", 572, 84, 0xa409dba8214e09da),
            ("DOOR", 672, 336, 0xf42f25e231f2ae3e),
            ("GARBAGE", 752, 80, 0x7542bd8bb54abc62),
            ("MONSTER1", 1040, 448, 0x769380eed818340e),
            ("MONSTER2", 576, 448, 0xf805399caa1901ac),
            ("PLAYER", 1504, 448, 0x6d22dfb0414c7311),
            ("STONE", 1008, 112, 0x521278ef2c573b24),
            ("USERBUTTON", 360, 360, 0xe55df202b5f850c1),
            ("WOW", 284, 284, 0x2a1d57b02e77d7c7),
            ("YEAH", 284, 284, 0xa57b631266831973),
            ("XICON", 128, 128, 0x8d7c668206d5e357),
            ("XICON2", 128, 128, 0x9d3fcc44fe672aff),
            ("GAMBADE", 1456, 896, 0x0945c2173800a1ab),
            ("LISTE", 32, 16, 0x896dd852414e7ab5),
            ("DOOR~01", 672, 336, 0x2e59e3584c686bcd),
            ("DOOR~02", 672, 336, 0xf1f308f6d0de1e50),
            ("DOOR~03", 672, 336, 0xf4d94681f5ee4ffc),
            ("DOOR~04", 672, 336, 0xa64b06ea90b50622),
            ("DOOR~05", 672, 336, 0x696330c1bc8249ba),
            ("DOOR~06", 672, 336, 0xd48613b4c872d933),
            ("DOOR~07", 672, 336, 0x9b6f8c2042a29887),
            ("DOOR~08", 672, 336, 0x90d9303d71e7a338),
            ("DOOR~09", 672, 336, 0x9e012a837aecbd05),
            ("DOOR~10", 672, 336, 0xd14fb3e54ea9df5e),
            ("DOOR~11", 672, 336, 0x7619f52dcaefa60b),
        ];
        let mut input = include_bytes!("../ressources/atlas-svg.bin").as_slice();
        assert_eq!(take(&mut input, 4)?, b"BNS3");
        let scale = u32::from(take(&mut input, 1)?[0]);
        assert_eq!(scale, 4);
        assert_eq!(usize::from(word(&mut input)?), EXPECTED.len());
        for (name, width, height, expected) in EXPECTED {
            let sheet = read_sheet(&mut input, scale)?;
            assert_eq!((sheet.name, sheet.w, sheet.h), (name, width, height));
            let surface = crate::illustrations::decode_surface(sheet.bytes)?;
            assert_eq!((surface.width(), surface.height()), (width, height), "{name}");
            let digest = surface.with_lock(|pixels| {
                pixels.iter().fold(0xcbf29ce484222325u64, |d, &v| (d ^ u64::from(v)).wrapping_mul(0x100000001b3))
            });
            assert_eq!(digest, expected, "{name}");
        }
        assert!(input.is_empty());
        Ok(())
    }

    /// Les planches de Berti ne sont décodées qu’au besoin, selon la taille de la fenêtre :
    /// chacune est vérifiée ici, à ses dimensions.
    #[test]
    fn les_planches_de_berti_se_decodent_a_chaque_definition() {
        for density in [1, 2, 8] {
            let (player, stride) = berti_sheets(density).expect("planches présentes");
            for (data, (width, height)) in [(player, PLAYER_SHEET), (stride, STRIDE_SHEET)] {
                let surface = crate::illustrations::decode_surface(data).expect("planche lisible");
                assert_eq!((surface.width(), surface.height()), (width * density, height * density), "×{density}");
            }
        }
        assert!(berti_sheets(4).is_none());
    }
}
