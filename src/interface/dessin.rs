//! Dessin de la barre des menus, des menus ouverts et des dialogues.
use crate::px;
use super::*;

const GREY: Color = Color::RGB(192, 192, 192);
const BLUE: Color = Color::RGB(0, 0, 128);
const BLACK: Color = Color::RGB(0, 0, 0);
const WHITE: Color = Color::RGB(255, 255, 255);

fn button_name(l: Langue, id: u8) -> &'static str {
    match id {
        1 => l.texte(Texte::Ok),
        2 => l.texte(Texte::Annuler),
        6 => l.texte(Texte::Oui),
        _ => l.texte(Texte::Non),
    }
}

pub(super) fn box_rect(index: usize, count: usize) -> RectSpec {
    RectSpec(
        (px::at(W) - (px::pos(count) * 77 - 10)) / 2 + px::pos(index) * 77,
        263,
        67,
        37,
    )
}

fn fill(c: &mut WindowCanvas, r: RectSpec, color: Color) -> Resultat {
    c.set_draw_color(color);
    Ok(c.fill_rect(FRect::from(Rect::new(r.0, r.1, r.2, r.3)))?)
}

impl Session {
    pub fn draw_bar(&self, c: &mut WindowCanvas, art: &Art) -> Resultat {
        let l = self.language();
        fill(c, RectSpec(0, 0, W, BAR), GREY)?;
        fill(c, RectSpec(0, BAR_Y - 1, W, 1), BLACK)?;
        // Une ligne de base commune pour les trois menus, jambages compris.
        let (_, menu_y) = crate::police::centered_origin("Hg", 0, BAR - 1);
        for (i, &x) in MENU_X.iter().enumerate() {
            let active = self.ui.menu.is_some_and(|(m, _)| m == i);
            if active {
                fill(c, RectSpec(x, 1, if i == 1 { 86 } else { 59 }, 17), BLUE)?;
            }
            art.text(
                c,
                menu_name(l, i),
                x + 6,
                menu_y,
                1,
                if active { WHITE } else { BLACK },
            )?;
        }
        if let Some((m, selected)) = self.ui.menu {
            let items = menu(l, m);
            let x = MENU_X[m];
            let y = BAR_Y;
            let h = px::size(items.len() * 18 + 4);
            fill(c, RectSpec(x, y, POP_W, h), GREY)?;
            screen::frame(c, x, y, POP_W, h, false)?;
            for (i, &cmd) in items.iter().enumerate() {
                let top = y + 2 + 18 * px::pos(i);
                let active = selected == i;
                if active {
                    fill(c, RectSpec(x + 2, top, POP_W - 4, 18), BLUE)?;
                }
                let color = if !self.command_enabled(cmd) {
                    Color::RGB(112, 112, 112)
                } else if active {
                    WHITE
                } else {
                    BLACK
                };
                if let Some(checked) = self.command_checked(cmd) {
                    c.set_draw_color(color);
                    c.draw_rect(Rect::new(x+5, top+3, 12, 12))?;
                    if checked { art.text(c, "✓", x+7, top+4, 1, color)?; }
                }
                art.text(c, cmd.label(l), x + 23, top + 5, 1, color)?;
                let sc = cmd.shortcut();
                art.text(
                    c,
                    sc,
                    x + px::at(POP_W) - 9 - crate::police::width(sc),
                    top + 5,
                    1,
                    color,
                )?;
            }
        }
        Ok(())
    }
    pub fn draw_dialog(&self, c: &mut WindowCanvas, art: &mut Art) -> Resultat {
        if self.waiting_write() && !self.write_panel_visible() { return Ok(()); }
        let Some(d) = self.ui.dialog.as_ref() else {
            return Ok(());
        };
        let l = self.language();
        let title = match d {
            Dialog::Confirm(..) => l.texte(Texte::Titre),
            Dialog::Saving(_) => Command::Save.label(l),
            Dialog::Closing => Command::Quit.label(l),
            Dialog::Form(f) => match f.kind {
                FormKind::Create => Command::Save.label(l),
                FormKind::Open => Command::Open.label(l),
                FormKind::Password => Command::Password.label(l),
            },
            Dialog::Levels(_) => Command::Floors.label(l),
            Dialog::Ranks(_) => Command::Scores.label(l),
            Dialog::About { .. } => Command::About.label(l),
            Dialog::Error(_) => l.texte(Texte::Erreur),
        }
        .trim_end_matches('…');
        fill(c, RectSpec(75, 73, 390, 242), BLACK)?;
        fill(c, RectSpec(72, 70, 390, 242), GREY)?;
        screen::frame(c, 72, 70, 390, 242, false)?;
        fill(c, RectSpec(76, 74, 382, 22), BLUE)?;
        art.text(c, title, 86, 82, 1, WHITE)?;
        match d {
            Dialog::Saving(_) => art.text(c, l.texte(Texte::Enregistrement), 99, 154, 1, BLACK)?,
            Dialog::Closing => art.text(c, l.texte(Texte::EcritureOptions), 99, 154, 1, BLACK)?,
            Dialog::Confirm(..) => {
                art.text(
                    c,
                    l.texte(Texte::Confirmer),
                    105,
                    150,
                    1,
                    BLACK,
                )?;
            }
            Dialog::Error(e) => art.text(c, error(l, *e), 99, 154, 1, BLACK)?,
            Dialog::Form(f) => {
                let fields = if f.kind == FormKind::Password {
                    [
                        l.texte(Texte::AncienPasse),
                        l.texte(Texte::NouveauPasse),
                    ]
                } else {
                    [
                        l.texte(Texte::NomJoueur),
                        l.texte(Texte::MotDePasse),
                    ]
                };
                for (i, label) in fields.iter().enumerate() {
                    let y = 131 + px::pos(i) * 47;
                    art.text(c, label, 130, y - 14, 1, BLACK)?;
                    fill(c, RectSpec(130, y, 275, 22), WHITE)?;
                    screen::frame(c, 130, y, 275, 22, true)?;
                    let value = f.display_value(i);
                    let left = f.text_left(&value, i);
                    c.set_clip_rect(Rect::new(133, y+2, 269, 18));
                    art.text(c, &value, left, y + 6, 1, BLACK)?;
                    if f.field == i {
                        let (a, b) = f.range();
                        if b > a {
                            fill(
                                c,
                                RectSpec(left + crate::police::prefix(&value, a), y + 3, px::len(crate::police::prefix(&value,b) - crate::police::prefix(&value,a)), 16),
                                BLUE,
                            )?;
                            let selected: String = value.chars().skip(a).take(b - a).collect();
                            art.text(c, &selected, left + crate::police::prefix(&value, a), y + 6, 1, WHITE)?;
                        } else {
                            fill(
                                c,
                                RectSpec(left + crate::police::prefix(&value, f.cursor[i]), y + 3, 1, 16),
                                BLACK,
                            )?;
                        }
                    }
                    c.set_clip_rect(None);
                }
                if f.kind == FormKind::Open && !f.names.is_empty() {
                    screen::frame(c, 407, 131, 28, 22, false)?;
                    // La flèche de la liste est un pictogramme symétrique dans sa case.
                    if art.smooth() {
                        art.copy(c, "LISTE", Rect::new(0, 0, 8, 4), 417, 140)?;
                    } else {
                        c.set_draw_color(BLACK);
                        for row in 0..4 {
                            c.fill_rect(Rect::new(417 + row, 140 + row, 2, 1))?;
                            c.fill_rect(Rect::new(423 - row, 140 + row, 2, 1))?;
                        }
                    }
                    art.text(
                        c,
                        l.texte(Texte::ParcourirJoueurs),
                        107,
                        219,
                        1,
                        BLACK,
                    )?;
                }
                if let Some(e) = f.error {
                    art.text(c, error(l, e), 107, 239, 1, Color::RGB(150, 0, 0))?;
                }
            }
            Dialog::Levels(selected) => {
                let name = self.profile.player.as_ref().map_or_else(
                    || l.texte(Texte::PartieNeuve),
                    |p| p.name.as_str(),
                );
                art.text(c, name, 126, 104, 1, BLACK)?;
                let start = self.ui.level_first;
                for (i, n) in (start..=self.profile.progress.reached).take(7).enumerate() {
                    let y = 125 + px::pos(i) * 17;
                    let fg = if n == *selected { WHITE } else { BLACK };
                    fill(
                        c,
                        RectSpec(126, y, 280, 17),
                        if n == *selected { BLUE } else { WHITE },
                    )?;
                    let best = self.profile.progress.best[usize::from(n - 1)];
                    let steps = if best == 0 {
                        "–".into()
                    } else {
                        let unit = match (l, best % 100, best % 10) {
                            (Langue::Russe, 11..=14, _) => "шагов",
                            (Langue::Russe, _, 1) => "шаг",
                            (Langue::Russe, _, 2..=4) => "шага",
                            _ => l.texte(Texte::UnitesPas),
                        };
                        format!("{best} {unit}")
                    };
                    art.text(
                        c,
                        &format!("{} {n:02}     {steps}", l.texte(Texte::Etage)),
                        135,
                        y + 5,
                        1,
                        fg,
                    )?;
                }
                art.text(
                    c,
                    l.texte(Texte::ParcourirEtages),
                    112,
                    248,
                    1,
                    BLACK,
                )?;
            }
            Dialog::Ranks(ranks) => {
                let heads = [
                    l.texte(Texte::Place),
                    l.texte(Texte::Etages),
                    l.texte(Texte::ColonnePas),
                    l.texte(Texte::Nom),
                ];
                for (x, h) in [95, 150, 212, 296].into_iter().zip(heads) {
                    art.text(c, h, x, 109, 1, BLACK)?;
                }
                for i in 0..10 {
                    let y = 126 + px::pos(i) * 13;
                    art.text(c, &(i + 1).to_string(), 98, y, 1, BLACK)?;
                    if let Some(r) = ranks.get(i) {
                        art.text(c, &r.floors.to_string(), 152, y, 1, BLACK)?;
                        art.text(c, &r.steps.to_string(), 213, y, 1, BLACK)?;
                        art.text(c, &crate::police::fit(&r.name, 153), 296, y, 1, BLACK)?;
                    } else {
                        art.text(c, "-", 296, y, 1, BLACK)?;
                    }
                }
            }
            Dialog::About {
                eyes,
                previous,
                elapsed,
            } => {
                const X: i32 = 134;
                const Y: i32 = 118;
                if art.smooth() {
                    let t = (elapsed.as_secs_f32() / EYELID.as_secs_f32()).min(1.0);
                    let closed =
                        f32::from(u8::from(*previous)) * (1.0 - t) + f32::from(u8::from(*eyes)) * t;
                    art.about_icon(c, X, Y, closed)?;
                } else {
                    art.copy(c, if *eyes { "XICON2" } else { "XICON" }, Rect::new(0, 0, 32, 32), X, Y)?;
                }
                art.text(c, l.texte(Texte::Titre), 193, 116, 2, BLACK)?;
                art.text(c, &format!("{} {}",l.texte(Texte::Version),env!("CARGO_PKG_VERSION")), 195, 139, 1, BLACK)?;
                art.text(c, "Copyright © 1992", 143, 170, 1, BLACK)?;
                art.text(
                    c,
                    l.texte(Texte::Auteurs),
                    143,
                    188,
                    1,
                    BLACK,
                )?;
                art.text(c, "Rüdiger Appel", 205, 188, 1, BLACK)?;
                art.text(c, "Markuß Golschinski", 205, 202, 1, BLACK)?;
                art.text(c, l.texte(Texte::CreditMiseAJour), 143, 224, 1, BLACK)?;
                art.text(
                    c,
                    l.texte(Texte::Editeurs),
                    143,
                    244,
                    1,
                    BLACK,
                )?;
            }
        }
        let ids = self.buttons();
        for (i, &id) in ids.iter().enumerate() {
            let r = box_rect(i, ids.len());
            let pressed = self.ui.pressed == Some(i);
            let focus = self.ui.button == i
                && !matches!(&self.ui.dialog,Some(Dialog::Form(f)) if f.field<2 && i!=0);
            fill(c, r, GREY)?;
            screen::frame(c, r.0, r.1, r.2, r.3, pressed)?;
            if focus {
                c.set_draw_color(BLACK);
                c.draw_rect(Rect::new(r.0+4, r.1+4, r.2-8, r.3-8))?;
            }
            let shift = i32::from(pressed);
            let face = RectSpec(r.0 + shift, r.1 + shift, r.2, r.3);
            art.centered_label(c, button_name(l, id), face, BLACK)?;
        }
        Ok(())
    }
}
