//! Chronomètre chaque recherche, puis rejoue ses gestes hors chronomètre.
//! Par défaut, les 50 étages sont essayés avec les indices 0 à 5 inclus.
//! Pour les indices 100 à 103 de deux étages, ajouter --debut 100 --graines 4 --etages 2,7.
//! Dans le TSV, un point code une attente. En cas d'échec seuls l'étage,
//! l'indice et la durée sont renseignés.

use banana_fr::guide::parcours::chercher;
use banana_fr::{Direction, Game, LAST_LEVEL, Status};
use std::time::{Duration, Instant};

struct Options {
    debut: u32,
    fin: u32,
    etages: Vec<u8>,
}

fn options() -> Result<Options, String> {
    let mut debut: u32 = 0;
    let mut graines: u32 = 6;
    let mut etages: Vec<u8> = (1..=LAST_LEVEL).collect();
    let mut args = std::env::args().skip(1);
    while let Some(nom) = args.next() {
        let valeur = args
            .next()
            .ok_or_else(|| format!("Valeur manquante pour {nom}"))?;
        match nom.as_str() {
            "--debut" => debut = valeur.parse().map_err(|_| "Indice de départ invalide")?,
            "--graines" => graines = valeur.parse().map_err(|_| "Nombre de graines invalide")?,
            "--etages" => {
                etages.clear();
                for s in valeur.split(',') {
                    let e = s
                        .parse()
                        .ok()
                        .filter(|n| (1..=LAST_LEVEL).contains(n))
                        .ok_or_else(|| format!("Étage invalide « {s} »"))?;
                    if !etages.contains(&e) {
                        etages.push(e);
                    }
                }
            }
            _ => return Err(format!("Option inconnue « {nom} »")),
        }
    }
    let dernier = graines
        .checked_sub(1)
        .ok_or("Il faut au moins une graine")?;
    let fin = debut
        .checked_add(dernier)
        .ok_or("Dernier indice hors limites")?;
    Ok(Options { debut, fin, etages })
}

fn depart(etage: u8, indice: u32) -> Game {
    let mut jeu = Game::new(etage).expect("étage vérifié");
    // Même convention que mesurer_guide pour comparer les mêmes parties.
    jeu.set_seed(
        indice
            .wrapping_mul(0x9e37_79b9)
            .wrapping_add(u32::from(etage)),
    );
    jeu
}

/// Repart du plateau initial sans réutiliser les états simulés par la recherche.
/// Reproduit les quatre impulsions du bouton entre deux tours de l'interface.
fn rejouer(etage: u8, indice: u32, gestes: &[Option<Direction>]) -> Result<u32, &'static str> {
    let mut jeu = depart(etage, indice);
    let mut bouton = false;
    for &geste in gestes {
        if jeu.status != Status::Playing {
            return Err("gestes après la fin de partie");
        }
        jeu.tick(geste);
        if jeu.status == Status::Playing {
            for _ in 0..4 {
                bouton = jeu.next_button_blink(bouton);
            }
        }
        jeu.finish_door_animation();
    }
    if jeu.status != Status::Cleared || jeu.remaining != 0 {
        return Err("victoire non reproduite");
    }
    Ok(jeu.steps)
}

fn main() -> Result<(), String> {
    let o = options()?;
    let mut total = 0_u64;
    let mut victoires = 0_u64;
    let mut optimaux = 0_u64;
    let mut invalides = 0_u64;
    let mut duree = Duration::ZERO;
    println!("etage\tindice\tpas\ttours\tborne\ttemps_us\tgestes");
    for e in o.etages {
        for i in o.debut..=o.fin {
            total += 1;
            let jeu = depart(e, i);
            let debut = Instant::now();
            let resultat = chercher(&jeu, false, || false);
            let temps = debut.elapsed();
            duree += temps;
            let us = temps.as_micros();
            if let Some(p) = resultat {
                let borne = p.minimum;
                let pas = p.pas;
                match rejouer(e, i, &p.gestes) {
                    Ok(n) if n != pas => {
                        eprintln!("Étage {e}, indice {i}, {n} pas au lieu de {pas}")
                    }
                    Ok(n) if u64::from(n) < borne as u64 => {
                        eprintln!("Étage {e}, indice {i}, borne {borne} supérieure aux {n} pas")
                    }
                    Err(cause) => eprintln!("Étage {e}, indice {i}, {cause}"),
                    Ok(n) => {
                        victoires += 1;
                        optimaux += u64::from(u64::from(n) == borne as u64);
                        let tours = p.gestes.len();
                        let gestes: String = p
                            .gestes
                            .iter()
                            .map(|g| match g {
                                Some(Direction::Left) => 'L',
                                Some(Direction::Right) => 'R',
                                Some(Direction::Up) => 'U',
                                Some(Direction::Down) => 'D',
                                None => '.',
                            })
                            .collect();
                        println!("{e}\t{i}\t{pas}\t{tours}\t{borne}\t{us}\t{gestes}");
                        continue;
                    }
                }
                invalides += 1;
            }
            println!("{e}\t{i}\t\t\t\t{us}\t");
        }
    }
    eprintln!(
        "{victoires}/{total} victoires, {optimaux} à la borne, {} sans solution trouvée, {invalides} invalides, {:.3} s de recherche",
        total - victoires - invalides,
        duree.as_secs_f64()
    );
    if invalides != 0 {
        return Err("Échec du contrôle des parcours".into());
    }
    Ok(())
}
