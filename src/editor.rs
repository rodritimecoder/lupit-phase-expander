//! Flat studio editor: live transfer curve, metered faders, plain text toggles.

use crate::dsp::{target_gr_db, StageParams};
use crate::params::LupitParams;
use crate::tokens;
use egui::{
    pos2, vec2, Align2, Color32, CursorIcon, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2,
};
use nice_plug::context::gui::{GuiContext, ParamSetter};
use nice_plug::prelude::*;
use nice_plug_egui::{Frame, NiceEguiApp};
use std::sync::Arc;
use std::time::Duration;

pub const WIDTH: f32 = 680.0;
pub const HEIGHT: f32 = 438.0;

const PLOT_X0: f32 = 62.0;
const PLOT_X1: f32 = 338.0;
const PLOT_Y0: f32 = 90.0;
const PLOT_Y1: f32 = 272.0;

// ── parameters the face exposes ───────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ParamId {
    S1Floor,
    S2Floor,
    S1Thresh,
    S2Thresh,
    OutGain,
    Link,
    HpfOn,
}

#[allow(dead_code)] // the mock/preview surface
impl ParamId {
    pub const COUNT: usize = 7;
    pub const ALL: [ParamId; Self::COUNT] = [
        ParamId::S1Floor,
        ParamId::S2Floor,
        ParamId::S1Thresh,
        ParamId::S2Thresh,
        ParamId::OutGain,
        ParamId::Link,
        ParamId::HpfOn,
    ];

    pub fn range(self) -> (f32, f32) {
        match self {
            ParamId::S1Floor => (-40.0, -3.0),
            ParamId::S2Floor => (-30.0, -2.0),
            ParamId::S1Thresh => (-60.0, 0.0),
            ParamId::S2Thresh => (-60.0, 0.0),
            ParamId::OutGain => (-12.0, 12.0),
            ParamId::Link | ParamId::HpfOn => (0.0, 1.0),
        }
    }

    pub fn default_plain(self) -> f32 {
        match self {
            ParamId::S1Floor => -14.0,
            ParamId::S2Floor => -10.0,
            ParamId::S1Thresh => -32.0,
            ParamId::S2Thresh => -42.0,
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
    pub plot: Rect,
    pub stages: [Rect; 2],
    /// Vertical scale rect for each floor fader (same y range as the visible rail).
    pub floor_rail: [Rect; 2],
    pub floor_hit: [Rect; 2],
    pub gr_meter: [Rect; 2],
    pub thresh_track: [Rect; 2],
    pub thresh_hit: [Rect; 2],
    pub output_track: Rect,
    pub output_hit: Rect,
    pub toggles: [Rect; 2],
    pub dock_y: f32,
}

pub fn layout(canvas: Rect) -> Layout {
    let origin = canvas.min;
    let r = |x: f32, y: f32, w: f32, h: f32| {
        Rect::from_min_size(origin + vec2(x, y), vec2(w, h))
    };
    let x0 = 372.0;
    let x1 = 520.0;
    let stage_x = [x0, x1];
    let mut floor_rail = [Rect::NOTHING; 2];
    let mut floor_hit = [Rect::NOTHING; 2];
    let mut gr_meter = [Rect::NOTHING; 2];
    let mut thresh_track = [Rect::NOTHING; 2];
    let mut thresh_hit = [Rect::NOTHING; 2];
    let mut stages = [Rect::NOTHING; 2];

    for i in 0..2 {
        let cx = stage_x[i];
        stages[i] = r(cx, 58.0, 130.0, 280.0);
        let fx = cx + 38.0;
        floor_rail[i] = Rect::from_min_max(
            origin + vec2(fx - 18.0, 146.0),
            origin + vec2(fx + 18.0, 258.0),
        );
        floor_hit[i] = floor_rail[i].expand2(vec2(2.0, 4.0));
        let mx = cx + 76.0;
        gr_meter[i] = Rect::from_min_max(
            origin + vec2(mx - 5.0, 146.0),
            origin + vec2(mx + 5.0, 258.0),
        );
        thresh_track[i] = r(cx + 4.0, 326.0, 114.0, 3.0);
        thresh_hit[i] = Rect::from_min_max(
            pos2(thresh_track[i].left(), thresh_track[i].center().y - 12.0),
            pos2(thresh_track[i].right(), thresh_track[i].center().y + 12.0),
        );
    }

    let plot = Rect::from_min_max(
        origin + vec2(PLOT_X0, PLOT_Y0),
        origin + vec2(PLOT_X1, PLOT_Y1),
    );
    let output_track = Rect::from_min_max(origin + vec2(136.0, 387.0), origin + vec2(416.0, 391.0));
    let output_hit = Rect::from_min_max(
        pos2(132.0, 377.0) + origin.to_vec2(),
        pos2(420.0, 401.0) + origin.to_vec2(),
    );
    let toggles = [r(480.0, 372.0, 76.0, 36.0), r(564.0, 372.0, 86.0, 36.0)];

    Layout {
        canvas,
        window: r(10.0, 10.0, 660.0, 418.0),
        plot,
        stages,
        floor_rail,
        floor_hit,
        gr_meter,
        thresh_track,
        thresh_hit,
        output_track,
        output_hit,
        toggles,
        dock_y: origin.y + 350.0,
    }
}

// ── curve maths ───────────────────────────────────────────────────────────────────────

fn gr_db(threshold_db: f32, floor_db: f32, ratio: f32, knee_db: f32, level_db: f32) -> f32 {
    target_gr_db(
        &StageParams {
            threshold_db,
            floor_db,
            ratio,
            attack_ms: 0.0,
            release_ms: 0.0,
            knee_db,
        },
        level_db,
    )
}

/// Gain reduction of each stage in dB for a given input level, using the face's fixed
/// ratios and knees (the same defaults as `DspParams`).
pub fn combined_gain_db(
    s1_thresh: f32,
    s1_floor: f32,
    s2_thresh: f32,
    s2_floor: f32,
    input_db: f32,
) -> (f32, f32) {
    let g1 = gr_db(s1_thresh, s1_floor, 3.0, 4.0, input_db);
    let out1 = input_db + g1;
    let g2 = gr_db(s2_thresh, s2_floor, 2.0, 6.0, out1);
    (g1, g2)
}

pub fn plot_x(plot: Rect, input_db: f32) -> f32 {
    plot.left() + (input_db + 60.0) / 60.0 * plot.width()
}

pub fn plot_y(plot: Rect, output_db: f32) -> f32 {
    plot.bottom() - (output_db + 90.0) / 90.0 * plot.height()
}

pub fn curve_pos(plot: Rect, input_db: f32, output_db: f32) -> Pos2 {
    pos2(plot_x(plot, input_db), plot_y(plot, output_db))
}

fn host_stage_params(host: &dyn UiHost) -> (f32, f32, f32, f32) {
    (
        ParamId::S1Thresh.plain(host.norm(ParamId::S1Thresh)),
        ParamId::S1Floor.plain(host.norm(ParamId::S1Floor)),
        ParamId::S2Thresh.plain(host.norm(ParamId::S2Thresh)),
        ParamId::S2Floor.plain(host.norm(ParamId::S2Floor)),
    )
}

// ── interaction ───────────────────────────────────────────────────────────────────────

enum Edit {
    None,
    Value(f32),
    Reset,
}

#[derive(Clone, Copy)]
enum Axis {
    Vertical,
    Horizontal,
}

fn read_edit(ui: &Ui, resp: &Response, current: f32, scale: Rect, axis: Axis) -> Edit {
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

    if let Some(pos) = resp.interact_pointer_pos() {
        if shift {
            if resp.dragged() {
                let delta = match axis {
                    Axis::Vertical => -resp.drag_delta().y * 0.0015,
                    Axis::Horizontal => resp.drag_delta().x * 0.0015,
                };
                return Edit::Value((current + delta).clamp(0.0, 1.0));
            }
            return Edit::None;
        }
        if resp.drag_stopped() {
            return Edit::None;
        }
        let value = match axis {
            Axis::Vertical => {
                let t = (pos.y - scale.top()) / scale.height().max(1.0);
                (1.0 - t).clamp(0.0, 1.0)
            }
            Axis::Horizontal => {
                let t = (pos.x - scale.left()) / scale.width().max(1.0);
                t.clamp(0.0, 1.0)
            }
        };
        return Edit::Value(value);
    }

    Edit::None
}

fn apply(ui: &Ui, resp: &Response, host: &mut dyn UiHost, id: ParamId, scale: Rect, axis: Axis) {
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

    match read_edit(ui, resp, host.norm(id), scale, axis) {
        Edit::Value(v) => host.set_norm(id, v),
        Edit::Reset => host.reset(id),
        Edit::None => {}
    }

    if resp.hovered() {
        ui.ctx().set_cursor_icon(match axis {
            Axis::Vertical => CursorIcon::ResizeVertical,
            Axis::Horizontal => CursorIcon::ResizeHorizontal,
        });
    }
}

// ── painting ──────────────────────────────────────────────────────────────────────────

pub fn draw(ui: &mut Ui, host: &mut dyn UiHost, meters: MeterPair) {
    let canvas = ui.max_rect();
    let l = layout(canvas);
    let o = canvas.min;
    let painter = ui.painter().clone();

    painter.rect_filled(canvas, 0.0, tokens::CANVAS);
    // soft-ish hard offset shadow then window
    painter.rect_filled(l.window.translate(vec2(0.0, 6.0)), tokens::R_WIN, Color32::from_black_alpha(120));
    painter.rect_filled(l.window, tokens::R_WIN, tokens::INK_900);
    painter.rect_stroke(
        l.window,
        tokens::R_WIN,
        Stroke::new(1.0, tokens::RULE),
        StrokeKind::Inside,
    );

    let text = |pos: Pos2, anchor: Align2, s: &str, font: egui::FontId, color: Color32| {
        painter.text(pos, anchor, s, font, color);
    };

    // ── header ────────────────────────────────────────────────────────────────────────
    phase_mark(&painter, o + vec2(32.0, 31.0), 5.5);
    text(o + vec2(49.0, 35.0), Align2::LEFT_BOTTOM, "LUPIT", tokens::bold(13.0), tokens::TEXT);
    text(o + vec2(105.0, 35.0), Align2::LEFT_BOTTOM, "PHASE EXPANDER", tokens::sans(10.0), tokens::DIM);
    painter.circle_filled(o + vec2(556.0, 32.0), 2.5, tokens::GREEN);
    text(o + vec2(564.0, 35.0), Align2::LEFT_BOTTOM, "ON", tokens::sans(9.5), tokens::DIM);
    power_icon(&painter, o + vec2(634.0, 31.0), 9.5);
    painter.line_segment(
        [o + vec2(26.0, 46.0), o + vec2(654.0, 46.0)],
        Stroke::new(1.0, tokens::RULE),
    );

    // ── transfer graph ────────────────────────────────────────────────────────────────
    text(o + vec2(30.0, 72.0), Align2::LEFT_BOTTOM, "TRANSFER CURVE", tokens::sans(10.0), tokens::DIM);
    painter.line_segment([o + vec2(200.0, 68.0), o + vec2(212.0, 68.0)], Stroke::new(2.0, tokens::GREEN));
    text(o + vec2(217.0, 72.0), Align2::LEFT_BOTTOM, "OUT", tokens::sans(9.0), tokens::DIM);
    painter.line_segment([o + vec2(242.0, 68.0), o + vec2(254.0, 68.0)], Stroke::new(1.3, tokens::INK_500));
    text(o + vec2(259.0, 72.0), Align2::LEFT_BOTTOM, "1:1", tokens::sans(9.0), tokens::MUTED);
    text(o + vec2(334.0, 72.0), Align2::RIGHT_BOTTOM, "● LIVE", tokens::sans(9.0), tokens::GREEN);

    let plot = l.plot;
    painter.rect_filled(plot.expand(4.0), tokens::R_SM, tokens::INK_950);
    painter.rect_stroke(
        plot.expand(4.0),
        tokens::R_SM,
        Stroke::new(1.0, tokens::RULE),
        StrokeKind::Inside,
    );
    for i in 0..4 {
        let t = i as f32 / 3.0;
        let gx = plot.left() + t * plot.width();
        let gy = plot.top() + t * plot.height();
        let stroke = Stroke::new(1.0, tokens::RULE);
        painter.line_segment([pos2(gx, plot.top()), pos2(gx, plot.bottom())], stroke);
        painter.line_segment([pos2(plot.left(), gy), pos2(plot.right(), gy)], stroke);
    }
    for db in [-60.0f32, -30.0, 0.0] {
        text(
            pos2(plot_x(plot, db), plot.bottom() + 16.0),
            Align2::CENTER_CENTER,
            &format!("{}", db as i32),
            tokens::mono(9.0),
            tokens::MUTED,
        );
    }
    for db in [0.0f32, -30.0, -60.0, -90.0] {
        text(
            pos2(plot.left() - 8.0, plot_y(plot, db)),
            Align2::RIGHT_CENTER,
            &format!("{}", db as i32),
            tokens::mono(9.0),
            tokens::MUTED,
        );
    }
    // 1:1 diagonal
    painter.line_segment(
        [curve_pos(plot, -60.0, -60.0), curve_pos(plot, 0.0, 0.0)],
        Stroke::new(1.2, tokens::INK_500),
    );
    let (s1t, s1f, s2t, s2f) = host_stage_params(host);
    let mut pts = Vec::with_capacity(121);
    for k in 0..=120 {
        let db = -60.0 + k as f32 * 0.5;
        let (g1, g2) = combined_gain_db(s1t, s1f, s2t, s2f, db);
        pts.push(curve_pos(plot, db, db + g1 + g2));
    }
    painter.add(Shape::line(
        pts.clone(),
        Stroke::new(5.0, Color32::from_rgba_unmultiplied(0x62, 0xe0, 0xad, 28)),
    ));
    painter.add(Shape::line(pts, Stroke::new(2.0, tokens::GREEN)));

    // live operating point
    let live_in = meters.in_db;
    let live_out = live_in + meters.gr1_db + meters.gr2_db;
    let dot = curve_pos(
        plot,
        live_in.clamp(-60.0, 0.0),
        live_out.clamp(-90.0, 0.0),
    );
    let guide = Stroke::new(1.0, tokens::GREEN_DIM);
    painter.line_segment([pos2(dot.x, plot.top()), pos2(dot.x, plot.bottom())], guide);
    painter.line_segment([pos2(plot.left(), dot.y), pos2(plot.right(), dot.y)], guide);
    painter.circle_stroke(dot, 10.0, Stroke::new(1.0, tokens::GREEN_DIM));
    painter.circle_filled(dot, 5.5, tokens::GREEN);
    painter.circle_stroke(dot, 5.5, Stroke::new(1.5, tokens::INK_900));
    text(
        plot.left_top() + vec2(6.0, 18.0),
        Align2::LEFT_BOTTOM,
        &format!("IN {:.1}   OUT {:.1}", live_in.clamp(-99.0, 99.0), live_out),
        tokens::mono(9.0),
        tokens::DIM,
    );

    // draggable threshold handles on the curve
    for (id, threshold) in [(ParamId::S1Thresh, s1t), (ParamId::S2Thresh, s2t)] {
        let (g1, g2) = combined_gain_db(s1t, s1f, s2t, s2f, threshold);
        let p = curve_pos(plot, threshold, threshold + g1 + g2);
        let hit = Rect::from_center_size(p, Vec2::splat(22.0));
        let resp = ui.interact(hit, ui.scope_id().with(("handle", id as usize)), Sense::click_and_drag());
        apply(ui, &resp, host, id, plot, Axis::Horizontal);
        let hovered = resp.hovered() || resp.dragged();
        painter.circle_filled(p, 5.5, tokens::INK_900);
        painter.circle_stroke(
            p,
            5.5,
            Stroke::new(1.3, if hovered { tokens::TEXT } else { tokens::TEXT_2 }),
        );
        painter.circle_filled(p, 1.8, tokens::GREEN);
    }
    // subtle separator between graph and stage strips
    painter.line_segment(
        [o + vec2(356.0, 60.0), o + vec2(356.0, 334.0)],
        Stroke::new(1.0, tokens::RULE),
    );

    // ── stage strips ─────────────────────────────────────────────────────────────────
    stage(
        ui, host, &l, 0, "STAGE 1", "COARSE", ParamId::S1Floor, ParamId::S1Thresh,
        tokens::GREEN, tokens::GREEN_DIM, meters.gr1_db,
    );
    stage(
        ui, host, &l, 1, "STAGE 2", "FINE TRIM", ParamId::S2Floor, ParamId::S2Thresh,
        tokens::BLUE, tokens::BLUE_DIM, meters.gr2_db,
    );

    // ── dock ─────────────────────────────────────────────────────────────────────────
    painter.line_segment(
        [o + vec2(28.0, 350.0), o + vec2(652.0, 350.0)],
        Stroke::new(1.0, tokens::RULE),
    );
    text(o + vec2(30.0, 392.0), Align2::LEFT_BOTTOM, "OUTPUT TRIM", tokens::sans(10.0), tokens::DIM);
    let norm = host.norm(ParamId::OutGain);
    let out = l.output_track;
    let resp = ui.interact(l.output_hit, ui.scope_id().with(("output", 0)), Sense::click_and_drag());
    apply(ui, &resp, host, ParamId::OutGain, out, Axis::Horizontal);
    painter.rect_filled(out, tokens::R_TRACK, tokens::INK_700);
    let center_x = out.center().x;
    painter.line_segment(
        [pos2(center_x, out.top() - 6.0), pos2(center_x, out.bottom() + 6.0)],
        Stroke::new(1.0, tokens::INK_500),
    );
    let knob = pos2(out.left() + norm * out.width(), out.center().y);
    knob_circle(&painter, knob, 8.5);
    text(
        o + vec2(450.0, 392.0),
        Align2::RIGHT_BOTTOM,
        &host.text(ParamId::OutGain),
        tokens::mono(10.0),
        tokens::TEXT,
    );

    // plain text toggles, no boxes
    for (i, (id, label)) in [
        (ParamId::Link, "LINK".to_string()),
        (ParamId::HpfOn, format!("HPF {:.0} Hz", host.hpf_hz())),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = l.toggles[i];
        let resp = ui.interact(rect, ui.scope_id().with(("toggle", id as usize)), Sense::click());
        if resp.clicked() {
            host.toggle(id);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let on = host.on(id);
        let bx = rect.left();
        painter.circle_filled(
            pos2(bx + 13.0, rect.center().y),
            3.2,
            if on { tokens::GREEN } else { tokens::MUTED },
        );
        text(
            pos2(bx + 22.0, rect.center().y),
            Align2::LEFT_CENTER,
            &label,
            tokens::sans(9.5),
            if on { tokens::TEXT } else { tokens::MUTED },
        );
    }

    let _ = l.dock_y;
}

#[allow(clippy::too_many_arguments)]
fn stage(
    ui: &mut Ui,
    host: &mut dyn UiHost,
    l: &Layout,
    index: usize,
    title: &str,
    role: &str,
    floor_id: ParamId,
    thresh_id: ParamId,
    accent: Color32,
    accent_dim: Color32,
    gr_db: f32,
) {
    let painter = ui.painter().clone();
    let o = l.canvas.min;
    let cx = l.stages[index].left();
    let dot_c = o + vec2(cx + 4.0, 68.0);
    painter.circle_filled(dot_c, 2.6, accent);
    painter.text(o + vec2(cx + 12.0, 72.0), Align2::LEFT_BOTTOM, title, tokens::sans(10.0), tokens::TEXT);
    painter.text(o + vec2(cx + 118.0, 72.0), Align2::RIGHT_BOTTOM, role, tokens::sans(8.5), tokens::MUTED);
    painter.text(o + vec2(cx + 4.0, 102.0), Align2::LEFT_BOTTOM, "FLOOR", tokens::sans(9.5), tokens::DIM);
    painter.text(
        o + vec2(cx + 4.0, 130.0),
        Align2::LEFT_BOTTOM,
        host.text(floor_id),
        tokens::bold(21.0),
        tokens::TEXT,
    );

    // floor fader
    let rail = l.floor_rail[index];
    let fx = rail.center().x;
    let (top, bottom) = (rail.top(), rail.bottom());
    let norm = host.norm(floor_id);
    let resp = ui.interact(l.floor_hit[index], ui.scope_id().with(("floor", index)), Sense::click_and_drag());
    apply(ui, &resp, host, floor_id, rail, Axis::Vertical);
    for k in 0..5 {
        let ty = top + k as f32 * (bottom - top) / 4.0;
        painter.line_segment(
            [pos2(fx - 16.0, ty), pos2(fx - 11.0, ty)],
            Stroke::new(1.0, tokens::INK_500),
        );
    }
    painter.rect_filled(
        Rect::from_min_max(pos2(fx - 2.0, top), pos2(fx + 2.0, bottom)),
        2.0,
        tokens::INK_700,
    );
    let fy = bottom - norm * (bottom - top);
    painter.rect_filled(
        Rect::from_min_max(pos2(fx - 2.0, fy), pos2(fx + 2.0, bottom)),
        2.0,
        accent_dim,
    );
    knob_circle(&painter, pos2(fx, fy), 9.0);

    // GR meter
    let meter = l.gr_meter[index];
    let mx = meter.center().x;
    painter.rect_stroke(
        meter,
        5.0,
        Stroke::new(1.0, tokens::RULE),
        StrokeKind::Inside,
    );
    let inner = meter.shrink2(vec2(3.0, 2.0));
    painter.rect_filled(inner, 3.0, tokens::INK_700);
    let depth = (-gr_db / 30.0).clamp(0.0, 1.0);
    let fill_h = (depth * (inner.height() - 2.0)).max(0.0);
    if fill_h > 0.0 {
        let fill = Rect::from_min_max(
            pos2(inner.left(), inner.bottom() - fill_h),
            inner.max,
        );
        painter.rect_filled(fill, 3.0, tokens::GREEN);
    }
    painter.text(o + vec2(mx, 274.0), Align2::CENTER_BOTTOM, "GR", tokens::sans(8.5), tokens::MUTED);
    painter.text(
        o + vec2(mx, 288.0),
        Align2::CENTER_BOTTOM,
        format!("{:.1}", gr_db),
        tokens::mono(9.5),
        tokens::GREEN,
    );

    // threshold slider
    painter.text(o + vec2(cx + 4.0, 316.0), Align2::LEFT_BOTTOM, "THRESH", tokens::sans(8.5), tokens::DIM);
    painter.text(
        o + vec2(cx + 118.0, 316.0),
        Align2::RIGHT_BOTTOM,
        host.text(thresh_id),
        tokens::mono(9.0),
        tokens::TEXT_2,
    );
    let track = l.thresh_track[index];
    let tresp = ui.interact(l.thresh_hit[index], ui.scope_id().with(("thresh", index)), Sense::click_and_drag());
    apply(ui, &tresp, host, thresh_id, track, Axis::Horizontal);
    let tnorm = host.norm(thresh_id);
    painter.rect_filled(track, 1.5, tokens::INK_700);
    let thx = track.left() + tnorm * track.width();
    painter.rect_filled(
        Rect::from_min_max(track.min, pos2(thx, track.bottom())),
        1.5,
        accent_dim,
    );
    knob_circle(&painter, pos2(thx, track.center().y), 5.0);
}

fn knob_circle(painter: &egui::Painter, center: Pos2, radius: f32) {
    painter.circle_filled(center + vec2(0.0, 1.5), radius + 1.5, Color32::from_black_alpha(90));
    painter.circle_filled(center, radius, tokens::KNOB);
    painter.circle_stroke(center, radius, Stroke::new(1.2, tokens::INK_950));
    painter.circle_filled(center, (radius * 0.24).max(1.5), tokens::KNOB_DOT);
}

fn phase_mark(painter: &egui::Painter, center: Pos2, r: f32) {
    painter.circle_stroke(center, r, Stroke::new(1.0, tokens::INK_500));
    let arc = |a0: f32, a1: f32| -> Vec<Pos2> {
        let n = 14;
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
        tokens::GREEN,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        arc(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2),
        tokens::BLUE,
        Stroke::NONE,
    ));
}

fn power_icon(painter: &egui::Painter, center: Pos2, r: f32) {
    painter.circle_stroke(center, r, Stroke::new(1.0, tokens::INK_500));
    let n = 12;
    let mut pts = Vec::new();
    for i in 0..=n {
        let a = -std::f32::consts::FRAC_PI_4 + i as f32 / n as f32 * 1.5 * std::f32::consts::PI;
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
}

impl LupitEditor {
    pub fn new(params: Arc<LupitParams>, meters: Arc<crate::Meters>) -> Self {
        Self {
            params,
            meters,
            gui_ctx: None,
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
        let setter = ctx.param_setter();
        let mut host = PluginHost {
            params: &self.params,
            setter,
        };
        draw(
            ui,
            &mut host,
            MeterPair {
                gr1_db: self.meters.gr1.load(std::sync::atomic::Ordering::Relaxed),
                gr2_db: self.meters.gr2.load(std::sync::atomic::Ordering::Relaxed),
                in_db: self.meters.in_db.load(std::sync::atomic::Ordering::Relaxed),
            },
        );
        ui.ctx()
            .request_repaint_after(Duration::from_millis(33));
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
            ParamId::S1Floor => &self.params.s1_floor,
            ParamId::S2Floor => &self.params.s2_floor,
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
