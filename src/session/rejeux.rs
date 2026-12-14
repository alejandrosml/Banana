//! Enregistrement de chaque essai d’étage et lecture des rejeux dans la fenêtre du jeu.
use super::*;
use crate::journal;
use crate::rejeu::{Fin, Geste, Issue, Rejeu};
use std::path::Path;

/// Rejeux de la session : l’essai qui s’enregistre, celui qui se rejoue, le dernier fini.
#[derive(Default)]
pub struct Rejeux {
    /// Essai en cours d’enregistrement, depuis le chargement de l’étage.
    pub essai: Option<Rejeu>,
    /// Graine juste après le dernier tour de l’essai : celle que sa fin notera.
    graine_apres: u32,
    /// Une fenêtre réduite ou la boîte À propos ont tiré au sort depuis le dernier tour : le
    /// prochain tour notera la graine et le clignement du bouton.
    pub decale: bool,
    /// Rejeu en cours de lecture.
    pub lecture: Option<Lecture>,
    /// Dernier essai fini ou quitté, s’il a joué au moins un tour.
    pub dernier: Option<Rejeu>,
    /// Le dernier essai est aussi rangé dans le dossier des préférences.
    pub sur_disque: bool,
}

pub struct Lecture {
    pub rejeu: Rejeu,
    /// Rang du prochain geste.
    pub rang: usize,
    /// Où revenir après le rejeu.
    pub retour: Retour,
    /// État juste après le dernier geste : il doit valoir la fin notée dans le rejeu.
    pub arrivee: Option<Fin>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Retour {
    Accueil,
    Etage(u8),
}

/// Fichier du dernier essai, dans le dossier des rejeux.
const DERNIER: &str = "dernier-essai.txt";

impl Session {
    /// Dossier des rejeux, à côté des autres préférences.
    pub fn dossier_rejeux(&self) -> Option<PathBuf> {
        Some(self.settings.language_file.as_deref()?.parent()?.join("rejeux"))
    }
    /// Le dernier essai peut-il être revu ?
    pub fn rejeu_disponible(&self) -> bool {
        self.rejeux.dernier.is_some() || self.rejeux.sur_disque
    }
    /// Un étage commence : son essai s’enregistre à partir d’ici.
    pub(super) fn demarrer_essai(&mut self, plateau: Option<&[u8; banana_fr::CELLS]>) {
        self.rejeux.essai = Some(Rejeu::nouveau(&self.game, plateau, self.turn.button_blink));
        self.rejeux.graine_apres = self.game.seed();
        self.rejeux.decale = false;
    }
    /// Juste avant un tour joué : son entrée s’ajoute à l’essai.
    pub(super) fn noter_tour(&mut self, input: Option<Direction>) {
        let decale = std::mem::take(&mut self.rejeux.decale);
        if let Some(essai) = &mut self.rejeux.essai {
            if decale {
                essai.gestes.push(Geste::Recale { graine: self.game.seed(), clignement: self.turn.button_blink });
            }
            essai.gestes.push(Geste::Tour(input));
        }
    }
    /// Juste après un tour, bulle de fin tirée : l’essai se clôt si l’étage s’achève, et le
    /// rejeu note où il en est arrivé après son dernier geste.
    pub(super) fn apres_tour(&mut self) {
        self.rejeux.graine_apres = self.game.seed();
        let fin = Fin { issue: Issue::de(&self.game), pas: self.game.steps, graine: self.game.seed() };
        if let Some(lecture) = &mut self.rejeux.lecture {
            if lecture.rang == lecture.rejeu.gestes.len() {
                lecture.arrivee = Some(fin);
            }
        } else if self.game.status != Status::Playing {
            self.clore_essai(fin.issue);
        }
    }
    /// Clôt l’essai en cours, s’il a joué au moins un tour, et le range comme dernier essai.
    pub(super) fn clore_essai(&mut self, issue: Issue) {
        let Some(mut essai) = self.rejeux.essai.take() else { return };
        if essai.tours() == 0 {
            return;
        }
        essai.fin = Some(Fin { issue, pas: self.game.steps, graine: self.rejeux.graine_apres });
        if let Some(dossier) = self.dossier_rejeux() {
            let texte = essai.ecrire();
            let mut fichiers = vec![dossier.join(DERNIER)];
            if issue == Issue::Reussi && essai.plateau.is_none() {
                fichiers.push(dossier.join(format!("etage-{:02}.txt", essai.etage)));
            }
            for fichier in fichiers {
                match ecrire_fichier(&fichier, &texte) {
                    Ok(()) => self.rejeux.sur_disque = true,
                    Err(e) => journal::note(format!("Rejeu non enregistré ({}) : {e}", fichier.display())),
                }
            }
        }
        self.rejeux.dernier = Some(essai);
    }
    /// Le prochain geste du rejeu, graine recalée au besoin. `None` : plus aucun geste.
    pub(super) fn geste_lu(&mut self) -> Option<Option<Direction>> {
        let lecture = self.rejeux.lecture.as_mut()?;
        while let Some(&geste) = lecture.rejeu.gestes.get(lecture.rang) {
            lecture.rang += 1;
            match geste {
                Geste::Recale { graine, clignement } => {
                    self.game.set_seed(graine);
                    self.turn.button_blink = clignement;
                }
                Geste::Tour(input) => return Some(input),
            }
        }
        None
    }
    /// Rejoue `rejeu` dans la fenêtre. L’essai en cours est d’abord clos et rangé.
    pub fn lancer_lecture(&mut self, rejeu: Rejeu, a: Option<&Sounds>) {
        let retour = match &self.rejeux.lecture {
            Some(lecture) => lecture.retour,
            None if self.page == Page::Game => Retour::Etage(self.game.level),
            None => Retour::Accueil,
        };
        self.clore_essai(Issue::Abandon);
        self.editeur = None;
        self.game = rejeu.partie();
        self.turn.button_blink = rejeu.clignement;
        self.ui.menu = None;
        self.options = None;
        self.commencer_etage(Page::Game, a);
        self.rejeux.lecture = Some(Lecture { rejeu, rang: 0, retour, arrivee: None });
    }
    /// Arrête le rejeu et revient où le joueur était : l’accueil, ou le début de son étage.
    pub fn fin_lecture(&mut self, a: Option<&Sounds>) {
        if let Some(lecture) = self.rejeux.lecture.take() {
            match lecture.retour {
                Retour::Accueil => self.load(0, a),
                Retour::Etage(n) => self.load(n, a),
            }
        }
    }
    /// V : revoit le dernier essai, celui qui vient d’être quitté si une partie est en cours.
    pub fn revoir(&mut self, a: Option<&Sounds>) {
        if self.rejeux.lecture.is_none() && self.page == Page::Game {
            self.clore_essai(Issue::Abandon);
        }
        let rejeu = self.rejeux.dernier.clone().or_else(|| {
            let chemin = self.dossier_rejeux()?.join(DERNIER);
            crate::rejeu::lire_fichier(&chemin)
                .inspect_err(|e| journal::note(format!("Dernier essai illisible : {e}")))
                .ok()
        });
        match rejeu {
            Some(rejeu) => self.lancer_lecture(rejeu, a),
            None => self.mark(Texte::AucunRejeu),
        }
    }
    /// Rejeu déposé sur la fenêtre.
    pub fn ouvrir_rejeu(&mut self, chemin: &Path, a: Option<&Sounds>) {
        match crate::rejeu::lire_fichier(chemin) {
            Ok(rejeu) => self.lancer_lecture(rejeu, a),
            Err(e) => {
                journal::note(format!("Rejeu illisible ({}) : {e}", chemin.display()));
                self.mark(Texte::RejeuIllisible);
            }
        }
    }
    /// Cherche, dans le dossier des préférences, un dernier essai laissé par une session
    /// précédente.
    pub(super) fn chercher_dernier_essai(&mut self) {
        self.rejeux.sur_disque = self.dossier_rejeux().is_some_and(|d| d.join(DERNIER).is_file());
    }
}

/// Écrit d’un coup : un fichier temporaire renommé, pour ne jamais laisser de rejeu tronqué.
pub(super) fn ecrire_fichier(chemin: &Path, texte: &str) -> std::io::Result<()> {
    if let Some(dossier) = chemin.parent() {
        std::fs::create_dir_all(dossier)?;
    }
    let temporaire = chemin.with_extension(format!("{}.tmp", std::process::id()));
    let resultat = std::fs::write(&temporaire, texte).and_then(|()| std::fs::rename(&temporaire, chemin));
    if resultat.is_err() {
        let _ = std::fs::remove_file(&temporaire);
    }
    resultat
}

/// Rejoue un fichier sans fenêtre et vérifie qu’il retombe exactement sur la fin notée :
/// même issue, même nombre de pas, même graine.
pub fn verifier(chemin: &Path) -> Result<String, String> {
    let rejeu = crate::rejeu::lire_fichier(chemin)?;
    let attendu = rejeu.fin.ok_or("le rejeu ne note pas sa fin")?;
    let quoi = if rejeu.plateau.is_some() { String::from("étage personnel") } else { format!("étage {}", rejeu.etage) };
    let limite = 4 * rejeu.gestes.len() + 400;
    let mut s = Session::new(crate::langues::Langue::Francais);
    s.lancer_lecture(rejeu, None);
    for _ in 0..limite {
        if s.rejeux.lecture.as_ref().is_none_or(|l| l.arrivee.is_some()) {
            break;
        }
        s.update(PULSE, None);
    }
    let obtenu = s.rejeux.lecture.as_ref().and_then(|l| l.arrivee).ok_or("le rejeu ne va pas jusqu’à son dernier geste")?;
    if obtenu != attendu {
        return Err(format!("{quoi} : fin {obtenu:?} au lieu de {attendu:?}"));
    }
    let issue = match obtenu.issue {
        Issue::Reussi => "réussi",
        Issue::Pris => "Berti pris",
        Issue::Abandon => "quitté",
    };
    Ok(format!("Rejeu conforme : {quoi}, {issue} en {} pas, graine finale {:08x}.", obtenu.pas, obtenu.graine))
}
