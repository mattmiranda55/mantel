//! Hardware test for mantel: a fullscreen flip clock and an image, measuring how Rune runs.
//!
//! Esc or q quits, s toggles the stats line.

#![forbid(unsafe_code)]

mod bench;
mod flip;
mod stats;

use flip::{Digit, Faces, Hinge};
use rune::{
    App, AppSpec, Color, Cursor, Cx, El, Image, ImageCache, Key, KeyEvent, Live, SurfaceFit,
    TextStyle, Tx, Waker, col, el, row, text,
};
use stats::{Flip, Meter, Sampler, Usage};
use std::cell::RefCell;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

const HELP: &str = "\
mantel hardware test

Usage: mantel [options]
  --image FILE     show this PNG, JPEG or WebP instead of the built-in one
  --seconds        show seconds, which flips every second instead of every minute
  --no-stats       start with the stats line hidden
  --bench          time several ways of drawing a flip (about 45 seconds), then quit
  --windowed       open in a window instead of fullscreen
  --log FILE       where to write one line of stats a minute (default: mantel-test.log)

Keys: Esc or q quits, s toggles the stats line";

struct Options {
    image: Option<PathBuf>,
    seconds: bool,
    stats: bool,
    fullscreen: bool,
    bench: bool,
    log: PathBuf,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut o = Options {
        image: None,
        seconds: false,
        stats: true,
        fullscreen: true,
        bench: false,
        log: "mantel-test.log".into(),
    };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut file = || {
            args.next()
                .map(PathBuf::from)
                .ok_or(format!("{arg} needs a file"))
        };
        match arg.as_str() {
            "--image" => o.image = Some(file()?),
            "--log" => o.log = file()?,
            "--seconds" => o.seconds = true,
            "--no-stats" => o.stats = false,
            "--bench" => o.bench = true,
            "--windowed" => o.fullscreen = false,
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(o)
}

struct State {
    seconds: bool,
    show_stats: bool,
    image_bytes: Option<Vec<u8>>,
    image: Option<Image>,
    digits: Vec<Digit>,
    hinge: Hinge,
    faces: Faces,
    /// When the flip on screen starts moving, which can be up to `WARM_UP_MS` away.
    flip_starts: Option<f64>,
    warm_up: Live<Color>,
    date: String,
    /// What is drawing, as the last frame reported it.
    gpu: RefCell<String>,
    meter: Rc<RefCell<Meter>>,
    sampler: Sampler,
    usage: Usage,
    last_flip: Option<Flip>,
    minute_sampler: Sampler,
    /// Lowest frame rate and longest gap since the last log line.
    minute_worst: Option<Flip>,
    log: Option<File>,
    logged_at: Instant,
    started: Instant,
}

fn setup(s: &mut State, waker: Waker) {
    s.faces.setup(waker.clone());
    if let Some(bytes) = s.image_bytes.take() {
        s.image = Some(ImageCache::new(waker).load(bytes));
    }
}

/// How long before the minute turns to put its flip on screen, not yet moving. After a rest, Rune
/// redraws the whole screen for several slow frames, and new digits have to be uploaded.
const WARM_UP_MS: i64 = 500;

fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    tx.instant();
    let now = jiff::Zoned::now();
    let (step, lead) = if s.seconds {
        (1_000, 0)
    } else {
        (60_000, WARM_UP_MS)
    };
    let ahead = &now + Duration::from_millis(lead as u64);
    let ahead_ms = ahead.timestamp().as_millisecond();
    let wait = (lead - ahead_ms.rem_euclid(step)).max(0);
    let mut changed = update_digits(s, &ahead, clock + wait as f64 / 1000.0);

    let date = now.strftime("%A, %B %-d  ·  %p").to_string();
    if s.date != date {
        s.date = date;
        changed = true;
    }

    if let Some(starts) = s.flip_starts {
        let progress = (clock - starts) / flip::DURATION;
        if progress < 1.0 {
            // Black on the black page. Rune skips a frame when nothing changes, as while warming up.
            s.warm_up
                .set(Color::BLACK.alpha(0.75 + progress as f32 / 4.0));
            if progress >= 0.0 {
                s.meter.borrow_mut().start_once();
                s.hinge.set(progress as f32);
            }
            tx.wake_after(Duration::ZERO);
            return changed;
        }
        finish_flip(s);
        changed = true;
    }

    if s.faces.poll(tx) {
        return changed;
    }
    tx.wake_at_unix((ahead_ms.div_euclid(step) + 1) * step - lead);
    changed
}

/// Shows the time `at`, with a flip from the time before it that starts moving at `starts`.
fn update_digits(s: &mut State, at: &jiff::Zoned, starts: f64) -> bool {
    let shown = at
        .strftime(if s.seconds { "%I%M%S" } else { "%I%M" })
        .to_string();
    if s.digits.iter().map(|d| d.current).eq(shown.chars()) {
        return false;
    }
    if s.digits.is_empty() {
        s.digits = shown
            .chars()
            .map(|current| Digit {
                current,
                previous: None,
            })
            .collect();
    } else {
        for (digit, next) in s.digits.iter_mut().zip(shown.chars()) {
            digit.previous = (digit.current != next).then_some(digit.current);
            digit.current = next;
        }
        s.hinge.set(0.0);
        s.flip_starts = Some(starts);
    }
    true
}

fn finish_flip(s: &mut State) {
    s.flip_starts = None;
    for digit in &mut s.digits {
        digit.previous = None;
    }
    s.last_flip = s.meter.borrow_mut().finish();
    if let Some(flip) = s.last_flip {
        let worst = s.minute_worst.get_or_insert(flip);
        worst.fps = worst.fps.min(flip.fps);
        worst.worst_ms = worst.worst_ms.max(flip.worst_ms);
    }
    if s.show_stats {
        s.usage = s.sampler.sample();
    }
    if s.logged_at.elapsed() >= Duration::from_secs(59) {
        s.logged_at = Instant::now();
        let usage = s.minute_sampler.sample();
        let line = format!(
            "{} up={}s {} gpu={}",
            jiff::Zoned::now().strftime("%F %T"),
            s.started.elapsed().as_secs(),
            describe(s.minute_worst.take(), usage),
            s.gpu.borrow()
        );
        write_log(s, &line);
    }
}

fn write_log(s: &mut State, line: &str) {
    if let Some(log) = &mut s.log
        && let Err(e) = writeln!(log, "{line}")
    {
        eprintln!("mantel: cannot write the log: {e}");
        s.log = None;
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
    match &key.key {
        Key::Escape => tx.quit(),
        Key::Text(t) if t == "q" => tx.quit(),
        Key::Text(t) if t == "s" => s.show_stats = !s.show_stats,
        _ => return false,
    }
    true
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let (w, h) = cx.window_size();
    let muted = Color::WHITE.alpha(0.6);

    // Each digit is 1 unit wide with 0.08 gaps, and pairs sit 0.35 apart.
    let pairs = s.digits.len() as f32 / 2.0;
    let units = pairs * 2.08 + (pairs - 1.0).max(0.0) * 0.35;
    let card_w = (w * 0.86 / units.max(1.0)).min(h * 0.36 / 1.45);
    let scale = cx.env().scale;
    let (card_w, card_h) = flip::card_size(card_w, card_w * 1.45, scale);
    let mut clock = row().gap(card_w * 0.35);
    for (p, pair) in s.digits.chunks(2).enumerate() {
        let mut group = row().gap(card_w * 0.08);
        for (i, digit) in pair.iter().enumerate() {
            group = group.child(flip::card(
                &format!("d{p}{i}"),
                digit,
                &s.hinge,
                &s.faces,
                card_w,
                card_h,
            ));
        }
        clock = clock.child(group);
    }

    let date = text(s.date.as_str())
        .font(TextStyle::new(h * 0.04, 500.0))
        .color(muted);
    let mut page = col()
        .w_full()
        .h_full()
        .center()
        .gap(h * 0.05)
        .fill(Color::BLACK)
        .hit()
        .cursor(Cursor::Hidden)
        .child(clock)
        .child(date)
        .child(el().absolute(0.0, 0.0).size(1.0, 1.0).live_fill(&s.warm_up))
        .children(s.faces.sheet(card_w, card_h, scale));

    if let Some(image) = &s.image {
        let side = h * 0.2;
        page = page.child(
            el().absolute(w - side * 1.6 - h * 0.04, h * 0.04)
                .size(side * 1.6, side)
                .radius(h * 0.015)
                .pixels_fit(image.pixels(), SurfaceFit::Fill),
        );
    }
    let gpu = cx
        .gpu_adapter_info()
        .map_or("CPU rendering, no GPU".into(), |a| {
            format!("{} ({:?}, {})", a.name, a.device_type, a.driver_info)
        });
    s.gpu.replace(gpu.clone());
    if s.show_stats {
        let line = format!(
            "{gpu}  {:.0}x{:.0}  {}",
            w * scale,
            h * scale,
            describe(s.last_flip, s.usage)
        );
        page = page.child(
            text(line)
                .font(TextStyle::new((h * 0.017).max(11.0), 400.0))
                .color(muted)
                .absolute(h * 0.04, h * 0.95),
        );
    }
    page
}

fn main() {
    let args = rune::extra_args();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{HELP}");
        return;
    }
    let options = parse(args).unwrap_or_else(|e| fail(&format!("{e}\n\n{HELP}")));
    if options.bench {
        return bench::run(options.fullscreen);
    }
    let image = match &options.image {
        Some(path) => std::fs::read(path)
            .unwrap_or_else(|e| fail(&format!("cannot read {}: {e}", path.display()))),
        None => include_bytes!("../assets/test.png").to_vec(),
    };
    let log = File::options()
        .create(true)
        .append(true)
        .open(&options.log)
        .map_err(|e| {
            eprintln!(
                "mantel: not logging, cannot open {}: {e}",
                options.log.display()
            )
        })
        .ok();

    let meter = Rc::new(RefCell::new(Meter::default()));
    let (drawn, presented) = (meter.clone(), meter.clone());
    let mut minute_sampler = Sampler::default();
    minute_sampler.sample();
    let state = State {
        seconds: options.seconds,
        show_stats: options.stats,
        image_bytes: Some(image),
        image: None,
        digits: Vec::new(),
        hinge: Hinge::new(),
        faces: Faces::default(),
        flip_starts: None,
        warm_up: Live::new(Color::TRANSPARENT),
        date: String::new(),
        gpu: RefCell::default(),
        meter,
        sampler: Sampler::default(),
        usage: Usage::default(),
        last_flip: None,
        minute_sampler,
        minute_worst: None,
        log,
        logged_at: Instant::now(),
        started: Instant::now(),
    };
    let mut spec = AppSpec::without_init("mantel", (1280.0, 720.0), view);
    spec.setup = Some(setup);
    spec.poll = Some(poll);
    spec.on_key = Some(on_key);
    App::new_with(spec, move || state)
        .full_screen(options.fullscreen)
        // The page covers it all, but Rune clears a transparent window far more cheaply.
        .transparent(true)
        .on_frame_drawn(move |_| drawn.borrow_mut().drawn(Instant::now()))
        .on_frame_presented(move |f| presented.borrow_mut().presented(f.presented_at()))
        .run();
}

fn fail(message: &str) -> ! {
    eprintln!("mantel: {message}");
    std::process::exit(2);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<Options, String> {
        parse(&list.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn options_parse() {
        let o = args(&["--image", "a.png", "--seconds"]).unwrap();
        assert_eq!(o.image, Some("a.png".into()));
        assert!(o.seconds && o.stats && o.fullscreen);
        assert!(args(&["--image"]).is_err());
        assert!(args(&["--nope"]).is_err());
    }
}
