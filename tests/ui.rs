//! Geometry and interaction checks for the 2-knob studio-dark Ableton-layout editor.
//!
//! Headless: `egui::Context::run_ui` with synthetic pointer, no window or GPU.

use egui::{pos2, vec2, Modifiers, Pos2, Rect, Shape};
use lupit_phase_expander::editor::{
    curve_pos, draw, layout, meter_y, MeterPair, ParamId, PreviewHost, UiHost, HEIGHT, MIN_IN_DB,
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
        ("header", l.header),
        ("display", l.display),
        ("display bar", l.display_bar),
        ("plot", l.plot),
        ("in meter", l.in_meter),
        ("gr meter", l.gr_meter),
        ("out meter", l.out_meter),
        ("stage 1 knob", l.stage_knobs[0]),
        ("stage 2 knob", l.stage_knobs[1]),
        ("output knob", l.output_knob),
        ("toggle 1", l.toggles[0]),
        ("toggle 2", l.toggles[1]),
        ("view curve", l.view_toggles[0]),
        ("view activity", l.view_toggles[1]),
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
        l.in_meter,
        l.plot,
        l.gr_meter,
        l.out_meter,
        l.stage_knobs[0],
        l.stage_knobs[1],
        l.output_knob,
        l.toggles[0],
        l.toggles[1],
        l.view_toggles[0],
        l.view_toggles[1],
    ];
    for (i, a) in solids.iter().enumerate() {
        for b in solids.iter().skip(i + 1) {
            assert!(!overlaps(*a, *b), "widgets overlap: {a:?} and {b:?}");
        }
    }
    assert!(l.display.contains_rect(l.plot));
    assert!(l.display.contains_rect(l.in_meter));
    assert!(l.display.contains_rect(l.gr_meter));
    assert!(l.display.contains_rect(l.out_meter));
    assert!(l.display_bar.contains_rect(l.view_toggles[0]));
    assert!(l.display_bar.contains_rect(l.view_toggles[1]));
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

fn click(ctx: &egui::Context, host: &mut dyn UiHost, pos: Pos2, t0: f64) {
    frame_with(ctx, host, t0, vec![egui::Event::PointerMoved(pos)])
        .drop_without_applying_deltas();
    frame_with(ctx, host, t0 + 0.02, press(pos, Modifiers::default()))
        .drop_without_applying_deltas();
    frame_with(ctx, host, t0 + 0.04, release(pos, Modifiers::default()))
        .drop_without_applying_deltas();
    frame_with(ctx, host, t0 + 0.06, vec![]).drop_without_applying_deltas();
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
fn dragging_the_stage_and_output_knobs_changes_values() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let start = l.stage_knob_centers[0];
    let before = host.normalized(ParamId::S1Thresh);
    drag(
        &ctx,
        &mut host,
        start,
        start - vec2(0.0, 30.0),
        Modifiers::default(),
        0.0,
    );
    let after = host.normalized(ParamId::S1Thresh);
    assert!(
        after > before + 0.1,
        "dragging Stage 1 knob up moved {before} -> {after}"
    );

    let s2_start = l.stage_knob_centers[1];
    let s2_before = host.normalized(ParamId::S2Thresh);
    drag(
        &ctx,
        &mut host,
        s2_start,
        s2_start - vec2(0.0, 30.0),
        Modifiers::default(),
        0.5,
    );
    let s2_after = host.normalized(ParamId::S2Thresh);
    assert!(
        s2_after > s2_before + 0.1,
        "dragging Stage 2 knob up moved {s2_before} -> {s2_after}"
    );

    let out_start = l.output_knob_center;
    let out_before = host.normalized(ParamId::OutGain);
    drag(
        &ctx,
        &mut host,
        out_start,
        out_start + vec2(0.0, 30.0),
        Modifiers::default(),
        1.0,
    );
    let out_after = host.normalized(ParamId::OutGain);
    assert!(
        out_after < out_before - 0.1,
        "dragging OutGain knob down moved {out_before} -> {out_after}"
    );
}

#[test]
fn shift_drag_fine_adjustment_and_double_click_reset() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let start = l.stage_knob_centers[0]; // S1Thresh
    let end = start - vec2(0.0, 40.0);

    let before = host.normalized(ParamId::S1Thresh);
    drag(&ctx, &mut host, start, end, Modifiers::default(), 0.0);
    let normal_delta = (host.normalized(ParamId::S1Thresh) - before).abs();
    assert!(
        normal_delta > 0.15,
        "normal knob drag delta too small: {normal_delta}"
    );

    let mid = host.normalized(ParamId::S1Thresh);
    drag(&ctx, &mut host, start, end, Modifiers::SHIFT, 1.0);
    let shift_delta = (host.normalized(ParamId::S1Thresh) - mid).abs();
    assert!(
        shift_delta > 0.0 && shift_delta < normal_delta * 0.5,
        "shift drag {shift_delta} should be smaller than normal {normal_delta}"
    );

    let default_norm = PreviewHost::default().normalized(ParamId::S1Thresh);
    assert!((host.normalized(ParamId::S1Thresh) - default_norm).abs() > 0.05);
    frame_with(&ctx, &mut host, 2.00, vec![egui::Event::PointerMoved(start)])
        .drop_without_applying_deltas();
    frame_with(&ctx, &mut host, 2.02, press(start, Modifiers::default()))
        .drop_without_applying_deltas();
    frame_with(&ctx, &mut host, 2.04, release(start, Modifiers::default()))
        .drop_without_applying_deltas();
    frame_with(&ctx, &mut host, 2.08, press(start, Modifiers::default()))
        .drop_without_applying_deltas();
    frame_with(&ctx, &mut host, 2.10, release(start, Modifiers::default()))
        .drop_without_applying_deltas();
    frame_with(&ctx, &mut host, 2.12, vec![]).drop_without_applying_deltas();

    assert!(
        (host.normalized(ParamId::S1Thresh) - default_norm).abs() < 1e-4,
        "double-click did not reset S1Thresh"
    );
}

#[test]
fn hover_and_arrow_keys_step_value() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let pos = l.stage_knob_centers[0];
    let initial = host.normalized(ParamId::S1Thresh);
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
    let after_up = host.normalized(ParamId::S1Thresh);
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
    let after_down = host.normalized(ParamId::S1Thresh);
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
    output.drop_without_applying_deltas();
    assert!(
        texts.iter().any(|t| t == "HPF 145 Hz"),
        "expected dynamic HPF 145 Hz, got {texts:?}"
    );
    assert!(!texts.iter().any(|t| t == "HPF 90 Hz"));
}

#[test]
fn buttons_toggle_link_and_hpf() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    assert!(host.on(ParamId::Link));
    click(&ctx, &mut host, l.toggles[0].center(), 0.0);
    assert!(!host.on(ParamId::Link), "LINK toggle did not go off");
    click(&ctx, &mut host, l.toggles[0].center(), 0.1);
    assert!(host.on(ParamId::Link), "LINK toggle did not go on");

    assert!(host.on(ParamId::HpfOn));
    click(&ctx, &mut host, l.toggles[1].center(), 0.2);
    assert!(!host.on(ParamId::HpfOn), "HPF toggle did not go off");
}

#[test]
fn clicking_view_toggle_switches_to_activity_history() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    click(&ctx, &mut host, l.view_toggles[1].center(), 0.0);
    let output = frame_with(&ctx, &mut host, 0.1, vec![]);
    let mut texts = Vec::new();
    for clipped in &output.shapes {
        collect_texts(&clipped.shape, &mut texts);
    }
    output.drop_without_applying_deltas();
    assert!(
        texts.iter().any(|t| t.contains("ACTIVITY")),
        "expected activity history view label, got {texts:?}"
    );
}

#[test]
fn dragging_a_curve_handle_moves_the_threshold_on_warped_scale() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let s1t = -40.0;
    let from = curve_pos(l.plot, s1t, s1t);
    let to = curve_pos(l.plot, -24.0, -24.0);

    drag(&ctx, &mut host, from, to, Modifiers::default(), 0.0);
    let expected = (-24.0 - MIN_IN_DB) / (-MIN_IN_DB);
    let got = host.normalized(ParamId::S1Thresh);
    assert!(
        (got - expected).abs() < 0.05,
        "dragging the warped threshold handle produced {got}, expected about {expected}"
    );
}

#[test]
fn dragging_a_meter_threshold_triangle_moves_threshold() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let s1_y = meter_y(l.in_meter, -40.0, MIN_IN_DB, 0.0);
    let from = pos2(l.in_meter.right() + 6.0, s1_y);
    let to_y = meter_y(l.in_meter, -24.0, MIN_IN_DB, 0.0);
    let to = pos2(l.in_meter.right() + 6.0, to_y);

    drag(&ctx, &mut host, from, to, Modifiers::default(), 0.0);
    let expected = (-24.0 - MIN_IN_DB) / (-MIN_IN_DB);
    let got = host.normalized(ParamId::S1Thresh);
    assert!(
        (got - expected).abs() < 0.06,
        "dragging meter threshold triangle produced {got}, expected about {expected}"
    );
}
