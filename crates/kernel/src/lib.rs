//! Geometry kernel for Mechwright.
//!
//! Everything is millimetres, Z up, and every solid is a closed manifold at
//! all times. The document is a parametric tree ([`scene::Document`]); meshes
//! are a cache rebuilt from it, so low polygon counts come from choosing
//! segment counts, never from decimating afterwards.

pub mod apart;
pub mod api;
pub mod blender;
pub mod bought;
pub mod clamps;
pub mod clash;
pub mod components;
pub mod cables;
pub mod cams;
mod caps;
pub mod cases;
pub mod containers;
pub mod devices;
pub mod drawing;
pub mod drives;
pub mod edit;
pub mod examples;
pub mod export;
pub mod extras;
pub mod layout;
pub mod licence;
pub mod linkage;
pub mod linked;
pub mod fasteners;
pub mod fea;
pub mod gear_loads;
pub mod gear_mount;
pub mod gear_train;
pub mod follow;
pub mod form;
pub mod formula;
pub mod fits;
pub mod gear_parts;
pub mod gears;
pub mod gif;
pub mod grids;
pub mod history;
pub mod holders;
pub mod import;
pub mod materials;
pub mod mechanisms;
pub mod mesh;
pub mod nozzles;
pub mod outlines;
pub mod paths;
pub mod prices;
pub mod pictures;
pub mod pieces;
pub mod plugs;
pub mod printcheck;
pub mod printed;
pub mod profile;
pub mod recipe;
pub mod reducers;
pub mod run;
pub mod scene;
pub mod script;
pub mod snapshot;
pub mod stack;
pub mod step;
pub mod step_in;
mod step_round;
pub mod shaft_bore;
pub mod structure;
pub mod shape;
pub mod shared;
pub mod sizes;
pub mod sketch;
pub mod snaps;
pub mod spring_work;
pub mod drawers;
pub mod splitting;
pub mod springs;
pub mod sweep;
pub mod surfaces;
pub mod text;
pub mod trace;
pub mod traced_tray;
mod turners;
pub mod trials;
pub mod variables;
pub mod variants;

pub use glam;
pub use mesh::{MeshReport, Solid, TriMesh};

/// Why a solid could not be built. Shown to the user, so keep it plain.
#[derive(Debug, Clone, PartialEq)]
pub enum KernelError {
    /// A dimension is zero, negative or not a number.
    InvalidDimension(String),
    /// The font for a text shape could not be found or read.
    Font(String),
    /// The operation produced nothing (e.g. subtracting everything).
    Empty,
    /// The geometry library failed; the message is for the log.
    Internal(String),
    Io(String),
}

impl std::fmt::Display for KernelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidDimension(s) => write!(f, "{s}"),
            Self::Font(s) => write!(f, "font problem: {s}"),
            Self::Empty => write!(f, "the result is empty"),
            Self::Internal(s) => write!(f, "geometry error: {s}"),
            Self::Io(s) => write!(f, "file error: {s}"),
        }
    }
}

impl std::error::Error for KernelError {}

pub type Result<T> = std::result::Result<T, KernelError>;

/// Run geometry code so that a panic inside the boolean library becomes an
/// error instead of taking the application down.
pub fn guarded<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(p) => {
            let msg = p
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic".into());
            Err(KernelError::Internal(msg))
        }
    }
}

pub(crate) fn positive(name: &str, v: f64) -> Result<f64> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(KernelError::InvalidDimension(format!("{name} must be greater than 0")))
    }
}
