use super::*;

impl Session {
    pub fn board_frame(&self) -> screen::BoardFrame {
        if self.game.status == Status::Playing && self.turn.delay == 0 {
            screen::BoardFrame {
                phase: self.turn.phase,
                fraction: Some(self.pacing.remainder.as_secs_f32() / PULSE.as_secs_f32()),
                retiring_door: self.turn.retiring_door,
            }
        } else {
            screen::BoardFrame::key(self.turn.phase)
        }
    }
    pub fn draw(&self, c: &mut WindowCanvas, art: &mut Art) -> Result<(), Box<dyn std::error::Error>> {
        let language = self.language();
        art.set_language(language);
        art.begin_frame(c)?;
        c.set_viewport(Rect::new(0, BAR_Y, W, H));
        if self.editeur_visible() {
            self.dessiner_editeur(c, art)?;
        } else {
            self.dessiner_partie(c, art)?;
        }
        if self.ui.dialog.is_some() {
            self.draw_dialog(c, art)?;
        } else if let Some(selected) = self.options {
            screen::options(art, c, self, selected)?;
        } else if self.help && self.editeur_visible() {
            screen::panel(art, c, language.texte(Texte::EditeurTitre), language.aide_editeur())?;
        } else if self.help {
            screen::panel(art, c, language.texte(Texte::Aide), language.aide())?;
        } else if self.paused {
            screen::panel(
                art,
                c,
                language.texte(Texte::Pause),
                &[
                    language.texte(Texte::Reprendre),
                    language.texte(Texte::Rejouer),
                ],
            )?;
        }
        c.set_viewport(None);
        self.draw_bar(c, art)?;
        Ok(())
    }
    /// Bandeau, plateau ou illustration, légende et bouton des options de la partie.
    fn dessiner_partie(&self, c: &mut WindowCanvas, art: &mut Art) -> Result<(), Box<dyn std::error::Error>> {
        let language = self.language();
        let vue = self.solution.lecture().unwrap_or(self);
        art.hud(
            c,
            &vue.game,
            screen::Hud {
                steps: vue.turn.displayed_steps,
                paused: self.paused,
                blink: vue.turn.button_blink,
                reached: self.profile.progress.reached,
                pressed: self.ui.hud_pressed,
            },
        )?;
        if self.shows_heading() {
            art.heading(c, self.page == Page::End, language)?;
        } else {
            art.board_at(c, &vue.game, vue.board_frame())?;
            if let Some(cell) = self.turn.destination.filter(|_| self.page == Page::Game && !self.solution.active()) {
                screen::destination(c, cell, self.turn.holding)?;
            }
        }
        let caption = match self.page {
            Page::Title => Texte::Accueil,
            Page::End => Texte::Fin,
            Page::Game if self.rejeux.lecture.is_some() => Texte::RejeuEnCours,
            Page::Game if self.essai_perso() => Texte::EssaiPerso,
            Page::Game if self.profile.practice => Texte::Entrainement,
            Page::Game if self.settings.easy => Texte::EnJeuFacile,
            Page::Game => Texte::EnJeu,
        };
        let caption = self.solution.legende().or_else(|| self.visible_notice()).unwrap_or(caption);
        screen::caption(art, c, language.texte(caption))?;
        screen::options_button(art, c, language.texte(Texte::Options))?;
        Ok(())
    }
}
