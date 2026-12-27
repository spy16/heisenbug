//! Everything on screen. Colours come from the 256-colour palette so the app
//! looks right in terminals without true colour.

use std::time::Duration;

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Margin, Position, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, List, ListItem, ListState, Padding, Paragraph},
};
use unicode_width::UnicodeWidthStr;

use super::{
    App, Busy, COMMANDS, Play, Popup, SETTINGS, Screen,
    text::{chop, ellipsis, wrap},
};
use crate::{
    ai::{CauseGrade, FixGrade},
    case::{Case, Difficulty, Evidence, Role},
    game::{Entry, MAX_ATTEMPTS, Status, clock},
};

const ACCENT: Color = Color::Indexed(80);
const WARN: Color = Color::Indexed(214);
const BAD: Color = Color::Indexed(203);
const GOOD: Color = Color::Indexed(114);
const VIOLET: Color = Color::Indexed(141);
const DIM: Color = Color::Indexed(244);
const FAINT: Color = Color::Indexed(239);
const SPINNER: [&str; 8] = ["⣾", "⣽", "⣻", "⢿", "⡿", "⣟", "⣯", "⣷"];

fn difficulty_color(d: Difficulty) -> Color {
    match d {
        Difficulty::Easy => GOOD,
        Difficulty::Medium => ACCENT,
        Difficulty::Hard => WARN,
        Difficulty::Expert => BAD,
    }
}

fn panel(title: impl Into<String>, color: Color) -> Block<'static> {
    let title: String = title.into();
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(color))
        .title(
            Line::from(format!(" {title} "))
                .bold()
                .fg(if color == FAINT { DIM } else { color }),
        )
        .padding(Padding::horizontal(1))
}

fn dim(text: impl Into<String>) -> Span<'static> {
    Span::styled(text.into(), Style::new().fg(DIM))
}

fn keys(pairs: &[(&str, &str)]) -> Line<'static> {
    let mut spans = Vec::new();
    for (key, what) in pairs {
        spans.push(Span::styled(
            format!(" {key} "),
            Style::new().fg(ACCENT).bold(),
        ));
        spans.push(dim(format!("{what}  ")));
    }
    Line::from(spans)
}

/// Lines of wrapped prose in one style.
fn prose(out: &mut Vec<Line<'static>>, text: &str, width: usize, indent: &str, style: Style) {
    for row in wrap(text, width.saturating_sub(indent.width())) {
        out.push(Line::from(vec![
            Span::raw(indent.to_owned()),
            Span::styled(row, style),
        ]));
    }
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    area.centered(
        Constraint::Length(width.min(area.width)),
        Constraint::Length(height.min(area.height)),
    )
}

impl App {
    pub(super) fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        if area.width < 60 || area.height < 18 {
            let text = format!(
                "heisenbug needs at least 60x18.\nThis window is {}x{}.",
                area.width, area.height
            );
            frame.render_widget(Paragraph::new(text).centered(), area);
            return;
        }
        let [body, footer] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(area);
        let mut screen = std::mem::replace(&mut self.screen, Screen::Browse);
        match &mut screen {
            Screen::Browse => self.draw_browse(frame, body),
            Screen::Play(play) => self.draw_play(frame, body, play),
            Screen::Debrief(play) => draw_debrief(frame, body, play),
        }
        self.draw_footer(frame, footer, &screen);
        self.draw_popup(frame, body, &screen);
        self.screen = screen;
    }

    fn spinner(&self) -> &'static str {
        SPINNER[(self.started.elapsed().as_millis() / 100) as usize % SPINNER.len()]
    }

    fn draw_footer(&self, frame: &mut Frame, area: Rect, screen: &Screen) {
        let line = if let Some((text, _)) = &self.toast {
            Line::from(format!(
                " {}",
                ellipsis(&text.replace('\n', " "), area.width as usize - 2)
            ))
            .fg(WARN)
            .bold()
        } else {
            match screen {
                Screen::Browse if self.searching => keys(&[("Enter", "keep"), ("Esc", "clear")]),
                Screen::Browse => keys(&[
                    ("Enter", "play"),
                    ("r", "random"),
                    ("/", "search"),
                    ("t", "tags"),
                    ("c", "category"),
                    ("d", "difficulty"),
                    ("u", "unsolved"),
                    ("s", "stats"),
                    ("m", "model"),
                    ("?", "help"),
                    ("q", "quit"),
                ]),
                Screen::Play(play) if play.board_focus => keys(&[
                    ("↑↓", "choose"),
                    ("Enter", "open"),
                    ("Tab", "back to typing"),
                ]),
                Screen::Play(_) => keys(&[
                    ("Enter", "send"),
                    ("Tab", "evidence"),
                    ("PgUp/PgDn", "scroll"),
                    ("/solve", "answer"),
                    ("/hint", "clue"),
                    ("F1", "help"),
                    ("Esc", "save and leave"),
                ]),
                Screen::Debrief(_) => {
                    keys(&[("↑↓ PgUp/PgDn", "scroll"), ("Enter", "back to cases")])
                }
            }
        };
        frame.render_widget(line, area);
    }

    // ---- browse ---------------------------------------------------------

    fn draw_browse(&mut self, frame: &mut Frame, area: Rect) {
        let [head, main] =
            Layout::vertical([Constraint::Length(4), Constraint::Fill(1)]).areas(area);
        let solved = self
            .cases
            .iter()
            .filter(|c| self.records.get(&c.id).is_some_and(|r| r.solved))
            .count();
        let xp: u32 = self.records.values().map(|r| r.best_xp).sum();
        let model = if self.config.model.is_empty() {
            Span::styled("no AI model yet, press m", Style::new().fg(WARN))
        } else {
            dim(self.config.model.clone())
        };
        let mut second = vec![dim(" something is broken. find out why.   ")];
        if self.calm {
            second.push(Span::styled("calm mode", Style::new().fg(GOOD)));
        }
        frame.render_widget(
            Paragraph::new(vec![
                Line::default(),
                Line::from(vec![
                    Span::styled(" ◉ heisenbug ", Style::new().fg(ACCENT).bold()),
                    dim("  "),
                    Span::styled(
                        format!("{solved}/{}", self.cases.len()),
                        Style::new().bold(),
                    ),
                    dim(" solved   "),
                    Span::styled(xp.to_string(), Style::new().bold()),
                    dim(" XP   "),
                    model,
                ]),
                Line::from(second),
            ]),
            head,
        );

        let [left, right] =
            Layout::horizontal([Constraint::Percentage(52), Constraint::Fill(1)]).areas(main);
        let visible = self.visible();
        self.selected = self.selected.min(visible.len().saturating_sub(1));

        let mut filters = Vec::new();
        filters.extend(self.filter.category.clone());
        filters.extend(self.filter.difficulty.map(|d| d.to_string()));
        filters.extend(self.filter.tags.iter().map(|t| format!("#{t}")));
        if self.unsolved_only {
            filters.push("unsolved".into());
        }
        if self.searching || !self.filter.text.is_empty() {
            filters.push(format!(
                "/{}{}",
                self.filter.text,
                if self.searching { "▏" } else { "" }
            ));
        }
        let title = if filters.is_empty() {
            format!("Incidents ({})", visible.len())
        } else {
            ellipsis(
                &format!("Incidents ({}) {}", visible.len(), filters.join(" ")),
                left.width as usize - 6,
            )
        };
        let block = panel(title, if filters.is_empty() { FAINT } else { ACCENT });
        let inner = block.inner(left);
        frame.render_widget(block, left);
        if visible.is_empty() {
            frame.render_widget(
                Paragraph::new("\nNothing matches. Press Esc to clear the filters.")
                    .fg(DIM)
                    .centered(),
                inner,
            );
            frame.render_widget(panel("Ticket", FAINT), right);
            return;
        }
        let room = (inner.width as usize).saturating_sub(4 + 8 + 11);
        let items = visible.iter().map(|case| {
            let record = self.records.get(&case.id);
            let (mark, color) = match record {
                Some(r) if r.in_progress => ("◐", WARN),
                Some(r) if r.solved => ("●", GOOD),
                Some(_) => ("○", BAD),
                None => ("○", DIM),
            };
            let title = ellipsis(&case.title, room);
            let pad = " ".repeat(room.saturating_sub(title.width()));
            ListItem::new(Line::from(vec![
                Span::styled(format!("{mark} "), Style::new().fg(color)),
                Span::raw(format!("{title}{pad} ")),
                Span::styled(
                    format!("{:<7} ", case.difficulty),
                    Style::new().fg(difficulty_color(case.difficulty)),
                ),
                dim(format!("{:<10}", case.category)),
            ]))
        });
        let list = List::new(items).highlight_style(
            Style::new()
                .bg(Color::Indexed(24))
                .fg(Color::Indexed(231))
                .bold(),
        );
        let mut state = ListState::default().with_selected(Some(self.selected));
        frame.render_stateful_widget(list, inner, &mut state);

        let case = &visible[self.selected];
        let width = right.width.saturating_sub(4) as usize;
        let mut lines = Vec::new();
        prose(&mut lines, &case.title, width, "", Style::new().bold());
        lines.push(Line::from(vec![
            Span::styled(
                case.difficulty.label(),
                Style::new().fg(difficulty_color(case.difficulty)).bold(),
            ),
            dim(format!(
                "  {}  SLA {} min",
                case.category, case.impact.sla_minutes
            )),
        ]));
        let tags: Vec<_> = case.tags.iter().map(|t| format!("#{t}")).collect();
        prose(
            &mut lines,
            &tags.join(" "),
            width,
            "",
            Style::new().fg(VIOLET),
        );
        if let Some(r) = self.records.get(&case.id) {
            lines.push(Line::default());
            if r.in_progress {
                lines.push(Line::from("In progress. Enter resumes, n starts over.").fg(WARN));
            }
            if r.plays > 0 {
                let plays = if r.plays == 1 {
                    "once".into()
                } else {
                    format!("{} times", r.plays)
                };
                lines.push(Line::from(dim(format!(
                    "Played {plays}, best score {}",
                    r.best
                ))));
            }
        }
        lines.push(Line::default());
        prose(
            &mut lines,
            &format!("From {}", case.ticket.from),
            width,
            "",
            Style::new().fg(ACCENT),
        );
        prose(&mut lines, &case.ticket.body, width, "", Style::new());
        lines.push(Line::default());
        prose(
            &mut lines,
            &case.impact.summary,
            width,
            "",
            Style::new().fg(WARN),
        );
        frame.render_widget(Paragraph::new(lines).block(panel("Ticket", FAINT)), right);
    }

    // ---- play -----------------------------------------------------------

    fn draw_play(&mut self, frame: &mut Frame, area: Rect, play: &mut Play) {
        let [head, main] =
            Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
        self.draw_play_head(frame, head, play);
        let main = if area.width >= 96 {
            let [left, right] =
                Layout::horizontal([Constraint::Fill(1), Constraint::Length(38)]).areas(main);
            let metrics = play.case.impact.metrics.len() as u16;
            let summary = wrap(&play.case.impact.summary, 34).len() as u16;
            let [impact, board] = Layout::vertical([
                Constraint::Length(metrics + summary + if play.session.calm { 5 } else { 6 }),
                Constraint::Fill(1),
            ])
            .areas(right);
            draw_impact(frame, impact, play);
            draw_board(frame, board, play);
            left
        } else if play.board_focus {
            draw_board(frame, main, play);
            return;
        } else {
            main
        };

        let width = main.width.saturating_sub(4) as usize;
        let (rows, cursor) = play.input.layout(width.saturating_sub(2));
        let shown = rows.len().min(5);
        let first = (cursor.1 as usize + 1).saturating_sub(shown);
        let [log, entry] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(shown as u16 + 2)])
                .areas(main);

        let mut lines = transcript(play, width);
        match &self.busy {
            Some(Busy::Turn(message)) => {
                push_player(&mut lines, message, width);
                lines.push(Line::from(vec![
                    Span::styled(format!("{} ", self.spinner()), Style::new().fg(ACCENT)),
                    dim("working on it, the clock is paused"),
                ]));
            }
            _ if lines.is_empty() => {
                prose(
                    &mut lines,
                    "You have the ticket. Ask the client a question, run a command, or say what you want to check in plain words.",
                    width,
                    "",
                    Style::new().fg(DIM),
                );
                lines.push(Line::default());
                prose(
                    &mut lines,
                    "Try: what changed recently?   or: check the service logs",
                    width,
                    "",
                    Style::new().fg(DIM),
                );
            }
            _ => {}
        }
        let height = log.height.saturating_sub(2) as usize;
        let max = lines.len().saturating_sub(height);
        play.scroll = play.scroll.min(max);
        let title = if play.scroll > 0 {
            format!("Investigation, {} rows below", play.scroll)
        } else {
            "Investigation".into()
        };
        let view: Vec<_> = lines
            .into_iter()
            .skip(max - play.scroll)
            .take(height)
            .collect();
        frame.render_widget(Paragraph::new(view).block(panel(title, FAINT)), log);

        let color = if play.board_focus || self.busy.is_some() {
            FAINT
        } else {
            ACCENT
        };
        let block = panel("You", color);
        let inner = block.inner(entry);
        let text: Vec<Line> = if play.input.is_empty() {
            vec![Line::from(vec![
                Span::styled("› ", Style::new().fg(ACCENT)),
                dim(ellipsis(COMMANDS, width.saturating_sub(2))),
            ])]
        } else {
            rows.iter()
                .skip(first)
                .take(shown)
                .enumerate()
                .map(|(i, r)| {
                    Line::from(vec![
                        Span::styled(if i == 0 { "› " } else { "  " }, Style::new().fg(ACCENT)),
                        Span::raw(r.clone()),
                    ])
                })
                .collect()
        };
        frame.render_widget(Paragraph::new(text).block(block), entry);
        if self.popup.is_none() && !play.board_focus {
            frame.set_cursor_position(Position::new(
                inner.x + 2 + cursor.0,
                inner.y + cursor.1 - first as u16,
            ));
        }
    }

    fn draw_play_head(&self, frame: &mut Frame, area: Rect, play: &Play) {
        let (color, time) = timer(play);
        let alarm = play
            .alarm
            .is_some_and(|at| at.elapsed() < Duration::from_secs(4))
            && (self.started.elapsed().as_millis() / 300).is_multiple_of(2);
        let mut right = vec![dim(format!(
            "{}/{MAX_ATTEMPTS} attempts  {} hints  ",
            play.session.attempts.len(),
            play.session.hints_used
        ))];
        // The impact panel is hidden on narrow screens, so show one number here.
        if area.width < 96
            && let Some(m) = play.case.impact.metrics.first()
        {
            right = vec![Span::styled(
                format!("{} {}  ", m.show(play.session.elapsed), m.label),
                Style::new().fg(WARN),
            )];
        }
        right.push(Span::styled(
            format!(" {time} "),
            Style::new().fg(Color::Indexed(16)).bg(color).bold(),
        ));
        let right = Line::from(right);
        let room = (area.width as usize).saturating_sub(right.width() + 14);
        let badge = if alarm {
            Style::new().fg(Color::Indexed(231)).bg(BAD).bold()
        } else {
            Style::new().fg(BAD).bold()
        };
        let left = Line::from(vec![
            Span::styled(" ◉ INCIDENT ", badge),
            Span::styled(ellipsis(&play.case.title, room), Style::new().bold()),
        ]);
        frame.render_widget(left, area);
        frame.render_widget(right.alignment(Alignment::Right), area);
    }

    // ---- popups ---------------------------------------------------------

    fn draw_popup(&mut self, frame: &mut Frame, area: Rect, screen: &Screen) {
        let Some(popup) = &mut self.popup else { return };
        let play = match screen {
            Screen::Play(p) | Screen::Debrief(p) => Some(p),
            Screen::Browse => None,
        };
        let wide = 76.min(area.width - 4);
        let inner = wide as usize - 4;
        let mut lines: Vec<Line<'static>> = Vec::new();
        let (title, color) = match popup {
            Popup::Help => {
                help(&mut lines, inner);
                ("Help".to_owned(), ACCENT)
            }
            Popup::Ticket | Popup::Briefing => {
                let Some(play) = play else { return };
                let case = &play.case;
                prose(&mut lines, &case.title, inner, "", Style::new().bold());
                lines.push(Line::default());
                prose(
                    &mut lines,
                    &format!("From {}", case.ticket.from),
                    inner,
                    "",
                    Style::new().fg(ACCENT),
                );
                prose(&mut lines, &case.ticket.body, inner, "", Style::new());
                lines.push(Line::default());
                prose(
                    &mut lines,
                    &case.impact.summary,
                    inner,
                    "",
                    Style::new().fg(WARN),
                );
                lines.push(Line::default());
                prose(
                    &mut lines,
                    &case.client.environment,
                    inner,
                    "",
                    Style::new().fg(DIM),
                );
                if matches!(popup, Popup::Briefing) {
                    lines.push(Line::default());
                    let pressure = if play.session.calm {
                        "Calm mode: no countdown and no interruptions.".to_owned()
                    } else {
                        format!(
                            "You have {} minutes before the SLA is breached.",
                            case.impact.sla_minutes
                        )
                    };
                    prose(&mut lines, &pressure, inner, "", Style::new().bold());
                    lines.push(keys(&[
                        ("Enter", "take the page"),
                        ("z", "calm mode"),
                        ("Esc", "not now"),
                    ]));
                    ("INCOMING PAGE".into(), BAD)
                } else {
                    ("Ticket".into(), ACCENT)
                }
            }
            Popup::GiveUp => {
                prose(
                    &mut lines,
                    "Give up and read the answer? This scores 0.",
                    inner,
                    "",
                    Style::new(),
                );
                lines.push(Line::default());
                lines.push(keys(&[("y", "give up"), ("any other key", "keep digging")]));
                ("Give up".into(), WARN)
            }
            Popup::Stats => {
                stats(&mut lines, &self.cases, &self.categories, &self.records);
                ("Your record".into(), ACCENT)
            }
            Popup::Tags { cursor } => {
                let height = area
                    .height
                    .saturating_sub(4)
                    .min(self.tags.len() as u16 + 4);
                let rect = centered(area, 44, height);
                frame.render_widget(Clear, rect);
                let block = panel("Tags, matches any", VIOLET).title_bottom(keys(&[
                    ("Space", "toggle"),
                    ("x", "clear"),
                    ("Enter", "done"),
                ]));
                let items = self.tags.iter().map(|(tag, count)| {
                    let on = self.filter.tags.contains(tag);
                    ListItem::new(Line::from(vec![
                        Span::styled(
                            if on { "● " } else { "○ " },
                            Style::new().fg(if on { GOOD } else { DIM }),
                        ),
                        Span::raw(format!("{tag:<30}")),
                        dim(count.to_string()),
                    ]))
                });
                let list = List::new(items)
                    .block(block)
                    .highlight_style(Style::new().bg(Color::Indexed(24)).fg(Color::Indexed(231)));
                frame.render_stateful_widget(
                    list,
                    rect,
                    &mut ListState::default().with_selected(Some(*cursor)),
                );
                return;
            }
            Popup::Evidence { id, scroll } => {
                let Some(e) = play.and_then(|p| p.case.evidence(id)) else {
                    return;
                };
                let rect = area.inner(Margin::new(2, 1));
                let width = rect.width as usize - 4;
                output(&mut lines, e, width);
                let height = rect.height as usize - 2;
                *scroll = (*scroll).min(lines.len().saturating_sub(height));
                let view: Vec<_> = lines.into_iter().skip(*scroll).take(height).collect();
                frame.render_widget(Clear, rect);
                frame.render_widget(
                    Paragraph::new(view).block(
                        panel(e.title.clone(), ACCENT)
                            .title_bottom(keys(&[("↑↓", "scroll"), ("Esc", "close")])),
                    ),
                    rect,
                );
                return;
            }
            Popup::Solve { fields, focus } => {
                prose(
                    &mut lines,
                    "Name the actual mechanism, not just the component, and a fix you would defend in the review.",
                    inner,
                    "",
                    Style::new().fg(DIM),
                );
                let mut cursor = (0, 0);
                for (i, (label, field)) in ["What is the root cause?", "How do you fix it?"]
                    .iter()
                    .zip(fields.iter())
                    .enumerate()
                {
                    lines.push(Line::default());
                    let style = if i == *focus {
                        Style::new().fg(ACCENT).bold()
                    } else {
                        Style::new().fg(DIM)
                    };
                    lines.push(Line::from(Span::styled(*label, style)));
                    let (rows, at) = field.layout(inner - 2);
                    if i == *focus {
                        cursor = (at.0 + 2, lines.len() as u16 + at.1);
                    }
                    for row in rows {
                        lines.push(Line::from(vec![Span::styled("│ ", style), Span::raw(row)]));
                    }
                }
                lines.push(Line::default());
                lines.push(match self.busy {
                    Some(Busy::Judge { .. }) => Line::from(format!(
                        "{} reviewing your answer, the clock is paused",
                        SPINNER[(self.started.elapsed().as_millis() / 100) as usize % 8]
                    ))
                    .fg(ACCENT),
                    _ => keys(&[
                        ("Tab", "switch"),
                        ("Enter", "next / submit"),
                        ("Esc", "back"),
                    ]),
                });
                let used = play.map_or(0, |p| p.session.attempts.len());
                form(
                    frame,
                    area,
                    wide,
                    format!("Submit, attempt {} of {MAX_ATTEMPTS}", used + 1),
                    lines,
                    cursor,
                );
                return;
            }
            Popup::Settings { fields, focus } => {
                prose(
                    &mut lines,
                    "Works with any provider rig supports: anthropic, openai, gemini, ollama, openrouter, groq, mistral, deepseek, xai and more. For your own OpenAI-compatible server, use llamacpp/<model> with an endpoint.",
                    inner,
                    "",
                    Style::new().fg(DIM),
                );
                let mut cursor = (0, 0);
                for (i, ((label, help), field)) in SETTINGS.iter().zip(fields.iter()).enumerate() {
                    lines.push(Line::default());
                    let style = if i == *focus {
                        Style::new().fg(ACCENT).bold()
                    } else {
                        Style::new().fg(DIM)
                    };
                    lines.push(Line::from(vec![
                        Span::styled(*label, style),
                        dim(format!("  {help}")),
                    ]));
                    let (rows, at) = field.layout(inner - 2);
                    if i == *focus {
                        cursor = (at.0 + 2, lines.len() as u16 + at.1);
                    }
                    for row in rows {
                        lines.push(Line::from(vec![Span::styled("│ ", style), Span::raw(row)]));
                    }
                }
                lines.push(Line::default());
                prose(
                    &mut lines,
                    "Keys are read from the environment, such as ANTHROPIC_API_KEY or OPENAI_API_KEY, and never saved.",
                    inner,
                    "",
                    Style::new().fg(DIM),
                );
                lines.push(match self.busy {
                    Some(Busy::Connect) => Line::from(format!(
                        "{} connecting",
                        SPINNER[(self.started.elapsed().as_millis() / 100) as usize % 8]
                    ))
                    .fg(ACCENT),
                    _ => keys(&[
                        ("Tab", "next"),
                        ("Enter", "save and test"),
                        ("Esc", "close"),
                    ]),
                });
                form(frame, area, wide, "AI model".into(), lines, cursor);
                return;
            }
        };
        let rect = centered(area, wide, lines.len() as u16 + 2);
        frame.render_widget(Clear, rect);
        frame.render_widget(Paragraph::new(lines).block(panel(title, color)), rect);
    }
}

fn form(
    frame: &mut Frame,
    area: Rect,
    width: u16,
    title: String,
    lines: Vec<Line<'static>>,
    cursor: (u16, u16),
) {
    let rect = centered(area, width, lines.len() as u16 + 2);
    let room = rect.height.saturating_sub(2);
    // Keep the field being edited on screen when the form is too tall.
    let skip = (cursor.1 + 3)
        .saturating_sub(room)
        .min((lines.len() as u16).saturating_sub(room));
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(lines)
            .scroll((skip, 0))
            .block(panel(title, ACCENT)),
        rect,
    );
    frame.set_cursor_position(Position::new(
        rect.x + 2 + cursor.0,
        rect.y + 1 + cursor.1.saturating_sub(skip),
    ));
}

/// Time left before the SLA, then time since the breach.
fn timer(play: &Play) -> (Color, String) {
    let (elapsed, sla) = (
        play.session.elapsed,
        u64::from(play.case.impact.sla_minutes) * 60,
    );
    if play.session.calm {
        (GOOD, clock(elapsed))
    } else if elapsed >= sla {
        (BAD, format!("BREACHED +{}", clock(elapsed - sla)))
    } else {
        let left = sla - elapsed;
        let color = if left * 4 <= sla {
            BAD
        } else if left * 2 <= sla {
            WARN
        } else {
            GOOD
        };
        (color, clock(left))
    }
}

fn draw_impact(frame: &mut Frame, area: Rect, play: &Play) {
    let (color, time) = timer(play);
    let block = panel("User impact", color);
    let width = block.inner(area).width as usize;
    let elapsed = play.session.elapsed;
    let sla = u64::from(play.case.impact.sla_minutes) * 60;
    let mut lines = Vec::new();
    prose(
        &mut lines,
        &play.case.impact.summary,
        width,
        "",
        Style::new().fg(DIM),
    );
    lines.push(Line::default());
    for m in &play.case.impact.metrics {
        let value = m.show(elapsed);
        let label = ellipsis(&m.label, width.saturating_sub(value.width() + 3));
        let pad = " ".repeat(width.saturating_sub(label.width() + value.width() + 2));
        let arrow = if m.per_minute > 0.0 {
            "▲"
        } else if m.per_minute < 0.0 {
            "▼"
        } else {
            " "
        };
        lines.push(Line::from(vec![
            Span::raw(label),
            Span::raw(pad),
            Span::styled(value, Style::new().bold().fg(color)),
            Span::styled(format!(" {arrow}"), Style::new().fg(BAD)),
        ]));
    }
    lines.push(Line::default());
    let label = if play.session.calm {
        "on the clock"
    } else if elapsed >= sla {
        "over SLA"
    } else {
        "left before SLA breach"
    };
    lines.push(Line::from(vec![
        Span::styled(time, Style::new().fg(color).bold()),
        dim(format!(" {label}")),
    ]));
    if !play.session.calm {
        let full = (elapsed.min(sla) as usize * width) / sla.max(1) as usize;
        lines.push(Line::from(vec![
            Span::styled("━".repeat(full), Style::new().fg(color)),
            Span::styled("━".repeat(width - full), Style::new().fg(FAINT)),
        ]));
    }
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn draw_board(frame: &mut Frame, area: Rect, play: &mut Play) {
    let found = &play.session.revealed;
    let block = panel(
        format!("Evidence ({})", found.len()),
        if play.board_focus { ACCENT } else { FAINT },
    );
    if found.is_empty() {
        let text = wrap(
            "What you uncover is kept here. Tab to browse it.",
            area.width.saturating_sub(4) as usize,
        );
        frame.render_widget(Paragraph::new(text.join("\n")).fg(DIM).block(block), area);
        return;
    }
    let width = area.width.saturating_sub(6) as usize;
    let items = found
        .iter()
        .filter_map(|id| play.case.evidence(id))
        .map(|e| {
            ListItem::new(vec![
                Line::from(vec![
                    Span::styled("▪ ", Style::new().fg(ACCENT)),
                    Span::raw(ellipsis(&e.title, width)),
                ]),
                Line::from(vec![Span::raw("  "), dim(ellipsis(&e.command, width))]),
            ])
        });
    let list = List::new(items)
        .block(block)
        .highlight_style(Style::new().bg(Color::Indexed(24)));
    let selected = if play.board_focus {
        Some(play.board)
    } else {
        None
    };
    frame.render_stateful_widget(
        list,
        area,
        &mut ListState::default().with_selected(selected),
    );
}

fn push_player(out: &mut Vec<Line<'static>>, text: &str, width: usize) {
    for (i, row) in wrap(text, width.saturating_sub(2)).into_iter().enumerate() {
        let mark = if i == 0 { "› " } else { "  " };
        out.push(Line::from(vec![
            Span::styled(mark, Style::new().fg(ACCENT).bold()),
            Span::styled(row, Style::new().bold()),
        ]));
    }
    out.push(Line::default());
}

/// A command and its output, coloured by what each line looks like.
fn output(out: &mut Vec<Line<'static>>, e: &Evidence, width: usize) {
    for (i, line) in e.command.trim().lines().enumerate() {
        for (j, row) in chop(line, width.saturating_sub(2)).into_iter().enumerate() {
            let mark = if i + j == 0 { "$ " } else { "  " };
            out.push(Line::from(vec![
                Span::styled(mark, Style::new().fg(DIM)),
                Span::styled(row, Style::new().fg(VIOLET)),
            ]));
        }
    }
    for line in e.output.trim_matches('\n').lines() {
        for row in chop(line, width) {
            out.push(Line::from(row));
        }
    }
}

fn transcript(play: &Play, width: usize) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    for entry in &play.session.entries {
        match entry {
            Entry::Player(text) => {
                push_player(&mut out, text, width);
                continue;
            }
            Entry::Client(text) => {
                out.push(Line::from(play.case.ticket.from.clone()).fg(ACCENT));
                prose(&mut out, text, width, "", Style::new());
            }
            Entry::Evidence(id) => {
                let Some(e) = play.case.evidence(id) else {
                    continue;
                };
                output(&mut out, e, width);
            }
            Entry::Pager { from, text } => {
                let style = Style::new().fg(BAD);
                out.push(Line::from(vec![
                    Span::styled("▌ ", style),
                    Span::styled(from.clone(), style.add_modifier(Modifier::BOLD)),
                ]));
                for row in wrap(text, width.saturating_sub(2)) {
                    out.push(Line::from(vec![Span::styled("▌ ", style), Span::raw(row)]));
                }
            }
            Entry::Hint(text) => prose(
                &mut out,
                &format!("Hint: {text}"),
                width,
                "",
                Style::new().fg(WARN),
            ),
            Entry::Note(text) => prose(&mut out, text, width, "", Style::new().fg(DIM).italic()),
        }
        out.push(Line::default());
    }
    out
}

fn help(out: &mut Vec<Line<'static>>, width: usize) {
    prose(
        out,
        "Each incident has one fixed root cause and real evidence behind it. Question the client, look at the system, rule things out, then submit a cause and a fix.",
        width,
        "",
        Style::new(),
    );
    out.push(Line::default());
    for (key, what) in [
        (
            "type anything",
            "ask, theorise, or run a command. Exact syntax isn't needed",
        ),
        (
            "/solve",
            "submit your root cause and fix. You get 3 attempts",
        ),
        ("/hint", "a nudge, costs 10 points"),
        ("/ticket or F2", "read the ticket again"),
        ("/giveup", "see the answer, scores 0"),
        ("Tab", "browse the evidence you have found"),
        ("↑ ↓", "recall your earlier messages"),
    ] {
        out.push(Line::from(vec![
            Span::styled(format!("{key:<15}"), Style::new().fg(ACCENT).bold()),
            Span::raw(ellipsis(what, width.saturating_sub(15))),
        ]));
    }
    out.push(Line::default());
    prose(
        out,
        "Scoring starts at 100: -15 per wrong attempt, -5 per key clue you never saw, -10 for breaching the SLA and -1 per minute after that. Harder cases multiply it into more XP. In the case list, z turns on calm mode, which removes the clock.",
        width,
        "",
        Style::new().fg(DIM),
    );
}

fn stats(
    out: &mut Vec<Line<'static>>,
    cases: &[std::sync::Arc<Case>],
    categories: &[String],
    records: &std::collections::HashMap<String, crate::store::Record>,
) {
    let row = |out: &mut Vec<Line<'static>>, label: &str, color: Color, group: Vec<&Case>| {
        let solved: Vec<_> = group
            .iter()
            .filter_map(|c| records.get(&c.id))
            .filter(|r| r.solved)
            .collect();
        let bar = 24 * solved.len() / group.len().max(1);
        let average = solved
            .iter()
            .map(|r| r.best)
            .sum::<u32>()
            .checked_div(solved.len() as u32);
        out.push(Line::from(vec![
            Span::raw(format!("{label:<12}")),
            Span::styled("━".repeat(bar), Style::new().fg(color)),
            Span::styled("━".repeat(24 - bar), Style::new().fg(FAINT)),
            Span::raw(format!("  {:>3}/{:<3}", solved.len(), group.len())),
            dim(average.map_or(String::new(), |a| format!("  average best {a}"))),
        ]));
    };
    for c in categories {
        row(
            out,
            c,
            ACCENT,
            cases
                .iter()
                .map(|x| &**x)
                .filter(|x| x.category == *c)
                .collect(),
        );
    }
    out.push(Line::default());
    for d in Difficulty::ALL {
        row(
            out,
            d.label(),
            difficulty_color(d),
            cases
                .iter()
                .map(|x| &**x)
                .filter(|x| x.difficulty == d)
                .collect(),
        );
    }

    // Topics where cases were attempted but not solved.
    let mut weak = std::collections::BTreeMap::<&str, u32>::new();
    for case in cases {
        if records
            .get(&case.id)
            .is_some_and(|r| r.plays > 0 && !r.solved)
        {
            for tag in &case.tags {
                *weak.entry(tag).or_default() += 1;
            }
        }
    }
    if !weak.is_empty() {
        let mut weak: Vec<_> = weak.into_iter().collect();
        weak.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        let names: Vec<_> = weak.iter().take(6).map(|(t, _)| format!("#{t}")).collect();
        out.push(Line::default());
        out.push(Line::from(vec![
            dim("Worth another look  "),
            Span::styled(names.join(" "), Style::new().fg(VIOLET)),
        ]));
    }
}

fn draw_debrief(frame: &mut Frame, area: Rect, play: &mut Play) {
    let (case, session) = (&play.case, &play.session);
    let truth = &case.truth;
    let score = session.score(case);
    let width = (area.width.saturating_sub(6) as usize).min(110);
    let mut out: Vec<Line<'static>> = Vec::new();
    let (title, color) = match session.status {
        Status::Solved => ("Incident resolved", GOOD),
        Status::GaveUp => ("Incident handed over", WARN),
        _ => ("Incident unresolved", BAD),
    };

    let head = |out: &mut Vec<Line<'static>>, text: &str| {
        if !out.is_empty() {
            out.push(Line::default());
        }
        out.push(Line::from(text.to_owned()).fg(ACCENT).bold());
    };

    prose(&mut out, &case.title, width, "", Style::new().bold());
    let mut total = vec![
        Span::styled(
            format!("{} points", score.total),
            Style::new().fg(color).bold(),
        ),
        dim(format!(
            "   {} XP   {} on the clock",
            score.xp,
            clock(session.elapsed)
        )),
    ];
    if session.status == Status::Solved {
        for (label, cost) in [
            ("hints", score.hints),
            ("extra attempts", score.attempts),
            ("missed clues", score.missed_key),
            ("late", score.late),
        ] {
            if cost > 0 {
                total.push(dim(format!("   {label} -{cost}")));
            }
        }
    }
    out.push(Line::from(total));
    if !session.calm {
        let cost: Vec<_> = case
            .impact
            .metrics
            .iter()
            .map(|m| format!("{} {}", m.show(session.elapsed), m.label.to_lowercase()))
            .collect();
        prose(
            &mut out,
            &format!("By the time you finished: {}.", cost.join(", ")),
            width,
            "",
            Style::new().fg(WARN),
        );
    }

    if let Some(last) = session.attempts.last() {
        head(&mut out, "Review of your answer");
        let cause = match last.verdict.root_cause {
            CauseGrade::Correct => ("root cause correct", GOOD),
            CauseGrade::Partial => ("root cause partly right", WARN),
            CauseGrade::Wrong => ("root cause wrong", BAD),
        };
        let fix = match last.verdict.fix {
            FixGrade::Good => ("fix sound", GOOD),
            FixGrade::Partial => ("fix incomplete", WARN),
            FixGrade::Harmful => ("fix risky", BAD),
            FixGrade::Wrong => ("fix ineffective", BAD),
        };
        out.push(Line::from(vec![
            Span::styled(cause.0, Style::new().fg(cause.1)),
            dim("   "),
            Span::styled(fix.0, Style::new().fg(fix.1)),
        ]));
        prose(
            &mut out,
            &format!("You said: {} Fix: {}", last.cause, last.fix),
            width,
            "",
            Style::new().fg(DIM),
        );
        prose(&mut out, &last.verdict.feedback, width, "", Style::new());
    }

    head(&mut out, "Root cause");
    prose(&mut out, &truth.root_cause, width, "", Style::new());
    head(&mut out, "How it unfolded");
    for (i, step) in truth.chain.iter().enumerate() {
        bullet(&mut out, &format!("{}. ", i + 1), step, width, DIM);
    }
    head(&mut out, "The evidence");
    for role in [Role::Key, Role::Supporting, Role::RedHerring] {
        for e in case.evidence.iter().filter(|e| e.role == role) {
            let seen = session.revealed.contains(&e.id);
            let (mark, color, tail) = match (role, seen) {
                (Role::Key, true) => ("✓ ", GOOD, ""),
                (Role::Key, false) => ("✗ ", BAD, " (key, you missed this)"),
                (Role::Supporting, true) => ("✓ ", DIM, ""),
                (Role::RedHerring, true) => ("~ ", WARN, " (red herring)"),
                // Not worth a line if the player never saw it.
                (_, false) => continue,
            };
            bullet(&mut out, mark, &format!("{}{tail}", e.title), width, color);
            for line in e.command.trim().lines() {
                for row in chop(line, width.saturating_sub(4)) {
                    out.push(Line::from(vec![
                        Span::raw("    "),
                        Span::styled(row, Style::new().fg(VIOLET)),
                    ]));
                }
            }
            prose(&mut out, &e.note, width, "    ", Style::new().fg(DIM));
        }
    }
    head(&mut out, "Good fixes");
    for fix in &truth.fixes {
        bullet(&mut out, "✓ ", fix, width, GOOD);
    }
    head(&mut out, "Tempting but wrong");
    for bad in &truth.bad_fixes {
        bullet(
            &mut out,
            "✗ ",
            &format!("{}: {}", bad.fix, bad.why),
            width,
            BAD,
        );
    }
    head(&mut out, "Take away");
    prose(&mut out, &truth.lesson, width, "", Style::new().bold());

    let height = area.height.saturating_sub(2) as usize;
    let max = out.len().saturating_sub(height);
    play.scroll = play.scroll.min(max);
    let more = if play.scroll < max { " ▼ more " } else { "" };
    let view: Vec<_> = out.into_iter().skip(play.scroll).take(height).collect();
    let block = panel(title, color).title_bottom(Line::from(more).fg(DIM).right_aligned());
    frame.render_widget(Paragraph::new(view).block(block), area);
}

fn bullet(out: &mut Vec<Line<'static>>, mark: &str, text: &str, width: usize, color: Color) {
    for (i, row) in wrap(text, width.saturating_sub(mark.width()))
        .into_iter()
        .enumerate()
    {
        let lead = if i == 0 {
            mark.to_owned()
        } else {
            " ".repeat(mark.width())
        };
        out.push(Line::from(vec![
            Span::styled(lead, Style::new().fg(color)),
            Span::raw(row),
        ]));
    }
}
