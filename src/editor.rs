//! Studio-dark editor with an Ableton-inspired layout:
//! two big stage noise-floor knobs flanking a recessed display with vertical IN/GR/OUT meters,
//! a log-warped transfer curve, and a toggleable scrolling activity history view.

use crate::dsp::stage_gr_db;
use crate::params::LupitParams;
use crate::tokens;
use egui::{
    pos2, vec2, Align2, Color32, CursorIcon, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2,
};
use nice_plug::context::gui::{GuiContext, ParamSetter};
use nice_plug::prelude::*;
use nice_plug_egui::{Frame, NiceEguiApp};
use std::collections::VecDeque;
use std::f32::consts::{FRAC_PI_4, PI};
use std::sync::Arc;
use std::time::Duration;

pub const WIDTH: f32 = 716.0;
pub const HEIGHT: f32 = 340.0;

/// Minimum dB shown on the IN/OUT meters and transfer curve X axis.
pub const MIN_IN_DB: f32 = -72.0;
/// Minimum dB shown on the transfer curve Y axis.
pub const MIN_OUT_DB: f32 = -96.0;
/// Full-scale depth of the top-down GR meter.
const GR_METER_RANGE_DB: f32 = 60.0;

/// Exponent for the log-warped dB plot scale. Values < 1.0 give extra horizontal/vertical room
/// to the expander's working range while visibly spacing the dB grid like Live.
const PLOT_WARP: f32 = 0.65;
const HISTORY_LEN: usize = 128;

// ── view mode ─────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ViewMode {
    #[default]
    Curve,
    Activity,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HistorySample {
    pub in_db: f32,
    pub out_db: f32,
    pub gr_db: f32,
}

// ── parameters the face exposes ───────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ParamId {
    S1Thresh,
    S2Thresh,
    OutGain,
    Link,
    HpfOn,
}

#[allow(dead_code)] // the mock/preview surface
impl ParamId {
    pub const COUNT: usize = 5;
    pub const ALL: [ParamId; Self::COUNT] = [
        ParamId::S1Thresh,
        ParamId::S2Thresh,
        ParamId::OutGain,
        ParamId::Link,
        ParamId::HpfOn,
    ];

    pub fn range(self) -> (f32, f32) {
        match self {
            ParamId::S1Thresh => (MIN_IN_DB, 0.0),
            ParamId::S2Thresh => (MIN_IN_DB, 0.0),
            ParamId::OutGain => (-12.0, 12.0),
            ParamId::Link | ParamId::HpfOn => (0.0, 1.0),
        }
    }

    pub fn default_plain(self) -> f32 {
        match self {
            ParamId::S1Thresh => -40.0,
            ParamId::S2Thresh => -50.0,
            ParamId::OutGain => 0.0,
            ParamId::Link | ParamId::HpfOn => 1.0,
        }
    }

    fn is_bool(self) -> bool {
        matches!(self, ParamId::Link | ParamId::HpfOn)
    }

    fn default_norm(self) -> f32 {
        let (min, max) = self.range();
        if self.is_bool() {
            self.default_plain()
        } else {
            ((self.default_plain() - min) / (max - min)).clamp(0.0, 1.0)
        }
    }

    pub fn plain(self, normalized: f32) -> f32 {
        let (min, max) = self.range();
        min + normalized.clamp(0.0, 1.0) * (max - min)
    }

    pub fn format(self, plain: f32) -> String {
        match self {
            ParamId::Link | ParamId::HpfOn => String::new(),
            _ => format!("{plain:+.1} dB"),
        }
    }
}

/// What the editor needs from the host.
pub trait UiHost {
    fn norm(&self, id: ParamId) -> f32;
    fn text(&self, id: ParamId) -> String;
    fn on(&self, id: ParamId) -> bool;
    fn set_norm(&mut self, id: ParamId, normalized: f32);
    fn reset(&mut self, id: ParamId);
    fn toggle(&mut self, id: ParamId);
    fn begin(&mut self, _id: ParamId) {}
    fn end(&mut self, _id: ParamId) {}
    fn hpf_hz(&self) -> f32 {
        90.0
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MeterPair {
    pub gr1_db: f32,
    pub gr2_db: f32,
    pub in_db: f32,
}

// ── geometry ──────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct Layout {
    pub canvas: Rect,
    pub window: Rect,
    pub header: Rect,
    pub display: Rect,
    pub display_bar: Rect,
    pub plot: Rect,
    pub in_meter: Rect,
    pub gr_meter: Rect,
    pub out_meter: Rect,
    /// Two primary noise-floor rotary knob hit rects: `[S1Thresh, S2Thresh]`.
    pub stage_knobs: [Rect; 2],
    pub stage_knob_centers: [Pos2; 2],
    pub output_knob: Rect,
    pub output_knob_center: Pos2,
    /// Flat mode toggle buttons on the right rail: `[Link, HpfOn]`.
    pub toggles: [Rect; 2],
    /// View mode toggle buttons in the display bottom bar: `[Curve, Activity]`.
    pub view_toggles: [Rect; 2],
}

pub fn layout(canvas: Rect) -> Layout {
    let o = canvas.min;
    let r = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(o + vec2(x, y), vec2(w, h));

    let window = r(8.0, 8.0, WIDTH - 16.0, HEIGHT - 16.0);
    let header = r(8.0, 8.0, WIDTH - 16.0, 32.0);

    // Center recessed dark display (Ableton-style frame with bottom toolbar)
    let display = r(168.0, 48.0, 424.0, 272.0);
    let display_bar = r(168.0, 286.0, 424.0, 34.0);

    // Inside the display: IN/Thresh meter | Hero Graph | GR (top-down) | OUT meter
    let meter_top = 74.0;
    let meter_h = 190.0;
    let in_meter = r(184.0, meter_top, 18.0, meter_h);
    let plot = r(226.0, meter_top, 274.0, meter_h);
    let gr_meter = r(516.0, meter_top, 16.0, meter_h);
    let out_meter = r(552.0, meter_top, 18.0, meter_h);

    // Left rail: 2 stacked generous rotary knobs (Stage 1 Noise Floor, Stage 2 Fine Cleanup)
    let stage_knob_centers = [o + vec2(88.0, 120.0), o + vec2(88.0, 238.0)];
    let stage_knobs = stage_knob_centers.map(|c| Rect::from_center_size(c, Vec2::splat(54.0)));

    // Right rail: LINK + HPF flat toggles at top, OUT TRIM rotary knob below
    let toggles = [r(606.0, 62.0, 90.0, 28.0), r(606.0, 100.0, 90.0, 28.0)];
    let output_knob_center = o + vec2(651.0, 224.0);
    let output_knob = Rect::from_center_size(output_knob_center, Vec2::splat(54.0));

    // View toggles inside display bottom bar
    let view_toggles = [r(178.0, 292.0, 28.0, 22.0), r(210.0, 292.0, 28.0, 22.0)];

    Layout {
        canvas,
        window,
        header,
        display,
        display_bar,
        plot,
        in_meter,
        gr_meter,
        out_meter,
        stage_knobs,
        stage_knob_centers,
        output_knob,
        output_knob_center,
        toggles,
        view_toggles,
    }
}

// ── curve maths (log-warped dB) ───────────────────────────────────────────────────────

/// Gain reduction in dB of each Lupit stage for a given input level in dBFS.
pub fn combined_gain_db(s1_db: f32, s2_db: f32, input_db: f32) -> (f32, f32) {
    let g1 = stage_gr_db(s1_db, input_db);
    let out1 = input_db + g1;
    let g2 = stage_gr_db(s2_db, out1);
    (g1, g2)
}

fn warp(t: f32) -> f32 {
    t.clamp(0.0, 1.0).powf(PLOT_WARP)
}

fn unwarp(w: f32) -> f32 {
    w.clamp(0.0, 1.0).powf(1.0 / PLOT_WARP)
}

pub fn plot_x(plot: Rect, input_db: f32) -> f32 {
    let u = (input_db - MIN_IN_DB) / (-MIN_IN_DB);
    plot.left() + warp(u) * plot.width()
}

pub fn plot_x_to_norm(plot: Rect, x: f32) -> f32 {
    let w = (x - plot.left()) / plot.width().max(1.0);
    unwarp(w)
}

pub fn plot_y(plot: Rect, output_db: f32) -> f32 {
    let v = (output_db - MIN_OUT_DB) / (-MIN_OUT_DB);
    plot.bottom() - warp(v) * plot.height()
}

pub fn meter_y(meter: Rect, db: f32, min_db: f32, max_db: f32) -> f32 {
    let t = ((db - min_db) / (max_db - min_db)).clamp(0.0, 1.0);
    meter.bottom() - t * meter.height()
}

pub fn curve_pos(plot: Rect, input_db: f32, output_db: f32) -> Pos2 {
    pos2(plot_x(plot, input_db), plot_y(plot, output_db))
}

fn host_stage_params(host: &dyn UiHost) -> (f32, f32) {
    (
        ParamId::S1Thresh.plain(host.norm(ParamId::S1Thresh)),
        ParamId::S2Thresh.plain(host.norm(ParamId::S2Thresh)),
    )
}

// ── interaction ───────────────────────────────────────────────────────────────────────

enum Edit {
    None,
    Value(f32),
    Reset,
}

#[derive(Clone, Copy)]
enum DragMode {
    /// Relative vertical drag (best for rotary knobs).
    Rotary,
    /// Absolute vertical position on `scale` (best for meter threshold triangles).
    VerticalMeter,
    /// Absolute horizontal position mapped through `plot_x_to_norm` (for curve handles).
    WarpedCurveX,
}

fn read_edit(ui: &Ui, resp: &Response, current: f32, scale: Rect, mode: DragMode) -> Edit {
    let shift = ui.input(|i| i.modifiers.shift);
    let command = ui.input(|i| i.modifiers.command);

    if resp.double_clicked() || (resp.clicked() && command) {
        return Edit::Reset;
    }

    if resp.hovered() {
        let step = if shift { 0.01 } else { 0.05 };
        let mut delta = 0.0;
        ui.input(|i| {
            if i.key_pressed(egui::Key::ArrowUp) || i.key_pressed(egui::Key::ArrowRight) {
                delta += step;
            }
            if i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowLeft) {
                delta -= step;
            }
        });
        if delta != 0.0 {
            return Edit::Value((current + delta).clamp(0.0, 1.0));
        }
    }

    match mode {
        DragMode::Rotary => {
            if resp.dragged() {
                let speed = if shift { 0.0018 } else { 0.0055 };
                let delta = -resp.drag_delta().y * speed;
                if delta != 0.0 {
                    return Edit::Value((current + delta).clamp(0.0, 1.0));
                }
            }
        }
        DragMode::VerticalMeter => {
            if let Some(pos) = resp.interact_pointer_pos() {
                if shift {
                    if resp.dragged() {
                        return Edit::Value((current - resp.drag_delta().y * 0.0015).clamp(0.0, 1.0));
                    }
                    return Edit::None;
                }
                if resp.drag_stopped() {
                    return Edit::None;
                }
                let t = (pos.y - scale.top()) / scale.height().max(1.0);
                return Edit::Value((1.0 - t).clamp(0.0, 1.0));
            }
        }
        DragMode::WarpedCurveX => {
            if let Some(pos) = resp.interact_pointer_pos() {
                if shift {
                    if resp.dragged() {
                        return Edit::Value((current + resp.drag_delta().x * 0.0015).clamp(0.0, 1.0));
                    }
                    return Edit::None;
                }
                if resp.drag_stopped() {
                    return Edit::None;
                }
                return Edit::Value(plot_x_to_norm(scale, pos.x));
            }
        }
    }

    Edit::None
}

fn apply(
    ui: &Ui,
    resp: &Response,
    host: &mut dyn UiHost,
    id: ParamId,
    scale: Rect,
    mode: DragMode,
) {
    let gesture = ui.scope_id().with(("gesture", id as usize));
    let down = resp.is_pointer_button_down_on();
    let was = ui.memory(|m| m.data.get_temp::<bool>(gesture).unwrap_or(false));

    if down && !was {
        host.begin(id);
        ui.memory_mut(|m| m.data.insert_temp(gesture, true));
    }
    if !down && was {
        host.end(id);
        ui.memory_mut(|m| m.data.insert_temp(gesture, false));
    }

    match read_edit(ui, resp, host.norm(id), scale, mode) {
        Edit::Value(v) => host.set_norm(id, v),
        Edit::Reset => host.reset(id),
        Edit::None => {}
    }

    if resp.hovered() {
        ui.ctx().set_cursor_icon(match mode {
            DragMode::Rotary | DragMode::VerticalMeter => CursorIcon::ResizeVertical,
            DragMode::WarpedCurveX => CursorIcon::ResizeHorizontal,
        });
    }
}

fn view_mode_key(ui: &Ui) -> egui::Id {
    ui.scope_id().with("view_mode")
}

pub fn get_view_mode(ui: &Ui) -> ViewMode {
    ui.memory(|m| m.data.get_temp::<ViewMode>(view_mode_key(ui)).unwrap_or_default())
}

pub fn set_view_mode(ui: &Ui, mode: ViewMode) {
    ui.memory_mut(|m| m.data.insert_temp(view_mode_key(ui), mode));
}

// ── painting ──────────────────────────────────────────────────────────────────────────

pub fn draw(ui: &mut Ui, host: &mut dyn UiHost, meters: MeterPair) {
    draw_with_history(ui, host, meters, &[]);
}

pub fn draw_with_history(
    ui: &mut Ui,
    host: &mut dyn UiHost,
    meters: MeterPair,
    history: &[HistorySample],
) {
    let canvas = ui.max_rect();
    let l = layout(canvas);
    let o = canvas.min;
    let painter = ui.painter().clone();

    painter.rect_filled(canvas, 0.0, tokens::CANVAS);

    // Outer device bezel + subtle drop shadow
    painter.rect_filled(
        l.window.translate(vec2(0.0, 5.0)),
        tokens::R_WIN,
        Color32::from_black_alpha(130),
    );
    painter.rect_filled(l.window, tokens::R_WIN, tokens::INK_900);

    // Header bar (Ableton-style device strip)
    painter.rect_filled(
        l.header,
        egui::CornerRadius {
            nw: tokens::R_WIN as u8,
            ne: tokens::R_WIN as u8,
            sw: 0,
            se: 0,
        },
        tokens::INK_800,
    );
    painter.rect_stroke(
        l.window,
        tokens::R_WIN,
        Stroke::new(1.0, tokens::RULE),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [l.header.left_bottom(), l.header.right_bottom()],
        Stroke::new(1.0, tokens::RULE),
    );

    let text = |pos: Pos2, anchor: Align2, s: &str, font: egui::FontId, color: Color32| {
        painter.text(pos, anchor, s, font, color);
    };

    // ── header ────────────────────────────────────────────────────────────────────────
    painter.circle_filled(o + vec2(24.0, 24.0), 5.5, tokens::AMBER);
    phase_mark(&painter, o + vec2(43.0, 24.0), 5.5);
    text(
        o + vec2(57.0, 24.0),
        Align2::LEFT_CENTER,
        "LUPIT",
        tokens::bold(12.5),
        tokens::TEXT,
    );
    text(
        o + vec2(107.0, 24.0),
        Align2::LEFT_CENTER,
        "PHASE EXPANDER",
        tokens::sans(9.5),
        tokens::DIM,
    );
    painter.circle_filled(o + vec2(624.0, 24.0), 2.6, tokens::GREEN);
    text(
        o + vec2(632.0, 24.0),
        Align2::LEFT_CENTER,
        "ZERO LAT",
        tokens::mono(8.5),
        tokens::DIM,
    );
    power_icon(&painter, o + vec2(692.0, 24.0), 8.0);

    // ── left rail: 2 generous stacked noise-floor knobs ───────────────────────────────
    let stage_specs = [
        (0, ParamId::S1Thresh, "STAGE 1", "NOISE FLOOR", tokens::BLUE),
        (1, ParamId::S2Thresh, "STAGE 2", "FINE CLEANUP", tokens::AMBER),
    ];
    for (idx, id, title, subtitle, accent) in stage_specs {
        let center = l.stage_knob_centers[idx];
        painter.circle_filled(center - vec2(32.0, 36.0), 2.6, accent);
        draw_rotary_knob(
            ui,
            host,
            &painter,
            l.stage_knobs[idx],
            center,
            23.0,
            id,
            title,
            accent,
            false,
        );
        text(
            center + vec2(0.0, 48.0),
            Align2::CENTER_CENTER,
            subtitle,
            tokens::mono(7.5),
            tokens::MUTED,
        );
    }
    painter.line_segment(
        [o + vec2(30.0, 184.0), o + vec2(146.0, 184.0)],
        Stroke::new(1.0, tokens::INK_700),
    );
    text(
        o + vec2(88.0, 310.0),
        Align2::CENTER_CENTER,
        "ENV 0.5/50ms · Ø INV",
        tokens::mono(7.5),
        tokens::MUTED,
    );

    // ── center recessed display ───────────────────────────────────────────────────────
    painter.rect_filled(l.display, tokens::R_SM, tokens::INK_950);
    painter.rect_stroke(
        l.display,
        tokens::R_SM,
        Stroke::new(1.0, tokens::RULE),
        StrokeKind::Inside,
    );
    painter.rect_filled(
        l.display_bar,
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: tokens::R_SM as u8,
            se: tokens::R_SM as u8,
        },
        Color32::from_rgb(0x10, 0x14, 0x1b),
    );
    painter.line_segment(
        [l.display_bar.left_top(), l.display_bar.right_top()],
        Stroke::new(1.0, tokens::RULE),
    );

    // Meter headers
    text(
        pos2(l.in_meter.center().x, l.in_meter.top() - 11.0),
        Align2::CENTER_CENTER,
        "IN",
        tokens::sans(9.0),
        tokens::TEXT_2,
    );
    text(
        pos2(l.gr_meter.center().x, l.gr_meter.top() - 11.0),
        Align2::CENTER_CENTER,
        "GR",
        tokens::sans(9.0),
        tokens::TEXT_2,
    );
    text(
        pos2(l.out_meter.center().x, l.out_meter.top() - 11.0),
        Align2::CENTER_CENTER,
        "OUT",
        tokens::sans(9.0),
        tokens::TEXT_2,
    );

    let (s1t, s2t) = host_stage_params(host);
    let out_gain = ParamId::OutGain.plain(host.norm(ParamId::OutGain));
    let total_gr = (meters.gr1_db + meters.gr2_db).max(-120.0);
    let out_db = meters.in_db + total_gr + out_gain;

    // ── IN meter + draggable noise-floor triangles ────────────────────────────────────
    draw_level_meter(&painter, l.in_meter, meters.in_db, MIN_IN_DB, 0.0);
    for (id, thresh, color, offset_id) in [
        (ParamId::S1Thresh, s1t, tokens::BLUE, 100usize),
        (ParamId::S2Thresh, s2t, tokens::AMBER, 101usize),
    ] {
        let ty = meter_y(l.in_meter, thresh, MIN_IN_DB, 0.0);
        let tip = pos2(l.in_meter.right() + 2.0, ty);
        let tri_hit = Rect::from_center_size(tip + vec2(5.0, 0.0), vec2(16.0, 14.0));
        let resp = ui.interact(
            tri_hit,
            ui.scope_id().with(("thresh_tri", offset_id)),
            Sense::click_and_drag(),
        );
        apply(ui, &resp, host, id, l.in_meter, DragMode::VerticalMeter);
        let fill = if resp.hovered() || resp.dragged() {
            tokens::TEXT
        } else {
            color
        };
        painter.add(Shape::convex_polygon(
            vec![tip, tip + vec2(8.0, -4.5), tip + vec2(8.0, 4.5)],
            fill,
            Stroke::NONE,
        ));
    }

    // ── GR meter (top-down, Ableton orange/amber) ─────────────────────────────────────
    draw_gr_meter(&painter, l.gr_meter, meters.gr1_db, meters.gr2_db);

    // ── OUT meter ─────────────────────────────────────────────────────────────────────
    draw_level_meter(&painter, l.out_meter, out_db, MIN_IN_DB, 0.0);

    // ── hero plot (Curve or Activity History) ─────────────────────────────────────────
    let mode = get_view_mode(ui);
    match mode {
        ViewMode::Curve => {
            draw_transfer_curve(ui, host, &painter, l.plot, meters, s1t, s2t);
        }
        ViewMode::Activity => {
            draw_activity_history(&painter, l.plot, meters, history, s1t, s2t, out_gain);
        }
    }

    // ── display bottom toolbar: view toggles + live readouts ──────────────────────────
    for (i, (target_mode, label)) in [
        (ViewMode::Curve, "CURVE"),
        (ViewMode::Activity, "HISTORY"),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = l.view_toggles[i];
        let active = mode == target_mode;
        let resp = ui.interact(
            rect,
            ui.scope_id().with(("view_toggle", i)),
            Sense::click(),
        );
        if resp.clicked() {
            set_view_mode(ui, target_mode);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if active {
            painter.rect_filled(rect, 3.0, tokens::INK_700);
            painter.rect_stroke(
                rect,
                3.0,
                Stroke::new(1.0, tokens::BLUE_DIM),
                StrokeKind::Inside,
            );
        } else if resp.hovered() {
            painter.rect_filled(rect, 3.0, tokens::INK_800);
        }
        let icon_color = if active { tokens::AMBER } else { tokens::MUTED };
        match target_mode {
            ViewMode::Curve => {
                let c = rect.shrink2(vec2(7.0, 5.0));
                painter.add(Shape::line(
                    vec![
                        c.left_bottom(),
                        pos2(c.center().x - 1.0, c.top() + 3.0),
                        pos2(c.right(), c.top() + 1.0),
                    ],
                    Stroke::new(1.6, icon_color),
                ));
            }
            ViewMode::Activity => {
                let c = rect.shrink2(vec2(6.0, 5.0));
                painter.add(Shape::line(
                    vec![
                        pos2(c.left(), c.center().y + 2.0),
                        pos2(c.left() + 4.0, c.top() + 1.0),
                        pos2(c.center().x, c.bottom() - 2.0),
                        pos2(c.right() - 4.0, c.top() + 2.0),
                        pos2(c.right(), c.center().y + 1.0),
                    ],
                    Stroke::new(1.4, icon_color),
                ));
            }
        }
        resp.on_hover_text(label);
    }

    let bar_y = l.display_bar.center().y;
    painter.line_segment(
        [pos2(246.0 + o.x, bar_y - 8.0), pos2(246.0 + o.x, bar_y + 8.0)],
        Stroke::new(1.0, tokens::RULE),
    );
    text(
        pos2(o.x + 258.0, bar_y),
        Align2::LEFT_CENTER,
        if mode == ViewMode::Curve { "LOG" } else { "ENV" },
        tokens::mono(8.5),
        tokens::BLUE,
    );
    text(
        pos2(o.x + 306.0, bar_y),
        Align2::LEFT_CENTER,
        &format!("IN {:.1}", meters.in_db.clamp(-99.0, 99.0)),
        tokens::mono(9.0),
        tokens::TEXT_2,
    );
    text(
        pos2(o.x + 402.0, bar_y),
        Align2::LEFT_CENTER,
        &format!("GR {:.1}", total_gr.clamp(-99.0, 0.0)),
        tokens::mono(9.0),
        tokens::AMBER,
    );
    text(
        pos2(o.x + 580.0, bar_y),
        Align2::RIGHT_CENTER,
        &format!("OUT {:.1}", out_db.clamp(-99.0, 99.0)),
        tokens::mono(9.0),
        tokens::GREEN,
    );

    // ── right rail: LINK + HPF flat Ableton toggles + OUT TRIM knob ───────────────────
    for (i, (id, label)) in [
        (ParamId::Link, "LINK".to_string()),
        (ParamId::HpfOn, format!("HPF {:.0} Hz", host.hpf_hz())),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = l.toggles[i];
        let resp = ui.interact(
            rect,
            ui.scope_id().with(("toggle", id as usize)),
            Sense::click(),
        );
        if resp.clicked() {
            host.toggle(id);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let on = host.on(id);
        let fill = if on {
            tokens::AMBER
        } else if resp.hovered() {
            tokens::INK_700
        } else {
            tokens::INK_800
        };
        let stroke = if on {
            tokens::AMBER
        } else {
            tokens::INK_500
        };
        painter.rect_filled(rect, 3.0, fill);
        painter.rect_stroke(rect, 3.0, Stroke::new(1.0, stroke), StrokeKind::Inside);
        text(
            rect.center(),
            Align2::CENTER_CENTER,
            &label,
            tokens::bold(9.5),
            if on { tokens::INK_950 } else { tokens::TEXT_2 },
        );
    }

    draw_rotary_knob(
        ui,
        host,
        &painter,
        l.output_knob,
        l.output_knob_center,
        22.0,
        ParamId::OutGain,
        "OUT TRIM",
        tokens::BLUE,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_transfer_curve(
    ui: &mut Ui,
    host: &mut dyn UiHost,
    painter: &egui::Painter,
    plot: Rect,
    meters: MeterPair,
    s1t: f32,
    s2t: f32,
) {
    // Frame
    painter.rect_stroke(
        plot,
        0.0,
        Stroke::new(1.0, tokens::DISPLAY_GRID_MAJ),
        StrokeKind::Inside,
    );

    // Log-warped dB grid
    for db in [-60.0f32, -48.0, -36.0, -24.0, -12.0] {
        let gx = plot_x(plot, db);
        let stroke = Stroke::new(
            1.0,
            if db == -36.0 || db == -24.0 {
                tokens::DISPLAY_GRID_MAJ
            } else {
                tokens::DISPLAY_GRID
            },
        );
        painter.line_segment([pos2(gx, plot.top()), pos2(gx, plot.bottom())], stroke);
    }
    for db in [-72.0f32, -54.0, -36.0, -18.0] {
        let gy = plot_y(plot, db);
        let stroke = Stroke::new(
            1.0,
            if db == -36.0 {
                tokens::DISPLAY_GRID_MAJ
            } else {
                tokens::DISPLAY_GRID
            },
        );
        painter.line_segment([pos2(plot.left(), gy), pos2(plot.right(), gy)], stroke);
    }

    // 1:1 diagonal reference
    let mut ref_pts = Vec::with_capacity(73);
    for k in 0..=72 {
        let db = MIN_IN_DB + k as f32;
        ref_pts.push(curve_pos(plot, db, db));
    }
    painter.add(Shape::line(ref_pts, Stroke::new(1.1, tokens::INK_500)));

    // Subtle vertical noise-floor drop lines for Stage 1 & Stage 2
    for (thresh, color) in [
        (s1t, Color32::from_rgba_unmultiplied(0x63, 0xc7, 0xf5, 70)),
        (s2t, Color32::from_rgba_unmultiplied(0xff, 0xa7, 0x3b, 70)),
    ] {
        let gx = plot_x(plot, thresh);
        let top_y = plot_y(plot, thresh);
        let mut y = top_y;
        while y < plot.bottom() {
            painter.line_segment(
                [pos2(gx, y), pos2(gx, (y + 4.0).min(plot.bottom()))],
                Stroke::new(1.0, color),
            );
            y += 8.0;
        }
    }

    // Individual stage curves + bright combined curve
    let mut s1_pts = Vec::with_capacity(145);
    let mut s2_pts = Vec::with_capacity(145);
    let mut pts = Vec::with_capacity(145);
    for k in 0..=144 {
        let db = MIN_IN_DB + k as f32 * 0.5;
        let (g1, g2) = combined_gain_db(s1t, s2t, db);
        pts.push(curve_pos(plot, db, (db + g1 + g2).max(MIN_OUT_DB)));
        if k % 2 == 0 {
            s1_pts.push(curve_pos(plot, db, (db + g1).max(MIN_OUT_DB)));
            s2_pts.push(curve_pos(plot, db, (db + g2).max(MIN_OUT_DB)));
        }
    }
    painter.add(Shape::line(
        s1_pts,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x63, 0xc7, 0xf5, 55)),
    ));
    painter.add(Shape::line(
        s2_pts,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xff, 0xa7, 0x3b, 55)),
    ));

    // Combined curve (Ableton cyan/blue with soft glow)
    painter.add(Shape::line(
        pts.clone(),
        Stroke::new(5.0, Color32::from_rgba_unmultiplied(0x63, 0xc7, 0xf5, 30)),
    ));
    painter.add(Shape::line(pts, Stroke::new(2.1, tokens::BLUE)));

    // Axis edge labels
    for db in [-60.0f32, -48.0, -36.0, -24.0, -12.0] {
        painter.text(
            pos2(plot_x(plot, db), plot.bottom() + 9.0),
            Align2::CENTER_CENTER,
            format!("{}", db as i32),
            tokens::mono(8.0),
            tokens::MUTED,
        );
    }

    // Live operating point (Ableton solid amber ball + subtle crosshair)
    let live_in = meters.in_db.clamp(MIN_IN_DB, 0.0);
    let live_out = (meters.in_db + meters.gr1_db + meters.gr2_db).clamp(MIN_OUT_DB, 0.0);
    let dot = curve_pos(plot, live_in, live_out);
    painter.line_segment(
        [pos2(dot.x, plot.top()), pos2(dot.x, plot.bottom())],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xff, 0xa7, 0x3b, 55)),
    );
    painter.line_segment(
        [pos2(plot.left(), dot.y), pos2(plot.right(), dot.y)],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xff, 0xa7, 0x3b, 55)),
    );
    painter.circle_filled(
        dot,
        8.0,
        Color32::from_rgba_unmultiplied(0xff, 0xa7, 0x3b, 48),
    );
    painter.circle_filled(dot, 4.2, tokens::AMBER);

    // Draggable noise-floor rings anchored along the 1:1 line at each stage's exact dB level
    for (id, threshold, color) in [
        (ParamId::S1Thresh, s1t, tokens::BLUE),
        (ParamId::S2Thresh, s2t, tokens::AMBER),
    ] {
        let p = curve_pos(plot, threshold, threshold);
        let hit = Rect::from_center_size(p, Vec2::splat(22.0));
        let resp = ui.interact(
            hit,
            ui.scope_id().with(("handle", id as usize)),
            Sense::click_and_drag(),
        );
        apply(ui, &resp, host, id, plot, DragMode::WarpedCurveX);
        let hovered = resp.hovered() || resp.dragged();
        painter.circle_stroke(
            p,
            if hovered { 7.8 } else { 6.5 },
            Stroke::new(
                if hovered { 2.2 } else { 1.8 },
                if hovered { tokens::TEXT } else { color },
            ),
        );
    }
}

fn draw_activity_history(
    painter: &egui::Painter,
    plot: Rect,
    meters: MeterPair,
    history: &[HistorySample],
    s1t: f32,
    s2t: f32,
    out_gain: f32,
) {
    painter.rect_stroke(
        plot,
        0.0,
        Stroke::new(1.0, tokens::DISPLAY_GRID_MAJ),
        StrokeKind::Inside,
    );

    // Horizontal dB grid lines
    for db in [-12.0f32, -24.0, -36.0, -48.0, -60.0] {
        let gy = meter_y(plot, db, MIN_IN_DB, 0.0);
        painter.line_segment(
            [pos2(plot.left(), gy), pos2(plot.right(), gy)],
            Stroke::new(1.0, tokens::DISPLAY_GRID),
        );
    }
    // Noise-floor reference lines
    for (thresh, color) in [
        (s1t, Color32::from_rgba_unmultiplied(0x63, 0xc7, 0xf5, 120)),
        (s2t, Color32::from_rgba_unmultiplied(0xff, 0xa7, 0x3b, 120)),
    ] {
        let gy = meter_y(plot, thresh, MIN_IN_DB, 0.0);
        let mut x = plot.left();
        while x < plot.right() {
            painter.line_segment(
                [pos2(x, gy), pos2((x + 5.0).min(plot.right()), gy)],
                Stroke::new(1.0, color),
            );
            x += 9.0;
        }
    }

    let fallback_len = 64usize;
    let samples: Vec<HistorySample> = if history.is_empty() {
        (0..fallback_len)
            .map(|i| {
                let t = i as f32 / (fallback_len - 1) as f32;
                let wave = ((t * 11.0).sin() * 0.5 + 0.5) * 34.0;
                let in_db = (meters.in_db - 14.0 + wave).clamp(MIN_IN_DB, 0.0);
                let (g1, g2) = combined_gain_db(s1t, s2t, in_db);
                let gr = (g1 + g2).max(-GR_METER_RANGE_DB);
                HistorySample {
                    in_db,
                    out_db: (in_db + gr + out_gain).clamp(MIN_IN_DB, 0.0),
                    gr_db: gr,
                }
            })
            .collect()
    } else {
        history.to_vec()
    };

    if samples.len() >= 2 {
        let n = samples.len();
        let mut in_pts = Vec::with_capacity(n);
        let mut out_pts = Vec::with_capacity(n);
        let mut gr_pts = Vec::with_capacity(n);

        for (i, s) in samples.iter().enumerate() {
            let x = plot.left() + i as f32 / (n - 1) as f32 * plot.width();
            in_pts.push(pos2(x, meter_y(plot, s.in_db, MIN_IN_DB, 0.0)));
            out_pts.push(pos2(x, meter_y(plot, s.out_db, MIN_IN_DB, 0.0)));
            let gr_y =
                plot.top() + (-s.gr_db / GR_METER_RANGE_DB).clamp(0.0, 1.0) * plot.height() * 0.65;
            gr_pts.push(pos2(x, gr_y));
        }

        let ribbon_fill = Color32::from_rgba_unmultiplied(0xff, 0xa7, 0x3b, 42);
        let mut mesh = egui::Mesh::default();
        for (i, p) in gr_pts.iter().enumerate() {
            let base = mesh.vertices.len() as u32;
            mesh.colored_vertex(pos2(p.x, plot.top()), ribbon_fill);
            mesh.colored_vertex(*p, ribbon_fill);
            if i > 0 {
                mesh.add_triangle(base - 2, base - 1, base);
                mesh.add_triangle(base - 1, base + 1, base);
            }
        }
        painter.add(Shape::mesh(mesh));
        painter.add(Shape::line(gr_pts, Stroke::new(1.6, tokens::AMBER)));

        painter.add(Shape::line(
            in_pts,
            Stroke::new(1.3, Color32::from_rgba_unmultiplied(0x52, 0xe5, 0x8f, 95)),
        ));
        painter.add(Shape::line(out_pts, Stroke::new(1.9, tokens::GREEN)));
    }

    let legend_bg = Rect::from_min_size(plot.left_top() + vec2(4.0, 4.0), vec2(128.0, 14.0));
    painter.rect_filled(
        legend_bg,
        2.0,
        Color32::from_rgba_unmultiplied(0x0a, 0x0d, 0x12, 200),
    );
    painter.text(
        legend_bg.left_center() + vec2(4.0, 0.0),
        Align2::LEFT_CENTER,
        "ACTIVITY · IN / OUT / GR",
        tokens::mono(8.0),
        tokens::DIM,
    );
    painter.text(
        pos2(plot.left() + 4.0, plot.bottom() + 9.0),
        Align2::LEFT_CENTER,
        "OLDER",
        tokens::mono(7.5),
        tokens::MUTED,
    );
    painter.text(
        pos2(plot.right() - 4.0, plot.bottom() + 9.0),
        Align2::RIGHT_CENTER,
        "NOW",
        tokens::mono(7.5),
        tokens::MUTED,
    );
}

fn draw_level_meter(painter: &egui::Painter, rect: Rect, db: f32, min_db: f32, max_db: f32) {
    painter.rect_filled(rect, 2.0, tokens::INK_950);
    painter.rect_stroke(
        rect,
        2.0,
        Stroke::new(1.0, tokens::INK_600),
        StrokeKind::Inside,
    );
    let inner = rect.shrink2(vec2(2.0, 2.0));
    let frac = ((db - min_db) / (max_db - min_db)).clamp(0.0, 1.0);
    let h = frac * inner.height();
    if h > 0.5 {
        let fill = Rect::from_min_max(pos2(inner.left(), inner.bottom() - h), inner.max);
        let mid = inner.center().x;
        painter.rect_filled(
            Rect::from_min_max(fill.min, pos2(mid - 0.5, fill.bottom())),
            1.0,
            tokens::GREEN,
        );
        painter.rect_filled(
            Rect::from_min_max(pos2(mid + 0.5, fill.top()), fill.max),
            1.0,
            Color32::from_rgba_unmultiplied(0x52, 0xe5, 0x8f, 200),
        );
    }
    for tick_db in [-12.0f32, -24.0, -36.0, -48.0, -60.0] {
        let y = meter_y(inner, tick_db, min_db, max_db);
        painter.line_segment(
            [pos2(inner.left(), y), pos2(inner.right(), y)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x0a, 0x0d, 0x12, 130)),
        );
    }
}

fn draw_gr_meter(painter: &egui::Painter, rect: Rect, gr1_db: f32, gr2_db: f32) {
    painter.rect_filled(rect, 2.0, tokens::INK_950);
    painter.rect_stroke(
        rect,
        2.0,
        Stroke::new(1.0, tokens::INK_600),
        StrokeKind::Inside,
    );
    let inner = rect.shrink2(vec2(2.0, 2.0));
    let total = (-(gr1_db + gr2_db) / GR_METER_RANGE_DB).clamp(0.0, 1.0);
    let g1 = (-gr1_db / GR_METER_RANGE_DB).clamp(0.0, 1.0);
    let total_h = total * inner.height();
    if total_h > 0.5 {
        let fill = Rect::from_min_max(inner.min, pos2(inner.right(), inner.top() + total_h));
        painter.rect_filled(fill, 1.0, tokens::AMBER);
        let s1_y = inner.top() + (g1 * inner.height()).min(total_h);
        if s1_y > inner.top() + 1.0 && s1_y < inner.top() + total_h - 1.0 {
            painter.line_segment(
                [pos2(inner.left(), s1_y), pos2(inner.right(), s1_y)],
                Stroke::new(1.2, tokens::INK_950),
            );
        }
    }
    for k in 1..5 {
        let y = inner.top() + k as f32 / 5.0 * inner.height();
        painter.line_segment(
            [pos2(inner.left(), y), pos2(inner.right(), y)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x0a, 0x0d, 0x12, 120)),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rotary_knob(
    ui: &mut Ui,
    host: &mut dyn UiHost,
    painter: &egui::Painter,
    hit: Rect,
    center: Pos2,
    radius: f32,
    id: ParamId,
    label: &str,
    accent: Color32,
    bipolar: bool,
) {
    let resp = ui.interact(
        hit,
        ui.scope_id().with(("knob", id as usize)),
        Sense::click_and_drag(),
    );
    apply(ui, &resp, host, id, hit, DragMode::Rotary);
    let norm = host.norm(id).clamp(0.0, 1.0);
    let hovered = resp.hovered() || resp.dragged();

    // Label above knob
    painter.text(
        center - vec2(0.0, radius + 13.0),
        Align2::CENTER_CENTER,
        label,
        tokens::bold(9.5),
        tokens::TEXT_2,
    );

    // Arc sweep: 270° from bottom-left (135°) clockwise to bottom-right (405°)
    let start_angle = 0.75 * PI;
    let sweep = 1.5 * PI;
    let value_angle = start_angle + norm * sweep;
    let arc_r = radius;

    let arc_pts = |a0: f32, a1: f32, segs: usize| -> Vec<Pos2> {
        (0..=segs)
            .map(|i| {
                let t = i as f32 / segs as f32;
                let a = a0 + (a1 - a0) * t;
                center + vec2(a.cos(), a.sin()) * arc_r
            })
            .collect()
    };

    painter.add(Shape::line(
        arc_pts(start_angle, start_angle + sweep, 32),
        Stroke::new(3.2, tokens::INK_700),
    ));
    let (a0, a1) = if bipolar {
        let mid = start_angle + 0.5 * sweep;
        if value_angle >= mid {
            (mid, value_angle)
        } else {
            (value_angle, mid)
        }
    } else {
        (start_angle, value_angle)
    };
    if (a1 - a0).abs() > 0.01 {
        painter.add(Shape::line(
            arc_pts(a0, a1, 24),
            Stroke::new(3.2, if hovered { tokens::TEXT } else { accent }),
        ));
    }

    painter.circle_filled(center, radius - 4.8, tokens::INK_800);
    painter.circle_stroke(
        center,
        radius - 4.8,
        Stroke::new(1.0, if hovered { tokens::INK_500 } else { tokens::RULE }),
    );
    let inner_p = center + vec2(value_angle.cos(), value_angle.sin()) * (radius * 0.22);
    let outer_p = center + vec2(value_angle.cos(), value_angle.sin()) * (radius - 2.0);
    painter.line_segment(
        [inner_p, outer_p],
        Stroke::new(2.0, if hovered { tokens::TEXT } else { tokens::KNOB }),
    );

    // Value readout below knob
    painter.text(
        center + vec2(0.0, radius + 13.0),
        Align2::CENTER_CENTER,
        host.text(id),
        tokens::mono(9.5),
        tokens::TEXT,
    );
}

fn phase_mark(painter: &egui::Painter, center: Pos2, r: f32) {
    painter.circle_stroke(center, r, Stroke::new(1.0, tokens::INK_500));
    let arc = |a0: f32, a1: f32| -> Vec<Pos2> {
        let n = 12;
        let mut pts = Vec::with_capacity(n + 1);
        pts.push(center);
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let a = a0 + (a1 - a0) * t;
            pts.push(center + vec2(a.cos(), a.sin()) * (r - 1.2));
        }
        pts
    };
    painter.add(Shape::convex_polygon(
        arc(std::f32::consts::FRAC_PI_2, 3.0 * std::f32::consts::FRAC_PI_2),
        tokens::BLUE,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        arc(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2),
        tokens::AMBER,
        Stroke::NONE,
    ));
}

fn power_icon(painter: &egui::Painter, center: Pos2, r: f32) {
    painter.circle_stroke(center, r, Stroke::new(1.0, tokens::INK_500));
    let n = 12;
    let mut pts = Vec::new();
    for i in 0..=n {
        let a = -FRAC_PI_4 + i as f32 / n as f32 * 1.5 * PI;
        pts.push(center + vec2(a.cos(), a.sin()) * (r * 0.5));
    }
    painter.add(Shape::line(pts, Stroke::new(1.3, tokens::GREEN)));
    painter.line_segment(
        [center + vec2(0.0, -r * 0.4), center + vec2(0.0, 0.0)],
        Stroke::new(1.3, tokens::GREEN),
    );
}

// ── plugin editor ─────────────────────────────────────────────────────────────────────

pub struct LupitEditor {
    params: Arc<LupitParams>,
    meters: Arc<crate::Meters>,
    gui_ctx: Option<GuiContext>,
    history: VecDeque<HistorySample>,
}

impl LupitEditor {
    pub fn new(params: Arc<LupitParams>, meters: Arc<crate::Meters>) -> Self {
        Self {
            params,
            meters,
            gui_ctx: None,
            history: VecDeque::with_capacity(HISTORY_LEN),
        }
    }
}

impl NiceEguiApp for LupitEditor {
    fn build(
        &mut self,
        egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        tokens::install_fonts(&egui_ctx);
        self.gui_ctx = Some(nice_gui_ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut Frame) {
        let Some(ctx) = self.gui_ctx.clone() else {
            return;
        };
        let gr1_db = self.meters.gr1.load(std::sync::atomic::Ordering::Relaxed);
        let gr2_db = self.meters.gr2.load(std::sync::atomic::Ordering::Relaxed);
        let in_db = self.meters.in_db.load(std::sync::atomic::Ordering::Relaxed);
        let out_gain = self.params.out_gain.value();
        let total_gr = (gr1_db + gr2_db).max(-120.0);

        if self.history.len() == HISTORY_LEN {
            self.history.pop_front();
        }
        self.history.push_back(HistorySample {
            in_db,
            out_db: in_db + total_gr + out_gain,
            gr_db: total_gr,
        });
        let slice: Vec<HistorySample> = self.history.iter().copied().collect();

        let setter = ctx.param_setter();
        let mut host = PluginHost {
            params: &self.params,
            setter,
        };
        draw_with_history(
            ui,
            &mut host,
            MeterPair {
                gr1_db,
                gr2_db,
                in_db,
            },
            &slice,
        );
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }

    fn editor_closed(&mut self) {
        self.gui_ctx = None;
    }
}

struct PluginHost<'a> {
    params: &'a LupitParams,
    setter: ParamSetter<'a>,
}

impl PluginHost<'_> {
    fn float(&self, id: ParamId) -> Option<&FloatParam> {
        Some(match id {
            ParamId::S1Thresh => &self.params.s1_thresh,
            ParamId::S2Thresh => &self.params.s2_thresh,
            ParamId::OutGain => &self.params.out_gain,
            ParamId::Link | ParamId::HpfOn => return None,
        })
    }

    fn boolean(&self, id: ParamId) -> Option<&BoolParam> {
        Some(match id {
            ParamId::Link => &self.params.stereo_link,
            ParamId::HpfOn => &self.params.sc_hpf_on,
            _ => return None,
        })
    }
}

impl UiHost for PluginHost<'_> {
    fn norm(&self, id: ParamId) -> f32 {
        if let Some(p) = self.float(id) {
            p.modulated_normalized_value()
        } else if self.on(id) {
            1.0
        } else {
            0.0
        }
    }

    fn text(&self, id: ParamId) -> String {
        self.float(id).map(|p| p.to_string()).unwrap_or_default()
    }

    fn on(&self, id: ParamId) -> bool {
        self.boolean(id).map(|b| b.value()).unwrap_or(false)
    }

    fn set_norm(&mut self, id: ParamId, normalized: f32) {
        if let Some(p) = self.float(id) {
            let value = p.preview_plain(normalized);
            self.setter.set_parameter(p, value);
        } else if let Some(b) = self.boolean(id) {
            self.setter.set_parameter(b, normalized >= 0.5);
        }
    }

    fn reset(&mut self, id: ParamId) {
        if let Some(p) = self.float(id) {
            self.setter.set_parameter(p, p.default_plain_value());
        } else if let Some(b) = self.boolean(id) {
            self.setter.set_parameter(b, b.default_plain_value());
        }
    }

    fn toggle(&mut self, id: ParamId) {
        if let Some(b) = self.boolean(id) {
            self.setter.begin_set_parameter(b);
            self.setter.set_parameter(b, !b.value());
            self.setter.end_set_parameter(b);
        }
    }

    fn begin(&mut self, id: ParamId) {
        if let Some(p) = self.float(id) {
            self.setter.begin_set_parameter(p);
        } else if let Some(b) = self.boolean(id) {
            self.setter.begin_set_parameter(b);
        }
    }

    fn end(&mut self, id: ParamId) {
        if let Some(p) = self.float(id) {
            self.setter.end_set_parameter(p);
        } else if let Some(b) = self.boolean(id) {
            self.setter.end_set_parameter(b);
        }
    }

    fn hpf_hz(&self) -> f32 {
        self.params.sc_hpf.value()
    }
}

// ── preview / test host ──────────────────────────────────────────────────────────────

#[allow(dead_code)]
pub struct PreviewHost {
    norm: [f32; ParamId::COUNT],
}

impl Default for PreviewHost {
    fn default() -> Self {
        let mut norm = [0.0; ParamId::COUNT];
        for id in ParamId::ALL {
            norm[id as usize] = id.default_norm();
        }
        Self { norm }
    }
}

#[allow(dead_code)]
impl PreviewHost {
    pub fn normalized(&self, id: ParamId) -> f32 {
        self.norm[id as usize]
    }

    pub fn set_normalized(&mut self, id: ParamId, value: f32) {
        self.norm[id as usize] = value.clamp(0.0, 1.0);
    }
}

impl UiHost for PreviewHost {
    fn norm(&self, id: ParamId) -> f32 {
        self.norm[id as usize]
    }

    fn text(&self, id: ParamId) -> String {
        ParamId::format(id, id.plain(self.norm[id as usize]))
    }

    fn on(&self, id: ParamId) -> bool {
        self.norm[id as usize] >= 0.5
    }

    fn set_norm(&mut self, id: ParamId, normalized: f32) {
        self.set_normalized(id, normalized);
    }

    fn reset(&mut self, id: ParamId) {
        self.norm[id as usize] = id.default_norm();
    }

    fn toggle(&mut self, id: ParamId) {
        self.norm[id as usize] = if self.on(id) { 0.0 } else { 1.0 };
    }
}
