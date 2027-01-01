//! The list of what has been done: go back to any step, or take back one
//! step alone while the later ones stay.

use eframe::egui::{self, Align, Layout, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::history::Why;

use crate::app::{App, ToastKind};
use crate::i18n::{tr, trf};

enum Ask {
    Go(usize),
    Back(usize),
}

pub fn show(app: &mut App, ui: &mut Ui) {
    if !app.show_steps {
        return;
    }
    let skin = app.skin.clone();
    let (said, now) = app.steps();
    let mut open = true;
    let mut ask = None;
    let title = format!("{}  {}", icon::CLOCK_COUNTER_CLOCKWISE, tr("edit-steps").trim_end_matches('…'));
    let window = egui::Window::new(title).id(egui::Id::unique("steps-window"));
    window.default_pos(app.dialog_pos()).frame(skin.window()).collapsible(false).resizable(false).open(&mut open).show(ui.ctx(), |ui| crate::access::kept(ui, "steps", |ui| {
        let room = ui.ctx().content_rect();
        ui.set_width(440.0f32.min(room.width() - 60.0));
        ui.horizontal_top(|ui| {
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                crate::ui::help_button(ui, "the-list-of-steps", &tr("edit-steps"));
                ui.with_layout(Layout::top_down(Align::Min), |ui| ui.add(egui::Label::new(RichText::new(tr("steps-how")).color(skin.muted).small()).wrap()));
            });
        });
        crate::access::start(ui);
        ui.add_space(4.0);
        // Always the same height, however much has been done.
        let high = 320.0f32.min(room.height() - 190.0).max(120.0);
        let list = egui::ScrollArea::vertical().id_salt("steps-list").max_height(high).min_scrolled_height(high).auto_shrink([false, false]);
        list.show(ui, |ui| {
            for at in 0..=said.len() {
                let words = if at == 0 { tr("steps-start") } else { said[at - 1].clone() };
                ui.horizontal(|ui| {
                    let text = RichText::new(format!("{at}   {}", words.replace('\n', "; ")));
                    let text = if at > now { text.color(skin.muted) } else { text };
                    let tail = ui.spacing().interact_size.y + 2.0 * ui.spacing().item_spacing.x + ui.spacing().scroll.bar_width;
                    let wide = ui.available_width() - tail;
                    let row = ui.allocate_ui_with_layout(egui::vec2(wide, ui.spacing().interact_size.y), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_width(wide);
                        ui.add(egui::Button::selectable(at == now, text).truncate())
                    }).inner.on_hover_text(words.as_str());
                    if at == now && ui.memory(|m| m.data.get_temp::<usize>(egui::Id::unique("steps-seen"))) != Some(now) {
                        row.scroll_to_me(Some(Align::Center));
                        ui.memory_mut(|m| m.data.insert_temp(egui::Id::unique("steps-seen"), now));
                    }
                    if row.clicked() {
                        ask = Some(Ask::Go(at));
                    }
                    if at > 0 && at <= now {
                        let button = ui.add(egui::Button::new(icon::ARROW_U_UP_LEFT).frame(false));
                        if crate::access::tip(button, crate::access::of(&words, &tr("steps-only"))).clicked() {
                            ask = Some(Ask::Back(at - 1));
                        }
                    }
                });
            }
        });
    }));
    match ask {
        Some(Ask::Go(at)) => app.go_to_step(at),
        // The last one is taken back as Undo does, and can be done again.
        Some(Ask::Back(i)) if i + 1 == now => app.undo(),
        Some(Ask::Back(i)) => match app.take_back(i) {
            Ok(()) => app.toast(trf("steps-taken", &[&(i + 1)]), ToastKind::Info),
            Err(why) => {
                let why = tr(match why {
                    Why::Changed => "steps-no-changed",
                    Why::Needed => "steps-no-needed",
                    Why::Unbuilt => "steps-no-unbuilt",
                });
                app.toast(trf("steps-no", &[&(i + 1), &why]), ToastKind::Info);
            }
        },
        None => {}
    }
    app.show_steps = open && app.show_steps;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn going_to_a_step_and_taking_one_back_alone() {
        let (mut app, ctx) = crate::command::tests::app("steps");
        let step = |app: &mut App, tool: &str, args: serde_json::Value| {
            let out = app.run_command(tool, args).unwrap();
            app.build_parts();
            app.end_frame(&ctx);
            out
        };
        let a = step(&mut app, "add_box", json!({"width": 10, "depth": 10, "height": 10, "name": "first"}))["id"].clone();
        step(&mut app, "update_part", json!({"id": a, "position": [30, 0, 0]}));
        step(&mut app, "update_part", json!({"id": a, "color": "#ff0000"}));
        step(&mut app, "add_box", json!({"width": 5, "depth": 5, "height": 5, "name": "second"}));
        let (said, now) = app.steps();
        assert_eq!((said.len(), now), (4, 4));
        assert!(said[0].contains("first") && said[1].contains("30") && said[3].contains("second"), "{said:?}");

        app.go_to_step(1);
        assert_eq!((app.doc.parts.len(), app.doc.parts[0].transform.pos, app.steps().1), (1, [0.0; 3], 1));
        app.end_frame(&ctx);
        app.go_to_step(4);
        assert_eq!((app.doc.parts.len(), app.steps()), (2, (said, 4)));

        // The move goes, the colour and the second box stay.
        app.take_back(1).unwrap();
        app.end_frame(&ctx);
        assert_eq!((app.doc.parts.len(), app.doc.parts[0].transform.pos, app.doc.parts[0].color, app.steps().1), (2, [0.0; 3], [255, 0, 0], 5));
        assert_eq!(app.take_back(0), Err(Why::Changed));
        app.end_frame(&ctx);
        assert_eq!(app.steps().1, 5);
        app.undo();
        assert_eq!(app.doc.parts[0].transform.pos, [30.0, 0.0, 0.0]);
    }

    /// Closed and opened again, also under another name: the steps are there.
    #[test]
    fn steps_outlive_the_window() {
        let (mut app, ctx) = crate::command::tests::app("steps-kept");
        let folder = app.data_dir.clone();
        let box_of = |app: &mut App, width: f64| {
            app.run_command("add_box", json!({"width": width, "depth": 10, "height": 10})).unwrap();
            app.build_parts();
            app.end_frame(&ctx);
        };
        (1..=4).for_each(|i| box_of(&mut app, f64::from(i) + 0.1));
        app.go_to_step(3);
        let (file, moved) = (folder.join("first.gpb"), folder.join("moved.gpb"));
        let steps = app.steps();
        assert!(app.save_tab(0, file.clone()));
        app.close_tab(0);
        assert_eq!(app.steps(), (Vec::new(), 0));
        std::fs::rename(&file, &moved).unwrap();
        app.load(&moved);
        assert_eq!((app.steps(), app.dirty), (steps.clone(), false));
        app.go_to_step(1);
        assert_eq!(app.doc.parts.len(), 1);
        app.go_to_step(4);
        assert_eq!((app.doc.parts.len(), app.steps()), (4, (steps.0, 4)));
        // Changed by another program: they do not belong to it.
        assert!(app.save_tab(0, moved.clone()));
        app.close_tab(0);
        let text = std::fs::read_to_string(&moved).unwrap();
        std::fs::write(&moved, format!("{text}\n")).unwrap();
        app.load(&moved);
        assert_eq!(app.steps(), (Vec::new(), 0));
        // Ended without saving: one step for what came after.
        std::fs::write(&moved, text).unwrap();
        app.close_tab(0);
        app.load(&moved);
        box_of(&mut app, 7.0);
        box_of(&mut app, 8.0);
        app.write_session();
        let again = App::build(&ctx, false, folder.clone(), app.settings.clone());
        assert_eq!((again.doc.parts.len(), again.dirty, again.steps().0.len(), again.steps().1), (6, true, 5, 5));
        let mut again = again;
        again.undo();
        assert_eq!(again.doc.parts.len(), 4);
        // Not wanted: nothing is left.
        again.set_keep_steps(false);
        assert!(again.save_tab(0, moved.clone()));
        again.close_tab(0);
        again.load(&moved);
        assert_eq!(again.steps().0.len(), 0);
        assert!(std::fs::read_dir(folder.join("steps")).unwrap().next().is_none());
    }
}
