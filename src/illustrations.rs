//! Les écrans illustrés s'affichent dans le même cadre logique que ceux de 1992.
use crate::px;
use crate::langues::Langue;
use crate::screen::{Error, WindowCanvas, H, W};
use sdl3::pixels::PixelFormat;
use sdl3::rect::Rect;
use sdl3::render::{BlendMode, FRect, ScaleMode, Texture, TextureCreator};
use sdl3::surface::Surface;
use sdl3::video::WindowContext;

const WIDTH: u32 = 500;
const HEIGHT: u32 = 308;

// La réduction Lanczos hors ligne protège le lettrage et les traits fins sur les petites fenêtres.
struct Sources {
    intro: &'static [u8],
    ending: &'static [u8],
    german_title: &'static [u8],
    neutral_credit: &'static [u8],
    english_credit: &'static [u8],
    german_credit: &'static [u8],
}
macro_rules! image {
    ($name:literal,$density:literal) => {
        include_bytes!(concat!(
            "../ressources/ecrans-aplats/",
            $name,
            "-",
            $density,
            ".lz4"
        ))
    };
}
macro_rules! sources {
    ($density:literal) => {
        Sources {
            intro: image!("introduction", $density),
            ending: image!("fin", $density),
            german_title: image!("titre-de", $density),
            neutral_credit: image!("credit-neutre", $density),
            english_credit: image!("credit-en", $density),
            german_credit: image!("credit-de", $density),
        }
    };
}
const SOURCES: [Sources; 4] = [sources!("1"), sources!("2"), sources!("4"), sources!("8")];

#[derive(Copy, Clone, PartialEq, Eq)]
enum Scene {
    Intro(Langue),
    End,
}

fn resolution(width: u32, height: u32) -> usize {
    match width
        .div_ceil(W)
        .min(height.div_ceil(H + crate::interface::BAR))
    {
        0 | 1 => 0,
        2 => 1,
        3 | 4 => 2,
        _ => 3,
    }
}

// Les pixels sont déjà dans le format de transfert commun à Metal et Direct3D.
// La préparation des PNG et de leurs filtres se fait lors de la cuisson des ressources.
/// Planche avec transparence, comme celles de Berti : quatre octets BGRA par pixel.
pub(crate) fn decode_surface(bytes: &[u8]) -> Result<Surface<'static>, Error> {
    decode(bytes, 4)
}

/// Illustration opaque : trois octets BGR par pixel, sans la couche alpha toujours pleine
/// qui alourdissait l’exécutable de près de 4 Mo, et en écart vertical. L’alpha et les
/// rangées sont rétablis au décodage.
fn decode_opaque(bytes: &[u8]) -> Result<Surface<'static>, Error> {
    decode(bytes, 3)
}

/// Défait l’écart vertical de la cuisson : chaque rangée de `stride` octets y est rangée moins
/// celle du dessus, octet par octet et modulo 256, si bien que les aplats deviennent des zéros,
/// que LZ4 comprime bien mieux (−4,8 Mo). On lui rajoute la rangée du dessus, déjà rétablie.
/// Le compilateur vectorise l’addition, et le décodage complet n’en est pas plus lent : LZ4 a
/// moins d’octets à lire.
fn add_row_above(pixels: &mut [u8], stride: usize) {
    let mut rows = pixels.chunks_exact_mut(stride);
    let Some(mut above) = rows.next() else { return };
    for row in rows {
        for (p, a) in row.iter_mut().zip(above.iter()) {
            *p = p.wrapping_add(*a);
        }
        above = row;
    }
}

/// Écarte en place vers BGRA opaque les `count` pixels BGR décompressés au début de
/// `pixels`. Chaque passe traite le dernier quart des pixels restants : leurs octets BGR
/// précèdent alors entièrement l’endroit où s’écrivent leurs octets BGRA.
fn spread_opaque(pixels: &mut [u8], mut count: usize) {
    while count > 3 {
        let first = (3 * count).div_ceil(4);
        let (head, tail) = pixels.split_at_mut(4 * first);
        // Quatre pixels à la fois : le compilateur en fait un seul mélange d’octets.
        let (from, src_rest) = head[3 * first..3 * count].as_chunks::<12>();
        let (to, dst_rest) = tail[..4 * (count - first)].as_chunks_mut::<16>();
        for (s, d) in from.iter().zip(to) {
            d.copy_from_slice(&[
                s[0], s[1], s[2], 255, s[3], s[4], s[5], 255, s[6], s[7], s[8], 255, s[9], s[10], s[11], 255,
            ]);
        }
        for (s, d) in src_rest.as_chunks::<3>().0.iter().zip(dst_rest.as_chunks_mut::<4>().0) {
            d.copy_from_slice(&[s[0], s[1], s[2], 255]);
        }
        count = first;
    }
    for i in (0..count).rev() {
        let [b, g, r] = [pixels[3 * i], pixels[3 * i + 1], pixels[3 * i + 2]];
        pixels[4 * i..4 * i + 4].copy_from_slice(&[b, g, r, 255]);
    }
}

fn decode(bytes: &[u8], channels: usize) -> Result<Surface<'static>, Error> {
    let (header, block) = bytes.split_at_checked(4).ok_or("En-tête d’illustration incomplet")?;
    let width = u16::from_le_bytes([header[0], header[1]]) as u32;
    let height = u16::from_le_bytes([header[2], header[3]]) as u32;
    if width == 0 || height == 0 || width > WIDTH * 8 || height > HEIGHT * 8 {
        return Err("Dimensions d’illustration hors limites".into());
    }
    let mut surface = Surface::new(width, height, PixelFormat::BGRA32)?;
    let stride = width as usize * 4;
    // SDL aligne les lignes de ses surfaces sur quatre octets.
    if surface.pitch() as usize != stride {
        return Err("Alignement de la surface BGRA inattendu".into());
    }
    let count = width as usize * height as usize;
    let written = surface.with_lock_mut(|pixels| {
        let written = lz4_flex::block::decompress_into(block, pixels)?;
        if channels == 3 && written == 3 * count {
            add_row_above(&mut pixels[..written], 3 * width as usize);
            spread_opaque(pixels, count);
        }
        Ok::<_, lz4_flex::block::DecompressError>(written)
    })?;
    if written != channels * count {
        return Err("Illustration incomplète".into());
    }
    Ok(surface)
}

fn texture(
    factory: &TextureCreator<WindowContext>,
    scene: Scene,
    mut level: usize,
) -> Result<Texture<'_>, Error> {
    loop {
        let source = &SOURCES[level];
        let density = 1u32 << level;
        let mut surface = decode_opaque(if scene == Scene::End {
            source.ending
        } else {
            source.intro
        })?;
        if (surface.width(), surface.height()) != (WIDTH * density, HEIGHT * density) {
            return Err("Dimensions de l’illustration incorrectes".into());
        }
        if let Scene::Intro(language) = scene {
            // Après réduction, Lanczos touche trois pixels de plus autour de chaque zone.
            let margin = if density == 8 { 0 } else { 3 };
            let mut patch = |bytes, x, y| -> Result<(), Error> {
                let mut part = decode_opaque(bytes)?;
                let dst = Rect::new(
                    x * px::at(density) - margin,
                    y * px::at(density) - margin,
                    part.width(),
                    part.height(),
                );
                part.set_blend_mode(BlendMode::None)?;
                part.blit(None, &mut surface, dst)?;
                Ok(())
            };
            match language {
                Langue::Francais => {}
                Langue::English => patch(source.english_credit, 206, 280)?,
                Langue::Deutsch => {
                    patch(source.german_title, 266, 9)?;
                    patch(source.german_credit, 206, 280)?;
                }
                _ => patch(source.neutral_credit, 206, 280)?,
            }
        }
        match factory.create_texture_from_surface(&surface) {
            Ok(mut image) => {
                image.set_blend_mode(BlendMode::None);
                image.set_scale_mode(ScaleMode::Linear);
                return Ok(image);
            }
            // Un renderer limité peut encore afficher le meilleur niveau qu'il accepte.
            Err(_) if level > 0 => level -= 1,
            Err(error) => return Err(error.into()),
        }
    }
}

#[derive(Default)]
pub(super) struct Illustrations<'a> {
    current: Option<(Scene, usize, Texture<'a>)>,
}

impl<'a> Illustrations<'a> {
    /// À ×8, libérer l’illustration avant de charger sa remplaçante évite de
    /// conserver près de 40 Mo pendant le décodage et le transfert vers la carte.
    pub fn release(&mut self) {
        self.current = None;
    }

    pub fn draw(
        &mut self,
        canvas: &mut WindowCanvas,
        factory: &'a TextureCreator<WindowContext>,
        end: bool,
        language: Langue,
    ) -> Result<(), Error> {
        let scene = if end {
            Scene::End
        } else {
            Scene::Intro(language)
        };
        let (w, h) = banana_sdl_platform::drawable_size(canvas)?;
        let level = resolution(w, h);
        if self
            .current
            .as_ref()
            .is_none_or(|(shown, size, _)| (*shown, *size) != (scene, level))
        {
            self.release();
            self.current = Some((scene, level, texture(factory, scene, level)?));
        }
        let (_, _, image) = self.current.as_ref().expect("illustration chargée");
        canvas.copy(
            image,
            None,
            FRect::new(18., 52., px::fs(WIDTH), px::fs(HEIGHT)),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fnv(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf29ce484222325, |d, &v| (d ^ u64::from(v)).wrapping_mul(0x100000001b3))
    }

    /// Les illustrations, cuites sans couche alpha, redonnent au pixel près les blocs BGRA
    /// qu’elles remplacent (empreintes relevées sur ceux-ci), avec un alpha opaque partout.
    #[test]
    fn les_illustrations_sans_alpha_redonnent_les_memes_pixels() {
        const EXPECTED: [[u64; 5]; 4] = [
            [0x0983c50a90f8eec2, 0xf0260724a72e3f9f, 0x5aa551e1f16a67e6, 0x916145ac0c49fc92, 0x31aeea3fba8a522d],
            [0xc870af37334c5fc0, 0xd323b7241a2a5375, 0xebe6fe97442408ae, 0xcfbbfdbc2d7a6815, 0x0cadd4e9ac482d92],
            [0x64fcd86baf8fd5e3, 0x7cdaf5b5305a9ab3, 0x8adee97291ea9f52, 0xf79d6beb1e2f0b07, 0xf5ad1bc5c00ed4d2],
            [0x34e12e195d9ae746, 0xffea8457a9751608, 0xe44fd19b027e456c, 0xaf1dfe31597eb2df, 0xc0198754a52b307e],
        ];
        for (level, source) in SOURCES.iter().enumerate() {
            let images = [source.intro, source.ending, source.german_title, source.english_credit, source.german_credit];
            for (k, bytes) in images.into_iter().enumerate() {
                let surface = decode_opaque(bytes).expect("illustration lisible");
                surface.with_lock(|pixels| {
                    assert!(pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255), "×{} n° {k}", 1 << level);
                    assert_eq!(fnv(pixels), EXPECTED[level][k], "×{} n° {k}", 1 << level);
                });
                // Une illustration ne se lit pas comme une planche à transparence, ni l’inverse.
                assert!(decode_surface(bytes).is_err());
            }
        }
    }

    /// L’écart vertical se défait exactement, première rangée et rangée unique comprises, comme
    /// le calcule outils/textures_ecrans.py (rangée moins celle du dessus, modulo 256).
    #[test]
    fn l_ecart_vertical_se_defait() {
        for (width, height) in [(1, 1), (5, 1), (1, 6), (7, 5), (64, 3)] {
            let stride = 3 * width;
            let pixels: Vec<u8> = (0..stride * height).map(|i| (i * 37 + i / 5) as u8).collect();
            let mut ecart = pixels.clone();
            for i in stride..pixels.len() {
                ecart[i] = pixels[i].wrapping_sub(pixels[i - stride]);
            }
            add_row_above(&mut ecart, stride);
            assert_eq!(ecart, pixels, "{width} × {height}");
        }
    }

    /// L’écartement en place donne le même résultat qu’une copie, pour toutes les petites
    /// tailles où les passes successives changent de forme.
    #[test]
    fn l_ecartement_en_place_vaut_une_copie() {
        for count in 1..200 {
            let bgr: Vec<u8> = (0..3 * count).map(|i| (i * 7 + count) as u8).collect();
            let mut pixels = bgr.clone();
            pixels.resize(4 * count, 0xaa);
            spread_opaque(&mut pixels, count);
            let expected: Vec<u8> = bgr.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect();
            assert_eq!(pixels, expected, "{count} pixels");
        }
    }
}
