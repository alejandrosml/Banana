//! S montre une solution depuis la position courante. Une autre session, sans
//! profil ni fichiers, anime les gestes avec l’horloge et le lecteur de rejeux
//! du jeu. Quitter la démonstration suffit pour retrouver l’essai intact.
use super::rejeux::{Lecture, Retour};
use super::*;
use crate::rejeu::{Geste, Rejeu};
use banana_fr::guide::parcours::{Parcours, chercher};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

struct Demande {
    partie: Game,
    bouton: bool,
    annulee: Arc<AtomicBool>,
    reponse: Sender<Option<Parcours>>,
}

struct Apercu {
    vue: Box<Session>,
    annulee: Arc<AtomicBool>,
    reponse: Receiver<Option<Parcours>>,
    legende: Texte,
}

impl Drop for Apercu {
    fn drop(&mut self) {
        self.annulee.store(true, Ordering::Relaxed);
    }
}

/// Un seul fil à la première demande. Une rafale de S ne multiplie pas les
/// recherches et chaque réponse ne peut parvenir qu’à sa propre démonstration.
#[derive(Default)]
pub(super) struct Solution {
    fil: Option<Sender<Demande>>,
    apercu: Option<Apercu>,
}

fn ouvrir_fil() -> Option<Sender<Demande>> {
    let (envoi, demandes) = mpsc::channel::<Demande>();
    std::thread::Builder::new()
        .name("Banana-parcours".into())
        .spawn(move || {
            for demande in demandes {
                let annulee = || demande.annulee.load(Ordering::Relaxed);
                if !annulee() {
                    let trajet = chercher(&demande.partie, demande.bouton, annulee);
                    let _ = demande.reponse.send(trajet);
                }
            }
        })
        .ok()?;
    Some(envoi)
}

impl Solution {
    pub(super) fn active(&self) -> bool {
        self.apercu.is_some()
    }

    pub(super) fn arreter(&mut self) {
        self.apercu = None;
    }

    pub(super) fn lecture(&self) -> Option<&Session> {
        let apercu = self.apercu.as_ref()?;
        apercu.vue.rejeux.lecture.as_ref()?;
        Some(&apercu.vue)
    }

    pub(super) fn legende(&self) -> Option<Texte> {
        self.apercu.as_ref().map(|a| a.legende)
    }

    fn lancer(&mut self, vue: Box<Session>) -> bool {
        if self.fil.is_none() {
            self.fil = ouvrir_fil();
        }
        let Some(fil) = &self.fil else { return false };
        let (envoi, reponse) = mpsc::channel();
        let annulee = Arc::new(AtomicBool::new(false));
        let demande = Demande {
            partie: vue.game.clone(),
            bouton: vue.turn.button_blink,
            annulee: Arc::clone(&annulee),
            reponse: envoi,
        };
        if fil.send(demande).is_err() {
            self.fil = None;
            return false;
        }
        self.apercu = Some(Apercu {
            vue,
            annulee,
            reponse,
            legende: Texte::CalculSolution,
        });
        true
    }
}

impl Session {
    /// Avance la copie jusqu’au prochain conseil. Si le tour attend le guide,
    /// le bouton a déjà cligné. Aucun tirage supplémentaire dans ce cas.
    fn au_prochain_geste(&self) -> Box<Session> {
        let mut vue = Box::new(Session::new(self.language()));
        vue.page = Page::Game;
        vue.game = self.game.clone();
        vue.turn.button_blink = self.turn.button_blink;
        vue.turn.delay = self.turn.delay;
        vue.turn.phase = self.turn.phase;
        while vue.turn.delay > 0 || vue.turn.phase != 0 {
            vue.pulse(None);
        }
        if !self.turn.waiting {
            vue.turn.button_blink = vue.game.next_button_blink(vue.turn.button_blink);
        }
        // La première impulsion, déjà tirée, attend uniquement le premier geste.
        vue.turn.waiting = true;
        vue.pacing.remainder = PULSE;
        vue
    }

    pub(super) fn demander_solution(&mut self) {
        if self.page != Page::Game
            || !self.animated()
            || self.rejeux.lecture.is_some()
            || self.game.status != Status::Playing
            || self.game.remaining == 0
        {
            return;
        }
        let vue = self.au_prochain_geste();
        if !self.solution.lancer(vue) {
            self.mark(Texte::SolutionIndisponible);
        }
    }

    pub(super) fn actualiser_solution(&mut self, dt: Duration, sons: Option<&Sounds>) {
        let Some(apercu) = &mut self.solution.apercu else {
            return;
        };
        let vue = &mut apercu.vue;
        if vue.rejeux.lecture.is_none() {
            let parcours = match apercu.reponse.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.solution.arreter();
                    self.solution.fil = None;
                    self.mark(Texte::SolutionIndisponible);
                    return;
                }
                Ok(None) => {
                    self.solution.arreter();
                    self.mark(Texte::SolutionIntrouvable);
                    return;
                }
                Ok(Some(p)) => p,
            };
            apercu.legende = if usize::try_from(parcours.pas) == Ok(parcours.minimum) {
                Texte::SolutionMinimale
            } else {
                Texte::Solution
            };
            // Le lecteur débute à la position courante, y compris au milieu
            // d’un étage personnalisé. Ce rejeu en mémoire ne sera jamais écrit.
            let mut rejeu = Rejeu::nouveau(&vue.game, None, vue.turn.button_blink);
            rejeu.gestes = parcours.gestes.into_iter().map(Geste::Tour).collect();
            vue.rejeux.lecture = Some(Lecture {
                rejeu,
                rang: 0,
                retour: Retour::Accueil,
                arrivee: None,
            });
        }
        vue.settings.mute = self.settings.mute;
        vue.settings.enhanced = self.settings.enhanced;
        vue.update(dt, sons);
        // Le lecteur laisse la bulle finale visible pendant le délai habituel.
        if vue.rejeux.lecture.is_none() {
            self.solution.arreter();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn partie() -> Session {
        let mut s = Session::new(Langue::Francais);
        s.load(1, None);
        s
    }

    #[test]
    fn le_depart_du_solveur_tient_compte_de_chaque_impulsion() {
        // Après le premier geste, depuis chacune des quatre phases, on doit
        // retrouver le résultat de la simulation complète d’un tour du guide.
        let mut s = partie();
        s.turn.button_blink = true;
        let mut depuis_accueil = s.game.clone();
        let mut bouton = true;
        for _ in 0..=START_PULSES {
            bouton = depuis_accueil.next_button_blink(bouton);
        }
        let copie = s.au_prochain_geste();
        assert!(copie.game == depuis_accueil);
        assert_eq!(copie.turn.button_blink, bouton);
        s.key(Keycode::Right, None);
        s.update(PULSE * u32::from(START_PULSES + 1), None);
        banana_fr::guide::play(&mut depuis_accueil, &mut bouton, Some(Direction::Right));
        for phase in [1, 2, 3, 0] {
            assert_eq!(s.turn.phase, phase);
            let vue = s.au_prochain_geste();
            assert!(vue.game == depuis_accueil);
            assert_eq!(vue.turn.button_blink, bouton);
            if phase != 0 {
                s.update(PULSE, None);
            }
        }
        s.turn.waiting = true;
        let copie = s.au_prochain_geste();
        assert!(copie.game == s.game);
        assert_eq!(copie.turn.button_blink, s.turn.button_blink);
    }

    #[test]
    fn une_solution_ne_joue_aucun_tour_pour_le_joueur() {
        let mut s = partie();
        s.settings.easy = true;
        let cible = s.game.cells.iter().position(|c| c.tile == 4).unwrap();
        s.turn.destination = Some(cible);
        s.update(PULSE * 4 + Duration::from_millis(17), None);
        let avant = s.game.clone();
        let progression = s.profile.progress.clone();
        let essai = s.rejeux.essai.clone();
        let horloge = (s.pacing.remainder, s.pacing.page_time, s.turn.delay);
        s.key(Keycode::S, None);
        assert_eq!(s.solution.legende(), Some(Texte::CalculSolution));
        let debut = Instant::now();
        while s.solution.legende() == Some(Texte::CalculSolution) {
            assert!(debut.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(1));
            s.update(Duration::ZERO, None);
        }
        assert_eq!(s.solution.legende(), Some(Texte::SolutionMinimale));
        // Le premier geste est déjà joué. La victoire arrive au tour 55.
        s.update(PULSE * (54 * 4), None);
        let vue = s.solution.lecture().unwrap();
        assert_eq!((vue.game.status, vue.game.steps), (Status::Cleared, 54));
        s.update(PULSE * u32::from(END_PULSES + 1), None);
        assert!(!s.solution.active());
        assert!(s.game == avant);
        assert_eq!(s.profile.progress, progression);
        assert!(!s.profile.unsaved);
        assert_eq!(s.rejeux.essai, essai);
        assert!(s.rejeux.dernier.is_none());
        assert_eq!(s.turn.destination, Some(cible));
        assert_eq!(s.turn.count, 0);
        assert_eq!(
            (s.pacing.remainder, s.pacing.page_time, s.turn.delay),
            horloge
        );
    }

    #[test]
    fn le_demi_tour_de_l_etage_21_ne_deplace_que_la_copie() {
        // Au dix-septième pas de l’indice 3, le violet suit Berti avec
        // une case d’intervalle. La partie est encore en pleine animation.
        use banana_fr::position;
        let mut s = partie();
        s.load(21, None);
        s.game.set_seed(0xdaa6_6d40);
        s.turn.delay = 0;
        s.turn.waiting = true;
        s.turn.button_blink = false;
        for geste in b"RUUUULLLLRRRRRRRR" {
            let d = match geste {
                b'R' => Direction::Right,
                b'L' => Direction::Left,
                _ => Direction::Up,
            };
            s.turn.pending.push_back(Some(d));
            s.update(if s.turn.count == 0 { PULSE } else { PULSE * 4 }, None);
        }
        assert_eq!(s.turn.phase, 1);
        assert_eq!(s.game.player(), position(12, 4));
        assert_eq!(s.game.cells[position(10, 4).unwrap()].tile, 7);
        let avant = s.game.clone();
        let essai = s.rejeux.essai.clone();

        // Réponse contrôlée pour isoler le passage du solveur au lecteur.
        let (fil, reception) = mpsc::channel();
        s.solution.fil = Some(fil);
        s.key(Keycode::S, None);
        let demande = reception.try_recv().unwrap();
        let suite = b"L..RRRDLULLLLLLL.LLDDDD.UUUU............LLLLDDDD.";
        let gestes = suite
            .iter()
            .map(|g| match g {
                b'L' => Some(Direction::Left),
                b'R' => Some(Direction::Right),
                b'U' => Some(Direction::Up),
                b'D' => Some(Direction::Down),
                _ => None,
            })
            .collect();
        demande
            .reponse
            .send(Some(Parcours {
                gestes,
                pas: 30,
                minimum: 18,
            }))
            .unwrap();
        s.update(Duration::from_millis(50), None);
        assert_eq!(s.solution.legende(), Some(Texte::Solution));
        let vue = s.solution.lecture().unwrap();
        assert_eq!(vue.game.player(), position(11, 4));
        assert_eq!(vue.game.cells[position(9, 4).unwrap()].tile, 7);
        assert_eq!(s.animation_clock(), Some(Duration::from_millis(50)));
        s.key(Keycode::Escape, None);
        assert!(s.game == avant && !s.solution.active());
        assert_eq!(s.rejeux.essai, essai);
        assert_eq!((s.turn.count, s.turn.phase), (17, 1));
    }

    #[test]
    fn quitter_ou_changer_d_etage_invalide_les_reponses_en_vol() {
        let mut s = partie();
        let avant = s.game.clone();
        for touche in [Keycode::S, Keycode::Space, Keycode::Escape] {
            s.key(Keycode::S, None);
            let jeton = s.solution.apercu.as_ref().unwrap().annulee.clone();
            s.key(touche, None);
            assert!(jeton.load(Ordering::Relaxed));
            assert!(!s.solution.active() && !s.paused && s.game == avant);
        }
        s.key(Keycode::S, None);
        s.key(Keycode::Right, None);
        assert!(!s.solution.active());
        assert_eq!(s.turn.pending.pop_back(), Some(Some(Direction::Right)));
        s.key(Keycode::S, None);
        s.click(screen::BOARD_X + 400, screen::BOARD_Y + 200, None);
        assert!(!s.solution.active() && !s.turn.pending.is_empty());
        s.key(Keycode::S, None);
        s.load(2, None);
        s.update(PULSE, None);
        assert!(!s.solution.active());
        assert_eq!(s.game.level, 2);
    }

    #[test]
    fn la_solution_respecte_les_autres_modes() {
        let mut s = Session::new(Langue::Francais);
        s.key(Keycode::S, None);
        assert!(!s.solution.active());
        s.load(1, None);
        s.key(Keycode::S, None);
        s.open_menu(0);
        assert!(!s.solution.active());
        s.ui.menu = None;
        let r = Rejeu::nouveau(&s.game, None, false);
        s.lancer_lecture(r, None);
        s.key(Keycode::S, None);
        assert!(!s.solution.active() && s.rejeux.lecture.is_some());
        s.ouvrir_editeur(None);
        s.essayer(None);
        s.key(Keycode::S, None);
        assert!(s.solution.active() && s.essai_perso());
        s.key(Keycode::E, None);
        assert!(!s.solution.active() && s.editeur_visible());
    }
}
