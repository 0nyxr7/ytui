use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
    Frame,
};
use ratatui_image::StatefulImage;

use crate::app::{App, Mode};
use crate::ytdlp::{human_duration, watch_url};

pub fn draw(f: &mut Frame, app: &mut App) {
    let [search_a, body_a, logs_a, status_a] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(8),
        Constraint::Length(10),
        Constraint::Length(1),
    ])
    .areas(f.area());

    let [left_a, right_a] =
        Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).areas(body_a);

    let [thumb_a, info_a] =
        Layout::vertical([Constraint::Length(14), Constraint::Min(0)]).areas(right_a);

    draw_search(f, app, search_a);
    match app.mode {
        Mode::Formats => draw_formats(f, app, left_a),
        _ => draw_results(f, app, left_a),
    }
    draw_thumb(f, app, thumb_a);
    draw_info(f, app, info_a);
    draw_logs(f, app, logs_a);
    draw_status(f, app, status_a);
}

fn draw_search(f: &mut Frame, app: &App, area: Rect) {
    let (text, style) = match app.mode {
        Mode::Query => (format!("{}█", app.query), Style::default().fg(Color::Yellow)),
        _ => (app.query.clone(), Style::default()),
    };
    let p = Paragraph::new(text).style(style).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" search (Enter to run, / to edit) "),
    );
    f.render_widget(p, area);
}

fn draw_results(f: &mut Frame, app: &mut App, area: Rect) {
    let items: Vec<ListItem> = app
        .results
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let mark = if app.marked.contains(&i) { "[x] " } else { "[ ] " };
            let dur = v
                .duration
                .map(human_duration)
                .unwrap_or_else(|| "--:--".to_string());
            ListItem::new(Line::from(vec![
                Span::styled(mark, Style::default().fg(Color::Green)),
                Span::raw(format!("{dur:>8} ")),
                Span::styled(
                    v.title.clone(),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  — {}", v.channel),
                    Style::default().fg(Color::DarkGray),
                ),
            ]))
        })
        .collect();

    let title = format!(
        " results ({})  marked {} ",
        app.results.len(),
        app.marked.len()
    );
    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title(title))
        .highlight_style(Style::default().bg(Color::DarkGray).add_modifier(Modifier::BOLD))
        .highlight_symbol("▶ ");
    f.render_stateful_widget(list, area, &mut app.list);
}

fn draw_formats(f: &mut Frame, app: &mut App, area: Rect) {
    let items: Vec<ListItem> = app
        .formats
        .iter()
        .map(|fm| {
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{:<12}", fm.id),
                    Style::default().fg(Color::Cyan),
                ),
                Span::styled(fm.tags().join(" · "), Style::default().fg(Color::Gray)),
            ]))
        })
        .collect();

    let title = app
        .format_video
        .as_ref()
        .map(|v| format!(" formats — {} ", v.title))
        .unwrap_or_else(|| " formats ".to_string());

    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title(title))
        .highlight_style(Style::default().bg(Color::DarkGray).add_modifier(Modifier::BOLD))
        .highlight_symbol("▶ ");
    f.render_stateful_widget(list, area, &mut app.format_list);
}

fn draw_thumb(f: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::default().borders(Borders::ALL).title(" thumbnail ");
    let inner = block.inner(area);
    f.render_widget(block, area);

    let id = app.selected_video().map(|v| v.id.clone());
    let proto = match id {
        Some(id) => app.thumbs.get_mut(&id),
        None => None,
    };
    match proto {
        Some(proto) => f.render_stateful_widget(StatefulImage::default(), inner, proto),
        None => f.render_widget(Paragraph::new("loading thumbnail…"), inner),
    }
}

fn draw_info(f: &mut Frame, app: &App, area: Rect) {
    let lines: Vec<Line> = match app.selected_video() {
        Some(v) => vec![
            Line::from(Span::styled(
                v.title.clone(),
                Style::default().add_modifier(Modifier::BOLD),
            )),
            Line::from(format!("channel:  {}", v.channel)),
            Line::from(format!(
                "duration: {}",
                v.duration
                    .map(human_duration)
                    .unwrap_or_else(|| "?".to_string())
            )),
            Line::from(format!("id:       {}", v.id)),
            Line::from(format!("url:      {}", watch_url(&v.id))),
        ],
        None => vec![Line::from("no results yet")],
    };
    let p = Paragraph::new(lines)
        .wrap(Wrap { trim: true })
        .block(Block::default().borders(Borders::ALL).title(" details "));
    f.render_widget(p, area);
}

fn draw_logs(f: &mut Frame, app: &App, area: Rect) {
    let visible = area.height.saturating_sub(2) as usize;
    let start = app.logs.len().saturating_sub(visible);
    let lines: Vec<Line> = app
        .logs
        .iter()
        .skip(start)
        .map(|l| Line::styled(l.clone(), log_style(l)))
        .collect();
    let p = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" yt-dlp logs (live) "),
    );
    f.render_widget(p, area);
}

fn log_style(l: &str) -> Style {
    if l.starts_with('✘') || l.contains("ERROR") {
        Style::default().fg(Color::Red)
    } else if l.starts_with('✔') {
        Style::default().fg(Color::Green)
    } else if l.starts_with("[download]") {
        Style::default().fg(Color::Cyan)
    } else if l.starts_with('$') || l.starts_with('▶') {
        Style::default().fg(Color::Yellow)
    } else {
        Style::default().fg(Color::Gray)
    }
}

fn draw_status(f: &mut Frame, app: &App, area: Rect) {
    let busy = if app.searching {
        "searching… ".to_string()
    } else {
        String::new()
    };
    let help = match app.mode {
        Mode::Query => "type query · Enter run · Esc back",
        Mode::Browse => "↑↓ move · Space mark · Enter formats · d download · p play · / search · q quit",
        Mode::Formats => "↑↓ pick · Enter download · Esc/b back",
    };
    let text = format!(
        " {busy}dl:{} | dir:{} | {help}",
        app.active_downloads,
        app.download_dir.display()
    );
    f.render_widget(
        Paragraph::new(text).style(Style::default().bg(Color::Blue).fg(Color::White)),
        area,
    );
}
