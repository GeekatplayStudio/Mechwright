//! What is written under a commercial licence. The licence is one for the
//! whole program, so this file has a single test.

use gp_kernel::api::Session;
use gp_kernel::licence;
use gp_kernel::text::NoFonts;
use serde_json::json;

#[test]
fn files_carry_the_licence_they_were_made_under_and_are_listed() {
    let dir = std::env::temp_dir().join(format!("mechwright-licence-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let list = dir.join("items.json");
    let mut s = Session::new(Box::new(NoFonts), Vec::new());
    s.call("add_box", &json!({"width": 10, "depth": 10, "height": 10})).unwrap();
    let path = |name: &str| dir.join(name).display().to_string();
    let text = |name: &str| String::from_utf8_lossy(&std::fs::read(dir.join(name)).unwrap()).into_owned();
    let write = |s: &mut Session, name: &str| drop(s.call("export", &json!({"path": path(name)})).unwrap_or_else(|e| panic!("{name}: {e}")));
    let plain = ["a.stl", "a.obj", "a.ply", "a.glb", "a.step"];

    // Without one everything works, and says that it is for personal use.
    licence::set(None, Some(list.clone()));
    for name in plain {
        write(&mut s, name);
        assert!(text(name).contains("personal, noncommercial use"), "{name}");
    }
    s.call("save_project", &json!({"path": path("a.gpb")})).unwrap();
    assert!(!text("a.gpb").contains("made_under") && !list.exists());

    licence::set(Some("524459935"), Some(list.clone()));
    for name in plain {
        write(&mut s, name);
        assert!(text(name).contains("commercial licence 524459935"), "{name}");
    }
    write(&mut s, "a.3mf");
    write(&mut s, "a.stl");
    s.call("save_project", &json!({"path": path("a.gpb")})).unwrap();
    assert!(text("a.gpb").contains("524459935"));
    let items = licence::read(&list).unwrap();
    assert_eq!(items.len(), 7);
    assert_eq!(items.iter().find(|i| i.file.ends_with("a.stl")).unwrap().times, 2);

    // A project keeps the licences of before. It opens without one.
    licence::set(Some("600000001"), None);
    s.call("open_project", &json!({"path": path("a.gpb")})).unwrap();
    s.call("save_project", &json!({"path": path("b.gpb")})).unwrap();
    assert!(text("b.gpb").contains("524459935") && text("b.gpb").contains("600000001"));
    // The file with the numbers is still a good STL.
    licence::set(None, None);
    s.call("import_mesh", &json!({"path": path("a.stl")})).unwrap_or_else(|e| panic!("{e}"));
    std::fs::remove_dir_all(dir).unwrap();
}
