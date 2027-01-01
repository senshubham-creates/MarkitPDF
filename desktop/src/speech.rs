//! Reading aloud with the Supertonic 3 voice (see `natural`). Without its
//! files, or for a language it doesn't know, the computer's own voice reads:
//! `say` on a Mac, the Windows speech engine through PowerShell, and espeak on
//! Linux. Nothing is sent anywhere. The text is split into sentences, said one
//! at a time, so the one being read can be marked on the page.

use crate::selection::CharBox;

/// The sentences of a page, as ranges of its characters. A heading or a
/// caption is a sentence of its own.
pub fn sentences(chars: &[CharBox]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    let word = |s: usize, e: usize| chars[s..e].iter().any(|c| c.ch.is_alphanumeric());
    let mut push = |s: usize, e: usize| {
        let mut s = s;
        while s < e && chars[s].ch.is_whitespace() {
            s += 1;
        }
        if s < e && word(s, e) {
            out.push((s, e));
        }
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].ch;
        if matches!(c, '\n' | '\r') && new_block(chars, start, i) {
            push(start, i);
            start = i + 1;
        } else if matches!(c, '.' | '!' | '?' | '…') {
            // Closing quotes, brackets and "[2]" belong to the sentence.
            let mut e = i + 1;
            while e < chars.len() && matches!(chars[e].ch, '"' | '”' | '’' | ')' | ']' | '.') {
                e += 1;
            }
            let space = chars.get(e).is_none_or(|c| c.ch.is_whitespace());
            let next = chars[e.min(chars.len())..]
                .iter()
                .map(|c| c.ch)
                .find(|c| !c.is_whitespace());
            let small = next.is_some_and(char::is_lowercase);
            if space && !small && !(c == '.' && abbreviation(chars, start, i)) {
                push(start, e);
                start = e;
            }
            i = e;
            continue;
        }
        i += 1;
    }
    push(start, chars.len());
    out
}

/// Whether the text after the line break at `i` is a new paragraph or
/// heading: letters of another size, or a wide gap.
fn new_block(chars: &[CharBox], start: usize, i: usize) -> bool {
    let before = chars[start..i].iter().rev().find_map(|c| c.rect);
    let after = chars[i..].iter().take(4).find_map(|c| c.rect);
    let (Some(a), Some(b)) = (before, after) else {
        return false;
    };
    let size = (a.h / b.h).max(b.h / a.h);
    let gap = b.y - (a.y + a.h);
    size > 1.12 || gap > a.h * 0.9
}

/// "Dr.", "et al.", "e.g.", "J." and the number of "3." don't end one.
fn abbreviation(chars: &[CharBox], start: usize, dot: usize) -> bool {
    let w: Vec<char> = chars[start..dot]
        .iter()
        .rev()
        .map(|c| c.ch)
        .take_while(|c| !c.is_whitespace() && *c != '(')
        .collect();
    let w: String = w.into_iter().rev().collect();
    let one_letter = w.chars().count() == 1 && w.chars().all(char::is_uppercase);
    let heading_number = !w.is_empty()
        && w.chars().all(|c| c.is_ascii_digit() || c == '.')
        && chars[start..dot]
            .iter()
            .filter(|c| !c.ch.is_whitespace())
            .count()
            == w.len();
    one_letter
        || heading_number
        || matches!(
            w.to_lowercase().as_str(),
            "dr" | "mr"
                | "mrs"
                | "ms"
                | "prof"
                | "fig"
                | "figs"
                | "eq"
                | "no"
                | "vol"
                | "al"
                | "vs"
                | "e.g"
                | "i.e"
                | "cf"
                | "st"
                | "sec"
                | "pp"
                | "ed"
                | "eds"
                | "approx"
        )
}

/// What to say for some text: without "[2]" marks and hyphens at line ends.
pub fn spoken(text: &str) -> String {
    let joined = text.replace("-\n", "").replace('\n', " ");
    let mut out = String::new();
    let mut rest = joined.as_str();
    while let Some(i) = rest.find('[') {
        let close = rest[i..].find(']').map(|k| i + k);
        let mark = close.is_some_and(|c| {
            rest[i + 1..c]
                .chars()
                .all(|c| c.is_ascii_digit() || " ,;-–".contains(c))
        });
        match close {
            Some(c) if mark => {
                out.push_str(rest[..i].trim_end());
                rest = &rest[c + 1..];
            }
            _ => {
                out.push_str(&rest[..=i]);
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The natural voices to choose from, in the order of their numbers.
pub const VOICES: [&str; 10] = [
    "Female 1", "Female 2", "Female 3", "Female 4", "Female 5", "Male 1", "Male 2", "Male 3",
    "Male 4", "Male 5",
];

/// How to say something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Manner {
    /// 1 is normal.
    pub speed: f32,
    /// Which of `VOICES`.
    pub voice: usize,
}

/// Says one sentence at a time.
#[derive(Default)]
pub struct Voice {
    natural: crate::natural::Speaker,
    system: voice::Voice,
}

impl Voice {
    /// Whether the natural voices are here to choose from.
    pub fn has_natural() -> bool {
        crate::natural::available()
    }

    /// Starts saying `text`. `next` is what will probably follow, which the
    /// natural voice gets ready meanwhile.
    pub fn say(&mut self, text: &str, next: &[String], how: Manner) -> anyhow::Result<()> {
        self.stop();
        if self.natural.say(text, next, how)? {
            return Ok(());
        }
        let _ = next;
        self.system.say(text, how.speed)
    }

    /// Whether the voice is still being made, so nothing is heard yet.
    pub fn preparing(&self) -> bool {
        self.natural.preparing()
    }

    /// Whether the sentence has been said. Call it often: it also starts the
    /// sound once it is ready.
    pub fn finished(&mut self) -> anyhow::Result<bool> {
        if let Some(done) = self.natural.finished()? {
            return Ok(done);
        }
        Ok(self.system.finished())
    }

    pub fn stop(&mut self) {
        self.natural.stop();
        self.system.stop();
    }
}

/// The iPad's own voice.
#[cfg(target_os = "ios")]
mod voice {
    use anyhow::Result;
    use objc2::rc::Retained;
    use objc2_avf_audio::{AVSpeechBoundary, AVSpeechSynthesizer, AVSpeechUtterance};
    use objc2_foundation::NSString;

    #[derive(Default)]
    pub struct Voice {
        speaker: Option<Retained<AVSpeechSynthesizer>>,
    }

    impl Voice {
        pub fn say(&mut self, text: &str, speed: f32) -> Result<()> {
            self.stop();
            // SAFETY: plain calls; the rate is kept between its two ends.
            unsafe {
                let words = AVSpeechUtterance::speechUtteranceWithString(&NSString::from_str(text));
                // 0.5 is the usual speed, and 1 the fastest.
                words.setRate((0.5 + (speed - 1.0) * 0.12).clamp(0.3, 0.7));
                self.speaker
                    .get_or_insert_with(|| AVSpeechSynthesizer::new())
                    .speakUtterance(&words);
            }
            Ok(())
        }

        pub fn finished(&mut self) -> bool {
            // SAFETY: a plain question.
            self.speaker
                .as_ref()
                .is_none_or(|s| unsafe { !s.isSpeaking() })
        }

        pub fn stop(&mut self) {
            if let Some(s) = &self.speaker {
                // SAFETY: a plain call.
                unsafe { s.stopSpeakingAtBoundary(AVSpeechBoundary::Immediate) };
            }
        }
    }

    impl Drop for Voice {
        fn drop(&mut self) {
            self.stop();
        }
    }
}

#[cfg(not(any(windows, target_os = "ios")))]
mod voice {
    use anyhow::{Context, Result};
    use std::io::Write;
    use std::process::{Child, Command, Stdio};

    /// One program for each sentence; stopping it stops the voice.
    #[derive(Default)]
    pub struct Voice {
        child: Option<Child>,
    }

    impl Voice {
        pub fn say(&mut self, text: &str, speed: f32) -> Result<()> {
            self.stop();
            let wpm = (175.0 * speed).round().to_string();
            // The text goes in by standard input, never as an argument.
            let tries: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
                &[("/usr/bin/say", &["-r", "WPM", "-f", "-"])]
            } else {
                &[
                    ("espeak-ng", &["-s", "WPM", "--stdin"]),
                    ("espeak", &["-s", "WPM", "--stdin"]),
                ]
            };
            let mut child = tries
                .iter()
                .find_map(|(program, args)| {
                    Command::new(program)
                        .args(args.iter().map(|a| if *a == "WPM" { &wpm } else { *a }))
                        .stdin(Stdio::piped())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                        .ok()
                })
                .context("This computer has no voice to read with")?;
            if let Some(mut pipe) = child.stdin.take() {
                pipe.write_all(text.as_bytes())?;
            }
            self.child = Some(child);
            Ok(())
        }

        pub fn finished(&mut self) -> bool {
            self.child
                .as_mut()
                .is_none_or(|c| !matches!(c.try_wait(), Ok(None)))
        }

        pub fn stop(&mut self) {
            if let Some(mut c) = self.child.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }

    impl Drop for Voice {
        fn drop(&mut self) {
            self.stop();
        }
    }
}

#[cfg(windows)]
mod voice {
    use anyhow::{Context, Result};
    use base64::Engine as _;
    use std::io::{BufRead, BufReader, Write};
    use std::os::windows::process::CommandExt;
    use std::process::{Child, ChildStdin, Command, Stdio};
    use std::sync::mpsc::{Receiver, channel};

    /// One PowerShell that stays open (starting it takes a second): a line
    /// in is a speed and the text, a line out means it was said.
    const SCRIPT: &str = "Add-Type -AssemblyName System.Speech; \
        $v = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
        while (($l = [Console]::In.ReadLine()) -ne $null) { \
          $p = $l.Split(' '); $v.Rate = [int]$p[0]; \
          $v.Speak([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($p[1]))); \
          [Console]::Out.WriteLine('ok'); [Console]::Out.Flush() }";

    #[derive(Default)]
    pub struct Voice {
        shell: Option<(Child, ChildStdin, Receiver<()>)>,
        speaking: bool,
    }

    impl Voice {
        pub fn say(&mut self, text: &str, speed: f32) -> Result<()> {
            if self.speaking {
                self.stop();
            }
            if self.shell.is_none() {
                const NO_WINDOW: u32 = 0x0800_0000;
                let mut child = Command::new("powershell.exe")
                    .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .creation_flags(NO_WINDOW)
                    .spawn()
                    .context("The Windows voice couldn't start")?;
                let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
                let (stdin, stdout) = stdin.zip(stdout).context("No voice")?;
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    for _ in BufReader::new(stdout).lines().map_while(Result::ok) {
                        if tx.send(()).is_err() {
                            break;
                        }
                    }
                });
                self.shell = Some((child, stdin, rx));
            }
            if let Some((_, stdin, _)) = &mut self.shell {
                // Windows counts speed from -10 (a third) to 10 (three times).
                let rate = (speed.ln() / 3f32.ln() * 10.0).round() as i32;
                let text = base64::engine::general_purpose::STANDARD.encode(text);
                writeln!(stdin, "{rate} {text}")?;
                stdin.flush()?;
                self.speaking = true;
            }
            Ok(())
        }

        pub fn finished(&mut self) -> bool {
            if !self.speaking {
                return true;
            }
            let done = match &mut self.shell {
                // (Also when PowerShell has gone away.)
                Some((child, _, rx)) => {
                    rx.try_recv().is_ok() || !matches!(child.try_wait(), Ok(None))
                }
                None => true,
            };
            self.speaking = !done;
            done
        }

        pub fn stop(&mut self) {
            self.speaking = false;
            if let Some((mut child, ..)) = self.shell.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    impl Drop for Voice {
        fn drop(&mut self) {
            self.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PageRect;

    fn page(s: &str) -> Vec<CharBox> {
        s.chars().map(|ch| CharBox { ch, rect: None }).collect()
    }
    fn split(s: &str) -> Vec<String> {
        let c = page(s);
        sentences(&c)
            .into_iter()
            .map(|(a, b)| c[a..b].iter().map(|c| c.ch).collect())
            .collect()
    }

    #[test]
    fn sentences_end_where_they_should() {
        assert_eq!(
            split("One here. Dr. Smith et al. said “two.” Is it 3.5? Yes [2]. the end"),
            [
                "One here.",
                "Dr. Smith et al. said “two.”",
                "Is it 3.5?",
                "Yes [2]. the end"
            ]
        );
        assert_eq!(split("2. Method"), ["2. Method"]);
        assert!(split(" . \n").is_empty());
    }

    #[test]
    fn a_heading_is_read_on_its_own() {
        let mut c = page("Big title\nSmall text");
        for (i, ch) in c.iter_mut().enumerate() {
            let (y, h) = if i < 9 { (10.0, 24.0) } else { (40.0, 12.0) };
            ch.rect = (ch.ch != '\n').then_some(PageRect {
                x: i as f32 * 8.0,
                y,
                w: 8.0,
                h,
            });
        }
        assert_eq!(sentences(&c), [(0, 9), (10, 20)]);
    }

    #[test]
    fn citation_marks_are_not_read_out() {
        assert_eq!(
            spoken("as shown [2, 3]. Mar-\ngins [sic]"),
            "as shown. Margins [sic]"
        );
    }
}
