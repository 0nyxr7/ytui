# ytui

A terminal UI for searching YouTube, previewing thumbnails, and downloading or playing videos. Written in Rust with [ratatui](https://github.com/ratatui/ratatui).

## Features

- Search YouTube from the terminal (top 25 results)
- Thumbnail preview for the selected video
- Format picker with presets (best, 1080p, 720p, mp4, audio-only) and every format yt-dlp finds
- Mark multiple videos and download them in one go
- Live yt-dlp logs in a panel
- Play a video in mpv

## Requirements

- Rust and Cargo
- [yt-dlp](https://github.com/yt-dlp/yt-dlp) in `PATH` (search, formats, and downloads)
- [ffmpeg](https://ffmpeg.org/) in `PATH` (needed to merge video and audio into MKV)
- [mpv](https://mpv.io/) in `PATH` (only for playback)
- A terminal with image support for sharp thumbnails (kitty, sixel, or iTerm2). Other terminals fall back to half-block images.

## Build and run

```bash
cargo build --release
cargo run --release
```

Downloads go to `~/Videos/ytui` by default. Set `YTUI_DIR` to change the folder.

## Keys

| Key | Action |
|---|---|
| `/` | Edit search query |
| `Enter` (search box) | Run search |
| `↑` / `↓` or `j` / `k` | Move selection |
| `Space` | Mark or unmark a video |
| `Enter` (list) | Open format picker |
| `d` | Download marked videos, or the current one |
| `p` | Play current video in mpv |
| `Esc` / `b` | Go back |
| `q` or `Ctrl+C` | Quit |

## Disclaimer

For personal use only. Downloading videos may go against the YouTube Terms of Service. Check the rules where you live and respect copyright.
