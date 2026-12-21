//! Native GPU-rendered UI built with `anomalyco/rune`.
//!
//! Designed to run both headlessly (deterministic PNG snapshots + `rune::Runtime` interaction
//! tests) and embedded inside a DAW host window via `rune::embed::LayerHost::from_window_handle`
//! (Win32 `HWND`, X11/Wayland) or `CAMetalLayer` on macOS.

use crate::dsp::stage_gr_db;
use rune::tok::motion;
use rune::{
    canvas, col, el, row, text, AppSpec, Color, Cx, Drag, El, LineCap, Path, Phase, Shape,
    TextStyle, Tx,
};
use std::f32::consts::{FRAC_PI_4, PI};

pub const WIDTH: f32 = 716.0;
pub const HEIGHT: f32 = 340.0;
const MIN_IN_DB: f32 = -72.0;
const MIN_OUT_DB: f32 = -96.0;
const GR_RANGE_DB: f32 = 60.0;
const PLOT_WARP: f32 = 0.65;

fn srgb_to_lin(u: u8) -> f32 {
    let x = u as f32 / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color {
        r: srgb_to_lin(r),
        g: srgb_to_lin(g),
        b: srgb_to_lin(b),
        a,
    }
}

const CANVAS_BG: Color = Color { r: 0.003347, g: 0.004025, b: 0.006049, a: 1.0 };
const INK_950: Color = Color { r: 0.004025, g: 0.005182, b: 0.008023, a: 1.0 };
const INK_900: Color = Color { r: 0.006995, g: 0.009134, b: 0.014444, a: 1.0 };
const INK_800: Color = Color { r: 0.011612, g: 0.015996, b: 0.026241, a: 1.0 };
const INK_700: Color = Color { r: 0.018500, g: 0.026241, b: 0.043735, a: 1.0 };
const INK_600: Color = Color { r: 0.031896, g: 0.045186, b: 0.076185, a: 1.0 };
const INK_500: Color = Color { r: 0.063010, g: 0.088656, b: 0.147027, a: 1.0 };
const RULE: Color = Color { r: 0.019382, g: 0.027321, b: 0.046665, a: 1.0 };
const GRID: Color = Color { r: 0.009134, g: 0.012983, b: 0.022174, a: 1.0 };
const GRID_MAJ: Color = Color { r: 0.016807, g: 0.024158, b: 0.042311, a: 1.0 };
const BAR_BG: Color = Color { r: 0.005182, g: 0.006995, b: 0.010960, a: 1.0 };

const TEXT: Color = Color { r: 0.846873, g: 0.887923, b: 0.938686, a: 1.0 };
const TEXT_2: Color = Color { r: 0.479320, g: 0.545724, b: 0.658375, a: 1.0 };
const DIM: Color = Color { r: 0.246201, g: 0.300544, b: 0.401978, a: 1.0 };
const MUTED: Color = Color { r: 0.124772, g: 0.162029, b: 0.234551, a: 1.0 };

const BLUE: Color = Color { r: 0.124772, g: 0.571125, b: 0.913099, a: 1.0 };
const AMBER: Color = Color { r: 1.000000, g: 0.386429, b: 0.043735, a: 1.0 };
const GREEN: Color = Color { r: 0.084376, g: 0.783538, b: 0.274677, a: 1.0 };
const KNOB_NEEDLE: Color = Color { r: 0.775822, g: 0.830770, b: 0.913099, a: 1.0 };

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RuneViewMode {
    #[default]
    Curve,
    Activity,
}

#[derive(Clone, Copy, Debug)]
pub struct HistoryPoint {
    pub in_db: f32,
    pub out_db: f32,
    pub gr_db: f32,
}

#[derive(Clone, Debug)]
pub struct RuneState {
    pub stage1_db: f32,
    pub stage2_db: f32,
    pub out_db: f32,
    pub link: bool,
    pub hpf_on: bool,
    pub hpf_hz: f32,
    pub view_mode: RuneViewMode,
    pub in_db: f32,
    pub gr1_db: f32,
    pub gr2_db: f32,
    pub history: Vec<HistoryPoint>,
}

impl Default for RuneState {
    fn default() -> Self {
        let in_db = -30.0;
        let (gr1_db, gr2_db) = combined_gr(-40.0, -50.0, in_db);
        Self {
            stage1_db: -40.0,
            stage2_db: -50.0,
            out_db: 0.0,
            link: true,
            hpf_on: true,
            hpf_hz: 90.0,
            view_mode: RuneViewMode::Curve,
            in_db,
            gr1_db,
            gr2_db,
            history: demo_history(-40.0, -50.0),
        }
    }
}

impl RuneState {
    fn refresh_demo_meters(&mut self) {
        let (g1, g2) = combined_gr(self.stage1_db, self.stage2_db, self.in_db);
        self.gr1_db = g1;
        self.gr2_db = g2;
        self.history = demo_history(self.stage1_db, self.stage2_db);
    }
}

fn combined_gr(s1_db: f32, s2_db: f32, input_db: f32) -> (f32, f32) {
    let g1 = stage_gr_db(s1_db, input_db);
    let g2 = stage_gr_db(s2_db, input_db + g1);
    (g1, g2)
}

fn demo_history(s1_db: f32, s2_db: f32) -> Vec<HistoryPoint> {
    (0..96)
        .map(|i| {
            let t = i as f32 / 95.0;
            let speech = ((t * 14.0).sin() * 0.5 + 0.5).powf(1.8);
            let syllable = ((t * 42.0).sin() * 0.5 + 0.5) * 0.35;
            let in_db = (-56.0 + (speech * 38.0 + syllable * 12.0)).clamp(MIN_IN_DB, -4.0);
            let (g1, g2) = combined_gr(s1_db, s2_db, in_db);
            let gr_db = (g1 + g2).max(-GR_RANGE_DB);
            HistoryPoint {
                in_db,
                out_db: (in_db + gr_db).clamp(MIN_IN_DB, 0.0),
                gr_db,
            }
        })
        .collect()
}

fn warp(t: f32) -> f32 {
    t.clamp(0.0, 1.0).powf(PLOT_WARP)
}

fn unwarp(w: f32) -> f32 {
    w.clamp(0.0, 1.0).powf(1.0 / PLOT_WARP)
}

fn plot_x(w: f32, input_db: f32) -> f32 {
    warp((input_db - MIN_IN_DB) / (-MIN_IN_DB)) * w
}

fn plot_y(h: f32, output_db: f32) -> f32 {
    h - warp((output_db - MIN_OUT_DB) / (-MIN_OUT_DB)) * h
}

fn meter_y(h: f32, db: f32) -> f32 {
    let t = ((db - MIN_IN_DB) / (-MIN_IN_DB)).clamp(0.0, 1.0);
    h - t * h
}

fn push_circle_path(cx: f32, cy: f32, r: f32, steps: usize) -> Path {
    let mut p = Path::new();
    for i in 0..steps {
        let a = i as f32 * std::f32::consts::TAU / steps as f32;
        let pt = [cx + a.cos() * r, cy + a.sin() * r];
        p = if i == 0 { p.move_to(pt) } else { p.line_to(pt) };
    }
    p.close()
}

fn arc_points(cx: f32, cy: f32, r: f32, a0: f32, a1: f32, segs: usize) -> Vec<[f32; 2]> {
    (0..=segs)
        .map(|i| {
            let t = i as f32 / segs as f32;
            let a = a0 + (a1 - a0) * t;
            [cx + a.cos() * r, cy + a.sin() * r]
        })
        .collect()
}

fn header_icons_shape() -> Shape {
    let mut s = Shape::new().view_box(40.0, 18.0);
    // Amber dot
    s = s.fill_path(&push_circle_path(8.0, 9.0, 5.5, 24), AMBER);
    // Split phase emblem
    let left_half = {
        let mut p = Path::new().move_to([27.0, 9.0]);
        for i in 0..=14 {
            let a = std::f32::consts::FRAC_PI_2 + i as f32 / 14.0 * PI;
            p = p.line_to([27.0 + a.cos() * 4.5, 9.0 + a.sin() * 4.5]);
        }
        p.close()
    };
    let right_half = {
        let mut p = Path::new().move_to([27.0, 9.0]);
        for i in 0..=14 {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 / 14.0 * PI;
            p = p.line_to([27.0 + a.cos() * 4.5, 9.0 + a.sin() * 4.5]);
        }
        p.close()
    };
    s.fill_path(&left_half, BLUE)
        .fill_path(&right_half, AMBER)
        .stroke_path(&push_circle_path(27.0, 9.0, 5.5, 24), 1.0, LineCap::Round, INK_500)
}

fn power_icon_shape() -> Shape {
    let ring = push_circle_path(9.0, 9.0, 7.8, 28);
    let arc = arc_points(9.0, 9.0, 4.0, -FRAC_PI_4, -FRAC_PI_4 + 1.5 * PI, 16);
    Shape::new()
        .view_box(18.0, 18.0)
        .stroke_path(&ring, 1.0, LineCap::Round, INK_500)
        .stroke(arc, 1.4, GREEN)
        .line([9.0, 4.8], [9.0, 9.0], 1.4, LineCap::Round, GREEN)
}

fn knob_shape(norm: f32, accent: Color, bipolar: bool, size: f32) -> Shape {
    let cx = size * 0.5;
    let cy = size * 0.5;
    let r = size * 0.5 - 4.0;
    let start = 0.75 * PI;
    let sweep = 1.5 * PI;
    let val_a = start + norm.clamp(0.0, 1.0) * sweep;

    let mut s = Shape::new()
        .view_box(size, size)
        .stroke(arc_points(cx, cy, r, start, start + sweep, 36), 3.4, INK_700);

    let (a0, a1) = if bipolar {
        let mid = start + 0.5 * sweep;
        if val_a >= mid {
            (mid, val_a)
        } else {
            (val_a, mid)
        }
    } else {
        (start, val_a)
    };
    if (a1 - a0).abs() > 0.01 {
        s = s.stroke(arc_points(cx, cy, r, a0, a1, 28), 3.4, accent);
    }

    let cap = push_circle_path(cx, cy, r - 5.2, 32);
    let inner = [cx + val_a.cos() * (r * 0.22), cy + val_a.sin() * (r * 0.22)];
    let outer = [cx + val_a.cos() * (r - 2.0), cy + val_a.sin() * (r - 2.0)];

    s.fill_path(&cap, INK_800)
        .stroke_path(&cap, 1.0, LineCap::Round, RULE)
        .line(inner, outer, 2.1, LineCap::Round, KNOB_NEEDLE)
}

fn level_meter_shape(db: f32, w: f32, h: f32) -> Shape {
    let mut s = Shape::new().view_box(w, h);
    let frac = ((db - MIN_IN_DB) / (-MIN_IN_DB)).clamp(0.0, 1.0);
    let fill_h = frac * (h - 4.0);
    if fill_h > 0.5 {
        let top = (h - 2.0) - fill_h;
        let mid = w * 0.5;
        s = s
            .fill(
                vec![[2.0, top], [mid - 0.5, top], [mid - 0.5, h - 2.0], [2.0, h - 2.0]],
                GREEN,
            )
            .fill(
                vec![
                    [mid + 0.5, top],
                    [w - 2.0, top],
                    [w - 2.0, h - 2.0],
                    [mid + 0.5, h - 2.0],
                ],
                rgba(0x52, 0xe5, 0x8f, 0.78),
            );
    }
    for tick in [-12.0f32, -24.0, -36.0, -48.0, -60.0] {
        let y = 2.0 + meter_y(h - 4.0, tick);
        s = s.line([2.0, y], [w - 2.0, y], 1.0, LineCap::Butt, rgba(0x0a, 0x0d, 0x12, 0.55));
    }
    s
}

fn gr_meter_shape(gr1_db: f32, gr2_db: f32, w: f32, h: f32) -> Shape {
    let mut s = Shape::new().view_box(w, h);
    let total = (-(gr1_db + gr2_db) / GR_RANGE_DB).clamp(0.0, 1.0);
    let g1 = (-gr1_db / GR_RANGE_DB).clamp(0.0, 1.0);
    let inner_h = h - 4.0;
    let total_h = total * inner_h;
    if total_h > 0.5 {
        s = s.fill(
            vec![
                [2.0, 2.0],
                [w - 2.0, 2.0],
                [w - 2.0, 2.0 + total_h],
                [2.0, 2.0 + total_h],
            ],
            AMBER,
        );
        let split_y = 2.0 + (g1 * inner_h).min(total_h);
        if split_y > 3.0 && split_y < 2.0 + total_h - 1.0 {
            s = s.line([2.0, split_y], [w - 2.0, split_y], 1.2, LineCap::Butt, INK_950);
        }
    }
    for k in 1..5 {
        let y = 2.0 + k as f32 / 5.0 * inner_h;
        s = s.line([2.0, y], [w - 2.0, y], 1.0, LineCap::Butt, rgba(0x0a, 0x0d, 0x12, 0.5));
    }
    s
}

fn transfer_curve_shape(s: &RuneState, w: f32, h: f32) -> Shape {
    let mut sh = Shape::new().view_box(w, h);

    // Log-warped grid
    for db in [-60.0f32, -48.0, -36.0, -24.0, -12.0] {
        let gx = plot_x(w, db);
        let c = if db == -36.0 || db == -24.0 { GRID_MAJ } else { GRID };
        sh = sh.line([gx, 0.0], [gx, h], 1.0, LineCap::Butt, c);
    }
    for db in [-72.0f32, -54.0, -36.0, -18.0] {
        let gy = plot_y(h, db);
        let c = if db == -36.0 { GRID_MAJ } else { GRID };
        sh = sh.line([0.0, gy], [w, gy], 1.0, LineCap::Butt, c);
    }

    // 1:1 diagonal reference
    let ref_pts: Vec<[f32; 2]> = (0..=72)
        .map(|k| {
            let db = MIN_IN_DB + k as f32;
            [plot_x(w, db), plot_y(h, db)]
        })
        .collect();
    sh = sh.stroke(ref_pts, 1.1, INK_500);

    // Dashed vertical noise-floor guides
    for (thresh, col_c) in [
        (s.stage1_db, rgba(0x63, 0xc7, 0xf5, 0.32)),
        (s.stage2_db, rgba(0xff, 0xa7, 0x3b, 0.32)),
    ] {
        let gx = plot_x(w, thresh);
        let mut y = plot_y(h, thresh);
        while y < h {
            sh = sh.line([gx, y], [gx, (y + 4.0).min(h)], 1.0, LineCap::Butt, col_c);
            y += 8.0;
        }
    }

    // Individual + combined transfer curves
    let mut s1_pts = Vec::with_capacity(73);
    let mut s2_pts = Vec::with_capacity(73);
    let mut comb_pts = Vec::with_capacity(145);
    for k in 0..=144 {
        let db = MIN_IN_DB + k as f32 * 0.5;
        let (g1, g2) = combined_gr(s.stage1_db, s.stage2_db, db);
        comb_pts.push([plot_x(w, db), plot_y(h, (db + g1 + g2).max(MIN_OUT_DB))]);
        if k % 2 == 0 {
            s1_pts.push([plot_x(w, db), plot_y(h, (db + g1).max(MIN_OUT_DB))]);
            s2_pts.push([plot_x(w, db), plot_y(h, (db + g2).max(MIN_OUT_DB))]);
        }
    }
    sh = sh
        .stroke(s1_pts, 1.0, rgba(0x63, 0xc7, 0xf5, 0.26))
        .stroke(s2_pts, 1.0, rgba(0xff, 0xa7, 0x3b, 0.26))
        .stroke(comb_pts.clone(), 5.0, rgba(0x63, 0xc7, 0xf5, 0.14))
        .stroke(comb_pts, 2.2, BLUE);

    // Live operating dot + crosshair
    let live_in = s.in_db.clamp(MIN_IN_DB, 0.0);
    let live_out = (s.in_db + s.gr1_db + s.gr2_db).clamp(MIN_OUT_DB, 0.0);
    let dx = plot_x(w, live_in);
    let dy = plot_y(h, live_out);
    sh = sh
        .line([dx, 0.0], [dx, h], 1.0, LineCap::Butt, rgba(0xff, 0xa7, 0x3b, 0.25))
        .line([0.0, dy], [w, dy], 1.0, LineCap::Butt, rgba(0xff, 0xa7, 0x3b, 0.25))
        .fill_path(&push_circle_path(dx, dy, 8.0, 24), rgba(0xff, 0xa7, 0x3b, 0.20))
        .fill_path(&push_circle_path(dx, dy, 4.2, 24), AMBER);

    // Hollow threshold rings on 1:1 line
    for (thresh, c) in [(s.stage1_db, BLUE), (s.stage2_db, AMBER)] {
        let rx = plot_x(w, thresh);
        let ry = plot_y(h, thresh);
        sh = sh.stroke_path(&push_circle_path(rx, ry, 6.5, 28), 1.9, LineCap::Round, c);
    }

    sh
}

fn activity_shape(s: &RuneState, w: f32, h: f32) -> Shape {
    let mut sh = Shape::new().view_box(w, h);
    for db in [-12.0f32, -24.0, -36.0, -48.0, -60.0] {
        let gy = meter_y(h, db);
        sh = sh.line([0.0, gy], [w, gy], 1.0, LineCap::Butt, GRID);
    }
    for (thresh, c) in [
        (s.stage1_db, rgba(0x63, 0xc7, 0xf5, 0.48)),
        (s.stage2_db, rgba(0xff, 0xa7, 0x3b, 0.48)),
    ] {
        let gy = meter_y(h, thresh);
        let mut x = 0.0;
        while x < w {
            sh = sh.line([x, gy], [(x + 5.0).min(w), gy], 1.0, LineCap::Butt, c);
            x += 9.0;
        }
    }

    if s.history.len() >= 2 {
        let n = s.history.len();
        let mut in_pts = Vec::with_capacity(n);
        let mut out_pts = Vec::with_capacity(n);
        let mut gr_pts = Vec::with_capacity(n);
        for (i, pt) in s.history.iter().enumerate() {
            let x = i as f32 / (n - 1) as f32 * w;
            in_pts.push([x, meter_y(h, pt.in_db)]);
            out_pts.push([x, meter_y(h, pt.out_db)]);
            let gr_y = (-pt.gr_db / GR_RANGE_DB).clamp(0.0, 1.0) * h * 0.65;
            gr_pts.push([x, gr_y]);
        }
        let mut ribbon = Path::new().move_to([0.0, 0.0]);
        for &[x, y] in &gr_pts {
            ribbon = ribbon.line_to([x, y]);
        }
        ribbon = ribbon.line_to([w, 0.0]).close();

        sh = sh
            .fill_path(&ribbon, rgba(0xff, 0xa7, 0x3b, 0.17))
            .stroke(gr_pts, 1.6, AMBER)
            .stroke(in_pts, 1.3, rgba(0x52, 0xe5, 0x8f, 0.38))
            .stroke(out_pts, 2.0, GREEN);
    }

    sh
}

fn triangle_shape(color: Color) -> Shape {
    Shape::new()
        .view_box(10.0, 10.0)
        .fill(vec![[1.0, 5.0], [9.0, 0.5], [9.0, 9.5]], color)
}

fn curve_tab_icon(color: Color) -> Shape {
    Shape::new().view_box(16.0, 12.0).stroke(
        vec![[1.5, 10.5], [7.5, 3.0], [14.5, 1.5]],
        1.6,
        color,
    )
}

fn activity_tab_icon(color: Color) -> Shape {
    Shape::new().view_box(16.0, 12.0).stroke(
        vec![
            [1.0, 7.0],
            [4.5, 2.0],
            [8.0, 10.0],
            [11.5, 2.5],
            [15.0, 6.5],
        ],
        1.4,
        color,
    )
}

fn stage_knob(
    key: &'static str,
    title: &'static str,
    subtitle: &'static str,
    value_db: f32,
    default_db: f32,
    accent: Color,
    is_stage1: bool,
) -> El {
    let norm = (value_db - MIN_IN_DB) / (-MIN_IN_DB);
    let knob_dial = el()
        .key(key)
        .size(54.0, 54.0)
        .center()
        .child(canvas(knob_shape(norm, accent, false, 54.0)).size(54.0, 54.0))
        .on_drag(move |s: &mut RuneState, d: &mut Drag, _: &mut Tx| {
            let slot = if is_stage1 {
                &mut s.stage1_db
            } else {
                &mut s.stage2_db
            };
            match d.phase {
                Phase::Down => d.data = *slot,
                Phase::Move => {
                    *slot = (d.data - d.dy * 0.35).clamp(MIN_IN_DB, 0.0);
                    s.refresh_demo_meters();
                }
                Phase::Up => {}
            }
        })
        .on_double_press(move |s: &mut RuneState| {
            if is_stage1 {
                s.stage1_db = default_db;
            } else {
                s.stage2_db = default_db;
            }
            s.refresh_demo_meters();
        });

    col()
        .w_full()
        .center()
        .gap(3.0)
        .child(
            row()
                .center()
                .gap(5.0)
                .child(el().size(5.5, 5.5).radius(3.0).fill(accent))
                .child(text(title).font(TextStyle::new(9.5, 700.0)).color(TEXT_2)),
        )
        .child(knob_dial)
        .child(
            text(format!("{value_db:+.1} dB"))
                .font(TextStyle::new(10.0, 500.0))
                .color(TEXT),
        )
        .child(text(subtitle).font(TextStyle::new(7.5, 500.0)).color(MUTED))
}

fn flat_toggle(key: &'static str, label: String, on: bool, on_toggle: fn(&mut RuneState)) -> El {
    el()
        .key(key)
        .size(90.0, 28.0)
        .radius(4.0)
        .center()
        .fill(if on { AMBER } else { INK_800 })
        .border(1.0, if on { AMBER } else { INK_500 })
        .motion(motion::SNAPPY)
        .child(
            text(label)
                .font(TextStyle::new(9.5, 700.0))
                .color(if on { INK_950 } else { TEXT_2 }),
        )
        .on_press(on_toggle)
}

pub fn view(s: &RuneState, _: &mut Cx<RuneState>) -> El {
    let total_gr = (s.gr1_db + s.gr2_db).max(-120.0);
    let out_db = s.in_db + total_gr + s.out_db;

    // ── header ───────────────────────────────────────────────────────────────────────
    let header = row()
        .w_full()
        .h(32.0)
        .px(14.0)
        .py(0.0)
        .fill(INK_800)
        .items_center()
        .justify_between()
        .child(
            row()
                .items_center()
                .gap(8.0)
                .child(canvas(header_icons_shape()).size(40.0, 18.0))
                .child(text("LUPIT").font(TextStyle::new(12.5, 700.0)).color(TEXT))
                .child(
                    text("PHASE EXPANDER")
                        .font(TextStyle::new(9.5, 500.0))
                        .color(DIM),
                ),
        )
        .child(
            row()
                .items_center()
                .gap(8.0)
                .child(el().size(5.2, 5.2).radius(3.0).fill(GREEN))
                .child(text("ZERO LAT").font(TextStyle::new(8.5, 600.0)).color(DIM))
                .child(canvas(power_icon_shape()).size(18.0, 18.0)),
        );

    // ── left rail: 2 stacked Ableton noise-floor knobs ───────────────────────────────
    let left_rail = col()
        .w(156.0)
        .h_full()
        .px(10.0)
        .py(12.0)
        .items_center()
        .justify_between()
        .child(stage_knob(
            "stage1",
            "STAGE 1",
            "NOISE FLOOR",
            s.stage1_db,
            -40.0,
            BLUE,
            true,
        ))
        .child(el().w(116.0).h(1.0).fill(INK_700))
        .child(stage_knob(
            "stage2",
            "STAGE 2",
            "FINE CLEANUP",
            s.stage2_db,
            -50.0,
            AMBER,
            false,
        ))
        .child(
            text("ENV 0.5/50ms · Ø INV")
                .font(TextStyle::new(7.5, 500.0))
                .color(MUTED),
        );

    // ── center recessed display ──────────────────────────────────────────────────────
    let plot_w = 274.0;
    let plot_h = 190.0;
    let meter_h = 190.0;

    // IN meter + draggable noise-floor triangles
    let s1_tri_y = (meter_y(meter_h, s.stage1_db) - 5.0).clamp(0.0, meter_h - 10.0);
    let s2_tri_y = (meter_y(meter_h, s.stage2_db) - 5.0).clamp(0.0, meter_h - 10.0);
    let in_col = col()
        .gap(5.0)
        .child(
            el().w(18.0)
                .center()
                .child(text("IN").font(TextStyle::new(9.0, 600.0)).color(TEXT_2)),
        )
        .child(
            row()
                .gap(2.0)
                .child(
                    el()
                        .size(18.0, meter_h)
                        .radius(2.0)
                        .fill(INK_950)
                        .border(1.0, INK_600)
                        .child(canvas(level_meter_shape(s.in_db, 18.0, meter_h)).size(18.0, meter_h)),
                )
                .child(
                    el()
                        .size(12.0, meter_h)
                        .child(
                            el()
                                .key("s1_tri")
                                .absolute(0.0, s1_tri_y)
                                .size(10.0, 10.0)
                                .child(canvas(triangle_shape(BLUE)).size(10.0, 10.0))
                                .on_drag(|s: &mut RuneState, d: &mut Drag, _: &mut Tx| {
                                    match d.phase {
                                        Phase::Down => d.data = s.stage1_db,
                                        Phase::Move => {
                                            s.stage1_db =
                                                (d.data - d.dy * 0.38).clamp(MIN_IN_DB, 0.0);
                                            s.refresh_demo_meters();
                                        }
                                        Phase::Up => {}
                                    }
                                }),
                        )
                        .child(
                            el()
                                .key("s2_tri")
                                .absolute(0.0, s2_tri_y)
                                .size(10.0, 10.0)
                                .child(canvas(triangle_shape(AMBER)).size(10.0, 10.0))
                                .on_drag(|s: &mut RuneState, d: &mut Drag, _: &mut Tx| {
                                    match d.phase {
                                        Phase::Down => d.data = s.stage2_db,
                                        Phase::Move => {
                                            s.stage2_db =
                                                (d.data - d.dy * 0.38).clamp(MIN_IN_DB, 0.0);
                                            s.refresh_demo_meters();
                                        }
                                        Phase::Up => {}
                                    }
                                }),
                        ),
                ),
        );

    // Interactive plot (Transfer Curve or Activity History)
    let plot_shape = match s.view_mode {
        RuneViewMode::Curve => transfer_curve_shape(s, plot_w, plot_h),
        RuneViewMode::Activity => activity_shape(s, plot_w, plot_h),
    };
    let mut plot_box = el()
        .key("plot")
        .size(plot_w, plot_h)
        .border(1.0, GRID_MAJ)
        .child(canvas(plot_shape).size(plot_w, plot_h));

    if s.view_mode == RuneViewMode::Curve {
        let s1x = (plot_x(plot_w, s.stage1_db) - 10.0).clamp(0.0, plot_w - 20.0);
        let s1y = (plot_y(plot_h, s.stage1_db) - 10.0).clamp(0.0, plot_h - 20.0);
        let s2x = (plot_x(plot_w, s.stage2_db) - 10.0).clamp(0.0, plot_w - 20.0);
        let s2y = (plot_y(plot_h, s.stage2_db) - 10.0).clamp(0.0, plot_h - 20.0);
        plot_box = plot_box
            .child(
                el()
                    .key("s1_handle")
                    .absolute(s1x, s1y)
                    .size(20.0, 20.0)
                    .on_drag(move |s: &mut RuneState, d: &mut Drag, _: &mut Tx| {
                        match d.phase {
                            Phase::Down => d.data = plot_x(plot_w, s.stage1_db),
                            Phase::Move => {
                                let nx = ((d.data + d.dx) / plot_w).clamp(0.0, 1.0);
                                s.stage1_db = MIN_IN_DB + unwarp(nx) * (-MIN_IN_DB);
                                s.refresh_demo_meters();
                            }
                            Phase::Up => {}
                        }
                    }),
            )
            .child(
                el()
                    .key("s2_handle")
                    .absolute(s2x, s2y)
                    .size(20.0, 20.0)
                    .on_drag(move |s: &mut RuneState, d: &mut Drag, _: &mut Tx| {
                        match d.phase {
                            Phase::Down => d.data = plot_x(plot_w, s.stage2_db),
                            Phase::Move => {
                                let nx = ((d.data + d.dx) / plot_w).clamp(0.0, 1.0);
                                s.stage2_db = MIN_IN_DB + unwarp(nx) * (-MIN_IN_DB);
                                s.refresh_demo_meters();
                            }
                            Phase::Up => {}
                        }
                    }),
            );
    } else {
        plot_box = plot_box.child(
            el()
                .absolute(5.0, 5.0)
                .px(5.0)
                .py(2.0)
                .radius(2.0)
                .fill(rgba(0x0a, 0x0d, 0x12, 0.82))
                .child(
                    text("ACTIVITY · IN / OUT / GR")
                        .font(TextStyle::new(8.0, 500.0))
                        .color(DIM),
                ),
        );
    }

    let axis_footer = if s.view_mode == RuneViewMode::Curve {
        let mut axis = el().size(plot_w, 12.0);
        for db in [-60.0f32, -48.0, -36.0, -24.0, -12.0] {
            let x = (plot_x(plot_w, db) - 10.0).clamp(0.0, plot_w - 20.0);
            axis = axis.child(
                el().absolute(x, 0.0).w(20.0).center().child(
                    text(format!("{}", db as i32))
                        .font(TextStyle::new(7.5, 500.0))
                        .color(MUTED),
                ),
            );
        }
        axis
    } else {
        row()
            .w(plot_w)
            .h(12.0)
            .justify_between()
            .child(text("OLDER").font(TextStyle::new(7.5, 500.0)).color(MUTED))
            .child(text("NOW").font(TextStyle::new(7.5, 500.0)).color(MUTED))
    };

    let plot_col = col()
        .px(0.0)
        .py(0.0)
        .gap(3.0)
        .child(el().h(11.0))
        .child(plot_box)
        .child(axis_footer);

    let gr_col = col()
        .items_center()
        .gap(5.0)
        .child(text("GR").font(TextStyle::new(9.0, 600.0)).color(TEXT_2))
        .child(
            el()
                .size(16.0, meter_h)
                .radius(2.0)
                .fill(INK_950)
                .border(1.0, INK_600)
                .child(canvas(gr_meter_shape(s.gr1_db, s.gr2_db, 16.0, meter_h)).size(16.0, meter_h)),
        );

    let out_col = col()
        .items_center()
        .gap(5.0)
        .child(text("OUT").font(TextStyle::new(9.0, 600.0)).color(TEXT_2))
        .child(
            el()
                .size(18.0, meter_h)
                .radius(2.0)
                .fill(INK_950)
                .border(1.0, INK_600)
                .child(canvas(level_meter_shape(out_db, 18.0, meter_h)).size(18.0, meter_h)),
        );

    let curve_active = s.view_mode == RuneViewMode::Curve;
    let display_bar = row()
        .w_full()
        .h(33.0)
        .px(10.0)
        .py(0.0)
        .fill(BAR_BG)
        .items_center()
        .justify_between()
        .child(
            row()
                .items_center()
                .gap(5.0)
                .child(
                    el()
                        .key("tab_curve")
                        .size(28.0, 22.0)
                        .radius(3.0)
                        .center()
                        .fill(if curve_active { INK_700 } else { BAR_BG })
                        .border(1.0, if curve_active { rgba(0x63, 0xc7, 0xf5, 0.55) } else { BAR_BG })
                        .motion(motion::SNAPPY)
                        .child(
                            canvas(curve_tab_icon(if curve_active { AMBER } else { MUTED }))
                                .size(16.0, 12.0),
                        )
                        .on_press(|s: &mut RuneState| s.view_mode = RuneViewMode::Curve),
                )
                .child(
                    el()
                        .key("tab_activity")
                        .size(28.0, 22.0)
                        .radius(3.0)
                        .center()
                        .fill(if !curve_active { INK_700 } else { BAR_BG })
                        .border(1.0, if !curve_active { rgba(0x63, 0xc7, 0xf5, 0.55) } else { BAR_BG })
                        .motion(motion::SNAPPY)
                        .child(
                            canvas(activity_tab_icon(if !curve_active { AMBER } else { MUTED }))
                                .size(16.0, 12.0),
                        )
                        .on_press(|s: &mut RuneState| s.view_mode = RuneViewMode::Activity),
                )
                .child(el().w(1.0).h(14.0).fill(RULE))
                .child(
                    text(if curve_active { "LOG" } else { "ENV" })
                        .font(TextStyle::new(8.5, 600.0))
                        .color(BLUE),
                ),
        )
        .child(
            row()
                .items_center()
                .gap(22.0)
                .child(
                    text(format!("IN {:.1}", s.in_db.clamp(-99.0, 99.0)))
                        .font(TextStyle::new(9.0, 500.0))
                        .color(TEXT_2),
                )
                .child(
                    text(format!("GR {:.1}", total_gr.clamp(-99.0, 0.0)))
                        .font(TextStyle::new(9.0, 600.0))
                        .color(AMBER),
                )
                .child(
                    text(format!("OUT {:.1}", out_db.clamp(-99.0, 99.0)))
                        .font(TextStyle::new(9.0, 600.0))
                        .color(GREEN),
                ),
        );

    let center_display = col()
        .w(424.0)
        .h(272.0)
        .radius(4.0)
        .clip_rounded(4.0)
        .fill(INK_950)
        .border(1.0, RULE)
        .justify_between()
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(10.0)
                .justify_between()
                .child(in_col)
                .child(plot_col)
                .child(gr_col)
                .child(out_col),
        )
        .child(el().w_full().h(1.0).fill(RULE))
        .child(display_bar);

    // ── right rail: LINK, HPF, OUT TRIM ──────────────────────────────────────────────
    let out_norm = (s.out_db + 12.0) / 24.0;
    let out_knob = col()
        .items_center()
        .gap(4.0)
        .child(text("OUT TRIM").font(TextStyle::new(9.5, 700.0)).color(TEXT_2))
        .child(
            el()
                .key("out_trim")
                .size(52.0, 52.0)
                .center()
                .child(canvas(knob_shape(out_norm, BLUE, true, 52.0)).size(52.0, 52.0))
                .on_drag(|s: &mut RuneState, d: &mut Drag, _: &mut Tx| match d.phase {
                    Phase::Down => d.data = s.out_db,
                    Phase::Move => s.out_db = (d.data - d.dy * 0.14).clamp(-12.0, 12.0),
                    Phase::Up => {}
                })
                .on_double_press(|s: &mut RuneState| s.out_db = 0.0),
        )
        .child(
            text(format!("{:+.1} dB", s.out_db))
                .font(TextStyle::new(9.5, 500.0))
                .color(TEXT),
        );

    let right_rail = col()
        .w(116.0)
        .h_full()
        .px(12.0)
        .py(16.0)
        .items_center()
        .justify_between()
        .child(
            col()
                .gap(10.0)
                .child(flat_toggle("btn_link", "LINK".into(), s.link, |s| {
                    s.link = !s.link
                }))
                .child(flat_toggle(
                    "btn_hpf",
                    format!("HPF {:.0} Hz", s.hpf_hz),
                    s.hpf_on,
                    |s| s.hpf_on = !s.hpf_on,
                )),
        )
        .child(out_knob);

    // ── outer bezel ──────────────────────────────────────────────────────────────────
    let window = col()
        .size(WIDTH - 16.0, HEIGHT - 16.0)
        .radius(6.0)
        .clip_rounded(6.0)
        .fill(INK_900)
        .border(1.0, RULE)
        .child(header)
        .child(el().w_full().h(1.0).fill(RULE))
        .child(
            row()
                .w_full()
                .h(HEIGHT - 16.0 - 33.0)
                .items_center()
                .child(left_rail)
                .child(center_display)
                .child(right_rail),
        );

    el().key("root")
        .size(WIDTH, HEIGHT)
        .fill(CANVAS_BG)
        .center()
        .child(window)
}

/// Builds a Rune `AppSpec` ready for headless `--snap`, standalone desktop preview, or
/// `rune::embed::LayerHost::from_window_handle` inside a VST3/CLAP host window.
pub fn app_spec() -> AppSpec<RuneState> {
    AppSpec {
        scenes: &[("activity", |s: &mut RuneState| {
            s.view_mode = RuneViewMode::Activity;
        })],
        ..AppSpec::new("Lupit Phase Expander", (WIDTH, HEIGHT), RuneState::default, view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn runtime() -> Runtime<RuneState> {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(RuneState::default(), view, (WIDTH, HEIGHT), env);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn toggles_and_tabs_respond_headlessly() {
        let mut rt = runtime();
        assert!(rt.state.link);
        assert!(rt.state.hpf_on);
        assert_eq!(rt.state.view_mode, RuneViewMode::Curve);

        let (lx, ly) = rt.find("btn_link").expect("btn_link present");
        rt.pointer_down(lx, ly);
        rt.pointer_up(lx, ly);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.link);

        let (hx, hy) = rt.find("btn_hpf").expect("btn_hpf present");
        rt.pointer_down(hx, hy);
        rt.pointer_up(hx, hy);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.hpf_on);

        let (ax, ay) = rt.find("tab_activity").expect("tab_activity present");
        rt.pointer_down(ax, ay);
        rt.pointer_up(ax, ay);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.view_mode, RuneViewMode::Activity);
    }

    #[test]
    fn dragging_stage1_knob_changes_threshold() {
        let mut rt = runtime();
        let before = rt.state.stage1_db;
        let (kx, ky) = rt.find("stage1").expect("stage1 knob present");
        rt.pointer_down(kx, ky);
        rt.pointer_move(kx, ky - 30.0);
        rt.pointer_up(kx, ky - 30.0);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.stage1_db > before + 5.0,
            "expected drag up to raise stage1_db: {before} -> {}",
            rt.state.stage1_db
        );
    }
}
