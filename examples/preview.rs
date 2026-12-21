//! Off-screen render of the editor, so the design can be inspected without a DAW.
//!
//! `cargo run --example preview --features preview` writes:
//! - `target/ui-preview.png` (Transfer Curve view, 2x)
//! - `target/ui-preview-activity.png` (Activity History view, 2x)

use egui_kittest::Harness;
use lupit_phase_expander::editor::{
    combined_gain_db, draw_with_history, set_view_mode, HistorySample, MeterPair, PreviewHost,
    ViewMode, HEIGHT, MIN_IN_DB, WIDTH,
};
use lupit_phase_expander::tokens;

struct Preview {
    host: PreviewHost,
    fonts_ready: bool,
    mode: ViewMode,
    history: Vec<HistorySample>,
}

fn demo_history() -> Vec<HistorySample> {
    (0..96)
        .map(|i| {
            let t = i as f32 / 95.0;
            let speech = ((t * 14.0).sin() * 0.5 + 0.5).powf(1.8);
            let syllable = ((t * 42.0).sin() * 0.5 + 0.5) * 0.35;
            let in_db = (-56.0 + (speech * 38.0 + syllable * 12.0)).clamp(MIN_IN_DB, -4.0);
            let (g1, g2) = combined_gain_db(-40.0, -50.0, in_db);
            let gr_db = (g1 + g2).max(-60.0);
            HistorySample {
                in_db,
                out_db: (in_db + gr_db).clamp(MIN_IN_DB, 0.0),
                gr_db,
            }
        })
        .collect()
}

fn render_mode(mode: ViewMode, out_path: &str) {
    let scale = 2.0f32;
    let in_db = -30.0;
    let (gr1_db, gr2_db) = combined_gain_db(-40.0, -50.0, in_db);
    let meters = MeterPair {
        gr1_db,
        gr2_db,
        in_db,
    };
    let host = PreviewHost::default();

    let mut harness = Harness::builder()
        .with_size(egui::vec2(WIDTH, HEIGHT))
        .with_pixels_per_point(scale)
        .wgpu()
        .build_ui_state(
            move |ui, state: &mut Preview| {
                if state.fonts_ready {
                    egui::Area::new(ui.scope_id().with("preview"))
                        .fixed_pos(egui::Pos2::ZERO)
                        .constrain(false)
                        .show(ui.ctx(), |ui| {
                            let rect = egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(WIDTH, HEIGHT),
                            );
                            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                                set_view_mode(ui, state.mode);
                                draw_with_history(ui, &mut state.host, meters, &state.history);
                            });
                        });
                }
            },
            Preview {
                host,
                fonts_ready: false,
                mode,
                history: demo_history(),
            },
        );

    tokens::install_fonts(&harness.ctx);
    harness.state_mut().fonts_ready = true;
    harness.run();

    let image = harness.render().expect("wgpu render");
    let image = image::imageops::crop_imm(
        &image,
        0,
        0,
        (WIDTH * scale) as u32,
        (HEIGHT * scale) as u32,
    )
    .to_image();

    let path = std::path::Path::new(out_path);
    image.save(path).expect("write png");
    println!(
        "wrote {} ({}x{})",
        path.display(),
        image.width(),
        image.height()
    );
}

fn main() {
    render_mode(ViewMode::Curve, "target/ui-preview.png");
    render_mode(ViewMode::Activity, "target/ui-preview-activity.png");
}
