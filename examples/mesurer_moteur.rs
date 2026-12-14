//! Chronomètre la logique des 51 plateaux, sans SDL ni affichage.
use banana_fr::{Direction, Game, Status, LAST_LEVEL};
use std::hint::black_box;
use std::time::Instant;

fn main() {
    let moves = [None, Some(Direction::Left), Some(Direction::Right),
                 Some(Direction::Up), Some(Direction::Down)];
    for pass in 0..7 {
        let start = Instant::now();
        let mut state = 0x9e37_79b9u32;
        let mut total = 0u64;
        for level in 0..=LAST_LEVEL {
            let mut game = Game::new(level).unwrap();
            for _ in 0..4096 {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                game.tick(moves[((state >> 16) % 5) as usize]);
                game.finish_door_animation();
                total += u64::from(game.steps);
                if game.status != Status::Playing {
                    game = game.change_level(level).unwrap();
                }
            }
        }
        let us = start.elapsed().as_micros();
        if pass > 0 { println!("tours=208896 us={us} somme={}", black_box(total)); }
    }
}
