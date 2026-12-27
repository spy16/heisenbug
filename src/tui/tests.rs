use ratatui::{Terminal, backend::TestBackend};

use super::*;
use crate::ai::{CauseGrade, FixGrade};

struct Rig {
    app: App,
    /// Keeps the handle inside `app` usable.
    _runtime: tokio::runtime::Runtime,
}

fn rig() -> Rig {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let app = App::new(
        crate::case::load_all(&root.join("cases")).unwrap(),
        Store::open(std::path::Path::new(":memory:")).unwrap(),
        Config {
            model: "ollama/test".into(),
            ..Config::default()
        },
        Prompts::load(&root.join("prompts")).unwrap(),
        runtime.handle().clone(),
        Filter::default(),
        false,
    )
    .unwrap();
    Rig {
        app,
        _runtime: runtime,
    }
}

fn render(app: &mut App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| app.draw(f)).unwrap();
    terminal.backend().to_string()
}

fn press(app: &mut App, code: KeyCode) {
    app.key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn type_text(app: &mut App, text: &str) {
    text.chars().for_each(|c| press(app, KeyCode::Char(c)));
}

fn play(app: &mut App) -> &mut Play {
    match &mut app.screen {
        Screen::Play(p) | Screen::Debrief(p) => p,
        Screen::Browse => panic!("not in a case"),
    }
}

const SIZES: [(u16, u16); 5] = [(20, 5), (60, 18), (80, 24), (96, 20), (200, 60)];

#[test]
fn every_case_renders_at_every_size() {
    let Rig { mut app, _runtime } = rig();
    for index in 0..app.cases.len() {
        app.selected = index;
        app.start(false);
        for (w, h) in SIZES {
            render(&mut app, w, h);
        }
        press(&mut app, KeyCode::Enter);
        let p = play(&mut app);
        let case = p.case.clone();
        p.session.apply(
            "a fairly long question ".repeat(20),
            Turn {
                evidence: case.evidence.iter().map(|e| e.id.clone()).collect(),
                unavailable: vec!["something".into()],
                reply: Some("An answer. ".repeat(40)),
            },
        );
        p.session.tick(&case, 60 * 200);
        while p.session.hint(&case).is_some() {}
        for popup in [
            None,
            Some(Popup::Ticket),
            Some(Popup::Evidence {
                id: case.evidence[0].id.clone(),
                scroll: 999,
            }),
            Some(Popup::Solve {
                fields: [Input::new(&"long ".repeat(200)), Input::default()],
                focus: 1,
            }),
        ] {
            app.popup = popup;
            for (w, h) in SIZES {
                render(&mut app, w, h);
            }
        }
        app.popup = None;
        press(&mut app, KeyCode::Tab);
        for (w, h) in SIZES {
            render(&mut app, w, h);
        }
        press(&mut app, KeyCode::Esc);
        type_text(&mut app, "/giveup");
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Char('y'));
        assert!(matches!(app.screen, Screen::Debrief(_)));
        play(&mut app).scroll = 9999;
        for (w, h) in SIZES {
            render(&mut app, w, h);
        }
        press(&mut app, KeyCode::Enter);
    }
    for key in ['t', 's', 'm', '?'] {
        press(&mut app, KeyCode::Char(key));
        for (w, h) in SIZES {
            render(&mut app, w, h);
        }
        press(&mut app, KeyCode::Esc);
        assert!(app.popup.is_none());
    }
}

#[test]
fn nothing_shown_before_the_debrief_reveals_the_answer() {
    let Rig { mut app, _runtime } = rig();
    for index in 0..app.cases.len() {
        app.selected = index;
        let truth = app.cases[index].truth.clone();
        app.start(true);
        press(&mut app, KeyCode::Enter);
        let p = play(&mut app);
        p.session.submit(
            "x".into(),
            "y".into(),
            Verdict {
                root_cause: CauseGrade::Partial,
                fix: FixGrade::Partial,
                feedback: truth.root_cause.clone(),
            },
        );
        let screen = render(&mut app, 160, 50).to_lowercase();
        for spoiler in &truth.spoilers {
            assert!(!screen.contains(&spoiler.to_lowercase()), "{spoiler}");
        }
        press(&mut app, KeyCode::Esc);
    }
}

#[test]
fn the_impact_panel_shows_a_breach() {
    let Rig { mut app, _runtime } = rig();
    app.start(false);
    press(&mut app, KeyCode::Enter);
    assert!(render(&mut app, 140, 40).contains("left before SLA breach"));
    let p = play(&mut app);
    let case = p.case.clone();
    p.session
        .tick(&case, u64::from(case.impact.sla_minutes) * 60 + 65);
    let screen = render(&mut app, 140, 40);
    assert!(screen.contains("BREACHED +01:05"));
    assert!(screen.contains("SLA BREACHED"));
}

#[test]
fn filters_narrow_the_list_by_any_chosen_tag() {
    let Rig { mut app, _runtime } = rig();
    app.filter.tags = ["kafka".into(), "tls".into()].into();
    for tag in ["kafka", "tls"] {
        assert!(
            app.visible()
                .iter()
                .any(|c| c.tags.iter().any(|t| t == tag))
        );
    }
    assert!(
        app.visible()
            .iter()
            .all(|c| c.tags.iter().any(|t| t == "kafka" || t == "tls"))
    );
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.visible().len(), app.cases.len());
    press(&mut app, KeyCode::Char('/'));
    type_text(&mut app, "scylladb expert");
    let found = app.visible();
    assert!(!found.is_empty() && found.len() < app.cases.len());
}

#[test]
fn a_reply_that_arrives_after_leaving_is_ignored() {
    let Rig { mut app, _runtime } = rig();
    app.start(false);
    press(&mut app, KeyCode::Enter);
    let epoch = app.epoch;
    app.busy = Some(Busy::Turn("hi".into()));
    press(&mut app, KeyCode::Esc);
    assert!(app.busy.is_none());
    assert_ne!(app.epoch, epoch);
}

#[test]
fn paths_are_messages_and_not_commands() {
    let Rig { mut app, _runtime } = rig();
    app.start(false);
    press(&mut app, KeyCode::Enter);
    type_text(&mut app, "/var/log/syslog");
    press(&mut app, KeyCode::Enter);
    assert!(matches!(&app.busy, Some(Busy::Turn(m)) if m == "/var/log/syslog"));
}
