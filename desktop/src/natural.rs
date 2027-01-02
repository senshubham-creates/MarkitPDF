//! The Supertonic 3 voice: a small speech model that runs on the computer's
//! processor through sherpa-onnx, so reading works without the internet.
//! Its files come from `scripts/fetch-voice.sh`, which puts them in
//! `desktop/voice/` (and the release builds copy that folder into the app).
//!
//! One thread makes the sound. It is told what is wanted, in order: the
//! sentence to say now and the ones after it, so there is no wait between
//! sentences. Anything no longer wanted is dropped.

use crate::speech::{Manner, VOICES};
use anyhow::{Result, anyhow, bail};
use rodio::{MixerDeviceSink, Player, buffer::SamplesBuffer};
use sherpa_onnx::{
    GenerationConfig, OfflineTts, OfflineTtsConfig, OfflineTtsModelConfig,
    OfflineTtsSupertonicModelConfig,
};
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

/// Steps the model takes for a sentence: more sounds better, and is slower.
const STEPS: i32 = 8;

/// The quickest the model speaks without losing words. Faster reading than
/// this is made from it by `quicken`.
const MODEL_SPEED: f32 = 1.2;

/// Where the voice's files are, if they are anywhere.
fn voice_dir() -> Option<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(p) = std::env::var("MARKITPDF_VOICE_DIR") {
        dirs.push(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        // Next to MarkitPDF.exe on Windows; in the app's Resources on a Mac.
        dirs.push(dir.join("voice"));
        dirs.push(dir.join("../Resources/voice"));
    }
    dirs.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("voice"));
    dirs.into_iter().find(|d| d.join("voice.bin").is_file())
}

/// Whether the voice's files are here.
pub fn available() -> bool {
    static HERE: OnceLock<bool> = OnceLock::new();
    *HERE.get_or_init(|| voice_dir().is_some())
}

/// The language to read in, by its letters. `None` is one the model doesn't
/// know. Languages in Latin letters are all read as English.
fn language(text: &str) -> Option<&'static str> {
    let mut counts = [0usize; 9];
    for c in text.chars().filter(|c| c.is_alphabetic()) {
        counts[match c as u32 {
            0..=0x24F | 0x1E00..=0x1EFF => 0,
            0x370..=0x3FF | 0x1F00..=0x1FFF => 1,
            0x400..=0x52F => 2,
            0x600..=0x6FF | 0x750..=0x77F => 3,
            0x900..=0x97F => 4,
            0x1100..=0x11FF | 0xAC00..=0xD7AF => 5,
            0x3040..=0x30FF => 6,
            0x4E00..=0x9FFF => 7,
            _ => 8,
        }] += 1;
    }
    // Chinese characters with kana among them are Japanese.
    if counts[6] > 0 {
        counts[6] += std::mem::take(&mut counts[7]);
    }
    let most = (0..9).rev().max_by_key(|i| counts[*i])?;
    ["en", "el", "ru", "ar", "hi", "ko", "ja"]
        .get(most)
        .copied()
}

/// A sentence in a voice, as it goes to the model.
#[derive(Clone, Debug, PartialEq)]
struct Line {
    text: String,
    language: &'static str,
    how: Manner,
}

impl Line {
    fn new(text: &str, mut how: Manner) -> Option<Line> {
        // (A zero character would end the text early.)
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        how.voice = how.voice.min(VOICES.len() - 1);
        let language = language(&text)?;
        let text = match language {
            "en" => crate::words::in_words(&text),
            _ => text,
        };
        Some(Line {
            text,
            language,
            how,
        })
    }
}

#[derive(Clone)]
struct Sound {
    samples: Arc<[f32]>,
    rate: u32,
}

#[derive(Default)]
struct Work {
    /// What to make, the most urgent first.
    wanted: Vec<Line>,
    /// What was made of it; `None` if that failed.
    made: Vec<(Line, Option<Sound>)>,
    /// The model could not be loaded.
    broken: bool,
}

/// The thread that makes the sound, and what it shares.
#[derive(Default)]
struct Maker {
    work: Mutex<Work>,
    changed: Condvar,
}

impl Maker {
    fn get() -> Arc<Maker> {
        static MAKER: OnceLock<Arc<Maker>> = OnceLock::new();
        MAKER
            .get_or_init(|| {
                let maker = Arc::new(Maker::default());
                let m = maker.clone();
                std::thread::spawn(move || m.run());
                maker
            })
            .clone()
    }

    fn lock(&self) -> MutexGuard<'_, Work> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn want(&self, lines: Vec<Line>) {
        let mut work = self.lock();
        work.made.retain(|(l, _)| lines.contains(l));
        work.wanted = lines;
        self.changed.notify_all();
    }

    fn run(self: Arc<Maker>) {
        let Some(model) = load() else {
            self.lock().broken = true;
            return;
        };
        loop {
            let line = {
                let mut work = self.lock();
                loop {
                    let todo = work
                        .wanted
                        .iter()
                        .find(|l| !work.made.iter().any(|(m, _)| m == *l));
                    if let Some(l) = todo {
                        break l.clone();
                    }
                    work = self
                        .changed
                        .wait(work)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            };
            let (me, l) = (self.clone(), line.clone());
            // Long text comes in parts: stop between them if it isn't wanted.
            let go_on = move |_: &[f32], _: f32| me.lock().wanted.contains(&l);
            let config = GenerationConfig {
                speed: line.how.speed.min(MODEL_SPEED),
                sid: line.how.voice as i32,
                num_steps: STEPS,
                extra: Some([("lang".to_string(), line.language.into())].into()),
                ..Default::default()
            };
            let sound = model
                .generate_with_config(&line.text, &config, Some(go_on))
                .filter(|a| !a.samples().is_empty())
                .map(|a| {
                    let (samples, rate) = (a.samples(), a.sample_rate() as u32);
                    let faster = line.how.speed / MODEL_SPEED;
                    Sound {
                        samples: if faster > 1.0 {
                            quicken(samples, rate, faster).into()
                        } else {
                            samples.into()
                        },
                        rate,
                    }
                });
            let mut work = self.lock();
            if work.wanted.contains(&line) {
                work.made.push((line, sound));
            }
        }
    }
}

/// Makes speech `times` as fast at the same pitch: short overlapping pieces
/// are put closer together, each taken from where it best carries on the wave
/// before it (the WSOLA method).
fn quicken(sound: &[f32], rate: u32, times: f32) -> Vec<f32> {
    // Pieces of 30 ms, half overlapping, moved by up to 8 ms to fit.
    let half = rate as usize * 15 / 1000;
    let reach = rate as usize * 8 / 1000;
    if sound.len() < 4 * half + 2 * reach {
        return sound.to_vec();
    }
    let fade = |i: usize| 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / half as f32).cos();
    let mut out = sound[..half].to_vec();
    // Where the sound would go on by itself.
    let mut follow = half;
    for k in 1.. {
        let middle = (k as f32 * half as f32 * times) as usize;
        if middle + reach + 2 * half > sound.len() || follow + half > sound.len() {
            break;
        }
        let want = &sound[follow..follow + half];
        // Every 4th sample is enough to compare by.
        let fit = |at: usize| {
            let (mut dot, mut power) = (0.0, 1e-6);
            for i in (0..half).step_by(4) {
                dot += want[i] * sound[at + i];
                power += sound[at + i] * sound[at + i];
            }
            dot / f32::sqrt(power)
        };
        let best = (middle.saturating_sub(reach)..=middle + reach)
            .step_by(2)
            .map(|at| (at, fit(at)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(middle, |(at, _)| at);
        out.extend((0..half).map(|i| want[i] * (1.0 - fade(i)) + sound[best + i] * fade(i)));
        follow = best + half;
    }
    out.extend_from_slice(&sound[follow..]);
    out
}

fn load() -> Option<OfflineTts> {
    let dir = voice_dir()?;
    let file = |name: &str| Some(dir.join(name).to_string_lossy().into_owned());
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    OfflineTts::create(&OfflineTtsConfig {
        model: OfflineTtsModelConfig {
            supertonic: OfflineTtsSupertonicModelConfig {
                duration_predictor: file("duration_predictor.int8.onnx"),
                text_encoder: file("text_encoder.int8.onnx"),
                vector_estimator: file("vector_estimator.int8.onnx"),
                vocoder: file("vocoder.int8.onnx"),
                tts_json: file("tts.json"),
                unicode_indexer: file("unicode_indexer.bin"),
                voice_style: file("voice.bin"),
            },
            num_threads: (cores / 2).clamp(1, 4) as i32,
            ..Default::default()
        },
        ..Default::default()
    })
}

/// Plays what the maker makes.
#[derive(Default)]
pub struct Speaker {
    /// The line asked for, until its sound starts.
    waiting: Option<Line>,
    playing: Option<Player>,
    /// The computer's sound output, opened for the first sound.
    output: Option<MixerDeviceSink>,
}

impl Speaker {
    /// Returns false if this has to be read by another voice.
    pub fn say(&mut self, text: &str, next: &[String], how: Manner) -> Result<bool> {
        self.playing = None;
        self.waiting = None;
        if !available() || Maker::get().lock().broken {
            return Ok(false);
        }
        let Some(line) = Line::new(text, how) else {
            return Ok(false);
        };
        let mut lines = vec![line.clone()];
        lines.extend(next.iter().filter_map(|t| Line::new(t, how)));
        Maker::get().want(lines);
        self.waiting = Some(line);
        self.start()?;
        Ok(true)
    }

    /// Starts the sound if it is ready.
    fn start(&mut self) -> Result<()> {
        let Some(line) = &self.waiting else {
            return Ok(());
        };
        let sound = {
            let work = Maker::get();
            let work = work.lock();
            if work.broken {
                bail!("The reading voice couldn't start. Press play to use the computer's voice");
            }
            match work.made.iter().find(|(l, _)| l == line) {
                Some((_, sound)) => sound.clone(),
                None => return Ok(()),
            }
        };
        self.waiting = None;
        // (A sentence the model can't say is passed over.)
        let Some(sound) = sound else { return Ok(()) };
        if self.output.is_none() {
            let mut output = rodio::DeviceSinkBuilder::open_default_sink()
                .map_err(|_| anyhow!("No sound output was found"))?;
            output.log_on_drop(false);
            self.output = Some(output);
        }
        if let (Some(output), Some(rate)) = (&self.output, NonZero::new(sound.rate)) {
            let player = Player::connect_new(output.mixer());
            player.append(SamplesBuffer::new(
                NonZero::<u16>::MIN,
                rate,
                sound.samples.to_vec(),
            ));
            self.playing = Some(player);
        }
        Ok(())
    }

    pub fn preparing(&self) -> bool {
        self.waiting.is_some()
    }

    /// Whether the line was said; `None` if this isn't the voice saying it.
    pub fn finished(&mut self) -> Result<Option<bool>> {
        if let Err(e) = self.start() {
            self.stop();
            return Err(e);
        }
        if self.waiting.is_some() {
            return Ok(Some(false));
        }
        Ok(self.playing.as_ref().map(|p| p.empty()))
    }

    pub fn stop(&mut self) {
        // Dropping the player ends its sound.
        self.playing = None;
        self.waiting = None;
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        if available() {
            Maker::get().want(Vec::new());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const HOW: Manner = Manner {
        speed: 1.0,
        voice: 0,
    };

    #[test]
    fn reads_each_script_in_its_language() {
        assert_eq!(language("Plain English, and naïve café."), Some("en"));
        assert_eq!(language("यह एक वाक्य है, PDF में।"), Some("hi"));
        assert_eq!(language("これは漢字です"), Some("ja"));
        assert_eq!(language("这是中文"), None);
        assert_eq!(language("3.5"), Some("en"));
    }

    #[test]
    fn a_voice_that_is_gone_is_the_nearest_one() {
        let how = Manner { voice: 99, ..HOW };
        let line = Line::new("Zero\0 inside", how).unwrap();
        assert_eq!((line.text.as_str(), line.how.voice), ("Zero inside", 9));
    }

    #[test]
    fn faster_speech_keeps_its_pitch() {
        let rate = 44100;
        let tone = |i: usize| (i as f32 * 200.0 * std::f32::consts::TAU / rate as f32).sin();
        let sound: Vec<f32> = (0..rate as usize).map(tone).collect();
        let fast = quicken(&sound, rate, 1.6);
        let ratio = sound.len() as f32 / fast.len() as f32;
        assert!((1.5..1.7).contains(&ratio), "{ratio} times");
        let rises = fast.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0);
        let pitch = rises.count() as f32 * rate as f32 / fast.len() as f32;
        assert!((190.0..210.0).contains(&pitch), "{pitch} Hz");
        assert_eq!(quicken(&[0.5; 9], rate, 1.6), [0.5; 9]);
    }

    /// Needs the voice's files (`scripts/fetch-voice.sh`).
    #[test]
    fn makes_the_sound_of_what_is_wanted() {
        if !available() {
            let must = std::env::var_os("MARKITPDF_REQUIRE_VOICE").is_some();
            assert!(!must, "the voice's files are missing");
            return;
        }
        let maker = Maker::get();
        let fast = Manner {
            speed: 2.0,
            voice: 5,
        };
        let lines: Vec<Line> = [
            ("Hello there, reader.", HOW),
            ("Hello there, reader.", fast),
        ]
        .into_iter()
        .filter_map(|(t, how)| Line::new(t, how))
        .collect();
        maker.want(lines.clone());
        let start = Instant::now();
        while maker.lock().made.len() < 2 {
            assert!(!maker.lock().broken, "the model didn't load");
            assert!(start.elapsed() < Duration::from_secs(120), "too slow");
            std::thread::sleep(Duration::from_millis(50));
        }
        let seconds = |line: &Line| {
            let work = maker.lock();
            let (_, sound) = work.made.iter().find(|(l, _)| l == line).unwrap();
            let sound = sound.as_ref().unwrap();
            assert!(sound.samples.iter().any(|s| s.abs() > 0.05), "silence");
            sound.samples.len() as f32 / sound.rate as f32
        };
        let (normal, quick) = (seconds(&lines[0]), seconds(&lines[1]));
        assert!((0.8..5.0).contains(&normal), "{normal} s");
        assert!(quick < normal, "{quick} s is not quicker than {normal} s");
        maker.want(Vec::new());
        assert!(maker.lock().made.is_empty());
    }
}
