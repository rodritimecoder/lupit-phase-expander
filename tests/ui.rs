//! Geometry and interaction checks for the studio editor.
//!
//! Headless: `egui::Context::run_ui` with synthetic pointer, no window or GPU.

use egui::{pos2, vec2, Modifiers, Pos2, Rect, Shape};
use lupit_phase_expander::editor::{
    combined_gain_db, curve_pos, draw, layout, MeterPair, ParamId, PreviewHost, UiHost, HEIGHT,
    WIDTH,
};
use lupit_phase_expander::tokens;

fn canvas() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, HEIGHT))
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.intersects(b) && a.intersect(b).area() > 0.5
}

#[test]
fn layout_sits_inside_the_window_without_overlap() {
    let l = layout(canvas());
    for (name, rect) in [
        ("plot", l.plot),
        ("stage 1", l.stages[0]),
        ("stage 2", l.stages[1]),
        ("floor 1", l.floor_hit[0]),
        ("floor 2", l.floor_hit[1]),
        ("gr 1", l.gr_meter[0]),
        ("gr 2", l.gr_meter[1]),
        ("thresh 1", l.thresh_hit[0]),
        ("thresh 2", l.thresh_hit[1]),
        ("output", l.output_hit),
        ("toggle 1", l.toggles[0]),
        ("toggle 2", l.toggles[1]),
    ] {
        assert!(
            l.window.contains_rect(rect),
            "{name} escapes the window: {rect:?} vs {:?}",
            l.window
        );
        assert!(
            rect.width() > 0.0 && rect.height() > 0.0,
            "{name} has no area"
        );
    }

    let solids = [
        l.plot,
        l.stages[0],
        l.stages[1],
        l.output_hit,
        l.toggles[0],
        l.toggles[1],
    ];
    for (i, a) in solids.iter().enumerate() {
        for b in solids.iter().skip(i + 1) {
            assert!(!overlaps(*a, *b), "widgets overlap: {a:?} and {b:?}");
        }
    }
    for i in 0..2 {
        assert!(!overlaps(l.floor_hit[i], l.gr_meter[i]));
        assert!(!overlaps(l.floor_hit[i], l.thresh_hit[i]));
        assert!(!overlaps(l.gr_meter[i], l.thresh_hit[i]));
    }
    assert!(l.window.shrink(2.0).width() > 0.0);
}

fn frame_with(
    ctx: &egui::Context,
    host: &mut dyn UiHost,
    time: f64,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(canvas()),
        time: Some(time),
        events,
        ..Default::default()
    };
    ctx.run_ui(input, |ui| draw(ui, host, MeterPair::default()))
}

fn frame(ctx: &egui::Context, host: &mut dyn UiHost, events: Vec<egui::Event>) {
    frame_with(ctx, host, 0.0, events).drop_without_applying_deltas();
}

fn press(pos: Pos2, modifiers: Modifiers) -> Vec<egui::Event> {
    vec![egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers,
    }]
}

fn release(pos: Pos2, modifiers: Modifiers) -> Vec<egui::Event> {
    vec![egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers,
    }]
}

fn click(ctx: &egui::Context, host: &mut dyn UiHost, pos: Pos2) {
    frame_with(ctx, host, 0.00, vec![egui::Event::PointerMoved(pos)])
        .drop_without_applying_deltas();
    frame_with(ctx, host, 0.02, press(pos, Modifiers::default())).drop_without_applying_deltas();
    frame_with(ctx, host, 0.04, release(pos, Modifiers::default())).drop_without_applying_deltas();
    frame_with(ctx, host, 0.06, vec![]).drop_without_applying_deltas();
}

fn drag(
    ctx: &egui::Context,
    host: &mut dyn UiHost,
    from: Pos2,
    to: Pos2,
    modifiers: Modifiers,
    t0: f64,
) {
    frame_with(
        ctx,
        host,
        t0,
        vec![
            egui::Event::ModifiersChanged(modifiers),
            egui::Event::PointerMoved(from),
        ],
    )
    .drop_without_applying_deltas();
    frame_with(ctx, host, t0 + 0.02, press(from, modifiers)).drop_without_applying_deltas();
    frame_with(ctx, host, t0 + 0.04, vec![egui::Event::PointerMoved(to)])
        .drop_without_applying_deltas();
    frame_with(ctx, host, t0 + 0.06, release(to, modifiers)).drop_without_applying_deltas();
    frame_with(
        ctx,
        host,
        t0 + 0.08,
        vec![egui::Event::ModifiersChanged(Modifiers::default())],
    )
    .drop_without_applying_deltas();
}

#[test]
fn dragging_the_floor_fader_sets_the_value() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let rail = l.floor_rail[0];
    let pos = pos2(rail.center().x, rail.bottom() - rail.height() * 0.25);

    click(&ctx, &mut host, pos);

    let value = host.normalized(ParamId::S1Floor);
    assert!(
        (value - 0.25).abs() < 0.08,
        "clicking a quarter up the fader produced {value}"
    );

    host.reset(ParamId::S1Floor);
    assert!((host.normalized(ParamId::S1Floor) - 0.703).abs() < 0.01);
}

#[test]
fn clicking_the_threshold_and_output_tracks_sets_values() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let track = l.thresh_track[0];
    click(
        &ctx,
        &mut host,
        pos2(track.left() + track.width() * 0.75, track.center().y),
    );
    let value = host.normalized(ParamId::S1Thresh);
    assert!(
        (value - 0.75).abs() < 0.06,
        "clicking three quarters along the threshold produced {value}"
    );

    let out = l.output_track;
    click(
        &ctx,
        &mut host,
        pos2(out.left() + out.width() * 0.75, out.center().y),
    );
    let value = host.normalized(ParamId::OutGain);
    assert!(
        (value - 0.75).abs() < 0.06,
        "clicking three quarters along output trim produced {value}"
    );
}

#[test]
fn clicking_labels_does_not_change_parameter_values() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let floor_before = host.normalized(ParamId::S1Floor);
    let thresh_before = host.normalized(ParamId::S1Thresh);
    let cx = l.stages[0].left();

    // Header / value readout areas.
    click(&ctx, &mut host, pos2(cx + 40.0, 72.0));
    click(&ctx, &mut host, pos2(cx + 30.0, 130.0));
    click(&ctx, &mut host, pos2(cx + 30.0, 310.0));
    assert!(
        (host.normalized(ParamId::S1Floor) - floor_before).abs() < 1e-6,
        "clicking labels changed S1Floor"
    );
    assert!(
        (host.normalized(ParamId::S1Thresh) - thresh_before).abs() < 1e-6,
        "clicking labels changed S1Thresh"
    );
}

#[test]
fn shift_drag_fine_adjustment_and_double_click_reset() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let rail = l.floor_rail[0];
    let start = rail.center();
    let end = start - vec2(0.0, 40.0);

    drag(&ctx, &mut host, start, end, Modifiers::default(), 0.0);
    let normal_delta = (host.normalized(ParamId::S1Floor) - 0.5).abs();
    assert!(
        normal_delta > 0.15,
        "normal drag delta too small: {normal_delta}"
    );

    click(&ctx, &mut host, start);
    let mid = host.normalized(ParamId::S1Floor);
    drag(&ctx, &mut host, start, end, Modifiers::SHIFT, 1.0);
    let shift_delta = (host.normalized(ParamId::S1Floor) - mid).abs();
    assert!(
        shift_delta > 0.0 && shift_delta < normal_delta * 0.5,
        "shift drag {shift_delta} should be small but positive (normal {normal_delta})"
    );

    let track = l.thresh_track[0];
    let s_start = track.center();
    let s_end = s_start + vec2(40.0, 0.0);
    drag(&ctx, &mut host, s_start, s_end, Modifiers::default(), 2.0);
    let strip_normal = (host.normalized(ParamId::S1Thresh) - 0.5).abs();
    click(&ctx, &mut host, s_start);
    let strip_mid = host.normalized(ParamId::S1Thresh);
    drag(&ctx, &mut host, s_start, s_end, Modifiers::SHIFT, 3.0);
    let strip_shift = (host.normalized(ParamId::S1Thresh) - strip_mid).abs();
    assert!(
        strip_shift > 0.0 && strip_shift < strip_normal,
        "horizontal shift drag {strip_shift} < normal drag {strip_normal}"
    );

    let default_norm = PreviewHost::default().normalized(ParamId::S1Floor);
    assert!((host.normalized(ParamId::S1Floor) - default_norm).abs() > 0.05);
    frame_with(&ctx, &mut host, 4.00, vec![egui::Event::PointerMoved(start)])
        .drop_without_applying_deltas();
    frame_with(&ctx, &mut host, 4.02, press(start, Modifiers::default()))
        .drop_without_applying_deltas();
    frame_with(&ctx, &mut host, 4.04, release(start, Modifiers::default()))
        .drop_without_applying_deltas();
    frame_with(&ctx, &mut host, 4.08, press(start, Modifiers::default()))
        .drop_without_applying_deltas();
    frame_with(&ctx, &mut host, 4.10, release(start, Modifiers::default()))
        .drop_without_applying_deltas();
    frame_with(&ctx, &mut host, 4.12, vec![]).drop_without_applying_deltas();

    assert!(
        (host.normalized(ParamId::S1Floor) - default_norm).abs() < 1e-4,
        "double-click did not reset S1Floor"
    );
}

#[test]
fn hover_and_arrow_keys_step_value() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let pos = l.floor_rail[0].center();
    let initial = host.normalized(ParamId::S1Floor);
    frame(&ctx, &mut host, vec![egui::Event::PointerMoved(pos)]);
    frame(
        &ctx,
        &mut host,
        vec![egui::Event::Key {
            key: egui::Key::ArrowUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::default(),
        }],
    );
    let after_up = host.normalized(ParamId::S1Floor);
    assert!(
        (after_up - (initial + 0.05)).abs() < 1e-4,
        "ArrowUp stepped to {after_up}"
    );
    frame(
        &ctx,
        &mut host,
        vec![egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::default(),
        }],
    );
    let after_down = host.normalized(ParamId::S1Floor);
    assert!((after_down - initial).abs() < 1e-4);
}

fn collect_texts(shape: &Shape, out: &mut Vec<String>) {
    match shape {
        Shape::Text(t) => out.push(t.galley.text().to_owned()),
        Shape::Vec(shapes) => {
            for s in shapes {
                collect_texts(s, out);
            }
        }
        _ => {}
    }
}

#[test]
fn dynamic_hpf_toggle_reflects_host_hpf_hz() {
    struct CustomHpfHost {
        inner: PreviewHost,
        hz: f32,
    }

    impl UiHost for CustomHpfHost {
        fn norm(&self, id: ParamId) -> f32 {
            self.inner.norm(id)
        }
        fn text(&self, id: ParamId) -> String {
            self.inner.text(id)
        }
        fn on(&self, id: ParamId) -> bool {
            self.inner.on(id)
        }
        fn set_norm(&mut self, id: ParamId, normalized: f32) {
            self.inner.set_norm(id, normalized);
        }
        fn reset(&mut self, id: ParamId) {
            self.inner.reset(id);
        }
        fn toggle(&mut self, id: ParamId) {
            self.inner.toggle(id);
        }
        fn hpf_hz(&self) -> f32 {
            self.hz
        }
    }

    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = CustomHpfHost {
        inner: PreviewHost::default(),
        hz: 145.0,
    };
    let output = frame_with(&ctx, &mut host, 0.0, vec![]);
    let mut texts = Vec::new();
    for clipped in &output.shapes {
        collect_texts(&clipped.shape, &mut texts);
    }
    assert!(
        texts.iter().any(|t| t == "HPF 145 Hz"),
        "expected dynamic HPF 145 Hz, got {texts:?}"
    );
    assert!(!texts.iter().any(|t| t == "HPF 90 Hz"));
}

#[test]
fn text_toggles_toggle_link_and_hpf() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    assert!(host.on(ParamId::Link));
    click(&ctx, &mut host, l.toggles[0].center());
    assert!(!host.on(ParamId::Link), "LINK toggle did not go off");
    click(&ctx, &mut host, l.toggles[0].center());
    assert!(host.on(ParamId::Link), "LINK toggle did not go on");

    assert!(host.on(ParamId::HpfOn));
    click(&ctx, &mut host, l.toggles[1].center());
    assert!(!host.on(ParamId::HpfOn), "HPF toggle did not go off");
}

#[test]
fn dragging_a_curve_handle_moves_the_threshold() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let (s1t, s1f, s2t, s2f) = (-32.0, -14.0, -42.0, -10.0);
    let (g1, g2) = combined_gain_db(s1t, s1f, s2t, s2f, s1t);
    let from = curve_pos(l.plot, s1t, s1t + g1 + g2);
    let to = curve_pos(l.plot, -20.0, -20.0);

    drag(&ctx, &mut host, from, to, Modifiers::default(), 0.0);
    let expected = (-20.0 + 60.0) / 60.0;
    let got = host.normalized(ParamId::S1Thresh);
    assert!(
        (got - expected).abs() < 0.06,
        "dragging the threshold handle produced {got}, expected about {expected}"
    );
}
