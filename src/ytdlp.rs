use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;

use anyhow::{anyhow, Context, Result};
use serde_json::Value;

use crate::app::AppEvent;

#[derive(Clone, Debug)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub duration: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct Format {
    pub id: String,
    pub ext: String,
    pub height: Option<u64>,
    pub fps: Option<f64>,
    pub vcodec: String,
    pub acodec: String,
    pub abr: Option<f64>,
    pub tbr: Option<f64>,
    pub filesize: Option<u64>,
    pub note: String,
    pub dynamic_range: String,
}

impl Format {
    pub fn kind(&self) -> &'static str {
        if self.vcodec == "preset" {
            return "PRESET";
        }
        match (self.vcodec != "none", self.acodec != "none") {
            (true, true) => "COMBINED",
            (true, false) => "VIDEO-ONLY",
            (false, true) => "AUDIO-ONLY",
            _ => "UNKNOWN",
        }
    }

    /// Auto tags shown in the format picker.
    pub fn tags(&self) -> Vec<String> {
        if self.vcodec == "preset" {
            return vec!["PRESET".into(), self.ext.to_uppercase(), self.note.clone()];
        }
        let mut t = vec![self.kind().to_string(), self.ext.to_uppercase()];
        if let Some(h) = self.height {
            t.push(format!("{h}p"));
        }
        if let Some(f) = self.fps {
            if f > 30.0 {
                t.push(format!("{:.0}fps", f));
            }
        }
        if self.dynamic_range.contains("HDR") {
            t.push("HDR".into());
        }
        if self.vcodec != "none" {
            t.push(codec_short(&self.vcodec));
        }
        if self.acodec != "none" {
            t.push(format!("audio:{}", codec_short(&self.acodec)));
        }
        if let Some(a) = self.abr {
            t.push(format!("{a:.0}kbps"));
        }
        if let Some(s) = self.filesize {
            t.push(human_size(s));
        }
        if !self.note.is_empty() {
            t.push(self.note.clone());
        }
        t
    }

    /// yt-dlp -f selector. Video-only streams get best audio merged in automatically.
    pub fn selector(&self) -> String {
        if self.kind() == "VIDEO-ONLY" {
            format!("{}+bestaudio", self.id)
        } else {
            self.id.clone()
        }
    }
}

pub fn watch_url(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

pub fn human_size(b: u64) -> String {
    let f = b as f64;
    if f >= 1024f64.powi(3) {
        format!("{:.2}GiB", f / 1024f64.powi(3))
    } else if f >= 1024f64.powi(2) {
        format!("{:.1}MiB", f / 1024f64.powi(2))
    } else {
        format!("{:.0}KiB", f / 1024.0)
    }
}

pub fn human_duration(s: u64) -> String {
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

fn codec_short(c: &str) -> String {
    c.split('.').next().unwrap_or(c).to_string()
}

/// Built-in quick presets, shown at the top of the format picker.
pub fn presets() -> Vec<Format> {
    let mk = |id: &str, note: &str, ext: &str| Format {
        id: id.into(),
        ext: ext.into(),
        height: None,
        fps: None,
        vcodec: "preset".into(),
        acodec: "preset".into(),
        abr: None,
        tbr: None,
        filesize: None,
        note: note.into(),
        dynamic_range: String::new(),
    };
    vec![
        mk("bv*+ba/b", "best video+audio", "mkv"),
        mk("bv*[height<=1080]+ba/b[height<=1080]", "capped 1080p", "mkv"),
        mk("bv*[height<=720]+ba/b[height<=720]", "capped 720p", "mkv"),
        mk("bv*[ext=mp4]+ba[ext=m4a]/b[ext=mp4]", "mp4 friendly", "mp4"),
        mk("ba", "audio only", "m4a"),
    ]
}

/// Flat search: one JSON object per line, no per-video page fetch -> fast.
pub fn search(query: &str, n: usize) -> Result<Vec<Video>> {
    let q = format!("ytsearch{n}:{query}");
    let out = Command::new("yt-dlp")
        .args(["--flat-playlist", "--dump-json", "--no-warnings"])
        .arg(&q)
        .output()
        .context("yt-dlp not found in PATH")?;
    if !out.status.success() {
        return Err(anyhow!(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }

    let mut v = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let Ok(j) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let id = j["id"].as_str().unwrap_or("").to_string();
        if id.is_empty() {
            continue;
        }
        v.push(Video {
            id,
            title: j["title"].as_str().unwrap_or("?").to_string(),
            channel: j["channel"]
                .as_str()
                .or(j["uploader"].as_str())
                .unwrap_or("?")
                .to_string(),
            duration: j["duration"].as_f64().map(|d| d as u64),
        });
    }
    Ok(v)
}

/// Full metadata for one video (-J), parsed into Format rows.
pub fn formats(url: &str) -> Result<Vec<Format>> {
    let out = Command::new("yt-dlp")
        .args(["-J", "--no-playlist", "--no-warnings"])
        .arg(url)
        .output()
        .context("yt-dlp not found in PATH")?;
    if !out.status.success() {
        return Err(anyhow!(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }

    let j: Value = serde_json::from_slice(&out.stdout)?;
    let mut v: Vec<Format> = j["formats"]
        .as_array()
        .map(|a| a.iter().filter_map(parse_format).collect())
        .unwrap_or_default();

    v.sort_by(|a, b| {
        b.height
            .unwrap_or(0)
            .cmp(&a.height.unwrap_or(0))
            .then(
                b.tbr
                    .partial_cmp(&a.tbr)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    Ok(v)
}

fn parse_format(f: &Value) -> Option<Format> {
    Some(Format {
        id: f["format_id"].as_str()?.to_string(),
        ext: f["ext"].as_str().unwrap_or("?").into(),
        height: f["height"].as_u64(),
        fps: f["fps"].as_f64(),
        vcodec: f["vcodec"].as_str().unwrap_or("none").into(),
        acodec: f["acodec"].as_str().unwrap_or("none").into(),
        abr: f["abr"].as_f64(),
        tbr: f["tbr"].as_f64(),
        filesize: f["filesize"].as_u64().or(f["filesize_approx"].as_u64()),
        note: f["format_note"].as_str().unwrap_or("").into(),
        dynamic_range: f["dynamic_range"].as_str().unwrap_or("").into(),
    })
}

/// Runs yt-dlp in the background. Every stdout/stderr line becomes an AppEvent::Log
/// so the logs panel updates live; Finished/DownloadDone is sent when the process exits.
pub fn spawn_download(url: String, selector: String, dir: PathBuf, tx: Sender<AppEvent>) {
    thread::spawn(move || {
        let tmpl = dir.join("%(title).120B [%(id)s].%(ext)s");
        let _ = tx.send(AppEvent::Log(format!(
            "$ yt-dlp -f {selector} -N 4 --newline --merge-output-format mkv {url}"
        )));

        let child = Command::new("yt-dlp")
            .args([
                "-f",
                &selector,
                "-N",
                "4",
                "--newline",
                "--progress",
                "--no-colors",
                "--no-playlist",
                "--retries",
                "3",
                "--fragment-retries",
                "3",
                "--merge-output-format",
                "mkv",
                "-o",
            ])
            .arg(&tmpl)
            .arg(&url)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();

        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send(AppEvent::Log(format!("✘ cannot start yt-dlp: {e}")));
                let _ = tx.send(AppEvent::DownloadDone(-1));
                return;
            }
        };

        let h1 = pump(child.stdout.take(), tx.clone());
        let h2 = pump(child.stderr.take(), tx.clone());
        let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
        let _ = h1.join();
        let _ = h2.join();
        let _ = tx.send(AppEvent::DownloadDone(code));
    });
}

fn pump<R: Read + Send + 'static>(r: Option<R>, tx: Sender<AppEvent>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        if let Some(r) = r {
            for line in BufReader::new(r).lines().map_while(Result::ok) {
                if tx.send(AppEvent::Log(line)).is_err() {
                    break;
                }
            }
        }
    })
}

/// Hands playback to mpv (it resolves the stream itself via yt-dlp).
pub fn play(url: &str, selector: &str) -> Result<()> {
    Command::new("mpv")
        .arg(format!("--ytdl-format={selector}"))
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("mpv not found in PATH")?;
    Ok(())
}
