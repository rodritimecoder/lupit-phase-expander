//! Off-screen render of the editor, so the design can be inspected without a DAW.
//!
//! `cargo run --example preview --features preview` writes `target/ui-preview.png` at 2x.

use egui_kittest::Harness;
use lupit_phase_expander::editor::{draw, MeterPair, ParamId, PreviewHost, HEIGHT, WIDTH};
use lupit_phase_expander::tokens;

struct Preview {
    host: PreviewHost,
    fonts_ready: bool,
}

fn main() {
    let scale = 2.0f32;
    let margin = 8.0 * scale;

    let mut host = PreviewHost::default();
    host.set_normalized(ParamId::S1Floor, 0.72);
    host.set_normalized(ParamId::S2Floor, 0.58);

    let meters = MeterPair {
        gr1_db: -9.4,
        gr2_db: -2.6,
    };

    let mut harness = Harness::builder()
        .with_size(egui::vec2(WIDTH + 16.0, HEIGHT + 16.0))
        .with_pixels_per_point(scale)
        .wgpu()
        .build_ui_state(
            move |ui, state: &mut Preview| {
                if state.fonts_ready {
                    draw(ui, &mut state.host, meters);
                }
            },
            Preview {
                host,
                fonts_ready: false,
            },
        );

    tokens::install_fonts(&harness.ctx);
    harness.state_mut().fonts_ready = true;
    harness.run();

    let image = harness.render().expect("wgpu render");
    let image = image::imageops::crop_imm(
        &image,
        margin as u32,
        margin as u32,
        (WIDTH * scale) as u32,
        (HEIGHT * scale) as u32,
    )
    .to_image();

    let path = std::path::Path::new("target/ui-preview.png");
    image.save(path).expect("write png");
    println!(
        "wrote {} ({}x{})",
        path.display(),
        image.width(),
        image.height()
    );
}
