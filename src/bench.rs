//! `mantel bench`: times different ways of drawing one flipping digit, prints the results and quits.

use crate::modules::flip_clock::cards::{self, Digit, Faces, Half, Hinge};
use crate::stats::Meter;
use rune::{
    App, AppSpec, Color, Cursor, Cx, El, Family, Live, TextStyle, Tx, Waker, col, el, row, text,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

const WARM_UP: f64 = 1.0;
const MEASURE: f64 = 6.0;

#[derive(Clone, Copy, PartialEq)]
enum Case {
    /// One small square moves: the best this screen can do.
    Floor,
    /// The whole screen is redrawn, with no offscreen layers.
    Repaint,
    /// One digit flips, as the clock draws it.
    Flip,
    /// All four digits flip at once, as at 10:00.
    FlipAll,
    /// Flaps turn in 3D, which needs offscreen layers.
    Turn,
    /// Flaps turn in 3D and darken with `live_opacity`, which needs more of them.
    TurnShaded,
}

const CASES: [(Case, &str); 6] = [
    (Case::Floor, "floor"),
    (Case::Repaint, "repaint"),
    (Case::Flip, "flip"),
    (Case::FlipAll, "flip x4"),
    (Case::Turn, "turn"),
    (Case::TurnShaded, "turn+shade"),
];

struct State {
    case: usize,
    case_started: f64,
    measuring: bool,
    hinge: Hinge,
    faces: Faces,
    waker: Option<Waker>,
    /// Angle and shadow opacity of the top and bottom flap in the 3D cases.
    turn: [(Live<f32>, Live<f32>); 2],
    slide: Live<[f32; 2]>,
    /// Changes unseen every frame, as in the clock, so that Rune never skips one.
    tick: Live<Color>,
    tint: f32,
    meter: Rc<RefCell<Meter>>,
    screen: Cell<(f32, f32)>,
}

fn setup(s: &mut State, waker: Waker) {
    s.waker = Some(waker);
}

fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    tx.instant();
    let waker = s.waker.as_ref().expect("setup runs before the first poll");
    if s.faces.poll(tx, waker) {
        s.case_started = clock;
        return false;
    }
    let into = clock - s.case_started;
    let (case, name) = CASES[s.case];
    if !s.measuring && into >= WARM_UP {
        s.measuring = true;
        s.meter.borrow_mut().start();
    }
    if into >= WARM_UP + MEASURE {
        let flip = s.meter.borrow_mut().finish();
        let (fps, worst) = flip.map_or((0.0, 0.0), |f| (f.fps, f.worst_ms));
        println!("{name:<11} fps={fps:<5.1} worst_frame={worst:.1}ms");
        s.case += 1;
        s.case_started = clock;
        s.measuring = false;
        if s.case == CASES.len() {
            let (w, h) = s.screen.get();
            println!("screen {w:.0}x{h:.0}");
            s.case = 0;
            tx.quit();
        }
        tx.wake_after(Duration::ZERO);
        return true;
    }

    // Forward then back, since starting over would change the whole card in one frame.
    let turns = (into / cards::DURATION) % 2.0;
    let progress = (1.0 - (turns - 1.0).abs()) as f32;
    s.hinge.set(progress);
    let (top, bottom) = cards::angles(progress);
    for ((turn, shadow), angle) in s.turn.iter().zip([top, bottom]) {
        turn.set(angle);
        shadow.set(cards::shade(angle).a);
    }
    s.slide.set([progress * 200.0, 0.0]);
    s.tick
        .set(Color::BLACK.alpha(0.5 + (into % 1.0) as f32 / 2.0));
    s.tint = progress * 0.05;
    tx.wake_after(Duration::ZERO);
    case == Case::Repaint
}

/// The flaps of a flip from 3 to 4, turning in 3D.
fn turning(s: &State, shaded: bool, w: f32, h: f32) -> El {
    let flap = |ch: char, which: Half, y: f32, hinge_y: f32, (turn, shadow): &(_, Live<f32>)| {
        let text_y = if hinge_y == 1.0 { 0.0 } else { -h / 2.0 };
        el().size(w, h / 2.0)
            .fill(cards::card_color(0.0))
            .clip_corners(cards::corners(which, h))
            .child(
                cards::glyph(ch, cards::digit_style(Family::Sans, w, h), w, h)
                    .absolute(0.0, text_y),
            )
            .key(format!("turn-{ch}"))
            .absolute(0.0, y)
            .origin(0.5, hinge_y)
            .perspective(h * 3.0)
            .live_rotate_x(turn)
            .children(shaded.then(|| {
                el().absolute(0.0, 0.0)
                    .size(w, h / 2.0)
                    .fill(Color::BLACK)
                    .live_opacity(shadow)
            }))
    };
    el().absolute(0.0, 0.0)
        .size(w, h)
        .child(flap('3', Half::Top, 0.0, 1.0, &s.turn[0]))
        .child(flap('4', Half::Bottom, h / 2.0, 0.0, &s.turn[1]))
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let (w, h) = cx.window_size();
    let scale = cx.env().scale;
    s.screen.set((w * scale, h * scale));
    let (case, name) = CASES[s.case.min(CASES.len() - 1)];
    let (card_w, card_h) = cards::card_size(h * 0.36 / 1.45, h * 0.36, scale);

    let mut clock = row().gap(card_w * 0.08);
    for (i, (previous, current)) in "0123".chars().zip("1234".chars()).enumerate() {
        let last = i == 3;
        let flips = case == Case::FlipAll || (case == Case::Flip && last);
        let digit = Digit {
            current,
            previous: flips.then_some(previous),
        };
        let mut card = cards::card(&format!("b{i}"), &digit, &s.hinge, &s.faces, card_w, card_h);
        if last && matches!(case, Case::Turn | Case::TurnShaded) {
            card = card.child(turning(s, case == Case::TurnShaded, card_w, card_h));
        }
        clock = clock.child(card);
    }
    let mut page = col()
        .w_full()
        .h_full()
        .center()
        .gap(h * 0.05)
        .fill(Color {
            r: s.tint,
            g: s.tint,
            b: s.tint,
            a: 1.0,
        })
        .hit()
        .cursor(Cursor::Hidden)
        .child(clock)
        .child(
            text(name)
                .font(TextStyle::new(h * 0.04, 500.0))
                .color(Color::WHITE),
        )
        .child(el().absolute(0.0, 0.0).size(1.0, 1.0).live_fill(&s.tick))
        .children(s.faces.sheet(card_w, card_h, scale, Family::Sans));
    if case == Case::Floor {
        page = page.child(
            el().absolute(h * 0.04, h * 0.04)
                .size(20.0, 20.0)
                .fill(Color::WHITE)
                .live_offset(&s.slide),
        );
    }
    page
}

pub fn run(fullscreen: bool) {
    let meter = Rc::new(RefCell::new(Meter::default()));
    let (drawn, presented) = (meter.clone(), meter.clone());
    let state = State {
        case: 0,
        case_started: 0.0,
        measuring: false,
        hinge: Hinge::new(),
        faces: Faces::default(),
        waker: None,
        turn: [(); 2].map(|()| (Live::new(0.0), Live::new(0.0))),
        slide: Live::new([0.0, 0.0]),
        tick: Live::new(Color::BLACK),
        tint: 0.0,
        meter,
        screen: Cell::new((0.0, 0.0)),
    };
    let mut spec = AppSpec::without_init("mantel bench", (1280.0, 720.0), view);
    spec.setup = Some(setup);
    spec.poll = Some(poll);
    App::new_with(spec, move || state)
        .full_screen(fullscreen)
        .transparent(true)
        .on_frame_drawn(move |_| drawn.borrow_mut().drawn(Instant::now()))
        .on_frame_presented(move |f| presented.borrow_mut().presented(f.presented_at()))
        .run();
}
