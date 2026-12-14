//! Distances à pied sur un plateau figé, sans pousser ni ramasser.
use super::*;

/// Distance à pied de chaque case jusqu’à `goal` sur les cases vides et les peaux, comme
/// marche la recherche de chemin, en évitant les cases `forbidden`.
pub(super) fn walk_field(tiles: &Tiles, goal: usize, forbidden: &[bool; CELLS], field: &mut [u16; CELLS]) {
    *field = [NONE; CELLS];
    let mut queue = [0u16; CELLS];
    let (mut head, mut tail) = (0, 1);
    queue[0] = compact(goal);
    field[goal] = 0;
    while head < tail {
        let cell = usize::from(queue[head]);
        head += 1;
        for &n in &NEIGHBORS[cell] {
            let Some(n) = (n != NONE).then_some(usize::from(n)) else { continue };
            if field[n] == NONE && matches!(tiles[n], 0 | 4) && !forbidden[n] {
                field[n] = field[cell] + 1;
                queue[tail] = compact(n);
                tail += 1;
            }
        }
    }
}

/// Distance à pied de chaque case jusqu’à `goal`, sans pousser de bloc ni franchir de porte.
/// Dans la vue la plus favorable, où les blocs se traversent, Berti peut-il atteindre toutes
/// les cases `goals` sans jamais ouvrir de porte de la couleur `color` ? Les autres portes
/// s’ouvrent dès qu’il atteint une clé de leur couleur.
pub(super) fn reaches_without(tiles: &Tiles, start: usize, goals: &[usize], color: u8) -> bool {
    let mut seen = [false; CELLS];
    let mut open = [false; 6];
    let mut queue = vec![start];
    seen[start] = true;
    loop {
        while let Some(cell) = queue.pop() {
            for &n in &NEIGHBORS[cell] {
                let Some(n) = (n != NONE).then_some(usize::from(n)) else { continue };
                let tile = tiles[n];
                if seen[n] || tile == 3 || (matches!(tile, 19..=24) && !open[usize::from(tile - 19)]) {
                    continue;
                }
                seen[n] = true;
                queue.push(n);
            }
        }
        // Une clé atteinte ouvre les portes de sa couleur : la zone peut s’étendre.
        let mut more = false;
        for i in 0..CELLS {
            if seen[i] && matches!(tiles[i], 13..=18) && tiles[i] - 13 != color && !open[usize::from(tiles[i] - 13)] {
                open[usize::from(tiles[i] - 13)] = true;
                more = true;
            }
        }
        if !more {
            break;
        }
        queue.extend((0..CELLS).filter(|&i| seen[i]));
    }
    goals.iter().all(|&g| seen[g])
}

/// Berti peut-il aller de `from` à `to` sans rien pousser ni ramasser de clé ?
pub(super) fn walkable(tiles: &Tiles, from: usize, to: usize) -> bool {
    let mut seen = [false; CELLS];
    let mut queue = [0u16; CELLS];
    let (mut head, mut tail) = (0, 1);
    queue[0] = compact(from);
    seen[from] = true;
    while head < tail {
        let cell = usize::from(queue[head]);
        head += 1;
        if cell == to {
            return true;
        }
        for &n in &NEIGHBORS[cell] {
            if n != NONE && !seen[usize::from(n)] && matches!(tiles[usize::from(n)], 0 | 4) {
                seen[usize::from(n)] = true;
                queue[tail] = n;
                tail += 1;
            }
        }
    }
    false
}

pub(super) fn flood(tiles: &Tiles, goal: usize, field: &mut [u16; CELLS]) {
    *field = [NONE; CELLS];
    let mut queue = [0u16; CELLS];
    let (mut head, mut tail) = (0, 1);
    queue[0] = compact(goal);
    field[goal] = 0;
    while head < tail {
        let cell = queue[head] as usize;
        head += 1;
        for &n in &NEIGHBORS[cell] {
            if n != NONE && field[n as usize] == NONE && (tiles[n as usize] == 0 || is_item(tiles[n as usize])) {
                field[n as usize] = field[cell] + 1;
                queue[tail] = n;
                tail += 1;
            }
        }
    }
}

/// Direction qui rapproche du but d’un champ de distances, de préférence le cap actuel.
pub(super) fn downhill(field: &[u16; CELLS], cell: usize, facing: Option<Direction>) -> Option<Direction> {
    let here = field[cell];
    let closer = |d: Direction| step(cell, d.index()).is_some_and(|n| field[n] < here);
    facing.filter(|&d| closer(d)).or_else(|| DIRECTIONS.into_iter().find(|&d| closer(d)))
}
