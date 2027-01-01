//! The numbers of bins and of the pieces of a split part, written on them
//! in the views: the same as in the parts list.

use eframe::egui::{self, Align2, Painter, Rect, Vec2};
use gp_kernel::glam::DVec3;
use gp_kernel::scene::Part;

use crate::app::App;
use crate::camera::Camera;

/// The number at the end of a piece's name. Only pieces that were laid out
/// from a whole have one that says which of them it is.
pub fn of(part: &Part) -> Option<&str> {
    part.home?;
    let digits = part.name.trim_end().rsplit(' ').next()?;
    (!digits.is_empty() && digits.len() <= 4 && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}

/// Whether there is anything to number.
pub fn any(app: &App) -> bool {
    app.doc.parts.iter().filter(|p| of(p).is_some()).count() > 1
}

/// The name of each plate at its front left corner, when there are several.
pub fn plates(app: &App, painter: &Painter, cam: &Camera, rect: Rect) {
    let (count, step) = crate::print::plates_used(app);
    if count < 2 || !app.settings.show_grid {
        return;
    }
    let [wide, deep, _] = app.settings.print.size;
    for plate in 0..count {
        let corner = DVec3::new(step * plate as f64 - wide / 2.0, -deep / 2.0, 0.0);
        let Some(at) = cam.project(rect, corner) else { continue };
        let galley = painter.layout_no_wrap(crate::i18n::trf("plate-number", &[&(plate + 1)]), app.skin.font(12.0), app.skin.muted);
        let own = Rect::from_min_size(at + Vec2::new(0.0, 4.0), galley.size());
        if rect.contains_rect(own) {
            painter.galley(own.min, galley, app.skin.muted);
        }
    }
}

/// Write them, the nearest first; one that would cover another is left out.
pub fn draw(app: &App, painter: &Painter, cam: &Camera, rect: Rect) {
    if !app.settings.show_numbers || !any(app) {
        return;
    }
    let skin = &app.skin;
    let eye = cam.to_eye();
    // In the middle of the side that is seen from above, or from below: in
    // the opening of a bin, on the top of a piece.
    let up = eye.z >= 0.0;
    let mut marks: Vec<(f64, DVec3, &Part, &str)> = app.doc.parts.iter().filter(|p| p.visible).filter_map(|p| {
        let number = of(p)?;
        let (lo, hi) = app.scene.seen(&app.doc, Some(&[p.id]))?;
        let at = ((lo + hi) / 2.0).with_z(if up { hi.z } else { lo.z });
        Some((-at.dot(eye), at, p, number))
    }).collect();
    marks.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut taken: Vec<Rect> = Vec::new();
    for (_, at, part, number) in marks {
        let Some(at) = cam.project(rect, at) else { continue };
        let chosen = app.selection.contains(&part.id);
        let galley = painter.layout_no_wrap(number.to_owned(), skin.font(14.0), if chosen { skin.on_accent } else { skin.text });
        let high = galley.size().y + 6.0;
        let plate = Rect::from_center_size(at, Vec2::new((galley.size().x + 10.0).max(high), high));
        if !rect.contains_rect(plate) || taken.iter().any(|t| t.intersects(plate)) {
            continue;
        }
        painter.rect(plate, high / 2.0, if chosen { skin.accent } else { skin.panel }, egui::Stroke::new(1.0, skin.border), egui::StrokeKind::Inside);
        painter.galley(Align2::CENTER_CENTER.align_size_within_rect(galley.size(), plate).min, galley, skin.text);
        taken.push(plate);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bins_and_pieces_are_numbered_as_in_the_list_and_nothing_else_is() {
        let (mut app, _) = crate::command::tests::app("numbers");
        app.run_command("add_box", json!({"width": 20, "depth": 20, "height": 20, "name": "Box 7"})).unwrap();
        assert!(!any(&app) && of(&app.doc.parts[0]).is_none());
        app.run_command("add_drawer_bins", json!({"width": 200, "depth": 150, "height": 40, "columns": 2, "rows": 1})).unwrap();
        let numbers: Vec<&str> = app.doc.parts.iter().filter_map(of).collect();
        assert!(any(&app));
        assert_eq!(numbers, ["1", "2"]);
    }
}
