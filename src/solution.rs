//! Produit un rejeu du solveur sans ouvrir SDL ni toucher aux données du joueur.
use crate::rejeu::{Fin, Geste, Issue, Rejeu};
use banana_fr::{
    Game, Status,
    guide::{parcours::chercher, play},
};
use std::{ffi::OsString, fs::File, io::Write, path::Path};

fn resoudre(etage: u8, indice: u32) -> Result<(Rejeu, usize), String> {
    let mut jeu = Game::new(etage)
        .filter(|_| etage != 0)
        .ok_or("Choisir un étage de 1 à 50.")?;
    // À l'identique du banc de mesure, la graine désigne le premier geste.
    jeu.set_seed(
        indice
            .wrapping_mul(0x9e37_79b9)
            .wrapping_add(u32::from(etage)),
    );
    let mut bouton = false;
    let trajet = chercher(&jeu, bouton, || false)
        .ok_or("La recherche n’a pas trouvé de solution dans le budget prévu.")?;
    let mut rejeu = Rejeu::nouveau(&jeu, None, bouton);
    // Le lecteur d'un fichier traverse l'écran de départ avant le premier geste.
    rejeu.gestes.push(Geste::Recale {
        graine: jeu.seed(),
        clignement: bouton,
    });
    for entree in trajet.gestes {
        rejeu.gestes.push(Geste::Tour(entree));
        play(&mut jeu, &mut bouton, entree);
    }
    if jeu.status != Status::Cleared || jeu.steps != trajet.pas {
        return Err("La solution ne se rejoue pas à l’identique.".into());
    }
    jeu.select_end_bubble();
    rejeu.fin = Some(Fin {
        issue: Issue::Reussi,
        pas: jeu.steps,
        graine: jeu.seed(),
    });
    Ok((rejeu, trajet.minimum))
}

pub fn exporter(args: &[OsString]) -> Result<(), String> {
    let [etage, indice, fichier] = args else {
        return Err("Usage : --resoudre <étage> <indice de graine> <nouveau fichier.txt>".into());
    };
    let etage = etage
        .to_str()
        .and_then(|s| s.parse().ok())
        .ok_or("Étage non valide.")?;
    let indice = indice
        .to_str()
        .and_then(|s| s.parse().ok())
        .ok_or("Indice de graine non valide.")?;
    let (rejeu, borne) = resoudre(etage, indice)?;
    let fin = rejeu.fin.expect("solution vérifiée");
    let chemin = Path::new(fichier);
    let mut sortie = File::create_new(chemin).map_err(|e| format!("{} · {e}", chemin.display()))?;
    sortie
        .write_all(rejeu.ecrire().as_bytes())
        .map_err(|e| e.to_string())?;
    println!(
        "Étage {etage}, indice {indice}, {} pas en {} tours, borne {borne}.",
        fin.pas,
        rejeu.tours()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn le_fichier_exporte_est_un_rejeu_ordinaire_et_necrase_rien() {
        let path = crate::tests::dossier_test("solution").join("trajet.txt");
        let args = ["1".into(), "0".into(), path.clone().into_os_string()];
        exporter(&args).unwrap();
        assert!(exporter(&args).is_err());
        assert!(
            crate::session::rejeux::verifier(&path)
                .unwrap()
                .contains("réussi en 54 pas")
        );
        std::fs::remove_file(path).unwrap();
        assert!(resoudre(0, 0).is_err() && resoudre(51, 0).is_err());
    }
}
