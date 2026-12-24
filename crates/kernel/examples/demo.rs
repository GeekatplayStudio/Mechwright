//! Writes `samples/demo.gpb`: a small project that shows what Mechwright does.

use gp_kernel::gears::GearSpec;
use gp_kernel::mesh::BoolOp;
use gp_kernel::profile::Profile;
use gp_kernel::scene::{Document, JointKind};
use gp_kernel::shape::{Fill, Shape, Transform};

fn main() {
    let mut doc = Document::default();
    // An open container with 2 mm walls and rounded corners.
    let tray = doc.add(
        Shape::Extrude {
            profile: Profile::Rect { w: 70.0, h: 50.0, radius: 8.0 },
            height: 24.0,
            top_scale: 1.0,
            twist_deg: 0.0,
            segments: 32,
        },
        Fill::Shell { wall: 2.0, open_top: true, infill: 0.0 },
        Transform::at([-70.0, 50.0, 0.0]),
    );
    doc.part_mut(tray).unwrap().name = "tray".into();
    // A block with a hole cut through it.
    let block = doc.add(Shape::Box { size: [40.0, 30.0, 20.0] }, Fill::Solid, Transform::at([-70.0, -40.0, 0.0]));
    let pin = doc.add(
        Shape::Cylinder { radius: 6.0, top_radius: 6.0, height: 30.0, segments: 32 },
        Fill::Solid,
        Transform::at([-70.0, -40.0, -5.0]),
    );
    let cut = doc.combine(&[block, pin], BoolOp::Subtract).unwrap();
    doc.part_mut(cut).unwrap().name = "block with hole".into();
    // Two gears, meshed and linked.
    let small = GearSpec { teeth: 14, ..Default::default() };
    let large = GearSpec { teeth: 32, ..Default::default() };
    doc.add_gear_pair(small, large, [20.0, -30.0, 0.0]).unwrap();
    // A lid on a hinge.
    let lid = doc.add(Shape::Box { size: [70.0, 50.0, 2.0] }, Fill::Solid, Transform::at([-70.0, 50.0, 24.0]));
    doc.part_mut(lid).unwrap().name = "lid".into();
    let hinge = doc.add_joint(lid, JointKind::Hinge, [-70.0, 75.0, 24.0], [1.0, 0.0, 0.0]);
    if let Some(j) = doc.joints.iter_mut().find(|j| j.id == hinge) {
        j.limited = true;
        j.min = -110.0;
        j.max = 0.0;
        j.value = -35.0;
    }
    doc.add(Shape::Pyramid { sides: 4, radius: 18.0, top_scale: 0.0, height: 26.0 }, Fill::Solid, Transform::at([40.0, 60.0, 0.0]));
    doc.add(Shape::Sphere { radius: 14.0, segments: 32 }, Fill::Solid, Transform::at([85.0, 60.0, 0.0]));
    let path = std::path::Path::new("samples/demo.gpb");
    std::fs::write(path, doc.to_json().unwrap()).unwrap();
    println!("wrote {}", path.display());
}
