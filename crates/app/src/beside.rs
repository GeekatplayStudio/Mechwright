//! Something everybody knows beside the parts, to show how large they are.
//! It is only drawn: it is not in the project and is never exported.

use eframe::egui::{Painter, Rect, Vec2};
use gp_kernel::glam::DVec3;
use gp_kernel::profile::Profile;
use gp_kernel::shape::{Fill, Shape, build};
use gp_kernel::TriMesh;
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::camera::Camera;
use crate::i18n::tr;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Beside {
    #[default]
    Nothing,
    Euro,
    Quarter,
    Battery,
    Card,
}

impl Beside {
    pub const ALL: [Beside; 5] = [Beside::Nothing, Beside::Euro, Beside::Quarter, Beside::Battery, Beside::Card];

    pub fn key(self) -> &'static str {
        match self {
            Beside::Nothing => "beside-nothing",
            Beside::Euro => "beside-euro",
            Beside::Quarter => "beside-quarter",
            Beside::Battery => "beside-battery",
            Beside::Card => "beside-card",
        }
    }

    /// Its real size, mm: a 1 euro coin, a quarter dollar, an AA cell
    /// (IEC 60086, the largest), a bank card (ISO/IEC 7810 ID-1).
    pub fn size(self) -> DVec3 {
        match self {
            Beside::Nothing => DVec3::ZERO,
            Beside::Euro => DVec3::new(23.25, 23.25, 2.33),
            Beside::Quarter => DVec3::new(24.26, 24.26, 1.75),
            Beside::Battery => DVec3::new(14.5, 14.5, 50.5),
            Beside::Card => DVec3::new(85.6, 53.98, 0.76),
        }
    }

    /// Standing on Z = 0, its middle on the Z axis.
    pub fn mesh(self) -> TriMesh {
        let s = self.size();
        let round = |d: f64, h: f64, z: f64| build(&Shape::Cylinder { radius: d / 2.0, top_radius: d / 2.0, height: h, segments: 64 }, &Fill::Solid, &gp_kernel::text::NoFonts).map(|x| x.translated(DVec3::Z * z).mesh()).unwrap_or_default();
        match self {
            Beside::Nothing => TriMesh::default(),
            Beside::Euro | Beside::Quarter => round(s.x, s.z, 0.0),
            Beside::Battery => {
                let mut body = round(s.x, s.z - 1.0, 0.0);
                let cap = round(5.5, 1.0, s.z - 1.0);
                let first = body.positions.len() as u32;
                body.positions.extend(cap.positions);
                body.tris.extend(cap.tris.into_iter().map(|t| t.map(|i| i + first)));
                body
            }
            Beside::Card => build(&Shape::Extrude { profile: Profile::Rect { w: s.x, h: s.y, radius: 3.18 }, height: s.z, top_scale: 1.0, twist_deg: 0.0, segments: 32 }, &Fill::Solid, &gp_kernel::text::NoFonts).map(|x| x.mesh()).unwrap_or_default(),
        }
    }

    /// Where it stands: to the right of what is there, at its front.
    pub fn place(self, there: Option<(DVec3, DVec3)>) -> DVec3 {
        let Some((lo, hi)) = there else { return DVec3::ZERO };
        let half = self.size() / 2.0;
        let gap = ((hi - lo).length() * 0.06).max(5.0);
        DVec3::new(hi.x + gap + half.x, lo.y + half.y, lo.z)
    }
}

/// Its name and size, under it.
pub fn label(app: &App, painter: &Painter, cam: &Camera, rect: Rect) {
    let what = app.settings.beside;
    let Some((lo, hi)) = app.scene.beside() else { return };
    let Some(at) = cam.project(rect, DVec3::new((lo.x + hi.x) / 2.0, lo.y, lo.z)) else { return };
    let s = what.size();
    let number = |v: f64| crate::panels::trimmed(v, 2);
    let size = if s.x == s.y { crate::measure!("⌀ {} × {} mm", number(s.x), number(s.z)) } else { crate::measure!("{} × {} mm", number(s.x), number(s.y)) };
    let galley = painter.layout_no_wrap(format!("{}  {size}", tr(what.key())), app.skin.font(12.0), app.skin.text);
    let plate = Rect::from_center_size(at + Vec2::new(0.0, 18.0), galley.size() + Vec2::new(10.0, 4.0));
    if rect.contains_rect(plate) {
        crate::viewport::label_box(painter, &app.skin, plate, galley);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_has_its_real_size_and_stands_clear_of_the_parts() {
        for what in Beside::ALL.into_iter().skip(1) {
            let mesh = what.mesh();
            let (lo, hi) = mesh.positions.iter().map(|p| DVec3::from_array(*p)).fold((DVec3::MAX, DVec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
            assert!(((hi - lo) - what.size()).abs().max_element() < 0.05 && lo.z.abs() < 1e-6, "{what:?}: {lo} {hi}");
            let at = what.place(Some((DVec3::ZERO, DVec3::splat(20.0))));
            assert!(at.x + lo.x >= 25.0 - 1e-6 && at.z == 0.0);
        }
    }

    #[test]
    fn it_is_drawn_and_framed_but_is_no_part() {
        let (mut app, _) = crate::command::tests::app("beside");
        app.run_command("add_box", serde_json::json!({"width": 20, "depth": 20, "height": 20})).unwrap();
        app.build_parts();
        let before = app.scene.geometry.drawn.len();
        app.settings.beside = Beside::Euro;
        app.build_parts();
        assert!(app.scene.geometry.drawn.len() > before && app.doc.parts.len() == 1);
        let (lo, hi) = app.scene.beside().unwrap();
        assert!(lo.x > 10.0 && (hi.x - lo.x - 23.25).abs() < 1e-6);
        let above = ((lo + hi) / 2.0).with_z(200.0);
        assert!(app.scene.pick(&app.doc, above, -DVec3::Z, false).is_none());
    }
}
