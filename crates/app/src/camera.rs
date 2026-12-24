//! One view's camera: the standard engineering views plus a free perspective.

use eframe::egui::{Pos2, Rect};
use gp_kernel::glam::dcamera::rh::{proj::directx, view::look_at_mat4};
use gp_kernel::glam::{DMat4, DVec3};

/// Vertical field of view of the perspective camera, as in Meshwright.
const FOV: f64 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ViewKind {
    Perspective,
    Top,
    Bottom,
    Front,
    Back,
    Left,
    Right,
}

impl ViewKind {
    pub const ALL: [ViewKind; 7] = [
        ViewKind::Perspective,
        ViewKind::Top,
        ViewKind::Front,
        ViewKind::Right,
        ViewKind::Bottom,
        ViewKind::Back,
        ViewKind::Left,
    ];

    pub fn key(self) -> &'static str {
        match self {
            ViewKind::Perspective => "view-perspective",
            ViewKind::Top => "view-top",
            ViewKind::Bottom => "view-bottom",
            ViewKind::Front => "view-front",
            ViewKind::Back => "view-back",
            ViewKind::Left => "view-left",
            ViewKind::Right => "view-right",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub kind: ViewKind,
    pub target: DVec3,
    /// Eye distance; for flat views it sets how much is visible.
    pub distance: f64,
    pub yaw: f64,
    pub pitch: f64,
}

impl Camera {
    pub fn new(kind: ViewKind) -> Self {
        Self { kind, target: DVec3::new(0.0, 0.0, 10.0), distance: 260.0, yaw: -1.05, pitch: 0.5 }
    }

    pub fn is_flat(&self) -> bool {
        self.kind != ViewKind::Perspective
    }

    /// Unit vector from the target toward the eye.
    pub fn to_eye(&self) -> DVec3 {
        match self.kind {
            ViewKind::Perspective => DVec3::new(
                self.pitch.cos() * self.yaw.cos(),
                self.pitch.cos() * self.yaw.sin(),
                self.pitch.sin(),
            ),
            ViewKind::Top => DVec3::Z,
            ViewKind::Bottom => -DVec3::Z,
            ViewKind::Front => -DVec3::Y,
            ViewKind::Back => DVec3::Y,
            ViewKind::Left => -DVec3::X,
            ViewKind::Right => DVec3::X,
        }
    }

    fn up(&self) -> DVec3 {
        match self.kind {
            ViewKind::Top | ViewKind::Bottom => DVec3::Y,
            _ => DVec3::Z,
        }
    }

    /// Screen-right and screen-up directions in the world.
    pub fn axes(&self) -> (DVec3, DVec3) {
        let back = self.to_eye();
        let right = self.up().cross(back).normalize();
        (right, back.cross(right))
    }

    /// Height of the visible area at the target, in millimetres.
    fn visible_height(&self) -> f64 {
        2.0 * self.distance * (FOV.to_radians() / 2.0).tan()
    }

    pub fn mm_per_pixel(&self, rect: Rect) -> f64 {
        self.visible_height() / f64::from(rect.height().max(1.0))
    }

    pub fn view_proj(&self, aspect: f64) -> DMat4 {
        let eye = self.target + self.to_eye() * self.distance;
        let view = look_at_mat4(eye, self.target, self.up());
        let proj = if self.is_flat() {
            let hh = self.visible_height() / 2.0;
            let hw = hh * aspect;
            directx::orthographic(-hw, hw, -hh, hh, self.distance - 50_000.0, self.distance + 50_000.0)
        } else {
            let near = (self.distance * 0.02).clamp(0.05, 50.0);
            directx::perspective(FOV.to_radians(), aspect, near, self.distance * 40.0 + 5_000.0)
        };
        proj * view
    }

    fn matrix(&self, rect: Rect) -> DMat4 {
        self.view_proj(f64::from(rect.width() / rect.height().max(1.0)))
    }

    /// World position to screen; `None` behind the camera.
    pub fn project(&self, rect: Rect, p: DVec3) -> Option<Pos2> {
        let c = self.matrix(rect) * p.extend(1.0);
        if c.w <= 1e-9 {
            return None;
        }
        let (x, y) = (c.x / c.w, c.y / c.w);
        Some(Pos2::new(
            rect.left() + ((x + 1.0) / 2.0) as f32 * rect.width(),
            rect.top() + ((1.0 - y) / 2.0) as f32 * rect.height(),
        ))
    }

    /// The line of sight through a screen point: (origin, unit direction).
    pub fn ray(&self, rect: Rect, at: Pos2) -> (DVec3, DVec3) {
        let x = f64::from((at.x - rect.left()) / rect.width().max(1.0)) * 2.0 - 1.0;
        let y = 1.0 - f64::from((at.y - rect.top()) / rect.height().max(1.0)) * 2.0;
        let inv = self.matrix(rect).inverse();
        let near = inv.project_point3(DVec3::new(x, y, 0.0));
        let far = inv.project_point3(DVec3::new(x, y, 1.0));
        (near, (far - near).normalize_or(-self.to_eye()))
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        if self.is_flat() {
            // Turning a flat view turns it into the free one.
            let dir = self.to_eye();
            self.yaw = dir.y.atan2(dir.x);
            self.pitch = dir.z.asin().clamp(-1.5, 1.5);
            if self.kind == ViewKind::Top || self.kind == ViewKind::Bottom {
                self.yaw = -std::f64::consts::FRAC_PI_2;
            }
            self.kind = ViewKind::Perspective;
        }
        self.yaw -= f64::from(dx) * 0.008;
        self.pitch = (self.pitch + f64::from(dy) * 0.008).clamp(-1.55, 1.55);
    }

    pub fn pan(&mut self, dx: f32, dy: f32, rect: Rect) {
        let (right, up) = self.axes();
        let k = self.mm_per_pixel(rect);
        self.target += (-right * f64::from(dx) + up * f64::from(dy)) * k;
    }

    /// Zoom by `factor` (< 1 is closer), keeping `anchor` under the pointer.
    pub fn zoom(&mut self, factor: f64, anchor: Option<DVec3>) {
        let new = (self.distance * factor).clamp(1.0, 100_000.0);
        let applied = new / self.distance;
        if let Some(a) = anchor {
            self.target = a + (self.target - a) * applied;
        }
        self.distance = new;
    }

    /// Frame a box given by its corners.
    pub fn fit(&mut self, lo: DVec3, hi: DVec3) {
        self.target = (lo + hi) / 2.0;
        let radius = ((hi - lo).length() / 2.0).max(5.0);
        self.distance = radius / (FOV.to_radians() / 2.0).tan() * 1.25;
    }
}

/// Where a ray meets a plane through `point` with `normal`.
pub fn ray_plane(origin: DVec3, dir: DVec3, point: DVec3, normal: DVec3) -> Option<DVec3> {
    let denom = dir.dot(normal);
    if denom.abs() < 1e-9 {
        return None;
    }
    let t = (point - origin).dot(normal) / denom;
    (t.is_finite() && t.abs() < 1e7).then(|| origin + dir * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projecting_then_casting_a_ray_returns_to_the_point() {
        let rect = Rect::from_min_size(Pos2::new(40.0, 30.0), eframe::egui::vec2(800.0, 600.0));
        for kind in ViewKind::ALL {
            let cam = Camera::new(kind);
            let p = DVec3::new(12.0, -7.0, 4.0);
            let screen = cam.project(rect, p).unwrap();
            let (o, d) = cam.ray(rect, screen);
            let closest = o + d * (p - o).dot(d);
            assert!((closest - p).length() < 0.05, "{kind:?}: off by {}", (closest - p).length());
        }
    }

    #[test]
    fn top_view_looks_down_with_y_up() {
        let cam = Camera::new(ViewKind::Top);
        let (right, up) = cam.axes();
        assert!((right - DVec3::X).length() < 1e-9 && (up - DVec3::Y).length() < 1e-9);
    }
}
