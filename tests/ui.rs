//! Geometry and interaction checks for the editor.
//!
//! These run headless: `egui::Context::run` with a synthetic pointer, no window, no GPU. They
//! fail if a control moves off the canvas, overlaps another, or stops responding to a click.

use egui::{pos2, vec2, Pos2, Rect};
use lupit_phase_expander::editor::{
    draw, layout, MeterPair, ParamId, PreviewHost, UiHost, HEIGHT, WIDTH,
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

fn frame(ctx: &egui::Context, host: &mut PreviewHost, events: Vec<egui::Event>) {
    let mut input = egui::RawInput {
        screen_rect: Some(canvas()),
        events,
        ..Default::default()
    };
    input.time = Some(0.0);
    ctx.run_ui(input, |ui| draw(ui, host, MeterPair::default()))
        .drop_without_applying_deltas();
}

fn press(pos: Pos2) -> Vec<egui::Event> {
    vec![egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    }]
}

fn release(pos: Pos2) -> Vec<egui::Event> {
    vec![egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    }]
}

fn click(ctx: &egui::Context, host: &mut PreviewHost, pos: Pos2) {
    frame(ctx, host, vec![egui::Event::PointerMoved(pos)]);
    frame(ctx, host, press(pos));
    frame(ctx, host, release(pos));
    frame(ctx, host, vec![]);
}

#[test]
fn dragging_the_floor_ladder_sets_the_value() {
    let ctx = egui::Context::default();
    tokens::install_fonts(&ctx);
    let mut host = PreviewHost::default();

    let l = layout(canvas());
    let ladder = l.hero[0];
    // 25% up from the bottom of the card.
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
    let strip = l.strips[0];
    let pos = pos2(
        strip.left() + 132.0 + (strip.width() - 132.0 - 74.0) * 0.75,
        strip.center().y,
    );

    click(&ctx, &mut host, pos);

    let value = host.normalized(ParamId::S1Thresh);
    assert!(
        (value - 0.75).abs() < 0.06,
        "clicking three quarters along the strip produced {value}"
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
