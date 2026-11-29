//! Rendering mode with Export image settings it cannot meet says so instead of rendering and
//! saving an image of another size.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use texturecraft_ui_egui::TextureCraftApp;
use texturecraft_ui_egui::state::{ImageExport, Mode};

/// A Rendering mode harness on the sample project with the given Export image settings.
fn rendering(settings: ImageExport) -> Harness<'static, TextureCraftApp> {
    let session = texturecraft_engine::sample_session(256, 64).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 960.0))
        .with_context_setup(texturecraft_ui_egui::framework::install_headless)
        .build_eframe(|cc| TextureCraftApp::new(cc, session));
    h.run_steps(4);
    h.state_mut().ui.prefs.image_export = settings;
    h.state_mut().ui.mode = Mode::Rendering;
    h.run_steps(6);
    h
}

#[test]
fn a_size_over_the_limit_is_an_error_not_a_render_at_another_size() {
    // 4K times 4 is far over the 4096 px limit
    let h = rendering(ImageExport { preset: "4k".into(), scale: 4, ..ImageExport::default() });
    h.get_by_label_contains("pixels a side");
}

#[test]
fn a_size_under_the_minimum_is_an_error_too() {
    let h = rendering(ImageExport { width: 4, height: 4, scale: 1, ..ImageExport::default() });
    h.get_by_label_contains("under the minimum of 16 pixels");
}

#[test]
fn a_size_that_fits_renders_without_an_error() {
    let h = rendering(ImageExport { width: 64, height: 48, scale: 1, ..ImageExport::default() });
    assert!(h.query_by_label_contains("pixels a side").is_none());
    assert!(h.query_by_label_contains("under the minimum of 16 pixels").is_none());
}
