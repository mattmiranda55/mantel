//! Records a question from a microphone, and turns it into text.

use super::api::Api;
use crate::control;
use crate::modules::script::run::{Command, Outcome, Stop};
use rune::Waker;
use std::fs::OpenOptions;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const PROGRAM: &str = "arecord";

/// Samples per second, which is what speech recognizers want.
const RATE: u32 = 16_000;

/// A tenth of a second.
const PART: usize = RATE as usize / 10;

// In parts, too.
const LONGEST: usize = 300;
/// How long to wait for the first word.
const PATIENCE: usize = 80;
/// The pause that ends a question.
const PAUSE: usize = 15;
/// A question is louder than the room for at least this long. A finger on the screen isn't.
const SPEECH: usize = 3;
/// Microphones can crackle as they start.
const CRACKLE: usize = 3;

/// How much louder than the room a voice is, and how loud at least.
const LOUDER: f32 = 3.0;
const FAINTEST: f32 = 60.0;

/// How long a command can take to turn a question into text.
const TIMEOUT: Duration = Duration::from_secs(60);

/// In characters.
const LONGEST_QUESTION: usize = 2_000;

/// What turns a recording into text.
#[derive(Clone)]
pub enum Reader {
    OpenAi(Box<Api>),
    /// The path of the recording goes after it.
    Command(String),
}

pub struct Ear {
    pub microphone: String,
    pub reader: Reader,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    Question(String),
    Nothing,
    /// Somebody stopped it right away.
    Cancelled,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Recording,
    /// Turning it into text.
    Reading,
    Done(Result<Heard, String>),
}

struct Shared {
    stage: Stage,
    recorder: Option<Child>,
    /// Whether to stop recording.
    enough: bool,
    /// Whether nobody wants the question any more.
    dropped: bool,
}

/// One question. It stops when this is dropped.
pub struct Listening {
    shared: Arc<Mutex<Shared>>,
    _stop: Option<Stop>,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().expect("nothing panics while it holds this")
}

impl Ear {
    /// Starts to record, on a thread that wakes the app at each stage. `language` is a code like "en".
    pub fn listen(&self, waker: &Waker, language: &'static str) -> Listening {
        let shared = Arc::new(Mutex::new(Shared {
            stage: Stage::Recording,
            recorder: None,
            enough: false,
            dropped: false,
        }));
        let (microphone, waker) = (self.microphone.clone(), waker.clone());
        let (read, stop) = reading(self.reader.clone(), language);
        let sharing = Arc::clone(&shared);
        std::thread::spawn(move || {
            let tell = |stage| {
                lock(&sharing).stage = stage;
                waker();
            };
            let done = match record(PROGRAM, &microphone, &sharing) {
                Ok(Recording::Speech(samples)) => {
                    if lock(&sharing).dropped {
                        return;
                    }
                    tell(Stage::Reading);
                    read(&wav(&samples)).and_then(|text| question(&text))
                }
                Ok(Recording::Nothing) => Ok(Heard::Nothing),
                Ok(Recording::Cancelled) => Ok(Heard::Cancelled),
                Err(why) => Err(why),
            };
            tell(Stage::Done(done));
        });
        Listening {
            shared,
            _stop: stop,
        }
    }
}

impl Listening {
    pub fn stage(&self) -> Stage {
        lock(&self.shared).stage.clone()
    }

    /// Stops recording, and goes on with what there is.
    pub fn finish(&self) {
        let mut shared = lock(&self.shared);
        shared.enough = true;
        stop(&mut shared);
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        lock(&self.shared).dropped = true;
        self.finish();
    }
}

fn stop(shared: &mut Shared) {
    if let Some(recorder) = &mut shared.recorder {
        // It fails if the program is gone already.
        let _ = recorder.kill();
    }
}

type Read1 = Box<dyn FnOnce(&[u8]) -> Result<String, String> + Send>;

/// How to turn a recording into text, and what stops that.
fn reading(reader: Reader, language: &'static str) -> (Read1, Option<Stop>) {
    let command = match reader {
        Reader::OpenAi(api) => {
            let read = move |wav: &[u8]| api.transcribe(wav, language);
            return (Box::new(read), None);
        }
        Reader::Command(command) => command,
    };
    let path = match control::folder() {
        Ok(folder) => folder.join(format!("mantel-{}.wav", unique())),
        Err(e) => return (Box::new(|_| Err(e)), None),
    };
    let quoted = path.display().to_string().replace('\'', r"'\''");
    let (command, stop) = Command::new(format!("{command} '{quoted}'"), TIMEOUT);
    let read = move |wav: &[u8]| {
        let _file = save(&path, wav)?;
        match command.run() {
            Outcome::Passed(text) => Ok(text),
            Outcome::Failed { why, detail } => {
                let detail = detail.map(|detail| format!(": {detail}"));
                Err(format!(
                    "voice_command: {why}{}",
                    detail.unwrap_or_default()
                ))
            }
        }
    };
    (Box::new(read), Some(stop))
}

fn unique() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |now| now.as_nanos());
    format!("{}-{now}", std::process::id())
}

/// Deletes the file when it is dropped.
struct Recorded(PathBuf);

impl Drop for Recorded {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.0) {
            eprintln!("mantel: cannot delete {}: {e}", self.0.display());
        }
    }
}

/// Writes a recording that only its owner can read.
fn save(path: &Path, wav: &[u8]) -> Result<Recorded, String> {
    let cannot = |e| format!("cannot write {}: {e}", path.display());
    let mut options = OpenOptions::new();
    let file = options.write(true).create_new(true).mode(0o600).open(path);
    let mut file = file.map_err(cannot)?;
    let recorded = Recorded(path.into());
    file.write_all(wav).map_err(cannot)?;
    Ok(recorded)
}

enum Recording {
    Speech(Vec<i16>),
    Nothing,
    Cancelled,
}

fn record(program: &str, microphone: &str, shared: &Mutex<Shared>) -> Result<Recording, String> {
    let rate = RATE.to_string();
    let child = std::process::Command::new(program)
        .args(["-q", "-t", "raw", "-f", "S16_LE", "-c", "1"])
        .args(["-r", &rate, "-D", microphone])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = child.map_err(|e| match e.kind() {
        ErrorKind::NotFound => {
            format!("{program} is missing. `sudo apt install alsa-utils` installs it")
        }
        _ => format!("cannot run {program}: {e}"),
    })?;
    let mut sound = child.stdout.take().expect("it is piped");
    let mut errors = child.stderr.take().expect("it is piped");
    {
        let mut shared = lock(shared);
        shared.recorder = Some(child);
        if shared.enough {
            stop(&mut shared);
        }
    }

    let (mut samples, mut levels) = (Vec::new(), Vec::new());
    let mut part = [0; PART * 2];
    let end = loop {
        if sound.read_exact(&mut part).is_err() {
            break None;
        }
        let new = part
            .as_chunks()
            .0
            .iter()
            .map(|two| i16::from_le_bytes(*two));
        samples.extend(new);
        levels.push(level(&samples[samples.len() - PART..]));
        match judge(&levels) {
            Verdict::GoOn => {}
            verdict => break Some(verdict),
        }
    };
    let mut shared = lock(shared);
    stop(&mut shared);
    if let Some(mut recorder) = shared.recorder.take() {
        // It is stopped, so this takes no time.
        let _ = recorder.wait();
    }
    let enough = shared.enough;
    drop(shared);
    match end {
        Some(Verdict::Nothing) => Ok(Recording::Nothing),
        Some(_) => Ok(Recording::Speech(samples)),
        None if enough && levels.len() <= PAUSE => Ok(Recording::Cancelled),
        None if enough => Ok(Recording::Speech(samples)),
        None => {
            let mut why = Vec::new();
            let _ = errors.read_to_end(&mut why);
            let why = String::from_utf8_lossy(&why);
            let why = why.lines().map(str::trim).rfind(|line| !line.is_empty());
            let why = why.map_or("the recording broke off", reason);
            Err(format!("cannot record from {microphone:?}: {why}"))
        }
    }
}

/// Leaves out where in the program's code it happened, as in "arecord: main:834: audio open error".
fn reason(line: &str) -> &str {
    let line = line.strip_prefix("arecord: ").unwrap_or(line);
    match line.split_once(": ") {
        Some((place, reason)) if place.contains(':') => reason,
        _ => line,
    }
}

/// How loud a part is, from 0 to 32768. Cheap microphones are off center, which isn't sound.
fn level(part: &[i16]) -> f32 {
    let count = part.len() as f32;
    let middle = part.iter().map(|s| f32::from(*s)).sum::<f32>() / count;
    let power = part.iter().map(|s| (f32::from(*s) - middle).powi(2));
    (power.sum::<f32>() / count).sqrt()
}

#[derive(Debug, PartialEq)]
enum Verdict {
    GoOn,
    /// The question is over.
    Over,
    /// Nobody says anything.
    Nothing,
}

/// Decides whether to go on recording, from how loud each part was.
fn judge(levels: &[f32]) -> Verdict {
    if levels.len() >= LONGEST {
        return Verdict::Over;
    }
    let silent = levels.iter().take_while(|level| **level < 1.0).count();
    let heard = levels.get(silent + CRACKLE..).unwrap_or_default();
    // The room is as loud as the quietest parts, between the words.
    let mut sorted = heard.to_vec();
    sorted.sort_by(f32::total_cmp);
    let room = sorted.get(sorted.len() / 10).copied().unwrap_or_default();
    let loud = |level: &f32| *level > (room * LOUDER).max(FAINTEST);
    let speech = heard.iter().filter(|level| loud(level)).count();
    let pause = heard.iter().rev().take_while(|level| !loud(level)).count();
    if speech < SPEECH {
        if levels.len() >= PATIENCE {
            return Verdict::Nothing;
        }
    } else if pause >= PAUSE {
        return Verdict::Over;
    }
    Verdict::GoOn
}

fn wav(samples: &[i16]) -> Vec<u8> {
    let bytes = samples.len() as u32 * 2;
    let mut wav = Vec::with_capacity(44 + bytes as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    // Plain samples, on one channel.
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    wav.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    wav
}

fn question(text: &str) -> Result<Heard, String> {
    let text = control::one_line(text, LONGEST_QUESTION)
        .map_err(|e| format!("the question is too long: {e}"))?;
    // Whisper writes things like "[BLANK_AUDIO]" and "(wind blowing)" when nobody speaks.
    let around = |open, close| text.starts_with(open) && text.ends_with(close);
    if text.is_empty() || around('[', ']') || around('(', ')') {
        return Ok(Heard::Nothing);
    }
    Ok(Heard::Question(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `judge` part by part, and returns when it decided something.
    fn follow(levels: &[f32]) -> (usize, Verdict) {
        let verdicts = (1..=levels.len()).map(|count| (count, judge(&levels[..count])));
        let mut decided = verdicts.filter(|(_, verdict)| *verdict != Verdict::GoOn);
        decided.next().unwrap_or((levels.len(), Verdict::GoOn))
    }

    /// Parts that are this loud, each for a number of times.
    fn parts(parts: &[(f32, usize)]) -> Vec<f32> {
        let parts = parts.iter();
        parts
            .flat_map(|(level, count)| vec![*level; *count])
            .collect()
    }

    #[test]
    fn a_pause_ends_a_question() {
        // Words with short pauses in a room that isn't quiet, and the same without any wait before them.
        let words = [
            (2_000.0, 6),
            (150.0, 2),
            (900.0, 5),
            (150.0, 8),
            (1_500.0, 6),
        ];
        let speech = [&words[..], &[(150.0, 40)]].concat();
        let start = [(0.0, 2), (9_000.0, 1), (150.0, 12)];
        assert_eq!(follow(&parts(&speech)), (27 + PAUSE, Verdict::Over));
        let waited = parts(&[&start[..], &speech].concat());
        assert_eq!(follow(&waited), (15 + 27 + PAUSE, Verdict::Over));
    }

    #[test]
    fn it_does_not_wait_forever() {
        for quiet in [0.0, 20.0, 150.0, 3_000.0] {
            let room = parts(&[(quiet, 400)]);
            assert_eq!(follow(&room), (PATIENCE, Verdict::Nothing), "{quiet}");
        }
        // One tap on the screen.
        let tap = parts(&[(100.0, 10), (9_000.0, 2), (100.0, 100)]);
        assert_eq!(follow(&tap), (PATIENCE, Verdict::Nothing));
        let endless = parts(&[(100.0, 10)]);
        let endless = [endless, parts(&[(2_000.0, 8), (100.0, 2)]).repeat(40)].concat();
        assert_eq!(follow(&endless), (LONGEST, Verdict::Over));
    }

    #[test]
    fn levels_ignore_an_offset() {
        assert_eq!(level(&[500; PART]), 0.0);
        let wave: Vec<i16> = (0..PART)
            .map(|i| if i % 2 == 0 { 700 } else { 500 })
            .collect();
        assert_eq!(level(&wave), 100.0);
    }

    #[test]
    fn a_recording_is_a_wav_file() {
        let wav = wav(&[1, -2]);
        assert_eq!(
            (wav.len(), &wav[..4], &wav[8..16]),
            (48, &b"RIFF"[..], &b"WAVEfmt "[..])
        );
        assert_eq!(wav[4..8], 40u32.to_le_bytes());
        assert_eq!(wav[24..28], 16_000u32.to_le_bytes());
        assert_eq!(wav[40..], [4, 0, 0, 0, 1, 0, 0xfe, 0xff]);
    }

    #[test]
    fn noises_are_not_questions() {
        for nothing in ["", " \n", "[BLANK_AUDIO]\n", " (wind blowing)"] {
            assert_eq!(question(nothing), Ok(Heard::Nothing), "{nothing}");
        }
        let two = question(" How far is\n the moon?\n");
        assert_eq!(two, Ok(Heard::Question("How far is the moon?".into())));
        assert!(
            question(&"a".repeat(3_000))
                .unwrap_err()
                .contains("too long")
        );
    }

    fn shared() -> Mutex<Shared> {
        Mutex::new(Shared {
            stage: Stage::Recording,
            recorder: None,
            enough: false,
            dropped: false,
        })
    }

    #[test]
    fn it_says_why_it_cannot_record() {
        let why = |program: &str| record(program, "default", &shared()).err().unwrap();
        assert!(why("no-such-program").contains("apt install alsa-utils"));
        for (line, says) in [
            (
                "arecord: main:834: audio open error: No such file",
                "audio open error: No such file",
            ),
            ("arecord: xrun:1: a", "a"),
            ("arecord: a: b", "a: b"),
        ] {
            assert_eq!(reason(line), says);
        }
        // Ends without a word.
        assert_eq!(
            why("true"),
            "cannot record from \"default\": the recording broke off"
        );
    }

    #[test]
    fn a_recording_is_private_and_goes_away() {
        let folder = std::env::temp_dir().join(format!("mantel-test-{}", unique()));
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("a.wav");
        let saved = save(&path, b"hello").unwrap();
        let mode = std::os::unix::fs::PermissionsExt::mode;
        assert_eq!(mode(&path.metadata().unwrap().permissions()) & 0o777, 0o600);
        assert!(save(&path, b"again").is_err());
        drop(saved);
        assert!(!path.exists());
        std::fs::remove_dir(&folder).unwrap();
    }
}
