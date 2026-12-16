//! L’éditeur d’étages dans la session : ouverture, souris, clavier, essai de l’étage,
//! vérification par le solveur et fichiers des étages.
use super::*;
use crate::editeur::{self, Avis, Editeur, PALETTE, PAL_PAS, PAL_X, PAL_Y};
use crate::journal;
use crate::rejeu::Issue;
use banana_fr::grille::{self, Defaut};
use banana_fr::{CELLS, HEIGHT, WIDTH};
use sdl3::pixels::Color;
use std::path::Path;

/// Texte qui explique pourquoi une grille ne se joue pas.
fn texte_defaut(defaut: Defaut) -> Texte {
    match defaut {
        Defaut::SansBerti => Texte::SansBerti,
        Defaut::PlusieursBerti => Texte::PlusieursBerti,
        Defaut::SansPeau => Texte::SansPeau,
    }
}

impl Session {
    /// L’éditeur occupe l’écran : ni essai en cours, ni partie derrière lui qui avance.
    pub fn editeur_visible(&self) -> bool {
        self.editeur.as_ref().is_some_and(|e| !e.essai)
    }
    /// Un étage personnel est en train d’être essayé.
    pub fn essai_perso(&self) -> bool {
        self.editeur.as_ref().is_some_and(|e| e.essai)
    }
    /// La souris va à l’éditeur : rien n’est ouvert par-dessus lui.
    pub fn editeur_capte_souris(&self) -> bool {
        self.editeur_visible() && self.ui.dialog.is_none() && self.ui.menu.is_none() && self.options.is_none() && !self.help
    }
    pub fn dossier_etages(&self) -> Option<PathBuf> {
        Some(self.settings.language_file.as_deref()?.parent()?.join("etages"))
    }
    fn lire_brouillon(&self) -> Option<[u8; CELLS]> {
        let chemin = self.dossier_etages()?.join("brouillon.txt");
        editeur::lire_fichier(&chemin)
            .inspect_err(|e| if chemin.exists() { journal::note(format!("Brouillon d’étage illisible : {e}")) })
            .ok()
    }
    /// Garde l’étage en cours d’édition : il se retrouve à la prochaine ouverture.
    fn enregistrer_brouillon(&self) {
        if let (Some(e), Some(dossier)) = (&self.editeur, self.dossier_etages())
            && let Err(erreur) = super::rejeux::ecrire_fichier(&dossier.join("brouillon.txt"), &e.texte()) {
            journal::note(format!("Brouillon d’étage non enregistré : {erreur}"));
        }
    }
    /// Ouvre l’éditeur sur `cases`, ou sur le dernier étage édité. Pendant un essai, revient
    /// à l’éditeur. L’essai d’un étage du jeu en cours est clos et rangé.
    pub fn ouvrir_editeur(&mut self, cases: Option<[u8; CELLS]>) {
        self.ui.menu = None;
        self.options = None;
        self.help = false;
        self.paused = false;
        self.clore_essai(Issue::Abandon);
        let retour = match &self.rejeux.lecture {
            Some(lecture) => match lecture.retour {
                super::rejeux::Retour::Etage(n) => n,
                super::rejeux::Retour::Accueil => 0,
            },
            None if self.page == Page::Game && self.editeur.is_none() => self.game.level,
            None => self.editeur.as_ref().map_or(0, |e| e.retour),
        };
        self.rejeux.lecture = None;
        self.halt();
        match &mut self.editeur {
            Some(e) => {
                e.essai = false;
                if let Some(cases) = cases {
                    e.memoriser();
                    e.cases = cases;
                }
            }
            None => {
                let cases = cases.or_else(|| self.lire_brouillon()).unwrap_or_else(Editeur::vierge);
                self.editeur = Some(Editeur::nouveau(cases, retour));
            }
        }
        self.enregistrer_brouillon();
    }
    /// Quitte l’éditeur et revient où le joueur était : l’accueil, ou le début de son étage.
    pub fn quitter_editeur(&mut self, a: Option<&Sounds>) {
        self.enregistrer_brouillon();
        if let Some(e) = self.editeur.take() {
            self.load(e.retour, a);
        }
    }
    /// Joue l’étage édité, en entraînement : rien ne compte pour la progression.
    pub fn essayer(&mut self, a: Option<&Sounds>) {
        let Some(e) = &mut self.editeur else { return };
        if let Some(defaut) = grille::defaut(&e.cases) {
            e.essai = false;
            self.mark(texte_defaut(defaut));
            return;
        }
        let cases = e.cases;
        e.essai = true;
        e.trace = None;
        self.enregistrer_brouillon();
        self.clore_essai(Issue::Abandon);
        self.rejeux.lecture = None;
        let graine = self.game.seed();
        self.game = Game::from_tiles(0, &cases);
        self.game.set_seed(graine);
        self.commencer_etage(Page::Game, a);
        self.demarrer_essai(Some(&cases));
    }
    /// Fin d’un essai : pris, il recommence ; réussi, retour à l’éditeur.
    pub(super) fn fin_essai_perso(&mut self, a: Option<&Sounds>) {
        match self.game.status {
            Status::Caught => self.essayer(a),
            Status::Cleared => {
                self.ouvrir_editeur(None);
                self.mark(Texte::EtageTermine);
            }
            Status::Playing => {}
        }
    }
    /// Lance le solveur sur l’étage édité.
    pub fn verifier_etage(&mut self) {
        let Some(e) = &mut self.editeur else { return };
        if let Some(defaut) = grille::defaut(&e.cases) {
            self.mark(texte_defaut(defaut));
            return;
        }
        e.lancer_verification();
        self.notice = Some(Texte::Verification);
        self.notice_time = Duration::from_secs(60);
    }
    /// L’avis du solveur, s’il est arrivé, remplace l’annonce de la vérification.
    pub(super) fn recevoir_avis(&mut self) {
        let Some(e) = &mut self.editeur else { return };
        if let Some(avis) = e.avis() {
            self.mark(match avis {
                Avis::Soluble(_) => Texte::Soluble,
                Avis::Insoluble => Texte::Insoluble,
                Avis::Indecis => Texte::Indecis,
            });
        } else if !e.verifie() && self.notice == Some(Texte::Verification) {
            // Étage changé pendant la recherche : son avis ne vaut plus rien.
            self.notice_time = Duration::ZERO;
        }
    }
    /// Range une copie de l’étage, sous le premier numéro libre.
    pub fn enregistrer_copie(&mut self) {
        let (Some(e), Some(dossier)) = (&self.editeur, self.dossier_etages()) else {
            self.mark(Texte::Echec);
            return;
        };
        let texte = e.texte();
        let resultat = (1..1000)
            .map(|n| dossier.join(format!("etage-perso-{n:02}.txt")))
            .find(|chemin| !chemin.exists())
            .ok_or_else(|| std::io::Error::other("mille étages déjà enregistrés"))
            .and_then(|chemin| super::rejeux::ecrire_fichier(&chemin, &texte));
        match resultat {
            Ok(()) => self.mark(Texte::EtageEnregistre),
            Err(erreur) => {
                journal::note(format!("Étage non enregistré : {erreur}"));
                self.mark(Texte::Echec);
            }
        }
    }
    /// Montre le dossier des étages dans le Finder ou l’Explorateur.
    fn ouvrir_dossier_etages(&mut self) {
        let resultat = self.dossier_etages().ok_or_else(|| String::from("dossier des préférences indisponible")).and_then(|dossier| {
            std::fs::create_dir_all(&dossier).map_err(|e| e.to_string())?;
            sdl3::url::open_url(&crate::manuel::url_fichier(&dossier)).map_err(|e| e.to_string())
        });
        if let Err(erreur) = resultat {
            journal::note(format!("Dossier des étages impossible à ouvrir : {erreur}"));
            self.mark(Texte::Echec);
        }
    }
    /// Étage déposé sur la fenêtre : il s’ouvre dans l’éditeur.
    pub fn ouvrir_etage(&mut self, chemin: &Path) {
        match editeur::lire_fichier(chemin) {
            Ok(cases) => self.ouvrir_editeur(Some(cases)),
            Err(e) => {
                journal::note(format!("Étage illisible ({}) : {e}", chemin.display()));
                self.mark(Texte::EtageIllisible);
            }
        }
    }
    /// Touche reçue par l’éditeur. Faux pour les touches qui gardent leur effet habituel.
    pub(super) fn editeur_touche(&mut self, key: Keycode, a: Option<&Sounds>) -> bool {
        let Some(e) = &mut self.editeur else { return false };
        let (x, y) = banana_fr::coords(e.curseur);
        let mut change = false;
        match key {
            Keycode::Left | Keycode::Right | Keycode::Up | Keycode::Down => {
                let (dx, dy) = match key {
                    Keycode::Left => (-1, 0),
                    Keycode::Right => (1, 0),
                    Keycode::Up => (0, -1),
                    _ => (0, 1),
                };
                let x = (x + dx).clamp(0, px::pos(WIDTH) - 1);
                let y = (y + dy).clamp(0, px::pos(HEIGHT) - 1);
                e.curseur = banana_fr::position(x, y).unwrap_or(e.curseur);
            }
            Keycode::Return | Keycode::KpEnter | Keycode::Space => {
                e.memoriser();
                change = e.poser(e.curseur, e.piece());
            }
            Keycode::Delete | Keycode::Backspace => {
                e.memoriser();
                change = e.poser(e.curseur, 0);
            }
            Keycode::Tab | Keycode::PageDown => e.choix = (e.choix + 1) % PALETTE.len(),
            Keycode::PageUp => e.choix = (e.choix + PALETTE.len() - 1) % PALETTE.len(),
            Keycode::Z => change = e.annuler(),
            Keycode::N => {
                e.memoriser();
                e.cases = Editeur::vierge();
                change = true;
            }
            Keycode::T => self.essayer(a),
            Keycode::V => self.verifier_etage(),
            Keycode::S => self.enregistrer_copie(),
            Keycode::O => self.ouvrir_dossier_etages(),
            Keycode::Escape | Keycode::E => self.quitter_editeur(a),
            // Nouvelle partie, étages, classement, À propos et son gardent leur effet.
            Keycode::F2 | Keycode::F7 | Keycode::F11 | Keycode::F12 | Keycode::M => return false,
            _ => {}
        }
        if change {
            self.enregistrer_brouillon();
        }
        true
    }
    /// Case du plateau sous le point `(x, y)` de l’écran, s’il y en a une.
    fn case_sous(x: i32, y: i32) -> Option<usize> {
        let (bx, by) = (x - screen::BOARD_X, y - screen::BOARD_Y);
        if bx < 0 || by < 0 {
            return None;
        }
        banana_fr::position(bx / 24, by / 24)
    }
    /// Bouton de la souris enfoncé en `(x, y)` : choisit une pièce, ou en pose une. Le clic
    /// droit efface. Bouton tenu, la même pièce se pose sur chaque case survolée.
    pub fn editeur_appui(&mut self, x: i32, y: i32, droit: bool) {
        let Some(e) = &mut self.editeur else { return };
        if let Some(rang) = editeur::piece_sous(x, y) {
            e.choix = rang;
        } else if let Some(i) = Self::case_sous(x, y) {
            let piece = if droit { 0 } else { e.piece() };
            e.memoriser();
            e.trace = Some(piece);
            e.curseur = i;
            e.poser(i, piece);
        }
    }
    /// La souris glisse, bouton tenu : faux si rien n’a changé.
    pub fn editeur_glisse(&mut self, x: i32, y: i32) -> bool {
        // Un panneau peut s’ouvrir au clavier pendant que le bouton reste enfoncé.
        if !self.editeur_capte_souris() {
            return false;
        }
        let Some(e) = &mut self.editeur else { return false };
        let (Some(piece), Some(i)) = (e.trace, Self::case_sous(x, y)) else { return false };
        let change = e.curseur != i;
        e.curseur = i;
        e.poser(i, piece) || change
    }
    pub fn editeur_relache(&mut self) {
        if let Some(e) = &mut self.editeur {
            e.trace = None;
        }
        self.enregistrer_brouillon();
    }
    /// Palette, plateau édité, curseur et légende, à la place du bandeau et de la partie.
    pub(super) fn dessiner_editeur(&self, c: &mut WindowCanvas, art: &mut Art) -> Result<(), Box<dyn std::error::Error>> {
        let Some(e) = &self.editeur else { return Ok(()) };
        screen::frame(c, 14, 48, 508, 316, true)?;
        art.board_at(c, &Game::from_tiles(0, &e.cases), screen::BoardFrame::key(0))?;
        screen::destination(c, e.curseur, false)?;
        for (i, &piece) in PALETTE.iter().enumerate() {
            let x = PAL_X + PAL_PAS * px::pos(i);
            if i == e.choix {
                c.set_draw_color(Color::RGB(0, 0, 128));
                c.fill_rect(Rect::new(x - 2, PAL_Y - 2, 28, 28))?;
            }
            art.piece(c, piece, x, PAL_Y)?;
        }
        let legende = self.visible_notice().unwrap_or(Texte::EditeurAide);
        screen::caption(art, c, self.language().texte(legende))?;
        Ok(())
    }
}
