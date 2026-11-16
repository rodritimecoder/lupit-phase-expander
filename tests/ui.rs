//! Geometry and interaction checks for the editor.
//!
//! These run headless: `egui::Context::run` with a synthetic pointer, no window, no GPU. They
//! fail if a control moves off the canvas, overlaps another, or stops responding to a click.

use egui::{pos2, vec2, Modifiers, Pos2, Rect, Shape};
use lupit_phase_expander::editor::{
    draw, hero_ladder, layout, strip_ladder, MeterPair, ParamId, PreviewHost, UiHost, HEIGHT, WIDTH,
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
    let inner = l.window.shrink(tokens::B_2);

    for (name, rect) in [
        ("hero 1", l.hero[0]),
        ("hero 2", l.hero[1]),
        ("gr 1", l.gr[0]),
        ("gr 2", l.gr[1]),
        ("flow", l.flow),
        ("strip 1", l.strips[0]),
        ("strip 2", l.strips[1]),
        ("strip 3", l.strips[2]),
        ("rule", l.rule),
        ("chip 1", l.slots[0]),
        ("chip 2", l.slots[1]),
    ] {
        assert!(
            inner.contains_rect(rect),
            "{name} escapes the window: {rect:?} vs {inner:?}"
        );
        assert!(
            rect.width() > 0.0 && rect.height() > 0.0,
            "{name} has no area"
        );
    }

    let solids = [l.hero[0], l.hero[1], l.gr[0], l.gr[1], l.flow];
    for (i, a) in solids.iter().enumerate() {
        for b in solids.iter().skip(i + 1) {
            assert!(!overlaps(*a, *b), "widgets overlap: {a:?} and {b:?}");
        }
        for strip in l.strips {
            assert!(!overlaps(*a, strip), "strip overlaps {a:?}");
        }
    }

    let mut previous = l.strips[0];
    for strip in l.strips.iter().skip(1) {
        assert!(strip.top() > previous.bottom(), "strips are not stacked");
        previous = *strip;
    }

    assert!(
        l.rule.top() > previous.bottom(),
        "footer collides with strips"
    );
    assert!(l.titlebar.bottom() <= inner.top() + 26.0 + 0.5);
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
fn dragging_the_floor_ladder_sets_the_value() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let ladder = hero_ladder(l.hero[0]);
    // 25% up from the bottom of the ladder.
    let pos = pos2(ladder.center().x, ladder.bottom() - ladder.height() * 0.25);

    click(&ctx, &mut host, pos);

    let value = host.normalized(ParamId::S1Floor);
    assert!(
        (value - 0.25).abs() < 0.08,
        "clicking a quarter up the ladder produced {value}"
    );

    // And the default is recoverable.
    host.reset(ParamId::S1Floor);
    assert!((host.normalized(ParamId::S1Floor) - 0.703).abs() < 0.01);
}

#[test]
fn clicking_a_strip_ladder_sets_the_threshold() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let ladder = strip_ladder(l.strips[0]);
    let pos = pos2(ladder.left() + ladder.width() * 0.75, ladder.center().y);

    click(&ctx, &mut host, pos);

    let value = host.normalized(ParamId::S1Thresh);
    assert!(
        (value - 0.75).abs() < 0.06,
        "clicking three quarters along the strip produced {value}"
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

    // Click inside the "STAGE 1 FLOOR" label area and readout area (outside the ladder hitbox).
    click(
        &ctx,
        &mut host,
        pos2(l.hero[0].left() + 24.0, l.hero[0].top() + 14.0),
    );
    click(
        &ctx,
        &mut host,
        pos2(l.hero[0].left() + 30.0, l.hero[0].bottom() - 20.0),
    );
    assert!(
        (host.normalized(ParamId::S1Floor) - floor_before).abs() < 1e-6,
        "clicking hero label/readout changed S1Floor from {floor_before} to {}",
        host.normalized(ParamId::S1Floor)
    );

    // Click inside the "THRESH 1" label area and right-side value readout.
    click(
        &ctx,
        &mut host,
        pos2(l.strips[0].left() + 24.0, l.strips[0].center().y),
    );
    click(
        &ctx,
        &mut host,
        pos2(l.strips[0].right() - 20.0, l.strips[0].center().y),
    );
    assert!(
        (host.normalized(ParamId::S1Thresh) - thresh_before).abs() < 1e-6,
        "clicking strip label/readout changed S1Thresh from {thresh_before} to {}",
        host.normalized(ParamId::S1Thresh)
    );
}

#[test]
fn shift_drag_fine_adjustment_and_double_click_reset() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let ladder = hero_ladder(l.hero[0]);
    let start = ladder.center();
    let end = start - vec2(0.0, 40.0);

    // Normal drag from midpoint (0.5) up 40px.
    drag(&ctx, &mut host, start, end, Modifiers::default(), 0.0);
    let normal_delta = (host.normalized(ParamId::S1Floor) - 0.5).abs();
    assert!(
        normal_delta > 0.15,
        "normal drag delta too small: {normal_delta}"
    );

    // Reset to midpoint, then Shift+drag the same 40px.
    click(&ctx, &mut host, start);
    let mid = host.normalized(ParamId::S1Floor);
    drag(&ctx, &mut host, start, end, Modifiers::SHIFT, 1.0);
    let shift_delta = (host.normalized(ParamId::S1Floor) - mid).abs();
    assert!(
        shift_delta > 0.0 && shift_delta < normal_delta * 0.5,
        "expected shift+drag delta ({shift_delta}) to be positive and < half normal delta ({normal_delta})"
    );

    // Horizontal Shift+drag on a strip should also fine-adjust.
    let s_ladder = strip_ladder(l.strips[0]);
    let s_start = s_ladder.center();
    let s_end = s_start + vec2(40.0, 0.0);
    drag(&ctx, &mut host, s_start, s_end, Modifiers::default(), 2.0);
    let strip_normal = (host.normalized(ParamId::S1Thresh) - 0.5).abs();
    click(&ctx, &mut host, s_start);
    let strip_mid = host.normalized(ParamId::S1Thresh);
    drag(&ctx, &mut host, s_start, s_end, Modifiers::SHIFT, 3.0);
    let strip_shift = (host.normalized(ParamId::S1Thresh) - strip_mid).abs();
    assert!(
        strip_shift > 0.0 && strip_shift < strip_normal,
        "expected horizontal shift+drag ({strip_shift}) < normal drag ({strip_normal})"
    );

    // Double-click on the hero ladder resets S1Floor to default.
    let default_norm = PreviewHost::default().normalized(ParamId::S1Floor);
    assert!((host.normalized(ParamId::S1Floor) - default_norm).abs() > 0.05);
    frame_with(
        &ctx,
        &mut host,
        4.00,
        vec![egui::Event::PointerMoved(start)],
    )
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
        "double-click did not reset S1Floor (got {}, expected {default_norm})",
        host.normalized(ParamId::S1Floor)
    );
}

#[test]
fn hover_and_arrow_keys_step_value() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let ladder = hero_ladder(l.hero[0]);
    let pos = ladder.center();
    let initial = host.normalized(ParamId::S1Floor);

    // Hover over the ladder.
    frame(&ctx, &mut host, vec![egui::Event::PointerMoved(pos)]);

    // ArrowUp steps up.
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
        "ArrowUp stepped to {after_up}, expected {}",
        initial + 0.05
    );

    // ArrowDown steps back down.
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
    assert!(
        (after_down - initial).abs() < 1e-4,
        "ArrowDown stepped to {after_down}, expected {initial}"
    );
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
fn dynamic_hpf_chip_reflects_host_hpf_hz() {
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
        texts.iter().any(|t| t == "HPF 145"),
        "expected dynamic HPF 145 chip text, got {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t == "HPF 90"),
        "hardcoded HPF 90 should not appear when hpf_hz() is 145"
    );
}

#[test]
fn the_footer_chips_toggle() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    assert!(host.on(ParamId::Link));

    click(&ctx, &mut host, l.slots[0].center());
    assert!(!host.on(ParamId::Link), "LINK chip did not toggle off");

    click(&ctx, &mut host, l.slots[0].center());
    assert!(host.on(ParamId::Link), "LINK chip did not toggle on");
}
