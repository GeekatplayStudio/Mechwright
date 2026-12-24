use std::fs;

use super::*;

fn color(hex: &str) -> Color {
    Color::try_from(hex.to_owned()).unwrap()
}

fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in files {
        fs::write(dir.path().join(name), text).unwrap();
    }
    dir
}

fn find<'a>(themes: &'a [Theme], id: &str) -> &'a Theme {
    themes.iter().find(|t| t.id == id).unwrap()
}

fn messages(errors: &[ThemeError]) -> Vec<String> {
    errors.iter().map(ToString::to_string).collect()
}

#[test]
fn colours_round_trip_as_hex() {
    assert_eq!(color("#01aBfF"), Color([1, 171, 255]));
    assert_eq!(String::from(Color([1, 171, 255])), "#01abff");
    for bad in ["", "#", "123456", "#12345", "#1234567", "#12345g", "#+12345", "#ééé", "red"] {
        let error = Color::try_from(bad.to_owned()).unwrap_err();
        assert!(error.contains(bad) && error.contains("#c26d3a"), "{error}");
    }
}

#[test]
fn contrast_follows_wcag() {
    let (black, white) = (color("#000000"), color("#ffffff"));
    assert!((contrast(black, white) - 21.0).abs() < 1e-9);
    assert!((contrast(white, black) - 21.0).abs() < 1e-9);
    assert!((contrast(white, white) - 1.0).abs() < 1e-9);
    // Published reference values, one per channel, plus one in the linear segment.
    for (hex, expected) in
        [("#ff0000", 3.998), ("#00ff00", 1.372), ("#0000ff", 8.592), ("#777777", 4.478), ("#0a0a0a", 19.798)]
    {
        assert!((contrast(color(hex), white) - expected).abs() < 0.001, "{hex}");
    }
}

#[test]
fn built_ins_are_complete_and_ordered() {
    let themes = built_in();
    let ids: Vec<_> = themes.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["geekatplay-dark", "geekatplay-light", "high-contrast", "neutral-grey", "midnight"]);
    assert_eq!(themes[0].colors, Colors::default());
    assert_eq!(themes[0].shape, Shape::default());
    for theme in &themes {
        let c = &theme.colors;
        assert_eq!(theme.dark, contrast(c.background, Color([255; 3])) > 4.5, "{}", theme.id);
    }
}

#[test]
fn built_in_text_is_readable() {
    for theme in built_in() {
        let c = &theme.colors;
        let needed = if theme.id == "high-contrast" { 7.0 } else { 4.5 };
        let surfaces = [c.background, c.panel, c.elevated, c.hover, c.input];
        for (number, ink) in [c.text, c.text_muted, c.success, c.warning, c.danger].into_iter().enumerate() {
            for surface in surfaces {
                let ratio = contrast(ink, surface);
                assert!(ratio >= needed, "{} ink {number} on {surface:?}: {ratio}", theme.id);
            }
        }
        assert!(contrast(c.on_accent, c.accent) >= needed, "{}", theme.id);
        // The second accent is for text, on panels and on cards.
        for surface in [c.panel, c.elevated, c.background] {
            let ink = c.accent_2.unwrap_or(c.accent);
            assert!(contrast(ink, surface) >= needed, "{} accent text on {surface:?}", theme.id);
        }
        assert!(contrast(c.accent, c.panel) >= 3.0, "{}", theme.id);
        assert!(contrast(c.mask, c.canvas) >= 2.5, "{}", theme.id);
    }
}

#[test]
fn image_surroundings_are_neutral() {
    let neutral = |Color([r, g, b]): Color| r == g && g == b;
    let themes = built_in();
    for theme in themes.iter().filter(|t| t.id != "midnight") {
        assert!(neutral(theme.colors.canvas), "{}", theme.id);
    }
    let c = &find(&themes, "neutral-grey").colors;
    for chrome in [
        c.background,
        c.panel,
        c.elevated,
        c.hover,
        c.input,
        c.border,
        c.text,
        c.text_muted,
        c.accent,
        c.on_accent,
        c.canvas,
    ] {
        assert!(neutral(chrome), "{chrome:?}");
    }
    // No second, coloured accent near the picture either.
    assert_eq!(c.accent_2, None);
}

#[test]
fn built_in_looks_are_within_range() {
    for theme in built_in() {
        assert_eq!(theme.shape, super::load::clamped(&theme.shape), "{}", theme.id);
    }
}

/// Skins written before the second accent, panel corners and shadows existed.
#[test]
fn an_old_complete_skin_still_loads() {
    let old = r##"{"id":"old","name":"Old","author":"Me","dark":true,"colors":{"background":"#101215",
        "panel":"#14171b","elevated":"#1a1e24","hover":"#232830","input":"#121519","border":"#272c34",
        "text":"#e6e4e0","text_muted":"#aba9a5","accent":"#3399ff","on_accent":"#101215",
        "success":"#4ab884","warning":"#e09f3e","danger":"#e06c6c","canvas":"#1b1b1b","mask":"#ff3fa4"},
        "shape":{"corner_radius":6.0,"spacing":8.0,"border_width":1.0,"text_size":14.0}}"##;
    let dir = folder(&[("old.json", old)]);
    let (themes, errors) = load_all(dir.path());
    assert!(errors.is_empty(), "{:?}", messages(&errors));
    let old = find(&themes, "old");
    assert_eq!(old.colors.accent, color("#3399ff"));
    // Its own accent is not mixed with the default theme's gold.
    assert_eq!(old.colors.accent_2, None);
    let kept = Shape { corner_radius: 6.0, border_width: 1.0, text_size: 14.0, ..Shape::default() };
    assert_eq!(old.shape, kept);
}

#[test]
fn a_skin_can_set_its_own_second_accent_and_shape() {
    let skin =
        r##"{"colors":{"accent":"#112233","accent_2":"#445566"},"shape":{"shadow":0.25,"panel_radius":12}}"##;
    let dir = folder(&[("mine.json", skin), ("keeps.json", r##"{"colors":{"text":"#ffffff"}}"##)]);
    let (themes, errors) = load_all(dir.path());
    assert!(errors.is_empty(), "{:?}", messages(&errors));
    let mine = find(&themes, "mine");
    assert_eq!(mine.colors.accent_2, Some(color("#445566")));
    assert_eq!(mine.shape, Shape { shadow: 0.25, panel_radius: 12.0, ..Shape::default() });
    // Without a new accent the second accent of the base theme stays.
    assert_eq!(find(&themes, "keeps").colors.accent_2, Colors::default().accent_2);
    assert!(Colors::default().accent_2.is_some());
}

#[test]
fn a_skin_on_a_plain_theme_stays_plain() {
    let dir = folder(&[("x.json", r##"{"id":"neutral-grey","colors":{"text":"#ffffff"}}"##)]);
    let (themes, errors) = load_all(dir.path());
    assert!(errors.is_empty(), "{:?}", messages(&errors));
    assert_eq!(find(&themes, "neutral-grey").colors.accent_2, None);
}

#[test]
fn a_missing_folder_is_not_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let (themes, errors) = load_all(&dir.path().join("none"));
    assert_eq!(themes, built_in());
    assert!(errors.is_empty());
}

#[test]
fn an_unusable_folder_is_reported_but_built_ins_remain() {
    let dir = folder(&[("skins", "a file, not a folder")]);
    let (themes, errors) = load_all(&dir.path().join("skins"));
    assert_eq!(themes.len(), 5);
    let errors = messages(&errors);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("skins: could not open"), "{errors:?}");
}

#[test]
fn a_partial_skin_inherits_everything_else() {
    let dir = folder(&[("mine.json", r##"{"colors":{"accent":"#112233"}}"##)]);
    let (themes, errors) = load_all(dir.path());
    assert!(errors.is_empty(), "{:?}", messages(&errors));
    let mine = themes.last().unwrap();
    assert_eq!((mine.id.as_str(), mine.name.as_str(), mine.author.as_str()), ("mine", "mine", ""));
    assert!(mine.dark);
    let expected = Colors { accent: Color([0x11, 0x22, 0x33]), accent_2: None, ..Colors::default() };
    assert_eq!(mine.colors, expected);
    assert_eq!(themes.len(), 6);
}

#[test]
fn a_light_skin_starts_from_the_light_theme() {
    let dir = folder(&[("day.json", r#"{"dark":false,"name":"Day","author":"Me"}"#)]);
    let (themes, _) = load_all(dir.path());
    let day = find(&themes, "day");
    assert_eq!(day.colors, find(&themes, "geekatplay-light").colors);
    assert_eq!((day.name.as_str(), day.author.as_str(), day.dark), ("Day", "Me", false));
}

#[test]
fn reusing_a_built_in_id_replaces_it_in_place() {
    let dir = folder(&[("x.json", r##"{"id":"midnight","colors":{"text":"#ffffff"}}"##)]);
    let (themes, errors) = load_all(dir.path());
    assert!(errors.is_empty());
    assert_eq!(themes.len(), 5);
    let base = built_in().remove(4);
    assert_eq!(themes[4].colors, Colors { text: Color([255; 3]), ..base.colors });
}

#[test]
fn new_skins_follow_in_file_name_order_and_clashes_are_reported() {
    let dir = folder(&[
        ("b.json", r#"{"id":"two"}"#),
        ("a.JSON", r#"{"id":"one"}"#),
        ("c.json", r#"{"id":"one","name":"late"}"#),
        ("notes.txt", "ignored"),
    ]);
    fs::create_dir(dir.path().join("folder.json")).unwrap();
    let (themes, errors) = load_all(dir.path());
    let extra: Vec<_> = themes[5..].iter().map(|t| (t.id.as_str(), t.name.as_str())).collect();
    assert_eq!(extra, [("one", "one"), ("two", "two")]);
    let errors = messages(&errors);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("c.json: ") && errors[0].contains("a.JSON"), "{errors:?}");
}

#[test]
fn bad_skins_say_what_is_wrong_and_the_rest_still_load() {
    let cases = [
        ("a.json", "{", "not a valid skin"),
        ("b.json", "[1]", "not a valid skin"),
        ("c.json", r#"{"colours":{}}"#, "colours"),
        ("d.json", r##"{"colors":{"acent":"#000000"}}"##, "acent"),
        ("e.json", r#"{"shape":{"radius":1}}"#, "radius"),
        ("f.json", r#"{"colors":{"accent":"red"}}"#, "#c26d3a"),
        ("g.json", r#"{"id":"  "}"#, "\"id\""),
        ("h.json", r#"{"id":7}"#, "\"id\""),
        ("i.json", r#"{"dark":"yes"}"#, "boolean"),
    ];
    let dir = folder(&cases.map(|(name, text, _)| (name, text)));
    fs::write(dir.path().join("ok.json"), "{}").unwrap();
    let (themes, errors) = load_all(dir.path());
    assert_eq!(themes.len(), 6);
    let errors = messages(&errors);
    assert_eq!(errors.len(), cases.len());
    for (error, (name, _, expected)) in errors.iter().zip(cases) {
        assert!(error.starts_with(name) && error.contains(expected), "{error}");
    }
}

#[test]
fn size_is_limited_and_a_byte_order_mark_is_accepted() {
    assert_eq!(MAX_SKIN_BYTES, 65_536);
    let limit = 65_536;
    let padded = |size: usize| format!("{{{}}}", " ".repeat(size - 2));
    let dir = folder(&[
        ("fits.json", &padded(limit)),
        ("huge.json", &padded(limit + 1)),
        ("bom.json", "\u{feff}{}"),
    ]);
    let (themes, errors) = load_all(dir.path());
    assert_eq!(themes[5..].iter().map(|t| &t.id).collect::<Vec<_>>(), ["bom", "fits"]);
    let errors = messages(&errors);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("huge.json") && errors[0].contains("too large"));
}

#[test]
fn shape_values_are_kept_in_range() {
    let shape = |json: &str| {
        let dir = folder(&[("s.json", &format!(r#"{{"shape":{json}}}"#))]);
        load_all(dir.path()).0.pop().unwrap().shape
    };
    let low = shape(
        r#"{"corner_radius":-1,"spacing":0,"border_width":-1,"text_size":1,
            "panel_radius":-1,"shadow":-1}"#,
    );
    let expected = Shape {
        corner_radius: 0.0,
        spacing: 2.0,
        border_width: 0.0,
        text_size: 10.0,
        panel_radius: 0.0,
        shadow: 0.0,
    };
    assert_eq!(low, expected);
    let high = shape(
        r#"{"corner_radius":99,"spacing":99,"border_width":99,"text_size":1e39,
            "panel_radius":99,"shadow":9}"#,
    );
    let expected = Shape {
        corner_radius: 20.0,
        spacing: 24.0,
        border_width: 4.0,
        text_size: 24.0,
        panel_radius: 20.0,
        shadow: 2.0,
    };
    assert_eq!(high, expected);
    let kept = shape(
        r#"{"corner_radius":3,"spacing":5,"border_width":2,"text_size":18,
            "panel_radius":9,"shadow":0.5}"#,
    );
    let expected = Shape {
        corner_radius: 3.0,
        spacing: 5.0,
        border_width: 2.0,
        text_size: 18.0,
        panel_radius: 9.0,
        shadow: 0.5,
    };
    assert_eq!(kept, expected);
}

#[test]
fn the_example_skin_loads_and_is_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let skins = dir.path().join("deep/skins");
    let path = write_example_skin(&skins).unwrap();
    assert_eq!(path, skins.join("example-skin.json"));
    let (themes, errors) = load_all(&skins);
    assert!(errors.is_empty(), "{:?}", messages(&errors));
    let example = find(&themes, "example-skin");
    assert_eq!((example.name.as_str(), &example.colors), ("My skin", &Colors::default()));
    fs::write(&path, "edited").unwrap();
    assert_eq!(write_example_skin(&skins).unwrap(), path);
    assert_eq!(fs::read_to_string(&path).unwrap(), "edited");
}

#[test]
fn the_example_skin_reports_a_folder_it_cannot_make() {
    let dir = folder(&[("file", "")]);
    assert!(write_example_skin(&dir.path().join("file")).is_err());
}
