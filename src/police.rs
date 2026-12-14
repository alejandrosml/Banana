//! Open Sans SemiBold et Noto Sans CJK, à la taille de l’interface et à deux densités Retina.
use crate::langues::Langue;
use crate::px;
use crate::screen::{png, Error, WindowCanvas};
use sdl3::pixels::Color;
use sdl3::render::{BlendMode, FPoint, ScaleMode, Texture, TextureCreator, Vertex, VertexIndices};
use sdl3::video::WindowContext;
use std::cell::{Cell, RefCell};

const AVANCES: &[u8] = include_bytes!("../ressources/interface/avances.bin");
const BOUNDS: &[u8] = include_bytes!("../ressources/interface/bornes.bin");
const SUPPLEMENT: &str = include_str!("../ressources/interface/supplement.txt");
// Chaque entrée triée contient le point de code et quatre indices de dessin (JP, KR, SC, TC).
// Les variantes régionales d’une même lettre ont toujours la même avance.
const UNICODE: &[u8] = include_bytes!("../ressources/interface/unicode-index.bin");
const METRICS: &[u8] = include_bytes!("../ressources/interface/unicode-metriques.bin");

struct Glyph {
    page: usize,
    slot: usize,
    advance: i32,
    bounds: &'static [u8],
}

fn glyph(ch: char, region: usize) -> Glyph {
    let i = match ch {
        ' '..='~' => ch as usize - 32,
        '\u{a0}'..='ÿ' => 95 + ch as usize - 160,
        _ => {
            let entries = UNICODE.as_chunks::<12>().0;
            if let Ok(i) = entries.binary_search_by_key(&u32::from(ch), |r| {
                u32::from_le_bytes([r[0], r[1], r[2], r[3]])
            }) {
                let row = entries[i];
                let k = 4 + 2 * region;
                let slot = usize::from(u16::from_le_bytes([row[k], row[k + 1]]));
                let advance = i32::from(METRICS[5 * slot]);
                let bounds = &METRICS[5 * slot + 1..5 * slot + 5];
                return Glyph { page: 1, slot, advance, bounds };
            }
            SUPPLEMENT.chars().position(|v| v == ch).map_or('?' as usize - 32, |i| 191 + i)
        }
    };
    Glyph { page: 0, slot: i, advance: i32::from(AVANCES[i]), bounds: &BOUNDS[4 * i..4 * i + 4] }
}

#[cfg(test)]
pub(crate) fn has_glyph(ch: char) -> bool {
    let g = glyph(ch, 0);
    (ch == '?' || g.page != 0 || g.slot != '?' as usize - 32) && (ch.is_whitespace() || g.bounds[2] != 0)
}

pub fn advance(ch: char) -> i32 { glyph(ch, 0).advance }
pub fn width(s: &str) -> i32 { s.chars().map(advance).sum() }
pub fn prefix(s: &str, count: usize) -> i32 { s.chars().take(count).map(advance).sum() }

/// Origine de dessin qui centre l'encre visible dans un rectangle de contrôle.
pub fn centered_origin(text: &str, width: u32, height: u32) -> (i32, i32) {
    let mut pen = 0;
    let (mut left, mut top, mut right, mut bottom) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for ch in text.chars() {
        let g = glyph(ch, 0);
        let page = &PAGES[g.page];
        let bounds = g.bounds;
        if bounds[2] != 0 {
            left = left.min(pen + i32::from(bounds[0]) - page.x);
            right = right.max(pen + i32::from(bounds[2]) - page.x);
            top = top.min(i32::from(bounds[1]) - page.y);
            bottom = bottom.max(i32::from(bounds[3]) - page.y);
        }
        pen += g.advance;
    }
    if left == i32::MAX {
        return (0, 0);
    }
    // Arrondir les demi-pixels au plus proche sur la grille logique.
    ((px::at(width) - left - right + 1).div_euclid(2),
     (px::at(height) - top - bottom + 1).div_euclid(2))
}

pub fn fit(s: &str, available: i32) -> std::borrow::Cow<'_, str> {
    if width(s) <= available { return s.into(); }
    let mut budget = available - advance('…');
    let mut label = String::new();
    for ch in s.chars() {
        budget -= advance(ch);
        if budget < 0 { break; }
        label.push(ch);
    }
    label.push('…');
    label.into()
}

pub fn caret(s: &str, x: i32) -> usize {
    let mut left = 0;
    for (i, ch) in s.chars().enumerate() {
        let w = advance(ch);
        if 2 * (x - left) < w { return i; }
        left += w;
    }
    s.chars().count()
}

struct Page {
    cols: usize,
    rows: usize,
    w: i32,
    h: i32,
    x: i32,
    y: i32,
    png: [&'static [u8]; 3],
}

const PAGES: [Page; 2] = [
    Page {
        cols: 16, rows: AVANCES.len().div_ceil(16), w: 18, h: 19, x: 2, y: 5,
        png: [
            include_bytes!("../ressources/interface/lettres-1.png"),
            include_bytes!("../ressources/interface/lettres-2.png"),
            include_bytes!("../ressources/interface/lettres-4.png"),
        ],
    },
    Page {
        cols: 32, rows: (METRICS.len() / 5).div_ceil(32), w: 16, h: 17, x: 1, y: 4,
        png: [
            include_bytes!("../ressources/interface/unicode-1.png"),
            include_bytes!("../ressources/interface/unicode-2.png"),
            include_bytes!("../ressources/interface/unicode-4.png"),
        ],
    },
];

/// Chaque page ne se charge qu’au premier emploi à la densité choisie.
pub struct Font<'a> {
    factory: &'a TextureCreator<WindowContext>,
    textures: RefCell<[[Option<Texture<'a>>; 3]; 2]>,
    density: Cell<f32>,
    region: Cell<usize>,
    vertices: RefCell<Vec<Vertex>>,
}
impl<'a> Font<'a> {
    pub fn load(factory: &'a TextureCreator<WindowContext>) -> Result<Self, Error> {
        Ok(Self {
            factory,
            textures: RefCell::new([[const { None }; 3], [const { None }; 3]]),
            density: Cell::new(1.0),
            region: Cell::new(0),
            vertices: RefCell::new(Vec::new()),
        })
    }
    pub fn set_density(&self, density: f32) { self.density.set(density); }
    pub fn set_language(&self, language: Langue) {
        self.region.set(match language {
            Langue::Coreen => 1,
            Langue::ChinoisSimplifie => 2,
            Langue::ChinoisTraditionnel => 3,
            _ => 0,
        });
    }
    fn flush(&self, c: &mut WindowCanvas, page: usize, k: usize, vertices: &mut Vec<Vertex>) -> Result<(), Error> {
        if vertices.is_empty() { return Ok(()); }
        let mut textures = self.textures.borrow_mut();
        let slot = &mut textures[page][k];
        if slot.is_none() {
            let mut texture = self.factory.create_texture_from_surface(&png(PAGES[page].png[k])?)?;
            texture.set_blend_mode(BlendMode::Blend);
            texture.set_scale_mode(ScaleMode::Linear);
            *slot = Some(texture);
        }
        c.render_geometry(&vertices[..], slot.as_ref(), VertexIndices::Sequential)?;
        vertices.clear();
        Ok(())
    }
    pub fn draw(&self, c: &mut WindowCanvas, s: &str, mut x: i32, y: i32, scale: i32, color: Color) -> Result<(), Error> {
        let mut vertices = self.vertices.borrow_mut();
        vertices.clear();
        let tint = color.into();
        let d = self.density.get() * px::f(scale);
        let k = if d <= 1.15 { 0 } else if d <= 2.3 { 1 } else { 2 };
        let mut current = 0;
        for ch in s.chars() {
            let g = glyph(ch, self.region.get());
            let bounds = g.bounds;
            if bounds[2] != 0 {
                if current != g.page {
                    self.flush(c, current, k, &mut vertices)?;
                    current = g.page;
                }
                let page = &PAGES[current];
                let width = px::f(px::pos(page.cols) * page.w);
                let height = px::f(px::pos(page.rows) * page.h);
                let u = px::pos(g.slot % page.cols) * page.w;
                let v = px::pos(g.slot / page.cols) * page.h;
                let left = x - page.x * scale;
                let top = y - page.y * scale;
                let (x0,y0,x1,y1) = (i32::from(bounds[0]),i32::from(bounds[1]),
                                       i32::from(bounds[2]),i32::from(bounds[3]));
                for (dx, dy) in [(x0,y0), (x1,y0), (x1,y1), (x0,y0), (x1,y1), (x0,y1)] {
                    vertices.push(Vertex {
                        position: FPoint::new(px::f(left + dx * scale), px::f(top + dy * scale)),
                        color: tint,
                        tex_coord: FPoint::new(px::f(u + dx) / width, px::f(v + dy) / height),
                    });
                }
            }
            x += g.advance * scale;
        }
        self.flush(c, current, k, &mut vertices)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn les_accents_et_les_positions_du_curseur_suivent_la_police() {
        for ch in "ÉÈÊÀÇÜßœŒéèêàçü’…✓".chars() {
            assert!(has_glyph(ch));
            assert!(advance(ch)>0);
        }
        let name = "WiÉçЁ日本語한국어中文";
        for i in 0..=name.chars().count() { assert_eq!(caret(name,prefix(name,i)),i); }
        assert!(advance('W') > advance('i'));
        assert!(width(&fit(&"W".repeat(24),153))<=153);
        assert!(fit(&"W".repeat(24),153).ends_with('…'));
        assert_eq!(BOUNDS.len(), AVANCES.len()*4);
    }

    #[test]
    fn toutes_les_variantes_regionales_ont_la_meme_avance() {
        assert_eq!(UNICODE.len() % 12, 0);
        assert_eq!(METRICS.len() % 5, 0);
        for row in UNICODE.as_chunks::<12>().0 {
            let code = u32::from_le_bytes([row[0], row[1], row[2], row[3]]);
            let ch = char::from_u32(code).expect("caractère Unicode valide");
            assert!(has_glyph(ch), "{ch}");
            for region in 0..4 {
                let g = glyph(ch, region);
                assert_eq!(g.page, 1, "{ch}");
                assert_eq!(g.advance, advance(ch), "{ch}");
                assert!(g.advance > 0 && (ch.is_whitespace() || g.bounds[2] != 0), "{ch}");
            }
        }
        assert_eq!(width("日本語"), 36);
        assert_eq!(width("한국어"), 33);
        assert_eq!(width("简体中文"), width("繁體中文"));
    }
}
