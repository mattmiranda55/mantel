//! The window: places the enabled modules on it and reloads the config when it changes.

use crate::config::{self, Anchor, Config, Entry, Screen};
use crate::control::{self, Asked, Message, Order, Reply, Switch, Turn};
use crate::modules::{Look, Module, OFFSET_MS, Poll, Wake, assistant, calm, flip_clock};
use crate::night::{Light, Watch};
use crate::pages::Pages;
use crate::power::{self, Power};
use crate::stats::{Flip, Meter, Sampler, Usage};
use crate::words::{self, Words};
use jiff::{Timestamp, ZonedDateTime};
use rune::{
    Align, App, AppSpec, ArenaOutput, Color, Cursor, Cx, El, Family, GestureArena, GesturePhase,
    Key, KeyEvent, Live, PanRecognizer, RecognizerOutput, TextStyle, Tx, Waker, col, el, text,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

const LOOK_EVERY: Duration = Duration::from_millis(500);

/// How long after a new layout to poll again, once modules know the size they are drawn at.
const SETTLE_MS: i64 = 100;

/// How long before a page turns to get the pictures on the next one ready.
const AHEAD_MS: i64 = 5_000;

/// The space around a module in a card, as a part of the screen's height.
const CARD_EDGE: f32 = 0.02;

/// How far a finger has to go to turn the page, as a part of the screen's width.
const SWIPE: f32 = 0.08;

type Text = Result<String, String>;

/// What a finger did, or a mouse.
#[derive(Clone, Debug, PartialEq)]
enum Touch {
    /// On this module, if any, and on this part of it.
    Tap(Option<String>, Option<usize>),
    Swipe(Turn),
}

struct Shown {
    entry: Entry,
    module: Box<dyn Module>,
    /// Whether it is on screen, once it has been polled.
    on: Option<bool>,
}

struct State {
    path: PathBuf,
    screen: Screen,
    words: &'static Words,
    /// Lowest layer first.
    modules: Vec<Shown>,
    pages: Pages,
    night: Watch,
    /// Only where there is a monitor to turn off, and once something asks for it.
    power: Option<Power>,
    /// What to say over everything else, and until when in Unix milliseconds.
    message: Option<(Message, i64)>,
    /// Whether the modules are hidden, because the screen is off. A message still turns it on.
    dark: bool,
    /// Loaded font families by the name that the config gives them.
    fonts: HashMap<String, Family>,
    /// Why the config on disk is not the one on screen.
    error: Option<String>,
    /// The config from before the window opened, until the first poll shows it.
    first_text: Option<Text>,
    edits: Option<Receiver<Text>>,
    orders: Option<Receiver<Asked>>,
    /// Orders that came while the clock flips.
    waiting: Vec<Asked>,
    /// The last touch, until the next poll sees it.
    touch: Option<Touch>,
    waker: Option<Waker>,
    /// Width, height and display scale, as they were last drawn.
    window: Cell<Option<[f32; 3]>>,
    /// The time of the last poll.
    polled: Option<ZonedDateTime>,
    /// Changes unseen every frame while something moves. Rune skips a frame when nothing changes.
    tick: Live<Color>,
    stats: Stats,
}

struct Stats {
    /// What is drawing, as the last frame reported it.
    gpu: RefCell<String>,
    meter: Rc<RefCell<Meter>>,
    animating: bool,
    sampler: Sampler,
    usage: Usage,
    last: Option<Flip>,
    minute_sampler: Sampler,
    /// Lowest frame rate and longest gap since the last log line.
    minute_worst: Option<Flip>,
    logged_at: Instant,
    started: Instant,
}

fn read(path: &Path) -> Text {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

/// Sends the config each time it changes. Editors replace a file in steps, so it has to read the
/// same twice first.
fn watch(path: &Path, mut sent: Text, edits: &Sender<Text>, waker: &Waker) {
    let mut before = sent.clone();
    loop {
        std::thread::sleep(LOOK_EVERY);
        let now = read(path);
        if now == before && now != sent {
            sent = now.clone();
            if edits.send(now.clone()).is_err() {
                return;
            }
            waker();
        }
        before = now;
    }
}

fn setup(s: &mut State, waker: Waker) {
    s.waker = Some(waker.clone());
    let (send, receive) = channel();
    s.edits = Some(receive);
    let path = s.path.clone();
    let sent = s.first_text.clone().expect("nothing has polled yet");
    if !rune::is_headless() {
        match control::listen(waker.clone()) {
            Ok(orders) => s.orders = Some(orders),
            Err(e) => eprintln!("mantel: {e}"),
        }
    }
    std::thread::spawn(move || watch(&path, sent, &send, &waker));
}

fn obey(s: &mut State, order: &Order, now: &ZonedDateTime) -> Reply {
    match order {
        Order::Pages if s.pages.names().is_empty() => Err("the config has no pages".into()),
        Order::Pages => Ok(s.pages.names()),
        Order::Turn(to) => s.pages.pick(to, now).map(|()| Vec::new()),
        Order::Screen(to) => {
            if *to == Switch::Off && cfg!(target_os = "linux") {
                power::check(power::PROGRAM)?;
                start_power(s);
            }
            if *to == Switch::On {
                force_power(s);
            }
            s.night.switch(match to {
                Switch::On => Some(true),
                Switch::Off => Some(false),
                Switch::Auto => None,
            });
            Ok(Vec::new())
        }
        Order::Say(message) => {
            let until = now.timestamp().as_millisecond() + message.seconds * 1_000;
            s.message = Some((message.clone(), calm(until)));
            force_power(s);
            Ok(Vec::new())
        }
        Order::Clear => {
            s.message = None;
            Ok(Vec::new())
        }
        Order::Ask(question) => {
            let ask = |module: &mut dyn Module| {
                module.ask(question);
                true
            };
            to_assistant(s, now, ask).map(|()| Vec::new())
        }
        Order::Listen => to_assistant(s, now, |module| module.tap(None)).map(|()| Vec::new()),
    }
}

/// Asks something of an assistant, and turns to its page if none is on the screen.
fn to_assistant(
    s: &mut State,
    now: &ZonedDateTime,
    ask: impl FnOnce(&mut dyn Module) -> bool,
) -> Result<(), String> {
    if s.night.light() == Light::Off {
        return Err("the screen is off. `mantel screen on` turns it on".into());
    }
    let is_one = |shown: &&mut Shown| shown.entry.kind.name == assistant::KIND.name;
    let mut all: Vec<_> = s.modules.iter_mut().filter(is_one).collect();
    if all.is_empty() {
        return Err("no page has an assistant".into());
    }
    let late = now - Duration::from_millis(OFFSET_MS as u64);
    all.retain(|shown| shown.entry.times.contains(&late));
    let here = all
        .iter()
        .position(|shown| s.pages.shows(&shown.entry.name));
    let shown = all
        .get_mut(here.unwrap_or(0))
        .ok_or("the assistant is off the screen now, because of its `when`")?;
    if !ask(&mut *shown.module) {
        return Err("the assistant only listens with `voice = true`".into());
    }
    if here.is_none() {
        let page = s.pages.page_with(&shown.entry.name);
        let page = page.expect("a module that isn't shown is on another page");
        s.pages.pick(&Turn::To(page), now)?;
    }
    Ok(())
}

/// Keeps a touch for the next poll, which only the last one gets if the clock is flipping.
fn touched(s: &mut State, touch: Touch) {
    s.touch = Some(touch);
    let waker = s.waker.as_ref().expect("setup runs before the first poll");
    waker();
}

fn panned(s: &mut State, pan: ArenaOutput, _: &mut Tx) {
    if let RecognizerOutput::Pan {
        phase: GesturePhase::Ended,
        total_dx,
        cancelled: false,
        ..
    } = pan.output
        && let Some([w, ..]) = s.window.get()
        && total_dx.abs() >= w * SWIPE
    {
        let to = if total_dx < 0.0 {
            Turn::Next
        } else {
            Turn::Previous
        };
        touched(s, Touch::Swipe(to));
    }
}

/// Does what a touch asks for. If there is a message or the screen is off, it only ends that.
fn feel(s: &mut State, touch: &Touch, now: &ZonedDateTime) {
    if s.message.take().is_some() {
        return;
    }
    s.night.wake(now);
    if s.dark {
        return;
    }
    match touch {
        Touch::Swipe(to) => {
            // There can be no other page.
            let _ = s.pages.pick(to, now);
        }
        Touch::Tap(name, part) => {
            let is_it = |shown: &&mut Shown| Some(&shown.entry.name) == name.as_ref();
            if let Some(shown) = s.modules.iter_mut().find(is_it)
                && shown.on == Some(true)
                && shown.module.tap(*part)
                && s.pages.page_with(&shown.entry.name).is_some()
            {
                s.pages.stay(now);
            }
        }
    }
}

/// Shows a config, or the reason that it can't be shown over the layout that is already there.
fn load(s: &mut State, text: &Text, tx: &mut Tx) {
    let applied = text
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|text| config::check(text, &s.path))
        .and_then(|config| apply(s, config, tx));
    match &applied {
        Ok(()) => println!("showing {}", s.path.display()),
        Err(e) => eprintln!("mantel: {e}"),
    }
    s.error = applied.err();
}

fn apply(s: &mut State, config: Config, tx: &mut Tx) -> Result<(), String> {
    for font in config.fonts(&s.path)? {
        if let std::collections::hash_map::Entry::Vacant(new) = s.fonts.entry(font.name) {
            let families = tx.add_font(font.bytes);
            let family = families
                .into_iter()
                .next()
                .ok_or(format!("{} is not a font that works here", new.key()))?;
            // Rune wants names that live forever. There is one for each font file.
            new.insert(Family::Named(family.leak()));
        }
    }

    let turns_off = config.turns_off();
    // A module whose settings are the same keeps running, even if it moves.
    let same =
        |old: &Shown, new: &Entry| old.entry.name == new.name && old.entry.settings == new.settings;
    let mut built = Vec::new();
    for entry in config.modules {
        let running = s.modules.iter().any(|old| same(old, &entry));
        let module = if running { None } else { Some(entry.build()?) };
        built.push((entry, module));
    }
    let mut old = std::mem::take(&mut s.modules);
    s.modules = built
        .into_iter()
        .map(|(entry, module)| {
            if let Some(module) = module {
                let on = None;
                return Shown { entry, module, on };
            }
            let index = old
                .iter()
                .position(|old| same(old, &entry))
                .expect("modules are enabled once, and this one was running");
            Shown {
                entry,
                ..old.swap_remove(index)
            }
        })
        .collect();
    s.modules.sort_by_key(|shown| shown.entry.place.layer);
    let now = ZonedDateTime::now();
    s.pages.load(config.pages, config.every_ms, &now);
    s.night.load(config.night, &now);
    if turns_off {
        start_power(s);
    } else if s.night.by_hand != Some(false) {
        // Nothing needs it any more, so its problem doesn't matter.
        s.power.take_if(|power| power.problem.is_some());
    }
    s.screen = config.screen;
    s.words = config.words;
    Ok(())
}

/// Gets ready to turn the monitor off, again if that didn't work before.
fn start_power(s: &mut State) {
    let failed = |power: &Power| power.problem.is_some();
    if cfg!(target_os = "linux") && !rune::is_headless() && s.power.as_ref().is_none_or(failed) {
        let waker = s.waker.clone().expect("setup runs before the first poll");
        s.power = Some(Power::new(power::PROGRAM, waker));
    }
}

/// Makes sure that the monitor goes on, even if something else turned it off.
fn force_power(s: &mut State) {
    if power::check(power::PROGRAM).is_ok() {
        start_power(s);
    }
    if let Some(power) = &mut s.power {
        power.forget();
    }
}

fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    tx.instant();
    let mut changed = false;
    let edits = s.edits.as_ref().expect("setup runs before the first poll");
    let edit = edits.try_iter().last().or(s.first_text.take());
    let loaded = edit.is_some();
    if let Some(text) = edit {
        load(s, &text, tx);
        changed = true;
    }

    let now = ZonedDateTime::now();
    let now_ms = now.timestamp().as_millisecond();
    let (page, light) = (s.pages.current.clone(), s.night.light());
    let jumped = |before: &ZonedDateTime| {
        before.time_zone() != now.time_zone() || before.timestamp() > now.timestamp()
    };
    if s.polled.as_ref().is_some_and(jumped) {
        s.pages.look_again(&now);
        s.night.look_again(&now);
    }
    let busy = |shown: &Shown| shown.on == Some(true) && shown.module.is_busy(now_ms);
    if let Some(busy) = s.modules.iter().find(|shown| busy(shown)) {
        s.night.stay_awake(&now);
        if s.pages.page_with(&busy.entry.name).is_some() {
            s.pages.wait_if_due(&now);
        }
    }
    s.pages.turn_if_due(&now);
    s.night.look_if_due(&now);
    s.polled = Some(now.clone());
    s.waiting
        .extend(s.orders.iter().flat_map(Receiver::try_iter));
    let mut wake = Wake::Never;
    changed |= s.message.take_if(|(_, until)| *until <= now_ms).is_some();
    if calm(now_ms) == now_ms {
        changed |= !s.waiting.is_empty();
        for asked in std::mem::take(&mut s.waiting) {
            let reply = obey(s, &asked.order, &now);
            asked.answer(reply);
        }
    } else if !s.waiting.is_empty() {
        wake = Wake::At(calm(now_ms));
    }
    let is_flip_clock = |shown: &Shown| shown.entry.kind.name == flip_clock::KIND.name;
    let flips = |shown: &Shown| shown.on == Some(true) && is_flip_clock(shown);
    if s.touch.is_some() && calm(now_ms) != now_ms && s.modules.iter().any(flips) {
        wake = Wake::At(calm(now_ms));
    } else if let Some(touch) = s.touch.take() {
        feel(s, &touch, &now);
        changed = true;
    }
    let turned = s.pages.current != page;
    changed |= turned || s.night.light() != light;
    let was_dark = s.dark;
    s.dark = s.night.light() == Light::Off;
    let was_off = s.power.as_ref().is_some_and(Power::is_off);
    if let Some(power) = &mut s.power {
        power.set(!s.dark || s.message.is_some());
        changed |= power.listen();
        s.dark &= power.problem.is_none();
    }
    let relit = s.dark != was_dark;
    changed |= relit;
    let waker = s.waker.as_ref().expect("setup runs before the first poll");
    let mut wake_by = |new: Wake| wake = wake.min(new);
    if loaded || turned || relit {
        wake_by(Wake::At(now_ms + SETTLE_MS));
    }
    let turns_at = s.pages.turns_at.filter(|_| !s.dark);
    let says_until = s.message.as_ref().map(|(_, until)| *until);
    for at in [turns_at, s.night.next_look(), says_until]
        .into_iter()
        .flatten()
    {
        wake_by(Wake::At(at));
    }
    // Modules with times of their own come and go clear of the clock's flip.
    let late = |at: &ZonedDateTime| at - Duration::from_millis(OFFSET_MS as u64);
    for shown in &mut s.modules {
        let times = &shown.entry.times;
        let on_page = s.pages.shows(&shown.entry.name);
        let on = !s.dark && on_page && times.contains(&late(&now));
        let was_on = shown.on.replace(on);
        let next = times.next_change(&late(&now));
        let next = next.map(|at| at.as_millisecond() + OFFSET_MS);
        if on_page
            && !s.dark
            && let Some(at) = next
        {
            wake_by(Wake::At(at));
        }
        if was_on.is_some_and(|was_on| was_on != on) {
            changed = true;
            wake_by(Wake::At(now_ms + SETTLE_MS));
        }
        let comes_at = if on_page {
            next.filter(|_| !on)
        } else {
            s.pages.comes_at(&shown.entry.name)
        };
        let comes_at = comes_at.filter(|at| {
            let at = Timestamp::from_millisecond(*at).expect("it is within a year");
            times.contains(&late(&at.to_zoned_datetime(now.time_zone().clone())))
        });
        let load_at = comes_at.filter(|_| !s.dark && shown.module.loads_ahead());
        let ahead = load_at.is_some_and(|at| at - AHEAD_MS <= now_ms);
        if ahead {
            if let Some(window) = s.window.get() {
                let look = look(&shown.entry, &s.screen, &s.fonts, window, s.words);
                shown.module.view(&look);
            }
        } else if let Some(at) = load_at {
            wake_by(Wake::At(at - AHEAD_MS));
        }
        // The first poll starts the fetching, so it can't wait for the module's page.
        if on || ahead || was_on.is_none() {
            let update = shown.module.poll(&mut Poll {
                name: &shown.entry.name,
                now: &now,
                clock,
                tx,
                waker,
                words: s.words,
            });
            if on {
                changed |= update.changed;
                wake_by(update.wake);
            }
        }
        if !on && was_on != Some(false) {
            shown.module.hide();
        }
    }

    let animating = wake == Wake::Animating;
    let flipped = s.stats.animating && !animating;
    s.stats.animating = animating;
    if flipped {
        s.stats.last = s.stats.meter.borrow_mut().finish();
    }
    // Without a clock that flips, after a little over a minute.
    let quiet = !animating && s.stats.logged_at.elapsed() >= Duration::from_secs(65);
    if s.screen.stats && (flipped || quiet) {
        s.stats.log(flipped);
        changed = true;
    }
    match wake {
        Wake::At(ms) => tx.wake_at_unix(ms),
        Wake::Animating | Wake::WarmingUp => {
            if animating {
                s.stats.meter.borrow_mut().start_once();
            }
            s.tick
                .set(color(&s.screen.background).alpha(0.5 + (clock % 1.0) as f32 / 2.0));
            tx.wake_after(Duration::ZERO);
        }
        Wake::Never => {}
    }
    // While the monitor is off, a window can wait forever for its next frame.
    let off = s.power.as_ref().is_some_and(Power::is_off);
    changed && !(s.dark && was_off && off)
}

impl Stats {
    /// Logs a line if the last one is a minute old.
    fn log(&mut self, flipped: bool) {
        if let Some(flip) = self.last.filter(|_| flipped) {
            let worst = self.minute_worst.get_or_insert(flip);
            worst.fps = worst.fps.min(flip.fps);
            worst.worst_ms = worst.worst_ms.max(flip.worst_ms);
        }
        self.usage = self.sampler.sample();
        if self.logged_at.elapsed() >= Duration::from_secs(59) {
            self.logged_at = Instant::now();
            println!(
                "up={}s {} gpu={}",
                self.started.elapsed().as_secs(),
                describe(self.minute_worst.take(), self.minute_sampler.sample()),
                self.gpu.borrow()
            );
        }
    }
}

fn describe(flip: Option<Flip>, usage: Usage) -> String {
    let show = |v: Option<f64>, unit: &str| v.map_or("-".into(), |v| format!("{v:.1}{unit}"));
    format!(
        "fps={} worst_frame={} cpu={} mem={} temp={}",
        show(flip.map(|f| f.fps), ""),
        show(flip.map(|f| f.worst_ms), "ms"),
        show(usage.cpu, "%"),
        show(usage.rss_mb, "MB"),
        show(usage.temp_c, "C"),
    )
}

fn on_key(s: &mut State, key: &KeyEvent, tx: &mut Tx) -> bool {
    let quits = match &key.key {
        Key::Escape => true,
        Key::Text(t) => t == "q",
        _ => false,
    };
    if quits {
        if s.power.as_ref().is_some_and(Power::is_off)
            && let Err(e) = power::switch(power::PROGRAM, true)
        {
            eprintln!("mantel: {e}");
        }
        tx.quit();
    }
    quits
}

fn color(hex: &str) -> Color {
    rune::color::hex(hex).expect("the config was checked")
}

fn align(anchor: Anchor) -> Align {
    use Anchor::*;
    match anchor {
        TopLeft | Left | BottomLeft => Align::Start,
        Top | Center | Bottom => Align::Center,
        TopRight | Right | BottomRight => Align::End,
    }
}

/// Puts a module's anchor at a point, by letting it spill out of an empty box there.
fn place(module: El, x: f32, y: f32, anchor: Anchor) -> El {
    use Anchor::*;
    let point = el().absolute(x, y).size(0.0, 0.0);
    let point = match anchor {
        TopLeft | Left | BottomLeft => point.justify_start(),
        Top | Center | Bottom => point.justify_center(),
        TopRight | Right | BottomRight => point.justify_end(),
    };
    let point = match anchor {
        TopLeft | Top | TopRight => point.items_start(),
        Left | Center | Right => point.items_center(),
        BottomLeft | Bottom | BottomRight => point.items_end(),
    };
    point.child(module)
}

/// The font with that name, or the one that comes with mantel.
fn family(fonts: &HashMap<String, Family>, name: Option<&String>) -> Family {
    name.map_or(Family::Sans, |name| fonts[name])
}

/// How to draw a module in a window of that width, height and scale.
fn look<'a>(
    entry: &'a Entry,
    screen: &Screen,
    fonts: &HashMap<String, Family>,
    [w, h, scale]: [f32; 3],
    words: &'static Words,
) -> Look<'a> {
    let at = &entry.place;
    let edge = if at.card { h * CARD_EDGE } else { 0.0 };
    Look {
        name: &entry.name,
        size: at.size.of(h),
        scale,
        font: family(fonts, at.font.as_ref().or(screen.font.as_ref())),
        width: at.width.map(|width| width.of(w) - 2.0 * edge),
        align: align(at.anchor),
        screen_w: w,
        words,
        mark: screen.touch.then_some(mark),
    }
}

fn mark(part: El, name: &str, number: usize) -> El {
    let name = name.to_owned();
    part.on_background_press(move |s: &mut State, _: &mut Tx| {
        touched(s, Touch::Tap(Some(name.clone()), Some(number)));
    })
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let (w, h) = cx.window_size();
    let scale = cx.env().scale;
    s.window.set(Some([w, h, scale]));
    let on = |shown: &&Shown| shown.on == Some(true) && !shown.module.is_empty();
    let on = s.modules.iter().filter(on);
    let modules = on.map(|shown| {
        let at = &shown.entry.place;
        let look = look(&shown.entry, &s.screen, &s.fonts, [w, h, scale], s.words);
        let module = shown.module.view(&look);
        let module = match &at.title {
            Some(title) => col()
                .gap(h * 0.012)
                .child(
                    text(title.as_str())
                        .font(TextStyle::new(h * 0.019, 500.0).family(look.font))
                        .color(Color::WHITE.alpha(0.6))
                        .align(look.align),
                )
                .child(module),
            None => module,
        };
        let module = if at.card {
            el().padding(h * CARD_EDGE)
                .radius(h * 0.017)
                .fill(color(&s.screen.card))
                .border(1.0, color(&s.screen.card_border))
                .child(module)
        } else {
            module
        };
        let module = if s.screen.touch {
            let name = shown.entry.name.clone();
            module.on_background_press(move |s: &mut State, _: &mut Tx| {
                touched(s, Touch::Tap(Some(name.clone()), None));
            })
        } else {
            module
        };
        place(module, at.x.of(w), at.y.of(h), at.anchor).key(shown.entry.name.as_str())
    });
    let mut page = el()
        .w_full()
        .h_full()
        .fill(color(&s.screen.background))
        .hit()
        .cursor(Cursor::Hidden)
        .children(modules)
        .child(el().absolute(0.0, 0.0).size(1.0, 1.0).live_fill(&s.tick));
    if s.screen.touch {
        let sideways = |arena: &mut GestureArena| {
            arena.add(PanRecognizer::horizontal());
        };
        page = page
            .on_background_press(|s: &mut State, _: &mut Tx| touched(s, Touch::Tap(None, None)))
            .on_gesture_arena(sideways, panned);
    }

    let black = match s.night.light() {
        Light::Dim(black) => Some(black),
        _ => s.dark.then_some(1.0),
    };
    if let Some(black) = black {
        page = page.child(
            el().absolute(0.0, 0.0)
                .size(w, h)
                .fill(Color::BLACK.alpha(black)),
        );
    }
    if let Some((message, _)) = &s.message {
        let size = w.min(h) * 0.06;
        let font = family(&s.fonts, s.screen.font.as_ref());
        let words = text(message.text.as_str())
            .wrap_anywhere()
            .align(Align::Center)
            .max_w(w * 0.8)
            .font(TextStyle::new(size, 600.0).family(font))
            .color(Color::WHITE);
        let card = el()
            .padding(size)
            .radius(size * 0.4)
            .fill(Color::srgb(0x1c1c1e))
            .border(1.0, Color::WHITE.alpha(0.25))
            .child(words);
        page = page.child(place(card, w / 2.0, h / 2.0, Anchor::Center));
    }
    if s.screen.stats {
        let gpu = cx
            .gpu_adapter_info()
            .map_or("CPU rendering, no GPU".into(), |a| {
                format!("{} ({:?}, {})", a.name, a.device_type, a.driver_info)
            });
        let line = format!(
            "{gpu}  {:.0}x{:.0}  {}",
            w * scale,
            h * scale,
            describe(s.stats.last, s.stats.usage)
        );
        s.stats.gpu.replace(gpu);
        page = page.child(
            text(line)
                .font(TextStyle::new((h * 0.017).max(11.0), 400.0))
                .color(Color::WHITE.alpha(0.6))
                .absolute(h * 0.04, h * 0.95),
        );
    }
    let mistake = s.error.as_ref();
    let mistake = mistake.map(|error| format!("{}\n\n{error}", s.path.display()));
    let power = s.power.as_ref().and_then(|power| power.problem.clone());
    let messages: Vec<String> = mistake.into_iter().chain(power).collect();
    if !messages.is_empty() {
        page = page.child(
            el().absolute(h * 0.04, h * 0.04)
                .padding(h * 0.02)
                .radius(h * 0.01)
                .fill(Color::srgb_u8(0x7f, 0x1d, 0x1d))
                .child(
                    text(messages.join("\n\n"))
                        .nowrap()
                        .font(TextStyle::new((h * 0.022).max(13.0), 500.0))
                        .color(Color::WHITE),
                ),
        );
    }
    page
}

impl State {
    fn new(path: PathBuf, first_text: Option<Text>) -> Self {
        let mut minute_sampler = Sampler::default();
        minute_sampler.sample();
        Self {
            path,
            screen: Screen::default(),
            words: &words::EN,
            modules: Vec::new(),
            pages: Pages::default(),
            night: Watch::default(),
            power: None,
            message: None,
            dark: false,
            polled: None,
            error: None,
            fonts: HashMap::new(),
            first_text,
            edits: None,
            orders: None,
            waiting: Vec::new(),
            touch: None,
            waker: None,
            window: Cell::new(None),
            tick: Live::new(Color::TRANSPARENT),
            stats: Stats {
                gpu: RefCell::default(),
                meter: Rc::default(),
                animating: false,
                sampler: Sampler::default(),
                usage: Usage::default(),
                last: None,
                minute_sampler,
                minute_worst: None,
                logged_at: Instant::now(),
                started: Instant::now(),
            },
        }
    }
}

pub fn run(path: PathBuf, fullscreen: bool) {
    let preparing = crate::graphics::prepare();
    let text = read(&path);
    let state = State::new(path, Some(text));
    let meter = &state.stats.meter;
    let (drawn, presented) = (meter.clone(), meter.clone());
    let mut spec = AppSpec::without_init("mantel", (1280.0, 720.0), view);
    spec.setup = Some(setup);
    spec.poll = Some(poll);
    spec.on_key = Some(on_key);
    App::new_with(spec, move || state)
        .full_screen(fullscreen)
        .keep_awake(fullscreen)
        // The page covers it all, but Rune clears a transparent window far more cheaply.
        .transparent(!preparing)
        .on_frame_drawn(move |_| drawn.borrow_mut().drawn(Instant::now()))
        .on_frame_presented(move |f| presented.borrow_mut().presented(f.presented_at()))
        .run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime, TouchPhase};

    fn state() -> State {
        State::new("mantel.toml".into(), None)
    }

    fn date(settings: &str) -> Text {
        Ok(format!("[modules]\nenabled = ['date']\n[date]\n{settings}"))
    }

    fn address(s: &State) -> *const dyn Module {
        &*s.modules[0].module
    }

    #[test]
    fn a_bad_edit_keeps_the_layout() {
        let mut s = state();
        load(&mut s, &date("x = 1\ny = 1\nsize = 9"), &mut Tx::default());
        assert_eq!((s.modules.len(), &s.error), (1, &None));
        for bad in [
            date("x = 1"),
            date("x = 1\ny = 1\nsize = 9\ncolor = 'no'"),
            Err("gone".into()),
        ] {
            load(&mut s, &bad, &mut Tx::default());
            assert_eq!(s.modules.len(), 1);
            assert!(s.error.is_some());
        }
        load(&mut s, &date("x = 2\ny = 1\nsize = 9"), &mut Tx::default());
        assert_eq!(s.error, None);
    }

    #[test]
    fn moving_a_module_does_not_restart_it() {
        let mut s = state();
        load(&mut s, &date("x = 1\ny = 1\nsize = 9"), &mut Tx::default());
        let before = address(&s);
        load(
            &mut s,
            &date("x = 500\ny = 1\nsize = 9"),
            &mut Tx::default(),
        );
        assert!(std::ptr::addr_eq(before, address(&s)));
        assert_eq!(s.modules[0].entry.place.x.of(0.0), 500.0);
    }

    #[test]
    fn editing_a_labelled_module_restarts_only_that_one() {
        let mut s = state();
        let two = |color: &str| {
            let place = "x = 1\ny = 1\nsize = 9";
            Ok(format!(
                "[modules]\nenabled = ['date.a', 'date.b']\n\
                [date.a]\n{place}\n[date.b]\n{place}\ncolor = '{color}'"
            ))
        };
        load(&mut s, &two("#fff"), &mut Tx::default());
        let before: Vec<*const dyn Module> = s.modules.iter().map(|m| &*m.module as _).collect();
        load(&mut s, &two("#000"), &mut Tx::default());
        assert_eq!(s.error, None);
        assert!(std::ptr::addr_eq(before[0], &*s.modules[0].module));
        assert!(!std::ptr::addr_eq(before[1], &*s.modules[1].module));
    }

    /// Writes down what happens to it.
    struct Spy(Rc<RefCell<Vec<&'static str>>>);

    impl Module for Spy {
        fn poll(&mut self, _: &mut Poll) -> crate::modules::Update {
            self.0.borrow_mut().push("poll");
            crate::modules::Update {
                changed: false,
                wake: Wake::Animating,
            }
        }

        fn view(&self, _: &Look) -> El {
            el()
        }

        fn hide(&mut self) {
            self.0.borrow_mut().push("hide");
        }
    }

    /// One that is set up, but never hears of an edit.
    fn quiet_state() -> State {
        let mut s = state();
        s.edits = Some(channel().1);
        s.waker = Some(std::sync::Arc::new(|| {}));
        s
    }

    /// Two pages of 1000 by 500, with something in the middle of the first.
    fn touchable(more: &str) -> Runtime<State> {
        let mut s = quiet_state();
        let place = "x = '50%'\ny = '50%'\nsize = 100";
        let text = format!(
            "[screen]\n{more}\n[pages]\nevery = '8760h'\n[pages.a]\nenabled = ['date']\n\
            [pages.b]\nenabled = ['date.b']\n[date]\n{place}\n[date.b]\n{place}"
        );
        load(&mut s, &Ok(text), &mut Tx::default());
        assert_eq!(s.error, None);
        let mut runtime = Runtime::new(s, view, (1000.0, 500.0), Env::new(true, 1.0));
        poll(&mut runtime.state, 0.0, &mut Tx::default());
        runtime.frame(0.0);
        runtime
    }

    /// Moves a finger, and returns what the app made of it.
    fn swipe(runtime: &mut Runtime<State>, from: [f32; 2], to: [f32; 2]) -> Option<Touch> {
        let start = runtime.clock() + 1.0;
        let half = [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0];
        let steps = [
            (TouchPhase::Started, from),
            (TouchPhase::Moved, half),
            (TouchPhase::Moved, to),
            (TouchPhase::Ended, to),
        ];
        for ((phase, [x, y]), step) in steps.into_iter().zip(0..) {
            let time = start + 0.05 * f64::from(step);
            runtime.touch(1, phase, x, y, time);
            runtime.frame(time);
        }
        runtime.state.touch.take()
    }

    #[test]
    fn a_finger_taps_and_swipes() {
        let mut runtime = touchable("");
        let middle = [500.0, 250.0];
        let mut to = |x: f32, y: f32| swipe(&mut runtime, middle, [x, y]);
        assert_eq!(
            to(500.0, 250.0),
            Some(Touch::Tap(Some("date".into()), None))
        );
        assert_eq!(to(300.0, 260.0), Some(Touch::Swipe(Turn::Next)));
        assert_eq!(to(700.0, 240.0), Some(Touch::Swipe(Turn::Previous)));
        // Too short, or not sideways.
        assert_eq!(to(540.0, 250.0), None);
        assert_eq!(to(510.0, 450.0), None);
        let edge = [20.0, 20.0];
        assert_eq!(
            swipe(&mut runtime, edge, edge),
            Some(Touch::Tap(None, None))
        );

        // A mouse can do the same, but never shows.
        for [x, y] in [middle, edge] {
            runtime.pointer_move(x, y);
            assert_eq!(runtime.cursor(), Cursor::Hidden);
        }

        let mut off = touchable("touch = false");
        assert_eq!(swipe(&mut off, middle, middle), None);
        assert_eq!(swipe(&mut off, middle, [200.0, 250.0]), None);
    }

    #[test]
    fn a_touch_only_wakes_a_dark_screen() {
        let now = "2026-12-24T12:00:10[America/New_York]".parse().unwrap();
        let mut s = touchable("").state;
        let page = |s: &State| s.pages.current.clone().unwrap();
        let next = Touch::Swipe(Turn::Next);
        feel(&mut s, &next, &now);
        assert_eq!(page(&s), "b");
        s.night.switch(Some(false));
        s.dark = true;
        feel(&mut s, &next, &now);
        assert_eq!((page(&s), s.night.light()), ("b".into(), Light::On));
        s.dark = false;
        s.message = Some((Message::new("Hi", 30).unwrap(), 0));
        feel(&mut s, &next, &now);
        assert_eq!((page(&s), s.message.is_none()), ("b".into(), true));
        feel(&mut s, &next, &now);
        assert_eq!(page(&s), "a");
    }

    #[test]
    fn a_module_on_another_page_is_polled_once_and_hidden() {
        let mut s = quiet_state();
        let text = "[pages]\nevery = '8760h'\n[pages.a]\nenabled = ['date.a']\n\
            [pages.b]\nenabled = ['date']\n\
            [date]\nx = 1\ny = 1\nsize = 1\n[date.a]\nx = 1\ny = 1\nsize = 1";
        load(&mut s, &Ok(text.into()), &mut Tx::default());
        let seen = Rc::default();
        for shown in &mut s.modules {
            if shown.entry.name == "date" {
                shown.module = Box::new(Spy(Rc::clone(&seen)));
            }
        }
        for _ in 0..3 {
            poll(&mut s, 0.0, &mut Tx::default());
        }
        assert_eq!(*seen.borrow(), ["poll", "hide"]);
        assert!(!s.stats.animating);
        // Without its page, the module is on every one.
        s.pages = Pages::default();
        poll(&mut s, 0.0, &mut Tx::default());
        assert_eq!(*seen.borrow(), ["poll", "hide", "poll"]);
        assert!(s.stats.animating);
    }
}
