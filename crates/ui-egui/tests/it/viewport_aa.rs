//! The top bar's AA toggle switches the 3D view's anti-aliasing (4× MSAA and TAA together), remembers it in the
//! preferences for the next project, answers Alt+A, and leaves painting and Rendering mode
//! working; the camera button opens Export image.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texturecraft_ui_egui::TextureCraftApp;
use texturecraft_ui_egui::state::Mode;

/// The AA button and Alt+A switch both settings, the choice is a preference a new project takes, and painting and Rendering mode keep working.
#[test]
fn aa_toggle_switches_taa_persists_and_keeps_painting_working() {
    let session = texturecraft_engine::sample_session(256, 64).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 960.0))
        .with_context_setup(texturecraft_ui_egui::framework::install_headless)
        .build_eframe(|cc| TextureCraftApp::new(cc, session));
    h.run_steps(4);
    let aa = |h: &Harness<'_, TextureCraftApp>| {
        let d = &h.state().session.doc.project.display;
        assert_eq!(d.msaa, d.taa, "the toggle switches multisampling and the temporal refinement together");
        d.msaa
    };
    assert!(aa(&h), "on by default");

    h.get_by_label("Anti-aliasing").click();
    h.run_steps(3);
    assert!(!aa(&h), "off: one sample per pixel, no refinement");
    assert!(!h.state().ui.prefs.viewport_aa, "the choice is a preference");

    // Keyboard: Alt+A (the Viewport › Anti-aliasing shortcut) turns it back on, and off again.
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::A);
    h.run_steps(3);
    assert!(aa(&h));
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::A);
    h.run_steps(3);
    assert!(!aa(&h));

    // Painting still works with anti-aliasing off.
    let s = &mut h.state_mut().session;
    texturecraft_engine::execute(s, "layer.add.paint", &json!({})).unwrap();
    let before = s.history_labels().len();
    let (cx, cy) = (s.viewport.x / 2.0, s.viewport.y / 2.0);
    let r = texturecraft_engine::execute(s, "tool.stroke", &json!({"points": [[cx, cy], [cx + 20.0, cy + 5.0]]})).unwrap();
    assert!(s.history_labels().len() > before, "the stroke landed: {r}");
    h.run_steps(3);

    // A new project takes the preference (off), not the default (on).
    texturecraft_engine::execute(&mut h.state_mut().session, "project.new", &json!({"mesh": "sphere", "resolution": 128})).unwrap();
    h.run_steps(3);
    assert!(!aa(&h), "the new project follows the preference");

    // Rendering mode (path traced) runs with the toggle in either state.
    h.state_mut().ui.mode = Mode::Rendering;
    h.run_steps(4);
    h.state_mut().toggle_viewport_aa();
    h.run_steps(4);
    assert!(aa(&h) && h.state().ui.prefs.viewport_aa);
    h.state_mut().ui.mode = Mode::Painting;
    h.run_steps(3);
}

/// The top bar's camera button opens the Export image window, whose settings are part of the preferences.
#[test]
fn camera_button_opens_export_image() {
    let session = texturecraft_engine::sample_session(256, 64).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 960.0))
        .with_context_setup(texturecraft_ui_egui::framework::install_headless)
        .build_eframe(|cc| TextureCraftApp::new(cc, session));
    h.run_steps(4);
    assert!(!h.state().ui.windows.image_export);
    h.get_by_label("Export image (resolution, render scale, transparency) (Ctrl+Shift+P)").click();
    h.run_steps(4);
    assert!(h.state().ui.windows.image_export);
    h.get_by_label("Render scale");
    h.get_by_label("Transparent background");
    // The settings persist with the preferences.
    let prefs = serde_json::to_value(&h.state().ui.prefs).unwrap();
    assert_eq!(prefs["image_export"]["scale"], 1);
    assert_eq!(prefs["viewport_aa"], true);
}

/// The preference seeds a new project; it never overwrites what a project already chose.
#[test]
fn a_changed_mesh_or_an_opened_project_keeps_its_own_anti_aliasing() {
    let session = texturecraft_engine::sample_session(256, 64).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 960.0))
        .with_context_setup(texturecraft_ui_egui::framework::install_headless)
        .build_eframe(|cc| TextureCraftApp::new(cc, session));
    h.run_steps(4);
    assert!(h.state().ui.prefs.viewport_aa, "the preference is on");

    // The temporal refinement is off for this project only; a UV layout change gives the mesh a new id.
    h.state_mut().session.doc.project.display.taa = false;
    h.state_mut().session.mesh_id += 1;
    h.run_steps(3);
    let d = &h.state().session.doc.project.display;
    assert!(!d.taa && d.msaa, "a new mesh id of the same project leaves its settings alone");

    // A project opened from a file keeps the multisampling it was saved with.
    texturecraft_engine::execute(&mut h.state_mut().session, "project.new", &json!({"mesh": "sphere", "resolution": 128})).unwrap();
    h.state_mut().session.path = Some("opened.tcraft".into());
    h.state_mut().session.doc.project.display.msaa = false;
    h.run_steps(3);
    assert!(!h.state().session.doc.project.display.msaa, "an opened project's saved setting wins over the preference");
}

/// A fresh harness on the sample project.
fn sample_harness() -> Harness<'static, TextureCraftApp> {
    let session = texturecraft_engine::sample_session(256, 64).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 960.0))
        .with_context_setup(texturecraft_ui_egui::framework::install_headless)
        .build_eframe(|cc| TextureCraftApp::new(cc, session));
    h.run_steps(4);
    h
}

/// The top-bar toggle changes a saved project setting, so the project counts as modified (the close prompt and autosave see it).
#[test]
fn the_aa_toggle_marks_the_project_modified() {
    let mut h = sample_harness();
    h.state_mut().session.modified = false;
    h.state_mut().toggle_viewport_aa();
    assert!(h.state().session.modified, "an AA-only change to a clean project still asks to be saved");
}

/// `display.set` right after `project.new` (the same control poll) is not overwritten by the preference on the next frame.
#[test]
fn display_set_after_project_new_in_one_poll_survives_the_next_frame() {
    let mut h = sample_harness();
    let ctx = h.ctx.clone();
    let run = |h: &mut Harness<'_, TextureCraftApp>, id: &str, params: serde_json::Value| {
        texturecraft_ui_egui::control::handle(h.state_mut(), &ctx, "command.run", &json!({"id": id, "params": params}))
    };
    assert!(h.state().ui.prefs.viewport_aa, "the preference is on");
    let r = run(&mut h, "project.new", json!({"mesh": "sphere", "resolution": 128}));
    assert_eq!(r["ok"], true, "{r}");
    let r = run(&mut h, "display.set", json!({"msaa": false, "taa": false}));
    assert_eq!(r["ok"], true, "{r}");
    h.run_steps(3);
    let d = &h.state().session.doc.project.display;
    assert!(!d.msaa && !d.taa, "the command's setting wins over the preference");
}

/// A sized screenshot after the project closed is an error, not the closed project's retained frame.
#[test]
fn a_sized_screenshot_of_a_closed_project_is_an_error() {
    let mut h = sample_harness();
    let ctx = h.ctx.clone();
    let r = texturecraft_ui_egui::control::handle(h.state_mut(), &ctx, "command.run", &json!({"id": "file.close", "params": {}}));
    assert_eq!(r["ok"], true, "{r}");
    let r = texturecraft_ui_egui::control::handle(h.state_mut(), &ctx, "viewport.screenshot", &json!({"width": 64, "height": 64}));
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["error"].as_str().is_some_and(|e| e.contains("no rendered view")), "{r}");
}

/// A saved project opened from bytes (the browser's open path has no file path) keeps the AA flags it was
/// saved with, even when the preference differs; only a new project takes the preference.
#[test]
fn project_opened_from_bytes_keeps_its_saved_aa_flags() {
    let mut saved = texturecraft_engine::sample_session(256, 64).unwrap();
    texturecraft_engine::execute(&mut saved, "display.set", &json!({"msaa": false, "taa": false})).unwrap();
    let bytes = saved.to_project_bytes().unwrap();

    let session = texturecraft_engine::sample_session(256, 64).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 960.0))
        .with_context_setup(texturecraft_ui_egui::framework::install_headless)
        .build_eframe(|cc| TextureCraftApp::new(cc, session));
    h.run_steps(4);
    assert!(h.state().ui.prefs.viewport_aa, "the preference is on");

    texturecraft_ui_egui::web_files::load(h.state_mut(), "saved.tcraft", bytes);
    h.run_steps(4);
    let d = &h.state().session.doc.project.display;
    assert!(!d.msaa && !d.taa, "the saved AA-off setting survives opening from bytes");
}
