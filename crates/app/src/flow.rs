//! The work steps at the top of the window: build, test, materials,
//! strength, print. A step puts its panel in front and takes nothing away:
//! every tool, key and menu works in each of them, and the step goes along
//! with what is done.

use eframe::egui::{self, Align2, Key, RichText, Sense, Ui, Vec2};
use egui_phosphor::regular as icon;

use crate::app::{App, Mode, Tool};
use crate::dock::{Module, Place};
use crate::i18n::tr;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Build,
    Test,
    Materials,
    Strength,
    Print,
}

/// What the program remembers about the step between two frames.
#[derive(Default)]
pub struct State {
    pub step: Step,
    /// The form that was open in the last frame.
    form: Option<&'static str>,
}

impl Step {
    pub const ALL: [Step; 5] = [Step::Build, Step::Test, Step::Materials, Step::Strength, Step::Print];

    /// Its name on the bar.
    pub fn key(self) -> &'static str {
        match self {
            Step::Build => "flow-build",
            Step::Test => "flow-test",
            Step::Materials => "flow-materials",
            Step::Strength => "flow-strength",
            Step::Print => "flow-print",
        }
    }

    /// What it is for, in one line.
    pub fn about(self) -> String {
        tr(&format!("{}-about", self.key()))
    }

    /// The command that goes there.
    pub fn command(self) -> &'static str {
        match self {
            Step::Build => "step-build",
            Step::Test => "step-test",
            Step::Materials => "step-materials",
            Step::Strength => "print-strength",
            Step::Print => "file-print",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Step::Build => icon::PENCIL_RULER,
            Step::Test => icon::GEAR_SIX,
            Step::Materials => icon::PALETTE,
            Step::Strength => icon::SCALES,
            Step::Print => icon::PRINTER,
        }
    }

    /// The panel that is the step.
    fn module(self) -> Module {
        match self {
            Step::Build => Module::Properties,
            Step::Test => Module::Motion,
            Step::Materials => Module::Materials,
            Step::Strength => Module::Form,
            Step::Print => Module::Print,
        }
    }

    /// The step a form belongs to; those without one open where one is.
    fn of_form(key: &str) -> Option<Step> {
        if crate::library::group_of(key).is_some() {
            return Some(Step::Build);
        }
        match key {
            "print-strength" => Some(Step::Strength),
            "print-material" => Some(Step::Materials),
            "print-fits" | "print-gap-between" | "print-heat" | "print-run" | "print-compare" | "print-stack" | "modify-gear-load" => Some(Step::Test),
            _ => None,
        }
    }
}

/// Whether a tool makes something new, which belongs to building.
fn builds(tool: Tool) -> bool {
    !matches!(tool, Tool::Select | Tool::Lasso | Tool::Measure)
}

/// Go to a step.
pub fn go(app: &mut App, step: Step) {
    if step != Step::Build {
        if app.mode == Mode::Edit {
            app.toggle_mode();
        }
        if builds(app.tool) {
            app.set_tool(Tool::Select);
        }
    }
    app.flow.step = step;
    if step == Step::Strength {
        if !crate::strength::is_open(app) {
            crate::forms::open(app, "print-strength");
        }
    } else if crate::strength::is_open(app) {
        // Its answers are kept for the way back.
        crate::forms::close(app);
    }
    app.flow.form = app.form.as_ref().map(|f| f.key);
    front(app, step.module());
    crate::access::say(app, tr(step.key()));
}

/// Put a panel where it can be seen.
fn front(app: &mut App, module: Module) {
    let slot = app.settings.dock.slot(module);
    if slot.place == Place::Hidden {
        app.settings.dock.send_home(module);
    }
    if slot.collapsed {
        app.settings.dock.toggle_fold(module);
    }
    app.settings.show_right_panel |= app.settings.dock.slot(module).place.docked();
}

/// Once a frame: the step follows what is done.
pub fn tick(app: &mut App) {
    let form = app.form.as_ref().map(|f| f.key);
    if form != app.flow.form {
        app.flow.form = form;
        if let Some(step) = form.and_then(Step::of_form) {
            app.flow.step = step;
        }
    }
    let lost = app.flow.step == Step::Strength && !crate::strength::is_open(app);
    if lost || app.mode == Mode::Edit || builds(app.tool) {
        app.flow.step = Step::Build;
    }
}

/// Whether a panel belongs to what is done now. One that was taken out of
/// the side by hand was wanted for itself.
pub fn shows(app: &App, module: Module) -> bool {
    let out = matches!(app.settings.dock.slot(module).place, Place::Float | Place::Window);
    let step = app.flow.step;
    match module {
        Module::Materials | Module::Print => step.module() == module,
        Module::Properties => out || matches!(step, Step::Build | Step::Test),
        Module::Motion => out || step == Step::Test || app.settings.panels.motion_always,
        _ => true,
    }
}

/// How much is left between two steps, and inside one beside its name.
const GAP: f32 = 4.0;
pub const PAD: f32 = 10.0;

/// The line under the step in use.
pub fn underline(ui: &Ui, rect: egui::Rect, skin: &crate::skin::Skin) {
    let line = egui::Rect::from_min_max(egui::pos2(rect.left() + PAD, rect.bottom() - 2.0), egui::pos2(rect.right() - PAD, rect.bottom()));
    ui.painter().rect_filled(line, 1.0, skin.accent);
}

/// The steps, at the end of the menu row. The last one is the Print button
/// with what the checks say. Without room for the names the signs stay.
pub fn bar(app: &mut App, ui: &mut Ui) {
    let skin = app.skin.clone();
    let font = skin.font(skin.text_size);
    let sign = skin.sized(16.0);
    let names: Vec<_> = Step::ALL[..4].iter().map(|s| ui.painter().layout_no_wrap(tr(s.key()), font.clone(), skin.text)).collect();
    let pad = PAD;
    let high = ui.spacing().interact_size.y.max(skin.sized(24.0));
    let print = crate::print::button_width(app, ui);
    let room = ui.available_width() - print - 2.0 * GAP;
    let now = app.flow.step;
    // All names, that of the step in use, or none.
    let named: [fn(Step, Step) -> bool; 3] = [|_, _| true, |step, now| step == now, |_, _| false];
    let width = |step: Step, name: &egui::Galley, named: bool| 2.0 * pad + sign + if named { 6.0 + name.size().x } else { 0.0 } + if step == Step::Print { 0.0 } else { GAP };
    let wide = |named: fn(Step, Step) -> bool| Step::ALL.into_iter().zip(&names).map(|(s, n)| width(s, n, named(s, now))).sum::<f32>();
    let named = named.into_iter().find(|n| wide(*n) <= room).unwrap_or(named[2]);
    ui.spacing_mut().item_spacing.x = GAP;
    ui.add_space((room - wide(named)).max(0.0));
    for (step, name) in Step::ALL.into_iter().zip(names) {
        let (on, named) = (step == now, named(step, now));
        let words = name.text().to_owned();
        let width = width(step, &name, named) - GAP;
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, high), Sense::click());
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, &words));
        crate::start::note(ui.ctx(), step.key(), rect);
        if on {
            ui.painter().rect_filled(rect, skin.radius, skin.tint());
            underline(ui, rect, &skin);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, skin.radius, skin.hover);
        }
        let ink = if on { skin.accent_2 } else { skin.text };
        ui.painter().text(rect.left_center() + Vec2::new(pad + sign / 2.0, 0.0), Align2::CENTER_CENTER, step.glyph(), skin.font(15.0), ink);
        if named {
            ui.painter().galley_with_override_text_color(rect.left_center() + Vec2::new(pad + sign + 6.0, -name.size().y / 2.0), name, ink);
        }
        let response = response.on_hover_text(hint(app, ui, step, &words));
        if response.clicked() {
            go(app, step);
        }
    }
    crate::print::button(app, ui);
}

/// The name, the key and what the step is for.
pub fn hint(app: &App, ui: &Ui, step: Step, name: &str) -> String {
    let keys = crate::command::key_of(app, step.command()).map(|(m, k)| crate::command::key_text(ui.ctx(), m, k));
    format!("{name}{}\n{}", keys.map_or_else(String::new, |k| format!("  ({k})")), step.about())
}

/// The steps as a list, for the View menu.
pub fn listed(app: &mut App, ui: &mut Ui) {
    for step in Step::ALL {
        let mut button = egui::Button::selectable(app.flow.step == step, format!("{}   {}", step.glyph(), tr(step.key())));
        if let Some((m, k)) = crate::command::key_of(app, step.command()) {
            button = button.shortcut_text(crate::command::key_text(ui.ctx(), m, k));
        }
        if ui.add(button).on_hover_text(step.about()).clicked() {
            go(app, step);
            ui.close();
        }
    }
}

/// Ctrl+5 is the fifth step, beside the key that printing has everywhere.
pub const FIFTH: Key = Key::Num5;

/// The panel of the second step: what moves, what the checks found about
/// it, and what else can be tried.
pub fn test(app: &mut App, ui: &mut Ui) {
    crate::panels::motion(app, ui);
    if app.doc.parts.is_empty() {
        return;
    }
    let skin = app.skin.clone();
    let title = |ui: &mut Ui, key: &str| {
        ui.add_space(8.0);
        ui.label(RichText::new(tr(key)).color(skin.muted));
    };
    title(ui, "test-found");
    crate::print::found(app, ui);
    crate::panels::links(app, ui);
    title(ui, "test-more");
    let mut open = None;
    ui.horizontal_wrapped(|ui| {
        for key in ["print-fits", "print-gap-between", "print-stack", "print-heat", "modify-gear-load", "print-run"] {
            let why = crate::command::why_not(app, key);
            let button = ui.add_enabled(why.is_none(), egui::Button::new(tr(key)));
            let button = match &why {
                Some(why) => button.on_disabled_hover_text(why),
                None => button.on_hover_text(tr(&format!("{key}-about"))),
            };
            if button.clicked() {
                open = Some(key);
            }
        }
    });
    if let Some(key) = open {
        crate::forms::open(app, key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::tests::Bench;
    use eframe::egui::Modifiers;

    fn names(b: &mut Bench) -> Vec<String> {
        b.settle().iter().filter_map(|(_, n)| n.label().map(str::to_owned)).collect()
    }

    #[test]
    fn a_step_puts_its_panel_in_front_and_locks_nothing() {
        let mut b = Bench::new("flow-panels");
        b.boxes(2);
        for (key, step, panel) in [(Key::Num2, Step::Test, Module::Motion), (Key::Num3, Step::Materials, Module::Materials), (Key::Num5, Step::Print, Module::Print), (Key::P, Step::Print, Module::Print)] {
            go(&mut b.app, Step::Build);
            b.settle();
            b.press(Modifiers::COMMAND, key);
            assert_eq!(b.app.flow.step, step);
            assert!(names(&mut b).contains(&panel.title()), "{step:?} shows {panel:?}");
            assert!(names(&mut b).contains(&Module::Parts.title()));
        }
        assert!(!names(&mut b).contains(&Module::Properties.title()), "the panel of the print stands alone");
        // A tool is taken, and the step follows.
        b.press(Modifiers::NONE, Key::B);
        assert!(builds(b.app.tool));
        b.settle();
        assert_eq!(b.app.flow.step, Step::Build);
        // On the way to a step the tool is put down.
        b.press(Modifiers::COMMAND, Key::Num3);
        b.settle();
        assert_eq!((b.app.flow.step, b.app.tool), (Step::Materials, Tool::Select));
    }

    #[test]
    fn strength_comes_and_goes_with_its_card() {
        let mut b = Bench::new("flow-strength");
        b.boxes(1);
        b.press(Modifiers::COMMAND, Key::Num4);
        b.settle();
        assert!(crate::strength::is_open(&b.app) && b.app.flow.step == Step::Strength);
        b.press(Modifiers::COMMAND, Key::Num3);
        b.settle();
        assert!(b.app.form.is_none() && b.app.flow.step == Step::Materials);
        // Opened from elsewhere it is the same step; closed, one is back at building.
        crate::forms::open(&mut b.app, "print-strength");
        b.settle();
        assert_eq!(b.app.flow.step, Step::Strength);
        crate::forms::close(&mut b.app);
        b.settle();
        assert_eq!(b.app.flow.step, Step::Build);
    }

    #[test]
    fn a_form_takes_its_step_with_it() {
        let mut b = Bench::new("flow-forms");
        b.boxes(2);
        for (key, step) in [("print-heat", Step::Test), ("print-material", Step::Materials), ("add-gear", Step::Build)] {
            crate::forms::open(&mut b.app, key);
            b.settle();
            assert_eq!(b.app.flow.step, step, "{key}");
        }
        // A form that is open stays open from step to step.
        go(&mut b.app, Step::Test);
        b.settle();
        assert!(b.app.form.is_some() && b.app.flow.step == Step::Test);
    }

    #[test]
    fn every_step_has_a_key_and_says_what_it_is_for() {
        for step in Step::ALL {
            assert!(crate::command::usual_key(step.command()).is_some(), "{step:?}");
            assert_ne!(step.about(), format!("{}-about", step.key()));
        }
    }

    #[test]
    fn edit_goes_back_to_building() {
        let mut b = Bench::new("flow-edit");
        b.boxes(1);
        b.app.selection = vec![b.app.doc.parts[0].id];
        go(&mut b.app, Step::Materials);
        b.settle();
        b.app.toggle_mode();
        b.settle();
        assert!(b.app.mode == Mode::Edit && b.app.flow.step == Step::Build);
        go(&mut b.app, Step::Print);
        assert!(b.app.mode == Mode::Object);
    }
}
