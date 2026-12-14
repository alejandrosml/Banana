use crate::screen::{Art, WindowCanvas};
use banana_fr::{Direction, Game, LAST_LEVEL};
use sdl3::pixels::PixelFormat;
use sdl3::rect::Rect;
use std::time::Instant;

fn positions() -> Vec<Game> {
    (0..=LAST_LEVEL)
        .map(|n| {
            let mut g = Game::new(n).expect("étage interne valide");
            for d in [Direction::Up, Direction::Right, Direction::Down] {
                g.tick(Some(d));
            }
            g
        })
        .collect()
}

// Le rendu et la relecture des pixels sont mesurés dans des modes séparés.
pub fn run(
    c: &mut WindowCanvas,
    art: &mut Art,
    pixels: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let states = positions();
    let mut digest = 0xcbf29ce484222325u64;
    let rounds = if pixels { 1 } else { 6 };
    for pass in 0..rounds {
        let start = Instant::now();
        for g in &states {
            for phase in 0..4 {
                art.board(c, g, phase)?;
                if pixels {
                    let surface = c
                        .read_pixels(Rect::new(16, 50, 504, 312))?
                        .convert_format(PixelFormat::RGB24)?;
                    let pitch = surface.pitch() as usize;
                    surface.with_lock(|bytes| {
                        for row in bytes.chunks_exact(pitch) {
                            for &v in &row[..504 * 3] {
                                digest = (digest ^ u64::from(v)).wrapping_mul(0x100000001b3);
                            }
                        }
                    });
                }
                c.present();
            }
        }
        if !pixels && pass > 0 {
            println!("rendu\t204\t{}", start.elapsed().as_micros());
        }
    }
    if !pixels {
        // Trois étages visités pendant 68 images chacun, sans transition intermédiaire.
        for pass in 0..6 {
            let start = Instant::now();
            for level in [1, 25, 50] {
                for step in 0..68 {
                    art.board(c, &states[level], step % 4)?;
                    c.present();
                }
            }
            if pass > 0 {
                println!("etage_stable\t204\t{}", start.elapsed().as_micros());
            }
        }
    }
    if pixels {
        println!("plateaux_rgb24\t204\t{digest:016x}");
    }
    Ok(())
}
