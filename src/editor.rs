//! Interface: the deck (reels, VU meters, heads) above the controls.

use crate::i18n::{Lang, Strings};
use crate::machine::{Settings, SILENCE, ZERO_VU};
use crate::presets::{self, Preset, PRESETS};
use crate::{BobineParams, LimiterParam, Meters};
use nih_plug::prelude::{Editor, Enum, EnumParam, Param, ParamSetter};
use nih_plug_egui::create_egui_editor;
use nih_plug_egui::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2,
};
use std::f32::consts::{PI, TAU};
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub const WIDTH: u32 = 996;
pub const HEIGHT: u32 = 540;

const HEADER: f32 = 46.0;
const DECK_BOTTOM: f32 = 296.0;
const HINTS: f32 = 26.0;

const FACE: Color32 = Color32::from_rgb(38, 35, 32);
const FACE_LIGHT: Color32 = Color32::from_rgb(52, 48, 44);
const DECK: Color32 = Color32::from_rgb(23, 21, 19);
const DECK_EDGE: Color32 = Color32::from_rgb(12, 11, 10);
const TEXT: Color32 = Color32::from_rgb(234, 226, 210);
const TEXT_DIM: Color32 = Color32::from_rgb(152, 143, 128);
const AMBER: Color32 = Color32::from_rgb(238, 166, 62);
const RED: Color32 = Color32::from_rgb(214, 72, 52);
const BUTTON: Color32 = Color32::from_rgb(58, 53, 48);
const BUTTON_HOVER: Color32 = Color32::from_rgb(76, 70, 63);
const ALUMINIUM: Color32 = Color32::from_rgb(172, 168, 159);
const ALUMINIUM_LIGHT: Color32 = Color32::from_rgb(208, 204, 195);
const ALUMINIUM_DARK: Color32 = Color32::from_rgb(110, 106, 99);
const OXIDE: Color32 = Color32::from_rgb(54, 37, 27);
const OXIDE_LIGHT: Color32 = Color32::from_rgb(74, 52, 38);
const METER_FACE: Color32 = Color32::from_rgb(240, 226, 184);
const METER_INK: Color32 = Color32::from_rgb(34, 28, 24);

/// Radius of a reel, in points, and of the tape wound on the supply and take-up reels.
const REEL: f32 = 92.0;
const PACKS: [f32; 2] = [74.0, 56.0];
/// The reel stands for a 10.5 inch one: inches per point.
const INCHES_PER_POINT: f32 = 5.25 / REEL;
/// Peak level that lights the lamp of a meter: 16 dB above the peak of a sine at 0 VU, −2 dBFS on
/// the tape, where the reference tape holds a peak down by some 3 dB. Music that reads 0 VU peaks some 10 dB
/// above it, so the lamp stays off at the working level and comes on when the tape is pushed.
const LAMP_LEVEL: f32 = ZERO_VU as f32 * 6.31;

/// Bottom of the output meter, in dBFS, and gain reduction that fills the bar of the glue, in
/// decibels.
const METER_FLOOR_DB: f32 = -48.0;
const REDUCTION_FULL_DB: f32 = 12.0;

/// Seconds between two repaints while nothing moves.
const IDLE_REFRESH: f64 = 0.2;

struct State {
    params: Arc<BobineParams>,
    meters: Arc<Meters>,
    text: &'static Strings,
    /// Where the needles are, on the VU scale (1 is 0 VU).
    needles: [f32; 2],
    /// Brightness of the lamps, 0 to 1.
    lamps: [f32; 2],
    /// Rotation of the reels, in radians, and how fast they turn (0 stopped, 1 at speed).
    angles: [f32; 2],
    roll: f32,
    /// Output level of each track, in dBFS: what the bars show, falling back steadily.
    output_bars: [f32; 2],
    /// Highest output level lately, in dBFS, and for how long it has been held.
    output_hold: (f32, f32),
    /// Whether the output went over full scale since the light was last put out.
    clipped: bool,
    /// Gain reduction of the glue, in decibels (0 or less): what the bar shows, then the deepest
    /// lately and for how long it has been held.
    reduction_bar: f32,
    reduction_hold: (f32, f32),
    /// Whether something on the deck or in the meters is still moving in this frame.
    moving: bool,
    /// The controls as they were last drawn: the host may move them while nothing else does.
    drawn: Option<(Settings, bool)>,
    /// When a repaint was last asked for, on the clock of the interface.
    painted: f64,
    /// `BOBINE_DEMO=1` moves the meters and the reels without a host, to work on the interface.
    demo: bool,
    /// `BOBINE_DEMO=menu` also keeps the preset menu open.
    demo_menu: bool,
    /// `BOBINE_DEMO=still` stops the deck instead, as in a host whose transport is stopped (the
    /// standalone binary always plays), to check that the interface comes to rest.
    demo_still: bool,
    /// For the screenshots: the limiter is drawn on the third position of the valves.
    demo_valves: bool,
}

fn stroke(width: f32, color: Color32) -> Stroke {
    Stroke::new(width, color)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let channel = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(channel(a.r(), b.r()), channel(a.g(), b.g()), channel(a.b(), b.b()))
}

/// Point at `radius` from `center`; the angle turns clockwise from the right, as on the screen.
fn polar(center: Pos2, radius: f32, angle: f32) -> Pos2 {
    center + radius * vec2(angle.cos(), angle.sin())
}

fn arc(center: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
    let steps = (((to - from).abs() * radius / 3.0).ceil() as usize).max(2);
    (0..=steps)
        .map(|step| polar(center, radius, from + (to - from) * step as f32 / steps as f32))
        .collect()
}

pub fn create(params: Arc<BobineParams>, meters: Arc<Meters>) -> Option<Box<dyn Editor>> {
    create_egui_editor(
        params.editor_state.clone(),
        State {
            params,
            meters,
            text: Lang::system().strings(),
            needles: [0.0; 2],
            lamps: [0.0; 2],
            angles: [0.0, 0.9],
            roll: 0.0,
            output_bars: [METER_FLOOR_DB; 2],
            output_hold: (METER_FLOOR_DB, 0.0),
            clipped: false,
            reduction_bar: 0.0,
            reduction_hold: (0.0, 0.0),
            moving: false,
            drawn: None,
            painted: 0.0,
            demo: std::env::var("BOBINE_DEMO").is_ok_and(|value| !value.is_empty() && value != "still"),
            demo_still: std::env::var("BOBINE_DEMO").is_ok_and(|value| value == "still"),
            demo_menu: std::env::var("BOBINE_DEMO").is_ok_and(|value| value == "menu"),
            demo_valves: std::env::var("BOBINE_DEMO").is_ok_and(|value| value == "valves"),
        },
        |ctx, _| {
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = FACE;
            visuals.window_fill = Color32::from_rgb(30, 27, 25);
            visuals.window_stroke = stroke(1.0, FACE_LIGHT);
            visuals.override_text_color = Some(TEXT);
            ctx.set_visuals(visuals);
        },
        move |ctx, setter, state| {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(FACE))
                .show(ctx, |ui| {
                    state.text = Lang::from_setting(&state.params.language.read()).strings();
                    let shown = (state.params.settings(), state.params.link.value());
                    state.moving = state.demo || state.drawn != Some(shown);
                    state.drawn = Some(shown);
                    let full = ui.max_rect();
                    let (header_rect, rest) = full.split_top_bottom_at_y(full.top() + HEADER);
                    let (deck_rect, rest) = rest.split_top_bottom_at_y(full.top() + DECK_BOTTOM);
                    let (controls_rect, hints_rect) = rest.split_top_bottom_at_y(rest.bottom() - HINTS);
                    header(ui, setter, state, header_rect);
                    deck(ui, state, deck_rect);
                    controls(ui, setter, state, controls_rect);
                    ui.painter().text(
                        hints_rect.center() - vec2(0.0, 3.0),
                        Align2::CENTER_CENTER,
                        state.text.hints,
                        FontId::proportional(11.0),
                        mix(TEXT_DIM, FACE, 0.25),
                    );
                });
            // The meters and the reels move without any user action: the interface is drawn again
            // at once while they do. At rest it is only drawn a few times per second (the mouse and
            // the keyboard wake it up by themselves). This function still runs at every frame of
            // the window, so sound coming back is seen at once; asking at each of them for a later
            // repaint would push it back for ever, hence the clock kept here.
            let now = ctx.input(|input| input.time);
            if state.moving || now - state.painted >= IDLE_REFRESH {
                state.painted = now;
                ctx.request_repaint();
            }
        },
    )
}

/// A small reel, as in `docs/logo.svg`.
fn draw_logo(painter: &egui::Painter, center: Pos2, radius: f32) {
    painter.circle_filled(center, radius, AMBER);
    for spoke in 0..3 {
        let angle = -PI / 2.0 + spoke as f32 * TAU / 3.0;
        painter.circle_filled(polar(center, radius * 0.56, angle), radius * 0.24, FACE);
    }
    painter.circle_filled(center, radius * 0.16, FACE);
}

/// Button that stays lit while `on` is true.
fn toggle(ui: &mut egui::Ui, rect: Rect, id: &str, label: &str, on: bool) -> egui::Response {
    let response = ui.interact(rect, ui.id().with(id), Sense::click());
    let fill = match (on, response.hovered()) {
        (true, false) => AMBER,
        (true, true) => mix(AMBER, Color32::WHITE, 0.15),
        (false, true) => BUTTON_HOVER,
        (false, false) => BUTTON,
    };
    ui.painter().rect_filled(rect, 6.0, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        if on { Color32::from_rgb(32, 22, 8) } else { TEXT },
    );
    response
}

fn header(ui: &mut egui::Ui, setter: &ParamSetter, state: &mut State, rect: Rect) {
    let text = state.text;
    let painter = ui.painter().clone();
    let middle = rect.center().y;
    draw_logo(&painter, pos2(rect.left() + 30.0, middle), 11.0);
    let name = painter.text(
        pos2(rect.left() + 50.0, middle),
        Align2::LEFT_CENTER,
        "Bobine",
        FontId::proportional(19.0),
        TEXT,
    );
    painter.text(
        pos2(name.right() + 10.0, middle + 2.0),
        Align2::LEFT_CENTER,
        text.subtitle,
        FontId::proportional(12.0),
        TEXT_DIM,
    );

    preset_menu(ui, setter, state, pos2(rect.left() + 262.0, middle - 13.0));

    let language_rect = Rect::from_min_size(pos2(rect.right() - 58.0, middle - 13.0), vec2(40.0, 26.0));
    let language = Lang::from_setting(&state.params.language.read());
    if toggle(ui, language_rect, "language", &language.code().to_uppercase(), false)
        .on_hover_text(text.language_tip)
        .clicked()
    {
        *state.params.language.write() = language.next().code().to_owned();
    }

    let link = &state.params.link;
    let link_rect = Rect::from_min_size(pos2(language_rect.left() - 122.0, middle - 13.0), vec2(112.0, 26.0));
    if toggle(ui, link_rect, "link", text.link, link.value())
        .on_hover_text(text.link_tip)
        .clicked()
    {
        setter.begin_set_parameter(link);
        setter.set_parameter(link, !link.value());
        setter.end_set_parameter(link);
    }
}

/// Input gain, in decibels, that brings the loud passages of the track to `target` VU on the tape.
/// `None` until the audio thread has measured the track.
fn input_for(meters: &Meters, target: f32) -> Option<f32> {
    let source = meters.source.load(Ordering::Relaxed);
    (source as f64 > SILENCE).then(|| (target - 20.0 * source.log10()).clamp(-12.0, 24.0))
}

/// Puts the controls where a preset wants them. The output level and the gain link stay as they
/// are. The input follows the level measured on the track, if there is one.
fn apply_preset(setter: &ParamSetter, params: &BobineParams, meters: &Meters, preset: &Preset) {
    fn set<P: Param>(setter: &ParamSetter, param: &P, value: P::Plain) {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, value);
        setter.end_set_parameter(param);
    }
    let input = input_for(meters, preset.input_db).unwrap_or(preset.input_db);
    set(setter, &params.input, input);
    set(setter, &params.speed, preset.speed.into());
    set(setter, &params.formula, preset.formula.into());
    set(setter, &params.lows, preset.lows);
    set(setter, &params.highs, preset.highs);
    set(setter, &params.flutter, preset.flutter);
    set(setter, &params.hiss, preset.hiss);
    set(setter, &params.mix, preset.mix);
    set(setter, &params.warmth, preset.warmth);
    set(setter, &params.glue, preset.glue);
    set(setter, &params.limiter, preset.limiter.into());
    set(setter, &params.iron, 1.0);
}

/// A small arrow button; `forward` points it to the right.
fn arrow(ui: &mut egui::Ui, rect: Rect, id: &str, forward: bool) -> egui::Response {
    let response = ui.interact(rect, ui.id().with(id), Sense::click());
    let fill = if response.hovered() { BUTTON_HOVER } else { BUTTON };
    ui.painter().rect_filled(rect, 6.0, fill);
    let (center, side) = (rect.center(), if forward { 1.0 } else { -1.0 });
    ui.painter().add(Shape::line(
        vec![
            center + vec2(-2.5 * side, -5.0),
            center + vec2(2.5 * side, 0.0),
            center + vec2(-2.5 * side, 5.0),
        ],
        stroke(1.8, TEXT),
    ));
    response
}

/// The preset menu, between two arrows that step through the presets.
fn preset_menu(ui: &mut egui::Ui, setter: &ParamSetter, state: &mut State, origin: Pos2) {
    const WIDTH: f32 = 214.0;
    const ROW: f32 = 25.0;
    let text = state.text;
    let params = state.params.clone();
    let current = presets::current(&params.settings());
    let mut chosen = None;

    let previous_rect = Rect::from_min_size(origin, vec2(26.0, 26.0));
    let menu_rect = Rect::from_min_size(origin + vec2(30.0, 0.0), vec2(WIDTH, 26.0));
    let next_rect = Rect::from_min_size(origin + vec2(34.0 + WIDTH, 0.0), vec2(26.0, 26.0));
    if arrow(ui, previous_rect, "previous preset", false)
        .on_hover_text(text.previous_tip)
        .clicked()
    {
        chosen = Some(current.map_or(PRESETS.len() - 1, |index| (index + PRESETS.len() - 1) % PRESETS.len()));
    }
    if arrow(ui, next_rect, "next preset", true)
        .on_hover_text(text.next_tip)
        .clicked()
    {
        chosen = Some(current.map_or(0, |index| (index + 1) % PRESETS.len()));
    }

    let popup = ui.id().with("preset menu");
    if state.demo_menu {
        ui.memory_mut(|memory| memory.open_popup(popup));
    }
    let open = ui.memory(|memory| memory.is_popup_open(popup));
    let response = ui.interact(menu_rect, ui.id().with("preset button"), Sense::click());
    if response.clicked() {
        ui.memory_mut(|memory| memory.toggle_popup(popup));
    }
    let lit = open || response.hovered();
    ui.painter().rect_filled(menu_rect, 6.0, Color32::from_rgb(24, 22, 20));
    ui.painter().rect_stroke(
        menu_rect,
        6.0,
        stroke(1.0, if lit { mix(FACE_LIGHT, AMBER, 0.6) } else { FACE_LIGHT }),
        StrokeKind::Inside,
    );
    ui.painter().text(
        menu_rect.left_center() + vec2(11.0, 0.0),
        Align2::LEFT_CENTER,
        current.map_or(text.custom, |index| text.presets[index]),
        FontId::proportional(12.5),
        if current.is_some() { TEXT } else { TEXT_DIM },
    );
    let chevron = menu_rect.right_center() - vec2(14.0, 0.0);
    ui.painter().add(Shape::line(
        vec![
            chevron + vec2(-4.5, -2.0),
            chevron + vec2(0.0, 2.5),
            chevron + vec2(4.5, -2.0),
        ],
        stroke(1.6, if lit { AMBER } else { TEXT_DIM }),
    ));
    let response = if open {
        response
    } else {
        response.on_hover_text(text.preset_tip)
    };

    egui::popup_below_widget(ui, popup, &response, egui::PopupCloseBehavior::CloseOnClick, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for (index, name) in text.presets.iter().enumerate() {
            let (row, row_response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
            let on = current == Some(index);
            if row_response.hovered() {
                ui.painter().rect_filled(row, 5.0, BUTTON);
            }
            if on {
                ui.painter()
                    .circle_filled(row.left_center() + vec2(9.0, 0.0), 2.5, AMBER);
            }
            ui.painter().text(
                row.left_center() + vec2(20.0, 0.0),
                Align2::LEFT_CENTER,
                *name,
                FontId::proportional(12.5),
                if on { AMBER } else { TEXT },
            );
            if row_response.clicked() {
                chosen = Some(index);
            }
        }
    });

    if let Some(index) = chosen {
        apply_preset(setter, &params, &state.meters, &PRESETS[index]);
    }
}

/// Where a line from `point` touches the circle, on the lower side.
fn tangent(center: Pos2, radius: f32, point: Pos2, clockwise: bool) -> Pos2 {
    let to_point = point - center;
    let spread = (radius / to_point.length()).clamp(-1.0, 1.0).acos();
    let direction = to_point.y.atan2(to_point.x);
    polar(
        center,
        radius,
        if clockwise {
            direction + spread
        } else {
            direction - spread
        },
    )
}

fn draw_reel(painter: &egui::Painter, center: Pos2, pack: f32, angle: f32) {
    // Shadow on the deck.
    painter.circle_filled(center + vec2(0.0, 5.0), REEL + 3.0, Color32::from_black_alpha(90));
    painter.circle_filled(center, REEL, Color32::from_rgb(30, 28, 26));
    // The tape, with a few turns catching the light.
    painter.circle_filled(center, pack, OXIDE);
    for ring in 1..4 {
        let radius = REEL * 0.3 + (pack - REEL * 0.3) * ring as f32 / 4.0;
        painter.circle_stroke(center, radius, stroke(1.0, mix(OXIDE, OXIDE_LIGHT, 0.5)));
    }
    painter.circle_stroke(center, pack - 0.5, stroke(1.5, OXIDE_LIGHT));

    // Three spokes of the flange, wider at the hub.
    for spoke in 0..3 {
        let middle = angle + spoke as f32 * TAU / 3.0;
        let (inner, outer) = (REEL * 0.24, REEL - 4.0);
        let points = vec![
            polar(center, inner, middle - 0.62),
            polar(center, outer, middle - 0.17),
            polar(center, outer, middle + 0.17),
            polar(center, inner, middle + 0.62),
        ];
        painter.add(Shape::convex_polygon(points, ALUMINIUM, stroke(1.0, ALUMINIUM_DARK)));
        // A slot in each spoke, as on a metal reel.
        painter.line_segment(
            [polar(center, REEL * 0.42, middle), polar(center, REEL * 0.8, middle)],
            stroke(3.0, mix(ALUMINIUM, ALUMINIUM_DARK, 0.75)),
        );
    }
    painter.circle_stroke(center, REEL - 3.5, stroke(7.0, ALUMINIUM));
    painter.circle_stroke(center, REEL, stroke(1.0, ALUMINIUM_DARK));
    painter.circle_stroke(center, REEL - 7.0, stroke(1.0, ALUMINIUM_DARK));

    // Hub, with the three notches that hold the reel.
    painter.circle_filled(center, REEL * 0.3, ALUMINIUM_LIGHT);
    painter.circle_stroke(center, REEL * 0.3, stroke(1.0, ALUMINIUM_DARK));
    painter.circle_stroke(center, REEL * 0.2, stroke(1.0, ALUMINIUM));
    for notch in 0..3 {
        let direction = angle + PI / 3.0 + notch as f32 * TAU / 3.0;
        painter.circle_filled(polar(center, REEL * 0.14, direction), REEL * 0.035, DECK_EDGE);
    }
    painter.circle_filled(center, REEL * 0.075, Color32::from_rgb(44, 41, 38));
    painter.circle_filled(center, REEL * 0.03, ALUMINIUM_LIGHT);
}

/// Marks of a VU scale, in VU.
const VU_MARKS: [i32; 11] = [-20, -10, -7, -5, -3, -2, -1, 0, 1, 2, 3];
/// Half the sweep of the needle, in radians.
const VU_SWEEP: f32 = 0.66;

/// Position on the scale, from 0 (rest) to 1 (+3 VU), of a level where 1 is 0 VU. A VU scale is
/// linear in voltage.
fn vu_position(level: f32) -> f32 {
    (level / 1.4125).clamp(0.0, 1.06)
}

fn draw_meter(painter: &egui::Painter, rect: Rect, level: f32, lamp: f32, channel: &str) {
    painter.rect_filled(rect.expand(6.0), 9.0, DECK_EDGE);
    painter.rect_stroke(rect.expand(6.0), 9.0, stroke(1.0, FACE_LIGHT), StrokeKind::Outside);
    painter.rect_filled(rect, 4.0, METER_FACE);
    // Warmer towards the edges, as a lit meter is.
    painter.rect_stroke(
        rect.shrink(1.5),
        4.0,
        stroke(3.0, Color32::from_rgb(226, 206, 156)),
        StrokeKind::Inside,
    );
    let painter = painter.with_clip_rect(rect);

    let pivot = pos2(rect.center().x, rect.bottom() + 36.0);
    let length = rect.height() + 36.0 - 30.0;
    // Angle from the vertical for a position on the scale.
    let at = |position: f32, radius: f32| {
        let angle = -VU_SWEEP + 2.0 * VU_SWEEP * position;
        pivot + radius * vec2(angle.sin(), -angle.cos())
    };
    let sweep = |from: f32, to: f32, radius: f32| -> Vec<Pos2> {
        (0..=32)
            .map(|step| at(from + (to - from) * step as f32 / 32.0, radius))
            .collect()
    };
    let zero = vu_position(1.0);
    painter.add(Shape::line(
        sweep(vu_position(0.1), zero, length),
        stroke(1.5, METER_INK),
    ));
    painter.add(Shape::line(sweep(zero, 1.0, length + 1.5), stroke(4.5, RED)));
    for mark in VU_MARKS {
        let position = vu_position(10f32.powf(mark as f32 / 20.0));
        let color = if mark > 0 { RED } else { METER_INK };
        let major = matches!(mark, -20 | -10 | -5 | 0 | 3);
        painter.line_segment(
            [
                at(position, length),
                at(position, length + if major { 9.0 } else { 6.0 }),
            ],
            stroke(if major { 1.6 } else { 1.1 }, color),
        );
        painter.text(
            at(position, length + 17.0),
            Align2::CENTER_CENTER,
            mark.abs().to_string(),
            FontId::proportional(9.5),
            color,
        );
    }
    painter.text(
        at(-0.045, length + 17.0),
        Align2::CENTER_CENTER,
        "−",
        FontId::proportional(11.0),
        METER_INK,
    );
    painter.text(
        at(1.055, length + 17.0),
        Align2::CENTER_CENTER,
        "+",
        FontId::proportional(11.0),
        RED,
    );
    painter.text(
        pos2(rect.center().x, rect.top() + 80.0),
        Align2::CENTER_CENTER,
        "VU",
        FontId::proportional(17.0),
        METER_INK,
    );
    painter.text(
        pos2(rect.left() + 12.0, rect.bottom() - 26.0),
        Align2::LEFT_CENTER,
        channel,
        FontId::proportional(12.0),
        mix(METER_INK, METER_FACE, 0.3),
    );

    // Lamp: lights up when the tape saturates heavily.
    let lamp_center = pos2(rect.right() - 15.0, rect.bottom() - 27.0);
    if lamp > 0.02 {
        painter.circle_filled(
            lamp_center,
            9.0,
            Color32::from_rgba_unmultiplied(255, 70, 40, (lamp * 70.0) as u8),
        );
    }
    painter.circle_filled(
        lamp_center,
        4.5,
        mix(Color32::from_rgb(112, 44, 34), Color32::from_rgb(255, 84, 52), lamp),
    );
    painter.circle_stroke(lamp_center, 4.5, stroke(1.0, METER_INK));

    // Needle and its shadow, then the cover that hides the pivot.
    let position = vu_position(level);
    painter.line_segment(
        [
            at(position, 20.0) + vec2(2.0, 2.0),
            at(position, length + 7.0) + vec2(2.0, 2.0),
        ],
        stroke(2.0, Color32::from_black_alpha(40)),
    );
    painter.line_segment([at(position, 20.0), at(position, length + 7.0)], stroke(1.6, METER_INK));
    let cover = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 15.0), rect.max);
    painter.rect_filled(cover, 0.0, Color32::from_rgb(30, 27, 25));
    painter.line_segment(
        [cover.left_top(), cover.right_top()],
        stroke(1.0, Color32::from_rgb(70, 64, 58)),
    );
}

fn deck(ui: &mut egui::Ui, state: &mut State, rect: Rect) {
    let text = state.text;
    let dt = ui.input(|input| input.stable_dt).min(0.1);
    let time = ui.input(|input| input.time) as f32;

    // Levels: from the audio thread, or made up for the demo.
    let mono = state.meters.mono.load(Ordering::Relaxed);
    let mut levels = [0.0f32; 2];
    let mut peaks = [0.0f32; 2];
    for track in 0..2 {
        levels[track] = state.meters.vu[track].load(Ordering::Relaxed);
        peaks[track] = state.meters.peak[track].swap(0.0, Ordering::Relaxed);
    }
    let mut rolling = state.meters.rolling.load(Ordering::Relaxed);
    if state.demo_still {
        rolling = false;
    }
    if state.demo {
        rolling = true;
        levels = [
            0.86 + 0.2 * (time * 2.3).sin() * (time * 0.7).cos(),
            0.74 + 0.22 * (time * 1.9 + 1.0).sin() * (time * 0.9).cos(),
        ];
        peaks = [if (time * 0.5).sin() > 0.8 { 0.9 } else { 0.0 }, 0.0];
    }
    for track in 0..2 {
        // The audio thread already gives the meter its 300 ms; this only smooths between frames.
        state.needles[track] += (levels[track] - state.needles[track]) * (1.0 - (-dt / 0.03).exp());
        let lit = if peaks[track] >= LAMP_LEVEL { 1.0 } else { 0.0 };
        state.lamps[track] = f32::max(lit, state.lamps[track] - dt / 0.35);
    }

    // Reels: the tape leaves the left one from below and runs to the right.
    let speed = state.params.speed.value();
    let inches_per_second = match speed {
        crate::SpeedParam::Slow => 7.5,
        crate::SpeedParam::Medium => 15.0,
        crate::SpeedParam::Fast => 30.0,
    };
    let target = if rolling { 1.0 } else { 0.0 };
    state.roll += (target - state.roll) * (1.0 - (-dt / 0.35).exp());
    for (angle, pack) in state.angles.iter_mut().zip(PACKS) {
        *angle = (*angle - state.roll * inches_per_second / (pack * INCHES_PER_POINT) * dt).rem_euclid(TAU);
    }
    // Still moving: the reels, a needle away from where it is going, a lamp going out.
    state.moving |= rolling || state.roll > 0.002;
    for track in 0..2 {
        state.moving |= (levels[track] - state.needles[track]).abs() > 0.002 || state.lamps[track] > 0.0;
    }

    let painter = ui.painter().clone();
    let panel = Rect::from_min_max(rect.min + vec2(14.0, 4.0), rect.max - vec2(14.0, 8.0));
    painter.rect_filled(panel, 10.0, DECK);
    painter.rect_stroke(panel, 10.0, stroke(1.0, DECK_EDGE), StrokeKind::Inside);
    painter.line_segment(
        [
            panel.left_bottom() + vec2(10.0, 0.5),
            panel.right_bottom() + vec2(-10.0, 0.5),
        ],
        stroke(1.0, FACE_LIGHT),
    );

    let middle = panel.center().x;
    let reels = [
        pos2(panel.left() + 112.0, panel.top() + 118.0),
        pos2(panel.right() - 112.0, panel.top() + 118.0),
    ];
    let tape_y = panel.bottom() - 30.0;
    let rollers = [pos2(middle - 202.0, tape_y - 7.0), pos2(middle + 202.0, tape_y - 7.0)];

    // Tape path: supply reel, roller, heads, roller, take-up reel.
    let tape = stroke(2.5, OXIDE_LIGHT);
    let below = |roller: Pos2| roller + vec2(0.0, 7.0);
    painter.line_segment(
        [tangent(reels[0], PACKS[0], below(rollers[0]), true), below(rollers[0])],
        tape,
    );
    painter.line_segment([below(rollers[0]), below(rollers[1])], tape);
    painter.line_segment(
        [below(rollers[1]), tangent(reels[1], PACKS[1], below(rollers[1]), false)],
        tape,
    );
    for roller in rollers {
        painter.circle_filled(roller, 7.0, ALUMINIUM);
        painter.circle_stroke(roller, 7.0, stroke(1.0, ALUMINIUM_DARK));
        painter.circle_filled(roller, 2.0, ALUMINIUM_DARK);
    }

    // Head block: erase, record, playback.
    let block = Rect::from_min_max(pos2(middle - 78.0, tape_y - 34.0), pos2(middle + 78.0, tape_y - 6.0));
    painter.rect_filled(block, 5.0, Color32::from_rgb(58, 55, 51));
    painter.rect_stroke(
        block,
        5.0,
        stroke(1.0, Color32::from_rgb(84, 80, 74)),
        StrokeKind::Inside,
    );
    for head in [-44.0, 0.0, 44.0] {
        let body = Rect::from_min_max(
            pos2(middle + head - 12.0, tape_y - 16.0),
            pos2(middle + head + 12.0, tape_y - 1.0),
        );
        painter.rect_filled(body, 3.0, ALUMINIUM);
        painter.rect_stroke(body, 3.0, stroke(1.0, ALUMINIUM_DARK), StrokeKind::Inside);
        painter.line_segment(
            [pos2(middle + head, tape_y - 9.0), pos2(middle + head, tape_y - 1.0)],
            stroke(1.0, ALUMINIUM_DARK),
        );
    }
    painter.text(
        pos2(middle, block.top() + 9.0),
        Align2::CENTER_CENTER,
        format!("{inches_per_second} ips"),
        FontId::proportional(10.5),
        TEXT_DIM,
    );

    for (index, center) in reels.into_iter().enumerate() {
        draw_reel(&painter, center, PACKS[index], state.angles[index]);
    }

    // Meters.
    let size = vec2(196.0, 124.0);
    let top = panel.top() + 22.0;
    let meters: Vec<(Rect, usize, &str)> = if mono {
        vec![(Rect::from_min_size(pos2(middle - size.x / 2.0, top), size), 0, "")]
    } else {
        vec![
            (
                Rect::from_min_size(pos2(middle - size.x - 13.0, top), size),
                0,
                text.left,
            ),
            (Rect::from_min_size(pos2(middle + 13.0, top), size), 1, text.right),
        ]
    };
    for (meter, track, channel) in meters {
        draw_meter(&painter, meter, state.needles[track], state.lamps[track], channel);
        ui.interact(meter, ui.id().with(("meter", track)), Sense::hover())
            .on_hover_text(text.meter_tip);
    }
}

/// A level in decibels with a typographic sign, as the knobs show theirs, and its unit.
fn signed_db(db: f32, unit: &str) -> String {
    let rounded = (db * 10.0).round() / 10.0;
    if rounded > 0.0 {
        format!("+{rounded:.1} {unit}")
    } else if rounded < 0.0 {
        format!("−{:.1} {unit}", -rounded)
    } else {
        format!("0.0 {unit}")
    }
}

/// The groove of a small horizontal meter, then its lit part between two positions (0 at the left
/// end, 1 at the right end).
fn draw_bar(painter: &egui::Painter, rect: Rect, from: f32, to: f32, color: Color32) {
    painter.rect_filled(rect, 2.0, Color32::from_rgb(22, 20, 18));
    let at = |position: f32| rect.left() + rect.width() * position.clamp(0.0, 1.0);
    if at(to) - at(from) > 0.5 {
        let lit = Rect::from_min_max(pos2(at(from), rect.top()), pos2(at(to), rect.bottom()));
        painter.rect_filled(lit, 2.0, color);
    }
}

/// Under the Glue knob: how much the glue is bringing the level down. The bar grows from the right,
/// as the needle of a gain reduction meter falls back from its rest.
fn reduction_meter(ui: &mut egui::Ui, state: &mut State, center: Pos2) {
    let dt = ui.input(|input| input.stable_dt).min(0.1);
    let mut reduction = state.meters.reduction.swap(0.0, Ordering::Relaxed).min(0.0);
    if state.demo {
        let time = ui.input(|input| input.time) as f32;
        reduction = -3.2 - 2.4 * (time * 1.7).sin() * (time * 0.6).cos();
    }
    // Down at once, back up at 20 dB per second; the mark waits a second and a half, then follows.
    state.reduction_bar = reduction.min(state.reduction_bar + 20.0 * dt).min(0.0);
    let (hold, age) = &mut state.reduction_hold;
    if state.reduction_bar <= *hold {
        (*hold, *age) = (state.reduction_bar, 0.0);
    } else {
        *age += dt;
        if *age > 1.5 {
            *hold = (*hold + 12.0 * dt).min(state.reduction_bar);
        }
    }
    let hold = *hold;
    state.moving |= hold < 0.0;

    let rect = Rect::from_center_size(center, vec2(56.0, 5.0));
    let painter = ui.painter();
    let position = |db: f32| 1.0 + db / REDUCTION_FULL_DB;
    draw_bar(painter, rect, position(state.reduction_bar), 1.0, AMBER);
    if hold < -0.1 {
        let x = rect.left() + rect.width() * position(hold).clamp(0.0, 1.0);
        painter.line_segment(
            [pos2(x, rect.top() - 1.5), pos2(x, rect.bottom() + 1.5)],
            stroke(1.5, TEXT),
        );
        painter.text(
            center + vec2(0.0, 15.0),
            Align2::CENTER_CENTER,
            signed_db(hold, "dB"),
            FontId::proportional(11.0),
            AMBER,
        );
    }
    let area = Rect::from_center_size(center + vec2(0.0, 6.0), vec2(70.0, 30.0));
    ui.interact(area, ui.id().with("reduction meter"), Sense::hover())
        .on_hover_text(state.text.reduction_tip);
}

/// Under the Output knob: the peak level of each track, the highest lately as a figure, and a
/// light that stays on once the output went over full scale.
fn output_meter(ui: &mut egui::Ui, state: &mut State, center: Pos2) {
    let dt = ui.input(|input| input.stable_dt).min(0.1);
    let mono = state.meters.mono.load(Ordering::Relaxed);
    let mut peaks = [0.0f32; 2];
    for (peak, shared) in peaks.iter_mut().zip(&state.meters.output) {
        *peak = shared.swap(0.0, Ordering::Relaxed);
    }
    if state.demo {
        let time = ui.input(|input| input.time) as f32;
        peaks = [
            0.42 + 0.3 * (time * 2.3).sin() * (time * 0.7).cos(),
            0.36 + 0.28 * (time * 1.9 + 1.0).sin() * (time * 0.9).cos(),
        ];
    }
    let decibels = peaks.map(|peak| (20.0 * peak.max(1e-6).log10()).max(METER_FLOOR_DB));
    // Up at once, down at 30 dB per second; the figure waits two seconds, then follows.
    for (bar, level) in state.output_bars.iter_mut().zip(decibels) {
        *bar = level.max(*bar - 30.0 * dt).max(METER_FLOOR_DB);
    }
    let highest = decibels[0].max(decibels[1]);
    let (hold, age) = &mut state.output_hold;
    if highest >= *hold {
        (*hold, *age) = (highest, 0.0);
    } else {
        *age += dt;
        if *age > 2.0 {
            *hold = (*hold - 30.0 * dt).max(highest);
        }
    }
    let hold = *hold;
    state.moving |= hold > METER_FLOOR_DB || state.output_bars.iter().any(|&bar| bar > METER_FLOOR_DB);
    state.clipped |= peaks[0].max(peaks[1]) > 1.0;

    let area = Rect::from_center_size(center + vec2(0.0, 6.0), vec2(70.0, 30.0));
    let response = ui.interact(area, ui.id().with("output meter"), Sense::click());
    if response.clicked() {
        state.clipped = false;
        state.output_hold = (METER_FLOOR_DB, 0.0);
    }
    let response = response.on_hover_text(state.text.output_meter_tip);

    let painter = ui.painter();
    let position = |db: f32| 1.0 - db / METER_FLOOR_DB;
    // The last 6 dB before full scale are drawn hotter.
    let hot = mix(AMBER, RED, 0.75);
    let rows: &[(usize, f32)] = if mono { &[(0, 0.0)] } else { &[(0, -3.5), (1, 3.5)] };
    for &(track, offset) in rows {
        let rect = Rect::from_center_size(center + vec2(-5.0, offset), vec2(46.0, if mono { 5.0 } else { 4.0 }));
        let level = position(state.output_bars[track]);
        draw_bar(painter, rect, 0.0, level, AMBER);
        if level > position(-6.0) {
            let from = rect.left() + rect.width() * position(-6.0);
            let to = rect.left() + rect.width() * level.min(1.0);
            painter.rect_filled(
                Rect::from_min_max(pos2(from, rect.top()), pos2(to, rect.bottom())),
                2.0,
                hot,
            );
        }
    }
    // The light, at the hot end of the bars.
    let light = center + vec2(24.0, 0.0);
    if state.clipped {
        painter.circle_filled(light, 6.5, Color32::from_rgba_unmultiplied(255, 70, 40, 60));
    }
    painter.circle_filled(
        light,
        3.5,
        if state.clipped {
            Color32::from_rgb(255, 84, 52)
        } else if response.hovered() {
            Color32::from_rgb(112, 44, 34)
        } else {
            Color32::from_rgb(84, 38, 30)
        },
    );
    painter.circle_stroke(light, 3.5, stroke(1.0, Color32::from_rgb(22, 20, 18)));
    if hold > METER_FLOOR_DB + 0.05 {
        painter.text(
            center + vec2(0.0, 15.0),
            Align2::CENTER_CENTER,
            signed_db(hold, "dBFS"),
            FontId::proportional(11.0),
            if state.clipped {
                Color32::from_rgb(255, 110, 84)
            } else {
                TEXT_DIM
            },
        );
    }
}

/// Wheel notches turned over a control during this frame.
fn wheel_notches(ui: &egui::Ui) -> f32 {
    ui.input(|input| {
        input
            .events
            .iter()
            .map(|event| match event {
                egui::Event::MouseWheel { unit, delta, .. } => match unit {
                    egui::MouseWheelUnit::Line => delta.y,
                    egui::MouseWheelUnit::Point => delta.y / 40.0,
                    egui::MouseWheelUnit::Page => delta.y * 4.0,
                },
                _ => 0.0,
            })
            .sum()
    })
}

/// A knob for a parameter. `bipolar` draws the value from the default position instead of from the
/// start of the scale, for controls that go both ways.
fn knob<P: Param>(
    ui: &mut egui::Ui,
    setter: &ParamSetter,
    param: &P,
    center: Pos2,
    label: &str,
    tip: &str,
    bipolar: bool,
) {
    const RADIUS: f32 = 27.0;
    // The scale runs clockwise from the lower left to the lower right.
    const START: f32 = 0.75 * PI;
    const SWEEP: f32 = 1.5 * PI;

    let rect = Rect::from_center_size(center, Vec2::splat(2.0 * RADIUS + 22.0));
    let response = ui.interact(rect, ui.id().with(label), Sense::click_and_drag());
    let value = param.unmodulated_normalized_value();
    let fine = ui.input(|input| input.modifiers.shift);

    if response.drag_started() {
        setter.begin_set_parameter(param);
    }
    if response.dragged() {
        let delta = -response.drag_delta().y / if fine { 1_400.0 } else { 200.0 };
        if delta != 0.0 {
            setter.set_parameter_normalized(param, (value + delta).clamp(0.0, 1.0));
        }
    }
    if response.drag_stopped() {
        setter.end_set_parameter(param);
    }
    if response.double_clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter_normalized(param, param.default_normalized_value());
        setter.end_set_parameter(param);
    }
    if response.hovered() && !response.dragged() {
        let notches = wheel_notches(ui);
        if notches != 0.0 {
            let step = if fine { 0.002 } else { 0.01 };
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, (value + notches * step).clamp(0.0, 1.0));
            setter.end_set_parameter(param);
        }
    }
    let active = response.hovered() || response.dragged();
    let response = response.on_hover_text(tip);
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }

    let value = param.unmodulated_normalized_value();
    let painter = ui.painter();
    let angle = START + SWEEP * value;
    // Scale, then the part that shows the value.
    painter.add(Shape::line(
        arc(center, RADIUS + 7.0, START, START + SWEEP),
        stroke(3.0, Color32::from_rgb(22, 20, 18)),
    ));
    let from = if bipolar {
        START + SWEEP * param.default_normalized_value()
    } else {
        START
    };
    if (angle - from).abs() > 0.01 {
        painter.add(Shape::line(arc(center, RADIUS + 7.0, from, angle), stroke(3.0, AMBER)));
    }
    if bipolar {
        painter.line_segment(
            [polar(center, RADIUS + 4.0, from), polar(center, RADIUS + 10.0, from)],
            stroke(1.5, TEXT_DIM),
        );
    }
    // Body: a dark cap with a lighter skirt, lit from above.
    painter.circle_filled(center + vec2(0.0, 3.0), RADIUS + 1.0, Color32::from_black_alpha(80));
    painter.circle_filled(center, RADIUS, Color32::from_rgb(70, 65, 59));
    painter.circle_filled(center, RADIUS - 1.5, Color32::from_rgb(48, 44, 40));
    painter.circle_filled(
        center,
        RADIUS - 6.0,
        if active {
            Color32::from_rgb(68, 62, 56)
        } else {
            Color32::from_rgb(60, 55, 50)
        },
    );
    painter.add(Shape::line(
        arc(center, RADIUS - 6.0, -0.85 * PI, -0.15 * PI),
        stroke(1.0, Color32::from_rgb(92, 86, 78)),
    ));
    painter.line_segment(
        [polar(center, RADIUS * 0.34, angle), polar(center, RADIUS - 3.0, angle)],
        stroke(2.5, if active { AMBER } else { TEXT }),
    );

    painter.text(
        center - vec2(0.0, RADIUS + 26.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.0),
        TEXT_DIM,
    );
    painter.text(
        center + vec2(0.0, RADIUS + 24.0),
        Align2::CENTER_CENTER,
        param.normalized_value_to_string(value, true),
        FontId::proportional(12.5),
        if active { AMBER } else { TEXT },
    );
}

/// A row of buttons for a parameter with a few choices.
fn selector<E: Enum + PartialEq + 'static>(
    ui: &mut egui::Ui,
    setter: &ParamSetter,
    param: &EnumParam<E>,
    rect: Rect,
    title: &str,
    labels: &[&str],
    tip: &str,
) {
    ui.painter().text(
        rect.left_top() - vec2(-2.0, 12.0),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(11.0),
        TEXT_DIM,
    );
    ui.painter().rect_filled(rect, 7.0, Color32::from_rgb(24, 22, 20));
    let current = param.value().to_index();
    let width = rect.width() / labels.len() as f32;
    for (index, label) in labels.iter().enumerate() {
        let cell =
            Rect::from_min_size(rect.min + vec2(index as f32 * width, 0.0), vec2(width, rect.height())).shrink(2.5);
        let response = ui
            .interact(cell, ui.id().with((title, index)), Sense::click())
            .on_hover_text(tip);
        let on = index == current;
        if on {
            ui.painter().rect_filled(cell, 5.0, AMBER);
        } else if response.hovered() {
            ui.painter().rect_filled(cell, 5.0, BUTTON);
        }
        ui.painter().text(
            cell.center(),
            Align2::CENTER_CENTER,
            *label,
            FontId::proportional(12.5),
            if on { Color32::from_rgb(32, 22, 8) } else { TEXT },
        );
        if response.clicked() && !on {
            setter.begin_set_parameter(param);
            setter.set_parameter(param, E::from_index(index));
            setter.end_set_parameter(param);
        }
    }
}

/// The choice of what the glue is made of: the soft one, wide enough for its name, then the six
/// positions of the valve limiter. Beside the title, how long the chosen position takes to let go.
fn limiter_selector(ui: &mut egui::Ui, setter: &ParamSetter, state: &State, rect: Rect) {
    const SOFT: f32 = 52.0;
    let text = state.text;
    let param = &state.params.limiter;
    let current = if state.demo_valves { 3 } else { param.value().to_index() };
    ui.painter().text(
        rect.left_top() - vec2(-2.0, 12.0),
        Align2::LEFT_CENTER,
        text.limiter,
        FontId::proportional(11.0),
        TEXT_DIM,
    );
    if current > 0 {
        ui.painter().text(
            rect.right_top() - vec2(2.0, 12.0),
            Align2::RIGHT_CENTER,
            format!("{} · {}", text.valves, text.releases[current - 1]),
            FontId::proportional(11.0),
            mix(AMBER, FACE, 0.25),
        );
    }
    ui.painter().rect_filled(rect, 7.0, Color32::from_rgb(24, 22, 20));
    let width = (rect.width() - SOFT) / 6.0;
    for index in 0..LimiterParam::variants().len() {
        let (left, cell_width) = if index == 0 {
            (0.0, SOFT)
        } else {
            (SOFT + (index - 1) as f32 * width, width)
        };
        let cell = Rect::from_min_size(rect.min + vec2(left, 0.0), vec2(cell_width, rect.height())).shrink(2.5);
        let response = ui
            .interact(cell, ui.id().with(("limiter", index)), Sense::click())
            .on_hover_text(text.limiter_tip);
        let on = index == current;
        if on {
            ui.painter().rect_filled(cell, 5.0, AMBER);
        } else if response.hovered() {
            ui.painter().rect_filled(cell, 5.0, BUTTON);
        }
        let label = if index == 0 {
            text.limiter_soft.to_owned()
        } else {
            index.to_string()
        };
        ui.painter().text(
            cell.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(12.5),
            if on { Color32::from_rgb(32, 22, 8) } else { TEXT },
        );
        if response.clicked() && !on {
            setter.begin_set_parameter(param);
            setter.set_parameter(param, LimiterParam::from_index(index));
            setter.end_set_parameter(param);
        }
    }
}

fn controls(ui: &mut egui::Ui, setter: &ParamSetter, state: &mut State, rect: Rect) {
    let text = state.text;
    let params = state.params.clone();

    let column = Rect::from_min_size(rect.min + vec2(28.0, 0.0), vec2(178.0, rect.height()));
    let speed_rect = Rect::from_min_size(column.min + vec2(0.0, 40.0), vec2(column.width(), 32.0));
    selector(
        ui,
        setter,
        &params.speed,
        speed_rect,
        text.speed,
        &["7.5", "15", "30"],
        text.speed_tip,
    );
    let formula_rect = Rect::from_min_size(column.min + vec2(0.0, 104.0), vec2(column.width(), 32.0));
    selector(
        ui,
        setter,
        &params.formula,
        formula_rect,
        text.formula,
        &text.formulas,
        text.formula_tip,
    );
    let limiter_rect = Rect::from_min_size(column.min + vec2(0.0, 168.0), vec2(column.width(), 32.0));
    limiter_selector(ui, setter, state, limiter_rect);

    let y = rect.top() + 108.0;
    let first = rect.left() + 272.0;
    let spacing = 75.0;
    let x = |index: usize| first + index as f32 * spacing;
    // Light lines between the groups: level in, tone, tape defects, level out.
    for index in [0usize, 3, 6, 8] {
        let line = if index == 0 {
            x(0) - spacing * 0.5 - 6.0
        } else {
            x(index) - spacing / 2.0
        };
        ui.painter().line_segment(
            [pos2(line, y - 56.0), pos2(line, y + 56.0)],
            stroke(1.0, Color32::from_rgb(50, 46, 42)),
        );
    }
    knob(
        ui,
        setter,
        &params.input,
        pos2(x(0), y),
        text.input,
        text.input_tip,
        true,
    );
    // Under it, the button that sets it from the level of the track.
    let target = presets::current(&params.settings()).map_or(0.0, |index| PRESETS[index].input_db);
    let level = input_for(&state.meters, target);
    let auto_rect = Rect::from_center_size(pos2(x(0), y + 78.0), vec2(48.0, 20.0));
    let response = ui.interact(auto_rect, ui.id().with("auto input"), Sense::click());
    let fill = match (level.is_some(), response.hovered()) {
        (true, true) => BUTTON_HOVER,
        (true, false) => BUTTON,
        (false, _) => Color32::from_rgb(46, 42, 38),
    };
    ui.painter().rect_filled(auto_rect, 10.0, fill);
    ui.painter().text(
        auto_rect.center(),
        Align2::CENTER_CENTER,
        text.auto,
        FontId::proportional(11.5),
        if level.is_some() {
            TEXT
        } else {
            mix(TEXT_DIM, FACE, 0.4)
        },
    );
    let response = response.on_hover_text(if level.is_some() {
        text.auto_tip
    } else {
        text.auto_waiting_tip
    });
    if let (Some(level), true) = (level, response.clicked()) {
        setter.begin_set_parameter(&params.input);
        setter.set_parameter(&params.input, level);
        setter.end_set_parameter(&params.input);
    }
    knob(ui, setter, &params.glue, pos2(x(1), y), text.glue, text.glue_tip, false);
    reduction_meter(ui, state, pos2(x(1), y + 75.0));
    // Faded while the valves it belongs to are out of the circuit.
    let valves = state.demo_valves || params.limiter.value() != LimiterParam::Soft;
    ui.scope(|ui| {
        if !valves {
            ui.multiply_opacity(0.4);
        }
        knob(ui, setter, &params.iron, pos2(x(2), y), text.iron, text.iron_tip, true);
    });
    knob(
        ui,
        setter,
        &params.warmth,
        pos2(x(3), y),
        text.warmth,
        text.warmth_tip,
        false,
    );
    knob(ui, setter, &params.lows, pos2(x(4), y), text.lows, text.lows_tip, false);
    knob(
        ui,
        setter,
        &params.highs,
        pos2(x(5), y),
        text.highs,
        text.highs_tip,
        true,
    );
    knob(
        ui,
        setter,
        &params.flutter,
        pos2(x(6), y),
        text.flutter,
        text.flutter_tip,
        false,
    );
    knob(ui, setter, &params.hiss, pos2(x(7), y), text.hiss, text.hiss_tip, false);
    knob(ui, setter, &params.mix, pos2(x(8), y), text.mix, text.mix_tip, false);
    let output_tip = if params.link.value() {
        text.output_linked_tip
    } else {
        text.output_tip
    };
    knob(ui, setter, &params.output, pos2(x(9), y), text.output, output_tip, true);
    output_meter(ui, state, pos2(x(9), y + 75.0));
}
