//! `--bench`: times different ways of drawing one flipping digit, prints the results and quits.

use crate::flip::{self, Digit, Hinge};
use crate::stats::Meter;
use rune::{
    App, AppSpec, Color, Cursor, Cx, El, Image, ImageCache, Live, TextStyle, Tx, Waker, col, el,
    row, text,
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
    /// Flaps squash flat instead of turning, with no offscreen layers.
    Squash,
    /// Flaps turn in 3D.
    Turn,
    /// Flaps turn in 3D and darken, as the clock draws them.
    TurnShaded,
}

const CASES: [(Case, &str); 5] = [
    (Case::Floor, "floor"),
    (Case::Repaint, "repaint"),
    (Case::Squash, "squash"),
    (Case::Turn, "turn"),
    (Case::TurnShaded, "turn+shade"),
];

struct State {
    case: usize,
    case_started: f64,
    measuring: bool,
    hinge: Hinge,
    top: Live<f32>,
    bottom: Live<f32>,
    slide: Live<[f32; 2]>,
    tint: f32,
    image: Option<Image>,
    meter: Rc<RefCell<Meter>>,
    screen: Cell<(f32, f32)>,
}

fn setup(s: &mut State, waker: Waker) {
    s.image = Some(ImageCache::new(waker).load(&include_bytes!("../assets/test.png")[..]));
}

fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    tx.instant();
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

    let progress = ((into / flip::DURATION) % 1.0) as f32;
    s.hinge.set(progress);
    s.top.set((1.0 - progress * 2.0).max(0.0));
    s.bottom.set((progress * 2.0 - 1.0).max(0.0));
    s.slide.set([progress * 200.0, 0.0]);
    s.tint = progress * 0.05;
    tx.wake_after(Duration::ZERO);
    case == Case::Repaint
}

fn squash(s: &State, w: f32, h: f32) -> El {
    let Some(image) = &s.image else { return el() };
    let flap = |key: &str, y: f32, origin: f32, height: &Live<f32>| {
        el().key(key.to_owned())
            .absolute(0.0, y)
            .size(w, h / 2.0)
            .origin(0.5, origin)
            .pixels(image.pixels())
            .live_h_frac(height)
    };
    el().size(w, h)
        .child(flap("squash-top", 0.0, 1.0, &s.top))
        .child(flap("squash-bottom", h / 2.0, 0.0, &s.bottom))
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let (w, h) = cx.window_size();
    let scale = cx.env().scale;
    s.screen.set((w * scale, h * scale));
    let (case, name) = CASES[s.case.min(CASES.len() - 1)];
    let (card_w, card_h) = (h * 0.36 / 1.45, h * 0.36);

    let turning = matches!(case, Case::Turn | Case::TurnShaded);
    let mut clock = row().gap(card_w * 0.08);
    for (i, current) in "1234".chars().enumerate() {
        let previous = (turning && i == 3).then_some('3');
        let digit = Digit { current, previous };
        let shaded = case == Case::TurnShaded;
        clock = clock.child(if case == Case::Squash && i == 3 {
            squash(s, card_w, card_h)
        } else {
            flip::card(&format!("b{i}"), &digit, &s.hinge, shaded, card_w, card_h)
        });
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
        );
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
        top: Live::new(1.0),
        bottom: Live::new(0.0),
        slide: Live::new([0.0, 0.0]),
        tint: 0.0,
        image: None,
        meter,
        screen: Cell::new((0.0, 0.0)),
    };
    let mut spec = AppSpec::without_init("mantel bench", (1280.0, 720.0), view);
    spec.setup = Some(setup);
    spec.poll = Some(poll);
    App::new_with(spec, move || state)
        .full_screen(fullscreen)
        .on_frame_drawn(move |_| drawn.borrow_mut().drawn(Instant::now()))
        .on_frame_presented(move |f| presented.borrow_mut().presented(f.presented_at()))
        .run();
}
