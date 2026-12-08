mod app;
mod thumb;
mod ui;
mod ytdlp;

use std::sync::mpsc;
use std::time::Duration;

use crossterm::event::{self, Event, KeyEventKind};
use ratatui_image::picker::Picker;

use app::{App, AppEvent};

fn main() -> anyhow::Result<()> {
    // Must run BEFORE ratatui::init(): probes the terminal for image support
    // (kitty / sixel / iterm2). Falls back to halfblocks if the terminal doesn't answer.
    let picker = Picker::from_query_stdio().unwrap_or_else(|_| Picker::from_fontsize((8, 16)));

    let (tx, rx) = mpsc::channel::<AppEvent>();

    // Input thread: forwards key presses into the same channel as background events.
    {
        let tx = tx.clone();
        std::thread::spawn(move || loop {
            match event::poll(Duration::from_millis(100)) {
                Ok(true) => {
                    if let Ok(Event::Key(k)) = event::read() {
                        if k.kind == KeyEventKind::Press && tx.send(AppEvent::Key(k)).is_err() {
                            break;
                        }
                    }
                }
                Ok(false) => {}
                Err(_) => break,
            }
        });
    }

    let mut terminal = ratatui::init();
    let mut app = App::new(picker, tx);
    let result = run(&mut terminal, &mut app, rx);
    ratatui::restore();
    result
}

fn run(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    rx: mpsc::Receiver<AppEvent>,
) -> anyhow::Result<()> {
    loop {
        terminal.draw(|f| ui::draw(f, app))?;

        // Wait for one event (or a tick so logs keep refreshing), then drain the queue.
        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(ev) => app.handle(ev),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        while let Ok(ev) = rx.try_recv() {
            app.handle(ev);
        }

        if app.should_quit {
            break;
        }
    }
    Ok(())
}
