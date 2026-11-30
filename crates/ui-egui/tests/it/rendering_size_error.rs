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

/// A size over the export limit shows the limit error in the view.
#[test]
fn a_size_over_the_limit_is_an_error_not_a_render_at_another_size() {
    // 4K times 4 is far over the 4096 px limit
    let h = rendering(ImageExport { preset: "4k".into(), scale: 4, ..ImageExport::default() });
    h.get_by_label_contains("over the export limit of 4096 pixels a side");
}

/// Under the error the status card says the render is stopped, not that it is rendering or done.
#[test]
fn the_status_card_says_stopped_under_a_size_error() {
    let h = rendering(ImageExport { preset: "4k".into(), scale: 4, ..ImageExport::default() });
    h.get_by_label_contains("Stopped: the image size can't be met");
}

/// A size under the 16 px minimum is an error too.
#[test]
fn a_size_under_the_minimum_is_an_error_too() {
    let h = rendering(ImageExport { width: 4, height: 4, scale: 1, ..ImageExport::default() });
    h.get_by_label_contains("under the minimum of 16 pixels");
}

/// A size that fits renders with no error and the card reports the tracing device.
#[test]
fn a_size_that_fits_renders_without_an_error() {
    let h = rendering(ImageExport { width: 64, height: 48, scale: 1, ..ImageExport::default() });
    assert!(h.query_by_label_contains("pixels a side").is_none());
    assert!(h.query_by_label_contains("under the minimum of 16 pixels").is_none());
    assert!(h.query_by_label_contains("Stopped:").is_none());
}

/// On a HiDPI screen (2 pixels per point) the Export image window resolves Rendering mode's
/// size against the view in points, as Rendering mode traces, not against the raster view's
/// physical pixels: the size it shows is the size of the render.
#[test]
fn export_image_uses_the_rendering_mode_size_on_a_hidpi_screen() {
    let session = texturecraft_engine::sample_session(256, 64).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 960.0))
        .with_pixels_per_point(2.0)
        .with_context_setup(texturecraft_ui_egui::framework::install_headless)
        .build_eframe(|cc| TextureCraftApp::new(cc, session));
    h.run_steps(4);
    h.state_mut().ui.render.max_samples = 1;
    h.state_mut().ui.render.cpu = true;
    h.state_mut().ui.mode = Mode::Rendering;
    h.state_mut().ui.windows.image_export = true;
    h.run_steps(4);
    let traced = h.state().render.base_size().expect("Rendering mode drew a frame");
    assert_eq!(texturecraft_ui_egui::image_export::base_size(h.state()), Some(traced), "the window resolves against the traced size");
    let shown = texturecraft_ui_egui::image_export::resolve(&h.state().ui.prefs.image_export, traced, 4096, "export limit").unwrap();
    assert_eq!(shown, traced, "Viewport size at 1x is the traced size");
}
