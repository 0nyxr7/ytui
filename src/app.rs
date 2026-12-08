use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::thread;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use image::DynamicImage;
use ratatui::widgets::ListState;
use ratatui_image::{picker::Picker, protocol::StatefulProtocol};

use crate::thumb;
use crate::ytdlp::{self, Format, Video};

const MAX_LOGS: usize = 500;
const DEFAULT_SELECTOR: &str = "bv*+ba/b";

pub enum AppEvent {
    Key(KeyEvent),
    SearchDone(Result<Vec<Video>, String>),
    ThumbDone(String, Result<DynamicImage, String>),
    FormatsDone(Result<Vec<Format>, String>),
    Log(String),
    DownloadDone(i32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Query,
    Browse,
    Formats,
}

pub struct App {
    picker: Picker,
    tx: Sender<AppEvent>,

    pub query: String,
    pub mode: Mode,
    pub searching: bool,

    pub results: Vec<Video>,
    pub list: ListState,
    pub marked: HashSet<usize>,

    pub thumbs: HashMap<String, StatefulProtocol>,
    thumb_pending: HashSet<String>,
    thumb_failed: HashSet<String>,

    pub formats: Vec<Format>,
    pub format_list: ListState,
    pub format_video: Option<Video>,

    pub logs: VecDeque<String>,
    pub active_downloads: usize,
    pub download_dir: PathBuf,
    pub should_quit: bool,
}

impl App {
    pub fn new(picker: Picker, tx: Sender<AppEvent>) -> Self {
        let download_dir = std::env::var("YTUI_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                std::env::var("HOME")
                    .map(|h| PathBuf::from(h).join("Videos").join("ytui"))
                    .unwrap_or_else(|_| PathBuf::from("."))
            });
        let _ = std::fs::create_dir_all(&download_dir);

        let mut logs = VecDeque::new();
        logs.push_back(
            "ready — type a query, Enter to search. Enter=formats · d=download · p=play · Space=mark"
                .to_string(),
        );

        Self {
            picker,
            tx,
            query: String::new(),
            mode: Mode::Query,
            searching: false,
            results: Vec::new(),
            list: ListState::default(),
            marked: HashSet::new(),
            thumbs: HashMap::new(),
            thumb_pending: HashSet::new(),
            thumb_failed: HashSet::new(),
            formats: Vec::new(),
            format_list: ListState::default(),
            format_video: None,
            logs,
            active_downloads: 0,
            download_dir,
            should_quit: false,
        }
    }

    pub fn selected_video(&self) -> Option<&Video> {
        self.list.selected().and_then(|i| self.results.get(i))
    }

    pub fn log(&mut self, s: impl Into<String>) {
        if self.logs.len() >= MAX_LOGS {
            self.logs.pop_front();
        }
        self.logs.push_back(s.into());
    }

    pub fn handle(&mut self, ev: AppEvent) {
        match ev {
            AppEvent::Key(k) => self.on_key(k),

            AppEvent::SearchDone(Ok(v)) => {
                self.searching = false;
                let n = v.len();
                self.results = v;
                self.marked.clear();
                self.list
                    .select(if self.results.is_empty() { None } else { Some(0) });
                self.mode = Mode::Browse;
                self.log(format!("search: {n} results"));
                self.request_thumb_for_selection();
            }
            AppEvent::SearchDone(Err(e)) => {
                self.searching = false;
                self.mode = Mode::Browse;
                self.log(format!("✘ search failed: {e}"));
            }

            AppEvent::ThumbDone(id, res) => {
                self.thumb_pending.remove(&id);
                match res {
                    Ok(img) => {
                        let proto = self.picker.new_resize_protocol(img);
                        self.thumbs.insert(id, proto);
                    }
                    Err(_) => {
                        self.thumb_failed.insert(id);
                    }
                }
            }

            AppEvent::FormatsDone(Ok(fmts)) => {
                self.formats = ytdlp::presets().into_iter().chain(fmts).collect();
                self.format_list.select(Some(0));
                self.mode = Mode::Formats;
                let n = self.formats.len();
                self.log(format!("{n} formats loaded (presets included)"));
            }
            AppEvent::FormatsDone(Err(e)) => self.log(format!("✘ formats failed: {e}")),

            AppEvent::Log(line) => self.log(line),

            AppEvent::DownloadDone(code) => {
                self.active_downloads = self.active_downloads.saturating_sub(1);
                if code == 0 {
                    self.log("✔ download finished");
                } else {
                    self.log(format!("✘ yt-dlp exited with code {code}"));
                }
            }
        }
    }

    // ---------- keys ----------

    fn on_key(&mut self, k: KeyEvent) {
        if k.kind != KeyEventKind::Press {
            return;
        }
        if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }
        match self.mode {
            Mode::Query => self.key_query(k.code),
            Mode::Browse => self.key_browse(k.code),
            Mode::Formats => self.key_formats(k.code),
        }
    }

    fn key_query(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char(c) => self.query.push(c),
            KeyCode::Backspace => {
                self.query.pop();
            }
            KeyCode::Esc => {
                if !self.results.is_empty() {
                    self.mode = Mode::Browse;
                }
            }
            KeyCode::Enter => {
                let q = self.query.trim().to_string();
                if q.is_empty() || self.searching {
                    return;
                }
                self.searching = true;
                self.log(format!("searching: {q}"));
                self.spawn_search(q);
            }
            _ => {}
        }
    }

    fn key_browse(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('/') => self.mode = Mode::Query,
            KeyCode::Down | KeyCode::Char('j') => self.move_sel(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_sel(-1),
            KeyCode::Char(' ') => self.toggle_mark(),
            KeyCode::Enter => self.open_formats(),
            KeyCode::Char('d') => self.download_marked_or_current(),
            KeyCode::Char('p') => self.play_current(),
            _ => {}
        }
    }

    fn key_formats(&mut self, code: KeyCode) {
        match code {
            KeyCode::Esc | KeyCode::Char('b') => self.mode = Mode::Browse,
            KeyCode::Down | KeyCode::Char('j') => self.move_fmt(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_fmt(-1),
            KeyCode::Enter => self.download_format(),
            _ => {}
        }
    }

    // ---------- actions ----------

    fn move_sel(&mut self, delta: isize) {
        if self.results.is_empty() {
            return;
        }
        let len = self.results.len() as isize;
        let cur = self.list.selected().unwrap_or(0) as isize;
        let next = (cur + delta).clamp(0, len - 1) as usize;
        self.list.select(Some(next));
        self.request_thumb_for_selection();
    }

    fn move_fmt(&mut self, delta: isize) {
        if self.formats.is_empty() {
            return;
        }
        let len = self.formats.len() as isize;
        let cur = self.format_list.selected().unwrap_or(0) as isize;
        let next = (cur + delta).clamp(0, len - 1) as usize;
        self.format_list.select(Some(next));
    }

    fn toggle_mark(&mut self) {
        if let Some(i) = self.list.selected() {
            if !self.marked.remove(&i) {
                self.marked.insert(i);
            }
        }
    }

    fn open_formats(&mut self) {
        let Some(v) = self.selected_video().cloned() else {
            return;
        };
        self.log(format!("fetching formats: {}", v.title));
        self.format_video = Some(v.clone());

        let tx = self.tx.clone();
        let url = ytdlp::watch_url(&v.id);
        thread::spawn(move || {
            let r = ytdlp::formats(&url).map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::FormatsDone(r));
        });
    }

    fn download_format(&mut self) {
        let Some(fmt) = self
            .format_list
            .selected()
            .and_then(|i| self.formats.get(i))
            .cloned()
        else {
            return;
        };
        let Some(v) = self.format_video.clone() else {
            return;
        };
        self.start_download(&v, fmt.selector());
        self.mode = Mode::Browse;
    }

    fn download_marked_or_current(&mut self) {
        let mut idxs: Vec<usize> = self.marked.iter().copied().collect();
        if idxs.is_empty() {
            if let Some(i) = self.list.selected() {
                idxs.push(i);
            }
        }
        idxs.sort_unstable();
        let jobs: Vec<Video> = idxs
            .iter()
            .filter_map(|&i| self.results.get(i).cloned())
            .collect();
        for v in jobs {
            self.start_download(&v, DEFAULT_SELECTOR.to_string());
        }
        self.marked.clear();
    }

    fn start_download(&mut self, v: &Video, selector: String) {
        self.active_downloads += 1;
        self.log(format!("▶ {}  [-f {}]", v.title, selector));
        ytdlp::spawn_download(
            ytdlp::watch_url(&v.id),
            selector,
            self.download_dir.clone(),
            self.tx.clone(),
        );
    }

    fn play_current(&mut self) {
        let Some(v) = self.selected_video().cloned() else {
            return;
        };
        match ytdlp::play(&ytdlp::watch_url(&v.id), DEFAULT_SELECTOR) {
            Ok(()) => self.log(format!("▶ mpv: {}", v.title)),
            Err(e) => self.log(format!("✘ mpv failed: {e}")),
        }
    }

    fn spawn_search(&mut self, q: String) {
        let tx = self.tx.clone();
        thread::spawn(move || {
            let r = ytdlp::search(&q, 25).map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::SearchDone(r));
        });
    }

    fn request_thumb_for_selection(&mut self) {
        if let Some(id) = self.selected_video().map(|v| v.id.clone()) {
            self.request_thumb(&id);
        }
    }

    fn request_thumb(&mut self, id: &str) {
        if self.thumbs.contains_key(id)
            || self.thumb_pending.contains(id)
            || self.thumb_failed.contains(id)
        {
            return;
        }
        self.thumb_pending.insert(id.to_string());
        let tx = self.tx.clone();
        let id = id.to_string();
        thread::spawn(move || {
            let res = thumb::fetch(&thumb::url_for(&id)).map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::ThumbDone(id, res));
        });
    }
}
