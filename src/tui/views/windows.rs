//! What opens over the rest: the help, the questions and the password.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::super::app::{Act, App, Window};
use super::super::pieces::{b, fit, line, t, window, wrap};
use super::super::theme;
use crate::engine::pacnew::{self, in_use};
use crate::engine::prompts::Kind;
use crate::i18n::{duration, word};
use crate::t as tr;

pub fn draw(app: &App, buf: &mut Buffer, area: Rect) {
    match &app.window {
        Window::None => {}
        Window::Help => help(buf, area),
        Window::Told(what) => {
            let lines = wrap(what, 60.min(area.width as usize - 8));
            let inside = window(buf, area, 66, lines.len() as u16 + 4, &tr!("It cannot start", "No puede empezar"));
            text(buf, inside, 0, lines, theme::TEXT);
            line(
                buf,
                inside,
                inside.height.saturating_sub(1),
                &Line::from(t(tr!("any key closes this", "cualquier tecla cierra esto"), theme::MUTED)),
            );
        }
        Window::Ask { question, at, until, .. } => {
            let room = 72.min(area.width as usize - 8);
            // pacman's own words, as they are: the title already says it in the user's language.
            let mut said: Vec<String> = question
                .context
                .iter()
                .filter(|l| !l.contains(&question.text) && !l.trim_end().ends_with("..."))
                .flat_map(|l| wrap(l.trim_start_matches(":: ").trim_end(), room))
                .collect();
            said.extend(wrap(question.text.trim_start_matches(":: "), room));
            let options: Vec<String> = if question.options.is_empty() {
                let (yes, no) = question.choices();
                vec![yes, no]
            } else {
                question.options.clone()
            };
            let most = (area.height as usize).saturating_sub(options.len() + 8).max(1);
            let said = said.split_off(said.len().saturating_sub(most));
            let title = question.title();
            let heads = wrap(&title, room);
            let inside = window(
                buf,
                area,
                room as u16 + 6,
                (heads.len() + said.len() + options.len() + 6) as u16,
                &tr!("pacman asks", "pacman pregunta"),
            );
            let mut y = heads.len() as u16;
            for (i, h) in heads.into_iter().enumerate() {
                line(buf, inside, i as u16, &Line::from(b(h, theme::loud_pink())));
            }
            y = text(buf, inside, y + 1, said, theme::MUTED) + 1;
            y = choices(buf, inside, y, &options, *at);
            let left = duration((until - app.time) as i64);
            let silence = if question.kind == Kind::Provider {
                tr!("↵ choose · in {left} it takes the one pacman suggests", "↵ elegir · en {left} se queda con la que sugiere pacman")
            } else {
                tr!("↵ choose · in {left}, silence is a no", "↵ elegir · en {left}, si no contestas, es que no")
            };
            line(buf, inside, y + 1, &Line::from(t(silence, theme::MUTED)));
        }
        Window::Password { retry, typed, .. } => {
            let inside = window(buf, area, 58, 7, &tr!("Password", "Contraseña"));
            let say = if *retry {
                t(tr!("That was not it. Try again:", "No es esa. Prueba otra vez:"), theme::PINK_HI)
            } else {
                t(tr!("sudo needs your password:", "sudo necesita tu contraseña:"), theme::TEXT)
            };
            line(buf, inside, 0, &Line::from(say));
            let n = typed.chars().count().min(inside.width as usize - 4);
            line(buf, inside, 2, &Line::from(vec![b("› ", theme::neon_pink()), t("•".repeat(n), theme::CYAN), t("█", theme::neon_cyan())]));
            line(
                buf,
                inside,
                4,
                &Line::from(t(
                    tr!("It is only kept in memory, until this ends", "Solo se guarda en memoria, hasta que esto acabe"),
                    theme::MUTED,
                )),
            );
        }
        Window::Leave { at } => {
            let inside = window(buf, area, 62, 9, &tr!("Stop the update?", "¿Parar la actualización?"));
            let y = text(
                buf,
                inside,
                0,
                wrap(
                    &tr!(
                        "What is halfway is finished first: cutting pacman short could leave the system unusable.",
                        "Lo que está a medias se termina: cortar a pacman podría dejar el sistema inservible."
                    ),
                    inside.width as usize,
                ),
                theme::TEXT,
            );
            choices(buf, inside, y + 1, &[tr!("Stop when this phase ends", "Parar cuando acabe esta fase"), tr!("Go on", "Seguir")], *at);
        }
        Window::Confirm { act, at } => {
            let Some(f) = app.pacnew_file() else { return };
            let (new, mine) = (f.display().to_string(), in_use(f).display().to_string());
            let (title, say, yes) = match act {
                Act::Replace => (
                    tr!("Use the new one?", "¿Usar el nuevo?"),
                    tr!(
                        "{mine} will be the new one. A copy of yours stays next to it, ending in .bak.",
                        "{mine} pasará a ser el nuevo. Al lado queda una copia del tuyo, acabada en .bak."
                    ),
                    tr!("Use the new one", "Usar el nuevo"),
                ),
                _ => (
                    tr!("Keep yours?", "¿Dejar el tuyo?"),
                    tr!("{new} will be deleted. Your file does not change.", "Se borrará {new}. Tu fichero no cambia."),
                    tr!("Keep mine", "Dejar el mío"),
                ),
            };
            let room = 58.min(area.width as usize - 8);
            let lines = wrap(&say, room);
            let danger = matches!(act, Act::Replace) && pacnew::boots(&in_use(f));
            let danger = danger.then(|| {
                tr!(
                    "The computer needs this file to start. If yours has something of your own, such as an encrypted disk, the new one may leave it unable to start. Better edit both.",
                    "El equipo necesita este fichero para arrancar. Si el tuyo tiene algo propio, como un disco cifrado, con el nuevo puede no arrancar. Mejor edita los dos."
                )
            });
            let danger = danger.map_or(vec![], |d| wrap(&format!("\n{d}"), room));
            let inside = window(buf, area, 64, (lines.len() + danger.len()) as u16 + 6, &title);
            let y = text(buf, inside, 0, lines, theme::TEXT);
            let y = if danger.is_empty() { y } else { text(buf, inside, y, danger, theme::PINK_HI) };
            choices(buf, inside, y + 1, &[yes, tr!("Leave it for later", "Dejarlo para luego")], *at);
        }
    }
}

fn text(buf: &mut Buffer, area: Rect, from: u16, lines: Vec<String>, color: ratatui::style::Color) -> u16 {
    let n = lines.len() as u16;
    lines.into_iter().enumerate().for_each(|(i, l)| line(buf, area, from + i as u16, &Line::from(t(l, color))));
    from + n
}

fn choices(buf: &mut Buffer, area: Rect, from: u16, options: &[String], at: usize) -> u16 {
    for (i, o) in options.iter().enumerate() {
        let y = from + i as u16;
        if y >= area.height {
            break;
        }
        let chosen = i == at;
        line(
            buf,
            area,
            y,
            &Line::from(vec![
                t(if chosen { "▸ " } else { "  " }, theme::neon_cyan()),
                Span::styled(
                    fit(&format!(" {o}"), area.width as usize - 2),
                    if chosen {
                        Style::default().fg(theme::LAVENDER).bg(theme::SURFACE_HI2).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(theme::MUTED)
                    },
                ),
            ]),
        );
    }
    from + options.len() as u16
}

fn help(buf: &mut Buffer, area: Rect) {
    let groups: [(String, Vec<(&str, String)>); 4] = [
        (
            tr!("Everywhere", "En todas partes"),
            vec![
                ("1 2 3 4  Tab", tr!("change view", "cambiar de vista")),
                ("↑ ↓  j k", tr!("choose, or move", "elegir, o mover")),
                ("q  Ctrl C", tr!("quit; during an update, stop after the phase", "salir; si actualiza, parar tras la fase")),
            ],
        ),
        (
            tr!("Before updating", "Antes de actualizar"),
            vec![
                ("↵", tr!("start", "empezar")),
                ("← →  [ ]", tr!("panel, and phase", "panel, y fase")),
                (word("Space  a", "Espacio  a"), tr!("tick a package; all of them", "marcar un paquete; todos")),
                ("p", tr!("leave the phase out, or bring it back", "excluir la fase, o recuperarla")),
                ("r", tr!("check again", "comprobar otra vez")),
            ],
        ),
        (tr!("Meanwhile, and at the end", "Mientras tanto, y al final"), vec![("l", tr!("the whole log", "el registro entero"))]),
        (
            ".pacnew".into(),
            vec![
                ("m", tr!("keep mine", "dejar el mío")),
                ("n", tr!("use the new one, with a copy of mine", "usar el nuevo, con copia del mío")),
                ("e", tr!("edit both, side by side", "editar los dos, uno al lado del otro")),
            ],
        ),
    ];
    let rows: usize = groups.iter().map(|g| g.1.len() + 2).sum::<usize>() + 1;
    let inside = window(buf, area, 74, rows as u16 + 2, &tr!("Help", "Ayuda"));
    // Without room for the blank lines, the keys are what matters.
    let tight = (inside.height as usize) < rows;
    let mut y = 0;
    for (title, keys) in groups {
        line(buf, inside, y, &Line::from(vec![t("· ", theme::PINK), Span::styled(title, theme::title())]));
        y += 1;
        for (k, what) in keys {
            line(buf, inside, y, &Line::from(vec![Span::raw("  "), b(fit(k, 15), theme::PINK_HI), t(what, theme::TEXT)]));
            y += 1;
        }
        y += u16::from(!tight);
    }
    line(
        buf,
        inside,
        y,
        &Line::from(vec![
            t(tr!("cyan", "cian"), theme::CYAN),
            t(tr!(" alive or done   ", " vivo o hecho   "), theme::MUTED),
            t(tr!("pink", "rosa"), theme::PINK),
            t(tr!(" failed or waiting for you   ", " falló o te espera   "), theme::MUTED),
            t(tr!("purple", "morado"), theme::ACCENT),
            t(tr!(" chosen", " elegido"), theme::MUTED),
        ]),
    );
}
