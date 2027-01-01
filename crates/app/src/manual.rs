//! The user manual. Its text is `docs/USER_GUIDE.md` and its pictures are
//! in `docs/images/manual`; both are built into the program. Opening it
//! writes a web page beside the settings and shows it in the browser, so
//! it needs no network and always describes this version.

use std::fmt::Write;
use std::path::{Path, PathBuf};

use eframe::egui;
use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::app::{App, Mode, ToastKind, Tool};
use crate::dock::Module;
use crate::i18n::trf;

const TEXT: &str = include_str!("../../../docs/USER_GUIDE.md");
const STYLE: &str = include_str!("manual.css");
/// Where the other documents are read online.
const ONLINE: &str = "https://github.com/GeekatplayStudio/Mechwright/blob/main/docs/";

macro_rules! pictures {
    ($($name:literal),* $(,)?) => {
        const PICTURES: &[(&str, &[u8])] = &[$(($name, include_bytes!(concat!("../../../docs/images/manual/", $name)))),*];
    };
}

pictures![
    "answer.png",
    "apart.png",
    "assistant.png",
    "barbs.png",
    "beam.png",
    "belt-properties.png",
    "beside.png",
    "boards.png",
    "bolts.png",
    "case-form.png",
    "cables.png",
    "caps.png",
    "case.png",
    "clamps.png",
    "coffee.png",
    "combine.png",
    "components.png",
    "containers.png",
    "crown-gear.png",
    "curve-cam.png",
    "curve.png",
    "docking.png",
    "double-gear.png",
    "drawer-base.png",
    "drawer.png",
    "drawing-sheet.png",
    "drawing.png",
    "drives.png",
    "edit-lines.png",
    "edit.png",
    "export.png",
    "fit-form.png",
    "fit-settings.png",
    "fit-test.png",
    "fits.png",
    "follow-lid.png",
    "form.png",
    "free-form.png",
    "gear-again.png",
    "gear-change.png",
    "gear-frame.png",
    "gear-kinds.png",
    "gear-load.png",
    "gear-match.png",
    "gear-mount.png",
    "gear-outside.png",
    "gear-train-again.png",
    "gear-worm.png",
    "gearbox.png",
    "grid.png",
    "groups.png",
    "guide.png",
    "gusset.png",
    "heat.png",
    "holders.png",
    "hoses.png",
    "import-step.png",
    "keys.png",
    "layout.png",
    "library.png",
    "licence.png",
    "linked.png",
    "lock.png",
    "measure.png",
    "mechanisms.png",
    "menu-add.png",
    "menu-edit.png",
    "menu-file.png",
    "menu-modify.png",
    "menu-print.png",
    "menu-view.png",
    "more.png",
    "no-mouse.png",
    "nozzle-form.png",
    "numbers.png",
    "opening.png",
    "outline-arcs.png",
    "outline-holes.png",
    "outline-other.png",
    "outline.png",
    "parts.png",
    "path-bar.png",
    "path-close.png",
    "materials.png",
    "surfaces.png",
    "menu-test.png",
    "steps.png",
    "test.png",
    "path.png",
    "pieces.png",
    "publish.png",
    "place-new.png",
    "planetary-gearbox.png",
    "plates.png",
    "plugs.png",
    "print-motion.png",
    "print-show.png",
    "print.png",
    "properties.png",
    "proven.png",
    "reducers.png",
    "remake.png",
    "ring.png",
    "run-spring.png",
    "run.png",
    "save.png",
    "scale-bend.png",
    "search.png",
    "settings.png",
    "sheet.png",
    "snap-hook.png",
    "spiral-bevel.png",
    "split-form.png",
    "split.png",
    "spring-form.png",
    "springs.png",
    "stack.png",
    "start.png",
    "steps.png",
    "storage-grids.png",
    "strength-bend.png",
    "strength.png",
    "terminal.png",
    "test-pieces.png",
    "test-prints.png",
    "text.png",
    "to-buy.png",
    "toolbar.png",
    "traced-tray.png",
    "typing.png",
    "update.png",
    "variables.png",
    "views.png",
    "window.png",
];

/// Narrows the contents list to the sections that hold the words typed.
const FILTER: &str = r##"<script>
const box = document.getElementById("find"), main = document.querySelector("main");
const parts = []; let last = null;
for (const e of main.children) {
  if (/^H[123]$/.test(e.tagName)) { last = { id: e.id, text: "" }; parts.push(last); }
  if (last) last.text += " " + e.textContent.toLowerCase();
}
box.addEventListener("input", () => {
  const words = box.value.toLowerCase().split(/\s+/).filter(Boolean);
  for (const link of document.querySelectorAll("nav a")) {
    const part = parts.find(p => "#" + p.id === link.getAttribute("href"));
    link.hidden = !part || !words.every(w => part.text.includes(w));
  }
});
</script>"##;

/// The address of a heading inside the page, made the way GitHub does.
fn slug(heading: &str) -> String {
    heading.to_lowercase().chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-')).map(|c| if c == ' ' { '-' } else { c }).collect()
}

/// The manual as a web page, and the addresses of its sections.
fn page() -> (String, Vec<String>) {
    let events: Vec<Event> = Parser::new_ext(TEXT, Options::ENABLE_TABLES).collect();
    let mut sections = Vec::new();
    let mut contents = String::new();
    let mut out = Vec::with_capacity(events.len());
    for (at, event) in events.iter().enumerate() {
        out.push(match event {
            Event::Start(Tag::Heading { level, classes, attrs, .. }) => {
                let title: String = events[at..]
                    .iter()
                    .take_while(|e| !matches!(e, Event::End(TagEnd::Heading(_))))
                    .filter_map(|e| if let Event::Text(t) | Event::Code(t) = e { Some(&**t) } else { None })
                    .collect();
                let id = slug(&title);
                if matches!(level, HeadingLevel::H2 | HeadingLevel::H3) {
                    let mut name = String::new();
                    let _ = escape(&mut name, &title);
                    let _ = writeln!(contents, "<a class=\"{level}\" href=\"#{id}\">{name}</a>");
                }
                sections.push(id.clone());
                Event::Start(Tag::Heading { level: *level, id: Some(id.into()), classes: classes.clone(), attrs: attrs.clone() })
            }
            // Other documents are not in the program: they open online.
            Event::Start(Tag::Link { link_type, dest_url, title, id }) if dest_url.contains(".md") && !dest_url.contains("://") => {
                Event::Start(Tag::Link { link_type: *link_type, dest_url: CowStr::from(format!("{ONLINE}{dest_url}")), title: title.clone(), id: id.clone() })
            }
            other => other.clone(),
        });
    }
    let mut body = String::new();
    pulldown_cmark::html::push_html(&mut body, out.into_iter());
    let page = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>Mechwright Studio {version}: user manual</title><style>{STYLE}</style></head>\n<body><nav><input id=\"find\" type=\"search\" placeholder=\"Find a section\" aria-label=\"Find a section\">\n{contents}</nav><main>\n{body}<footer>Mechwright Studio {version} · © 2026 Geekatplay Studio · MIT License</footer></main>{FILTER}</body></html>\n",
        version = env!("CARGO_PKG_VERSION"),
    );
    (page, sections)
}

/// Text made safe to put into a page.
fn escape(out: &mut String, text: &str) -> std::fmt::Result {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    Ok(())
}

/// Write the manual into a folder and return the file to open.
fn write(folder: &Path, section: &str) -> std::io::Result<PathBuf> {
    // The pictures sit where the text says they are.
    let pictures = folder.join("images").join("manual");
    std::fs::create_dir_all(&pictures)?;
    for (name, bytes) in PICTURES {
        std::fs::write(pictures.join(name), bytes)?;
    }
    let index = folder.join("index.html");
    std::fs::write(&index, page().0)?;
    if section.is_empty() {
        return Ok(index);
    }
    // The system drops the "#section" of a file it opens, so a small page
    // of its own leads there.
    let door = folder.join("open.html");
    std::fs::write(&door, format!("<!DOCTYPE html><meta charset=\"utf-8\"><script>location.replace(\"index.html#{section}\")</script><a href=\"index.html#{section}\">User manual</a>\n"))?;
    Ok(door)
}

/// Show the manual, at a section or, with an empty one, from the start.
pub fn open(app: &mut App, section: &str) {
    let done = write(&app.data_dir.join("manual"), section).and_then(|file| crate::app::open_with_system(&file));
    if let Err(e) = done {
        app.toast(trf("toast-manual-failed", &[&e]), ToastKind::Bad);
    }
}

/// Ask for a section from a place that does not have the app at hand.
pub fn ask(ctx: &egui::Context, section: &'static str) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("manual"), section));
}

/// Open what was asked for.
pub fn answer(app: &mut App, ctx: &egui::Context) {
    if let Some(section) = ctx.data_mut(|d| d.remove_temp::<&'static str>(egui::Id::unique("manual"))) {
        open(app, section);
    }
}

/// The section about the tool in hand.
pub fn for_tool(app: &App) -> &'static str {
    match app.tool {
        Tool::Select | Tool::Lasso if crate::path_edit::editing(app).is_some() => "paths",
        Tool::Pen => "paths",
        Tool::Select | Tool::Lasso if app.mode == Mode::Edit => "edit-mode-points-edges-and-faces",
        Tool::Select | Tool::Lasso => "selecting-and-moving",
        Tool::Measure => "measuring",
        Tool::Wall | Tool::Rect | Tool::Circle | Tool::Polygon => "drawn-shapes",
        Tool::Text => "text",
        _ => "ready-made-shapes",
    }
}

/// The section about a panel.
pub fn for_panel(module: Module) -> &'static str {
    match module {
        Module::Tools => "the-toolbar",
        Module::Options => "the-options-bar",
        Module::Parts => "the-parts-panel",
        Module::Properties => "the-properties-panel",
        Module::Motion => "motion-and-fit",
        Module::Print => "ready-to-print",
        Module::Materials => "materials",
        Module::Form => "forms",
        Module::Terminal => "the-terminal",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_is_there_and_used() {
        let named: Vec<&str> = TEXT.split("](images/manual/").skip(1).filter_map(|t| t.split(')').next()).collect();
        for name in &named {
            assert!(PICTURES.iter().any(|p| p.0 == *name), "{name} is not built in");
        }
        for (name, _) in PICTURES {
            assert!(named.contains(name), "{name} is not used");
        }
        assert_eq!(TEXT.matches("](images/").count(), named.len(), "all pictures are in images/manual");
    }

    #[test]
    fn every_help_button_and_link_leads_somewhere() {
        let (html, sections) = page();
        let mut unique = sections.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), sections.len(), "two sections have one address");
        for part in html.split("href=\"#").skip(1) {
            let to = part.split('"').next().unwrap();
            assert!(sections.iter().any(|s| s == to), "a link to #{to}");
        }
        // Every section named in the code.
        let mut wanted: Vec<String> = [Module::Tools, Module::Options, Module::Parts, Module::Properties, Module::Motion].map(|m| for_panel(m).to_owned()).to_vec();
        wanted.extend(["edit-mode-points-edges-and-faces", "selecting-and-moving", "measuring", "drawn-shapes", "text", "ready-made-shapes"].map(String::from));
        for entry in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src")).unwrap().flatten() {
            let code = std::fs::read_to_string(entry.path()).unwrap_or_default();
            wanted.extend(code.split("help_button(ui, \"").skip(1).filter_map(|t| t.split('"').next()).map(String::from));
        }
        for section in wanted {
            assert!(sections.contains(&section), "no section {section}");
        }
    }

    #[test]
    fn the_manual_is_written_where_it_can_be_opened() {
        let folder = std::env::temp_dir().join(format!("mechwright-manual-{}", std::process::id()));
        let door = write(&folder, "text").unwrap();
        assert!(std::fs::read_to_string(door).unwrap().contains("index.html#text"));
        assert!(std::fs::read_to_string(folder.join("index.html")).unwrap().contains("id=\"text\""));
        if std::env::var_os("MECHWRIGHT_KEEP").is_none() {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}
