//! The editor: `glitch-console` applied to a two-stage expander.
//!
//! Six primitives, no seventh. The window is a cream titlebar over an ink screen; each floor is
//! a `.bar` ladder with a mono readout; the gain-reduction meters are `.bar`s; stereo link and
//! the detector high-pass are `.chip`s; the footer is a `.rule` plus two `.line`s. There is no
//! rotary, no radius, no easing, and no colour outside [`crate::tokens`].

use crate::params::LupitParams;
use crate::tokens;
use egui::{
    pos2, vec2, Align2, Color32, CursorIcon, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use nice_plug::context::gui::{GuiContext, ParamSetter};
use nice_plug::prelude::*;
use nice_plug_egui::{Frame, NiceEguiApp};
use std::sync::Arc;
use std::time::Duration;

pub const WIDTH: f32 = 560.0;
pub const HEIGHT: f32 = 370.0;

const TITLEBAR_H: f32 = 26.0;
const HERO_H: f32 = 176.0;
const STRIP_H: f32 = 22.0;
const STRIP_GAP: f32 = 8.0;
const FOOTER_H: f32 = 26.0;
const CELLS_HERO: usize = 20;
const CELLS_STRIP: usize = 12;
const CELLS_METER: usize = 14;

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

    fn plain(self, normalized: f32) -> f32 {
        let (min, max) = self.range();
        min + normalized.clamp(0.0, 1.0) * (max - min)
    }

    pub fn format(self, plain: f32) -> String {
        match self {
            ParamId::Link | ParamId::HpfOn => String::new(),
            ParamId::OutGain => format!("{plain:+.1} dB"),
            _ => format!("{plain:+.1} dB"),
        }
    }
}

/// What the editor needs from the host. The plugin backs this with `ParamSetter`, the preview
/// binary and the tests back it with plain floats.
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
}

// ── geometry ──────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
#[allow(dead_code)] // read by `tests/ui.rs` and the preview
pub struct Layout {
    pub canvas: Rect,
    pub window: Rect,
    pub titlebar: Rect,
    pub dots: [Rect; 3],
    pub title: Pos2,
    pub chip: Rect,
    pub hero: [Rect; 2],
    pub gr: [Rect; 2],
    pub flow: Rect,
    pub strips: [Rect; 3],
    pub rule: Rect,
    pub footer_left: Pos2,
    pub footer_right: Pos2,
    pub slots: [Rect; 2],
}

pub fn layout(canvas: Rect) -> Layout {
    let window = Rect::from_min_max(
        canvas.min,
        canvas.max - vec2(tokens::SHADOW, tokens::SHADOW),
    );
    let inner = window.shrink(tokens::B_2);

    let titlebar = Rect::from_min_size(inner.min, vec2(inner.width(), TITLEBAR_H));

    let dot_y = titlebar.center().y;
    let dots = std::array::from_fn(|i| {
        Rect::from_min_size(
            pos2(inner.left() + 10.0 + i as f32 * 16.0, dot_y - 5.5),
            Vec2::splat(11.0),
        )
    });

    let title = pos2(dots[2].right() + 12.0, dot_y);

    let chip_w = 62.0;
    let chip = Rect::from_min_size(
        pos2(titlebar.right() - 10.0 - chip_w, titlebar.center().y - 8.0),
        vec2(chip_w, 16.0),
    );

    let body = Rect::from_min_max(pos2(inner.left(), titlebar.bottom()), inner.max)
        .shrink2(vec2(14.0, 12.0));

    // Two groups: hero ladder + its gain-reduction meter, with a signal-flow column between.
    let hero_w = 152.0;
    let gr_w = 38.0;
    let gap = 12.0;
    let group = hero_w + gap + gr_w;
    let between = (body.width() - group * 2.0).max(24.0);
    let top = body.top();

    let hero_rect = |i: usize| {
        let x = body.left() + i as f32 * (group + between);
        Rect::from_min_size(pos2(x, top), vec2(hero_w, HERO_H))
    };
    let gr_rect = |i: usize| {
        let x = body.left() + i as f32 * (group + between) + hero_w + gap;
        Rect::from_min_size(pos2(x, top), vec2(gr_w, HERO_H))
    };

    let flow_w = (between - 16.0).max(24.0);
    let flow = Rect::from_min_size(
        pos2(body.left() + group + (between - flow_w) * 0.5, top + 18.0),
        vec2(flow_w, HERO_H - 36.0),
    );

    let strips_top = top + HERO_H + 18.0;
    let strips = std::array::from_fn(|i| {
        Rect::from_min_size(
            pos2(body.left(), strips_top + i as f32 * (STRIP_H + STRIP_GAP)),
            vec2(body.width(), STRIP_H),
        )
    });

    let rule_y = body.bottom() - FOOTER_H;
    let rule = Rect::from_min_size(pos2(body.left(), rule_y), vec2(body.width(), tokens::B_1));
    let footer_y = rule_y + FOOTER_H * 0.5 + 3.0;

    let slot_w = 62.0;
    let slot_gap = 8.0;
    let slots = [
        Rect::from_min_size(
            pos2(body.right() - slot_w * 2.0 - slot_gap, footer_y - 8.0),
            vec2(slot_w, 16.0),
        ),
        Rect::from_min_size(
            pos2(body.right() - slot_w, footer_y - 8.0),
            vec2(slot_w, 16.0),
        ),
    ];

    Layout {
        canvas,
        window,
        titlebar,
        dots,
        title,
        chip,
        hero: [hero_rect(0), hero_rect(1)],
        gr: [gr_rect(0), gr_rect(1)],
        flow,
        strips,
        rule,
        footer_left: pos2(body.left(), footer_y),
        footer_right: pos2(slots[0].left() - 14.0, footer_y),
        slots,
    }
}

pub fn hero_ladder(rect: Rect) -> Rect {
    let pad = 10.0;
    Rect::from_min_max(
        pos2(rect.right() - pad - 22.0, rect.top() + pad),
        pos2(rect.right() - pad, rect.bottom() - pad),
    )
}

pub fn strip_ladder(rect: Rect) -> Rect {
    let label_w = 132.0;
    let value_w = 74.0;
    Rect::from_min_max(
        pos2(rect.left() + label_w, rect.top() + 5.0),
        pos2(rect.right() - value_w, rect.bottom() - 5.0),
    )
}

// ── interaction ──────────────────────────────────────────────────────────────────────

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

/// One interaction model for every ladder: drag to set, shift to trim finely, double-click or
/// Cmd-click to return to the default, arrows when hovered.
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

// ── painting ─────────────────────────────────────────────────────────────────────────

pub fn draw(ui: &mut Ui, host: &mut dyn UiHost, meters: MeterPair) {
    let canvas = ui.max_rect();
    let l = layout(canvas);
    let painter = ui.painter().clone();

    painter.rect_filled(canvas, tokens::R_0, tokens::INK_900);
    painter.rect_filled(
        Rect::from_min_max(
            l.window.min + Vec2::splat(tokens::SHADOW),
            l.window.max + Vec2::splat(tokens::SHADOW),
        ),
        tokens::R_0,
        tokens::INK_950,
    );
    painter.rect_filled(l.window, tokens::R_0, tokens::INK_800);

    // ── window: cream titlebar ───────────────────────────────────────────────────────
    painter.rect_filled(l.titlebar, tokens::R_0, tokens::PAPER);
    painter.rect_filled(
        Rect::from_min_max(
            pos2(l.titlebar.left(), l.titlebar.bottom() - tokens::B_2),
            l.titlebar.max,
        ),
        tokens::R_0,
        tokens::INK_950,
    );
    for (rect, colour) in
        l.dots
            .iter()
            .zip([tokens::DOT_PINK, tokens::DOT_YELLOW, tokens::DOT_MINT])
    {
        painter.rect_filled(*rect, tokens::R_0, tokens::INK_950);
        painter.rect_filled(rect.shrink(tokens::B_2), tokens::R_0, colour);
    }
    painter.text(
        l.title,
        Align2::LEFT_CENTER,
        "lupit phase expander",
        tokens::bold(tokens::FS_SM),
        tokens::INK_950,
    );
    painter.rect_filled(l.chip, tokens::R_0, tokens::INK_800);
    painter.text(
        l.chip.center(),
        Align2::CENTER_CENTER,
        "2-STAGE",
        tokens::bold(tokens::FS_2XS),
        tokens::CORAL,
    );

    // ── hero ladders ────────────────────────────────────────────────────────────────
    hero(
        ui,
        host,
        l.hero[0],
        0,
        "STAGE 1 FLOOR",
        ParamId::S1Floor,
        tokens::CORAL,
    );
    hero(
        ui,
        host,
        l.hero[1],
        1,
        "STAGE 2 FLOOR",
        ParamId::S2Floor,
        tokens::BLUE,
    );

    meter(ui, l.gr[0], "GR 1", meters.gr1_db);
    meter(ui, l.gr[1], "GR 2", meters.gr2_db);

    // ── signal flow (a `.line` list, nothing more) ───────────────────────────────────
    painter.rect_filled(
        Rect::from_min_size(l.flow.min, vec2(tokens::B_1, l.flow.height())),
        tokens::R_0,
        tokens::RULE,
    );
    let lines = ["in  x[n]", "s1  coarse", "s2  trim", "out y[n]"];
    for (i, line) in lines.iter().enumerate() {
        painter.text(
            pos2(l.flow.left() + 10.0, l.flow.top() + 16.0 + i as f32 * 30.0),
            Align2::LEFT_CENTER,
            *line,
            tokens::mono(tokens::FS_2XS),
            if i == 3 { tokens::TEXT_2 } else { tokens::DIM },
        );
    }
    painter.text(
        pos2(l.flow.left() + 10.0, l.flow.bottom() - 8.0),
        Align2::LEFT_BOTTOM,
        "wideband",
        tokens::mono(tokens::FS_2XS),
        tokens::MINT,
    );

    // ── strips ──────────────────────────────────────────────────────────────────────
    strip(ui, host, l.strips[0], 0, "THRESH 1", ParamId::S1Thresh);
    strip(ui, host, l.strips[1], 1, "THRESH 2", ParamId::S2Thresh);
    strip(ui, host, l.strips[2], 2, "OUTPUT TRIM", ParamId::OutGain);

    // ── footer: rule, lines, chips ──────────────────────────────────────────────────
    painter.rect_filled(l.rule, tokens::R_0, tokens::RULE);
    painter.text(
        l.footer_left,
        Align2::LEFT_CENTER,
        "drag · shift fine · cmd reset · arrows step",
        tokens::mono(tokens::FS_2XS),
        tokens::DIM,
    );
    painter.text(
        l.footer_right,
        Align2::RIGHT_CENTER,
        "30 fps · no lookahead",
        tokens::mono(tokens::FS_2XS),
        tokens::DIM,
    );
    chip(ui, host, l.slots[0], ParamId::Link, "LINK", tokens::MINT);
    let hpf_label = format!("HPF {:.0}", host.hpf_hz());
    chip(
        ui,
        host,
        l.slots[1],
        ParamId::HpfOn,
        &hpf_label,
        tokens::CORAL,
    );

    // ── window border last so it sits on every edge ─────────────────────────────────
    painter.rect_stroke(
        l.window,
        tokens::R_0,
        Stroke::new(tokens::B_2, tokens::INK_950),
        StrokeKind::Inside,
    );
}

fn hero(
    ui: &mut Ui,
    host: &mut dyn UiHost,
    rect: Rect,
    index: usize,
    label: &str,
    id: ParamId,
    accent: Color32,
) {
    let ladder = hero_ladder(rect);
    let resp = ui.interact(
        ladder.expand(4.0),
        ui.scope_id().with(("hero", index)),
        Sense::click_and_drag(),
    );
    let norm = host.norm(id);

    let pad = 10.0;
    apply(ui, &resp, host, id, ladder, Axis::Vertical);

    let painter = ui.painter();
    painter.rect_filled(rect, tokens::R_0, tokens::INK_800);
    painter.rect_stroke(
        rect,
        tokens::R_0,
        Stroke::new(
            tokens::B_1,
            if resp.hovered() { accent } else { tokens::RULE },
        ),
        StrokeKind::Inside,
    );

    painter.text(
        pos2(rect.left() + pad, rect.top() + pad),
        Align2::LEFT_TOP,
        label,
        tokens::mono(tokens::FS_2XS),
        tokens::DIM,
    );
    painter.extend(egui::Shape::dashed_line(
        &[
            pos2(rect.left() + pad, rect.top() + pad + 16.0),
            pos2(ladder.left() - pad, rect.top() + pad + 16.0),
        ],
        Stroke::new(tokens::B_1, tokens::INK_500),
        3.0,
        3.0,
    ));

    let (min, max) = id.range();
    painter.text(
        pos2(rect.left() + pad, rect.center().y - 12.0),
        Align2::LEFT_CENTER,
        if index == 0 { "coarse" } else { "fine trim" },
        tokens::mono(tokens::FS_2XS),
        tokens::DIM,
    );
    painter.text(
        pos2(rect.left() + pad, rect.bottom() - pad - 30.0),
        Align2::LEFT_TOP,
        format!("{min:.0}…{max:.0} dB"),
        tokens::mono(tokens::FS_2XS),
        tokens::DIM,
    );
    painter.text(
        pos2(rect.left() + pad, rect.bottom() - pad),
        Align2::LEFT_BOTTOM,
        host.text(id),
        tokens::bold(tokens::FS_XL),
        accent,
    );

    let cells = CELLS_HERO;
    let gap = 2.0;
    let cell_h = ((ladder.height() - gap * (cells - 1) as f32) / cells as f32).max(1.0);
    let lit = (norm * cells as f32).round() as usize;
    for i in 0..cells {
        let y = ladder.bottom() - (i + 1) as f32 * cell_h - i as f32 * gap;
        let cell = Rect::from_min_size(pos2(ladder.left(), y), vec2(ladder.width(), cell_h));
        let on = i < lit;
        painter.rect_filled(cell, tokens::R_0, if on { accent } else { tokens::INK_600 });
    }
    painter.rect_stroke(
        ladder.expand(tokens::B_1),
        tokens::R_0,
        Stroke::new(tokens::B_1, tokens::RULE),
        StrokeKind::Inside,
    );
}

fn meter(ui: &mut Ui, rect: Rect, label: &str, gr_db: f32) {
    let painter = ui.painter();
    painter.rect_filled(rect, tokens::R_0, tokens::INK_700);
    painter.rect_stroke(
        rect,
        tokens::R_0,
        Stroke::new(tokens::B_1, tokens::RULE),
        StrokeKind::Inside,
    );

    let pad = 6.0;
    painter.text(
        pos2(rect.center().x, rect.top() + pad),
        Align2::CENTER_TOP,
        label,
        tokens::mono(tokens::FS_2XS),
        tokens::DIM,
    );
    painter.text(
        pos2(rect.center().x, rect.bottom() - pad),
        Align2::CENTER_BOTTOM,
        format!("{:.0}", gr_db.abs()),
        tokens::mono(tokens::FS_2XS),
        tokens::TEXT_2,
    );

    let ladder = Rect::from_min_max(
        pos2(rect.left() + pad + 4.0, rect.top() + 22.0),
        pos2(rect.right() - pad - 4.0, rect.bottom() - 22.0),
    );

    let cells = CELLS_METER;
    let gap = 2.0;
    let cell_h = ((ladder.height() - gap * (cells - 1) as f32) / cells as f32).max(1.0);
    let depth = (-gr_db / 30.0).clamp(0.0, 1.0);
    let lit = (depth * cells as f32).round() as usize;
    for i in 0..cells {
        let y = ladder.bottom() - (i + 1) as f32 * cell_h - i as f32 * gap;
        let cell = Rect::from_min_size(pos2(ladder.left(), y), vec2(ladder.width(), cell_h));
        let on = i < lit;
        let colour = if !on {
            tokens::INK_600
        } else if i >= cells - 4 {
            tokens::PINK
        } else if i >= cells - 8 {
            tokens::YELLOW
        } else {
            tokens::MINT
        };
        painter.rect_filled(cell, tokens::R_0, colour);
    }
}

fn strip(ui: &mut Ui, host: &mut dyn UiHost, rect: Rect, index: usize, label: &str, id: ParamId) {
    let ladder = strip_ladder(rect);
    let resp = ui.interact(
        ladder.expand(4.0),
        ui.scope_id().with(("strip", index)),
        Sense::click_and_drag(),
    );
    let norm = host.norm(id);

    apply(ui, &resp, host, id, ladder, Axis::Horizontal);

    let painter = ui.painter();
    let accent = if resp.hovered() {
        tokens::CORAL
    } else {
        tokens::VIOLET
    };

    painter.text(
        pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        tokens::mono(tokens::FS_2XS),
        tokens::DIM,
    );

    let cells = CELLS_STRIP;
    let gap = 2.0;
    let cell_w = ((ladder.width() - gap * (cells - 1) as f32) / cells as f32).max(1.0);
    let lit = (norm * cells as f32).round() as usize;
    for i in 0..cells {
        let x = ladder.left() + i as f32 * (cell_w + gap);
        let cell = Rect::from_min_size(pos2(x, ladder.top()), vec2(cell_w, ladder.height()));
        painter.rect_filled(
            cell,
            tokens::R_0,
            if i < lit { accent } else { tokens::INK_600 },
        );
    }

    painter.text(
        pos2(rect.right(), rect.center().y),
        Align2::RIGHT_CENTER,
        host.text(id),
        tokens::mono(tokens::FS_XS),
        tokens::TEXT_2,
    );
}

fn chip(ui: &mut Ui, host: &mut dyn UiHost, rect: Rect, id: ParamId, label: &str, accent: Color32) {
    let resp = ui.interact(
        rect,
        ui.scope_id().with(("chip", id as usize)),
        Sense::click(),
    );
    if resp.clicked() {
        host.toggle(id);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let on = host.on(id);
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        tokens::R_0,
        if on { tokens::INK_700 } else { tokens::INK_800 },
    );
    painter.rect_stroke(
        rect,
        tokens::R_0,
        Stroke::new(tokens::B_1, if on { accent } else { tokens::RULE }),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        tokens::bold(tokens::FS_2XS),
        if on { accent } else { tokens::DIM },
    );
}

// ── plugin editor ────────────────────────────────────────────────────────────────────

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
            },
        );
        ui.ctx()
            .request_repaint_after(Duration::from_millis(tokens::SNAP_MS));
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

/// Plain-float host used by `cargo run --example preview` and the interaction tests.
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
