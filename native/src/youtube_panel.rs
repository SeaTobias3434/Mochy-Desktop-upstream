use crate::backend::Wake;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

pub static WINDOW: AtomicUsize = AtomicUsize::new(0);

struct Snapshot {
    state: i32,
    position: f64,
    duration: f64,
    volume: u8,
    ack: u64,
}

pub enum ResultState {
    Active,
    Ended,
    Closed,
    Failed,
}

/// A fresh pair of pipes per track keeps late events out of the next song.
pub struct Panel {
    child: Child,
    events: Receiver<Snapshot>,
    last: Instant,
    seq: u64,
    volume: u8,
    pub position: f64,
    pub duration: f64,
    pub playing: bool,
    pub buffering: bool,
}

fn percent(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 100.0).round() as u8
}

impl Panel {
    pub fn open(id: &str, position: f64, duration: f64, volume: f32, wake: Wake) -> Option<Self> {
        let hwnd = WINDOW.load(Ordering::Acquire);
        if hwnd == 0
            || id.len() != 11
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return None;
        }
        let path = std::env::current_exe().ok()?;
        let mut child = Command::new(path.parent()?.join("tools/MochyYouTube.exe"))
            .arg(hwnd.to_string())
            .arg(std::process::id().to_string())
            .arg(id)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .ok()?;
        let out = child.stdout.take()?;
        let (tx, events) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Ok((state, position, duration, volume, ack)) =
                    serde_json::from_str::<(i32, f64, f64, u8, u64)>(&line)
                {
                    let event = Snapshot {
                        state,
                        position,
                        duration,
                        volume,
                        ack,
                    };
                    if tx.send(event).is_err() {
                        return;
                    }
                    wake();
                }
            }
            drop(tx);
            wake();
        });
        let mut panel = Self {
            child,
            events,
            last: Instant::now(),
            seq: 0,
            volume: percent(volume),
            position,
            duration,
            playing: true,
            buffering: true,
        };
        panel.command("volume", panel.volume as f64);
        if position > 0.0 {
            panel.seek(position);
        }
        Some(panel)
    }

    fn command(&mut self, op: &str, value: f64) {
        self.seq += 1;
        if let Some(input) = self.child.stdin.as_mut() {
            let msg = serde_json::json!({"seq": self.seq, "op": op, "value": value});
            let _ = writeln!(input, "{msg}");
        }
    }

    pub fn pause(&mut self, paused: bool) {
        self.playing = !paused;
        self.command(if paused { "pause" } else { "play" }, 0.0);
    }

    pub fn seek(&mut self, at: f64) {
        self.position = at.max(0.0);
        self.command("seek", self.position);
    }

    pub fn poll(&mut self, level: f32) -> (ResultState, Option<f32>) {
        if percent(level) != self.volume {
            self.volume = percent(level);
            self.command("volume", self.volume as f64);
        }
        let mut volume = None;
        loop {
            match self.events.try_recv() {
                Ok(e) => {
                    self.last = Instant::now();
                    if e.state == -2 {
                        return (ResultState::Failed, None);
                    }
                    if e.state == 0 {
                        return (ResultState::Ended, None);
                    }
                    if e.ack < self.seq {
                        continue;
                    }
                    self.playing = matches!(e.state, 1 | 3);
                    self.buffering = e.state == 3;
                    self.position = e.position.max(0.0);
                    if e.duration > 0.0 {
                        self.duration = e.duration;
                    }
                    if e.volume <= 100 && e.volume != self.volume {
                        self.volume = e.volume;
                        volume = Some(e.volume as f32 / 100.0);
                    }
                }
                Err(TryRecvError::Disconnected) => return (ResultState::Closed, None),
                Err(TryRecvError::Empty) => break,
            }
        }
        if self.last.elapsed() > Duration::from_secs(35) {
            return (ResultState::Failed, None);
        }
        (ResultState::Active, volume)
    }
}
