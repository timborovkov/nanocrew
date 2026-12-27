//! Videos of a computer's two screens, for a nano to show its owner that something works.
//!
//! Each is recorded by whoever the screen runs as, so nothing the nano runs gets to the browser's. It's one
//! at a time, and `record_screen` in `ai/tools/recording.rs` is the only tool for it.

use std::sync::{Arc, PoisonError};
use std::time::Duration;

use tokio::sync::OwnedMutexGuard;

use super::browser::AS_BROWSER;
use super::desktop::{AS_SCREEN, Desk, put_up_desktop};
use super::docker::{Docker, unavailable};
use super::files::MAX_WRITE_BYTES;
use super::screen::{ScreenOf, browser_screen};
use super::{Desktop, Mode, Sandbox, lock};

/// Asks the recorder to end, so what was recorded is whole.
const END: &str = "\
    who=$(id -un)
    going=over
    pgrep -x -u $who ffmpeg >/dev/null && going=on
    [ -d .recording ] && : >.recording/stop
    for _ in $(seq 50); do
        pgrep -x -u $who ffmpeg >/dev/null || break
        sleep 0.1
    done
    pkill -KILL -x -u $who ffmpeg";

/// `$1` is the recorder, and `$2` says whether to draw the pointer.
const RECORD: &str = "\
    [ -S .screen/socket ] || exit 3
    command -v ffmpeg >/dev/null || exit 4
    rm -rf .recording
    mkdir -m 700 .recording
    XAUTHORITY=$PWD/.screen/secret DISPLAY=:$(cat .screen/number 2>/dev/null || echo 1) \
        setsid python3 -I -c \"$1\" .recording \"$2\" >/dev/null 2>&1 </dev/null &
    for _ in $(seq 100); do
        [ -s .recording/raw.mkv ] && exit 0
        sleep 0.1
    done
    : >.recording/stop
    exit 5";
const RECORDER: &str = include_str!("record.py");
const NO_SCREEN: i32 = 3;
const NO_RECORDER: i32 = 4;

/// Browsers and phones play an MP4 with its index first. Says whether it was still recording and how many
/// seconds it has, and then hands it over.
const HAND_OVER: &str = "\
    cd .recording 2>/dev/null && [ -s raw.mkv ] || exit 3
    timeout 40 ffmpeg -nostdin -loglevel error -y -i raw.mkv -c copy -movflags +faststart video.mp4 \
        >/dev/null 2>&1 </dev/null || { rm -f raw.mkv video.mp4; exit 5; }
    echo $going $(ffprobe -v error -show_entries format=duration -of csv=p=0 video.mp4)
    cat video.mp4 && rm -f raw.mkv video.mp4";
const NOTHING_THERE: i32 = 3;
const BROKEN: i32 = 5;

const TIME_LIMIT: Duration = Duration::from_secs(90);

/// What's being recorded on a computer, or was until something ended it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Recording {
    screen: ScreenOf,
    run_id: Option<u64>,
}

/// A finished recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    pub screen: ScreenOf,
    /// An MP4.
    pub video: Vec<u8>,
    pub seconds: u64,
    /// Whether it had ended before the nano was done.
    pub ended_early: bool,
}

impl Sandbox {
    /// Start to record one of the screens for a run. The desktop opens if it isn't.
    pub async fn start_recording(&self, name: &str, screen: ScreenOf, run_id: Option<u64>) -> laravel::Result<()> {
        // One from another run is of no use to anyone any more...
        if let Some(now) = self.recording_of(name, run_id) {
            return Err(laravel::abort_with(
                409,
                format!("You're recording your {} already. Stop that first.", now.screen.word()),
            ));
        }

        let _on = self.keep_on(name).await?;

        let started = match &*self.here()? {
            Mode::Docker(docker) => {
                if screen == ScreenOf::Browser {
                    self.with_browser().await?;
                }

                // If the run is stopped meanwhile, this still goes on until it records. Whoever ends it waits for
                // that, and has to find it here...
                let held = self.hold_recorder(name).await;
                lock(&self.recordings).insert(name.to_owned(), Recording { screen, run_id });
                let (docker, name) = (Arc::clone(docker), name.to_owned());

                tokio::spawn(async move {
                    let _held = held;
                    record(&docker, &name, screen).await
                })
                .await?
            }
            Mode::Fake(fake) => {
                fake.record(Some(screen));
                lock(&self.recordings).insert(name.to_owned(), Recording { screen, run_id });

                Ok(())
            }
        };

        // It may record all the same, if only the answer got lost. Then it's ended with its run, if not now...
        if started.is_err() && self.end_recording(name, screen).await.is_ok() {
            lock(&self.recordings).remove(name);
        }

        started
    }

    /// Stop recording, and get the video. It's gone from the computer after that.
    pub async fn stop_recording(&self, name: &str, run_id: Option<u64>) -> laravel::Result<Clip> {
        let Some(Recording { screen, .. }) = self.recording_of(name, run_id) else {
            return Err(laravel::abort_with(
                409,
                "You aren't recording anything. Start first, then do what the video should show.",
            ));
        };
        let _on = self.keep_on(name).await?;

        let answer = match &*self.here()? {
            Mode::Docker(docker) => {
                let script = format!("{END}\n{HAND_OVER}");
                let (code, answer) = docker
                    .run_script(name, user_of(screen), TIME_LIMIT, (&script, &[]), &[], MAX_WRITE_BYTES)
                    .await?;

                match code {
                    Some(0) => Some(answer),
                    Some(NOTHING_THERE) => None,
                    // It won't get any better, and would keep the nano from starting another one...
                    Some(BROKEN) => {
                        lock(&self.recordings).remove(name);

                        return Err(laravel::abort_with(
                            422,
                            "The recording broke, so there's no video. Start another one.",
                        ));
                    }
                    _ => return Err(unavailable("its recording didn't get here whole")),
                }
            }
            Mode::Fake(fake) => Some(fake.recorded()),
        };
        lock(&self.recordings).remove(name);

        answer
            .and_then(|answer| Clip::parse(screen, &answer))
            .ok_or_else(|| laravel::abort_with(422, "There's no recording any more. Start another one."))
    }

    /// End a recording before something that mustn't be on it, such as someone who's about to type a password.
    /// The nano still gets what was recorded until then. This goes by the computer itself, because a
    /// recording outlives a server that restarts.
    pub async fn end_recording(&self, name: &str, screen: ScreenOf) -> laravel::Result<()> {
        let docker = match &*self.here()? {
            Mode::Docker(docker) => docker.clone(),
            Mode::Fake(fake) => {
                fake.record(None);
                return Ok(());
            }
        };

        let _held = self.hold_recorder(name).await;

        // Then nothing records either, or there's nobody who could...
        if !docker.is_running(name).await?
            || (screen == ScreenOf::Desktop && self.desktop(name, true).await? == Desktop::Missing)
        {
            return Ok(());
        }

        let script = format!("{END}\n! pgrep -x -u $who ffmpeg >/dev/null");
        let (code, _) = docker
            .run_script(name, user_of(screen), TIME_LIMIT, (&script, &[]), &[], 0)
            .await?;

        if code == Some(0) {
            Ok(())
        } else {
            Err(unavailable("its recording didn't end"))
        }
    }

    /// End what a run records once it doesn't work any more, or what comes next would be on it.
    pub async fn end_recording_of(&self, name: &str, run_id: u64) -> laravel::Result<()> {
        match self.recording_of(name, Some(run_id)) {
            Some(recording) => self.end_recording(name, recording.screen).await,
            None => Ok(()),
        }
    }

    /// Wait for a recording that's just starting, and hold off others.
    async fn hold_recorder(&self, name: &str) -> OwnedMutexGuard<()> {
        let recorder = Arc::clone(
            self.recorders
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(name.to_owned())
                .or_default(),
        );

        recorder.lock_owned().await
    }

    fn recording_of(&self, name: &str, run_id: Option<u64>) -> Option<Recording> {
        lock(&self.recordings)
            .get(name)
            .copied()
            .filter(|recording| recording.run_id == run_id)
    }
}

async fn record(docker: &Docker, name: &str, screen: ScreenOf) -> laravel::Result<()> {
    let (script, pointer) = match screen {
        // Its clicks don't move the pointer, which would only be in the way...
        ScreenOf::Browser => (browser_screen(), "plain"),
        ScreenOf::Desktop => {
            put_up_desktop(docker, name, Desk::Nano).await?;
            (String::new(), "pointer")
        }
    };
    let script = format!("{script}\n{END}\n{RECORD}");
    let (code, _) = docker
        .run_script(
            name,
            user_of(screen),
            TIME_LIMIT,
            (&script, &[RECORDER, pointer]),
            &[],
            0,
        )
        .await?;

    match code {
        Some(0) => Ok(()),
        Some(NO_SCREEN | NO_RECORDER) => Err(laravel::abort_with(
            422,
            "This computer's image can't record its screen. It needs a newer one.",
        )),
        _ => Err(unavailable("its screen couldn't be recorded")),
    }
}

impl Clip {
    fn parse(screen: ScreenOf, answer: &[u8]) -> Option<Self> {
        let end = answer.iter().position(|byte| *byte == b'\n')?;
        let (going, seconds) = str::from_utf8(&answer[..end]).ok()?.split_once(' ')?;
        let video = &answer[end + 1..];

        (video.get(4..8) == Some(b"ftyp")).then(|| Self {
            screen,
            video: video.to_vec(),
            seconds: seconds.trim().parse().map_or(0, |seconds: f64| seconds.ceil() as u64),
            ended_early: going != "on",
        })
    }
}

impl ScreenOf {
    /// What a nano calls it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Browser => "browser",
            Self::Desktop => "desktop",
        }
    }
}

fn user_of(screen: ScreenOf) -> &'static [&'static str] {
    match screen {
        ScreenOf::Browser => &AS_BROWSER,
        ScreenOf::Desktop => &AS_SCREEN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_says_how_long_it_is_and_whether_it_was_cut_short() {
        let parse = |answer: &[u8]| Clip::parse(ScreenOf::Desktop, answer);
        let clip = parse(b"on 12.083333\n\0\0\0\x20ftypisom\nrest").expect("a clip");

        assert_eq!((clip.seconds, clip.ended_early), (13, false));
        assert_eq!(clip.video, b"\0\0\0\x20ftypisom\nrest");
        assert!(parse(b"over 1.0\n\0\0\0\x20ftypisom").is_some_and(|clip| clip.ended_early));
        assert_eq!(parse(b"on 1.0\nnot a video"), None);
        assert_eq!(parse(b""), None);
    }
}
