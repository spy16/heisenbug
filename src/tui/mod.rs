//! Application state, keys and the event loop. Drawing lives in `draw`.

mod draw;
mod text;

use std::{
    collections::HashMap,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

use anyhow::Result;
use ratatui::{
    DefaultTerminal,
    crossterm::{
        event::{
            self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent,
            KeyEventKind, KeyModifiers,
        },
        execute,
    },
};
use text::Input;

use crate::{
    ai::{Brain, Prompts, Turn, Verdict},
    case::{Case, Difficulty, Filter, categories, tag_counts},
    config::Config,
    game::{Entry, Session},
    store::{Record, Store},
};

const COMMANDS: &str = "/hint  /solve  /ticket  /giveup  /help  /quit";

enum Screen {
    Browse,
    Play(Box<Play>),
    Debrief(Box<Play>),
}

struct Play {
    case: Arc<Case>,
    session: Session,
    input: Input,
    /// Rows scrolled up from the newest message, or down in the debrief.
    scroll: usize,
    board_focus: bool,
    board: usize,
    /// How far back in the player's own messages Up has gone.
    recall: usize,
    alarm: Option<Instant>,
    /// The clock waits until the page has been accepted.
    accepted: bool,
}

enum Popup {
    Help,
    Stats,
    Briefing,
    Ticket,
    GiveUp,
    Tags { cursor: usize },
    Evidence { id: String, scroll: usize },
    Solve { fields: [Input; 2], focus: usize },
    Settings { fields: [Input; 4], focus: usize },
}

const SETTINGS: [(&str, &str); 4] = [
    ("Model", "vendor/model, for example ollama/qwen3:8b"),
    (
        "Judge model",
        "optional, grades your answers. Empty uses the model above",
    ),
    ("Endpoint", "optional, for a proxy or your own server"),
    (
        "API key variable",
        "optional, the NAME of an environment variable",
    ),
];

enum Busy {
    Turn(String),
    Judge { cause: String, fix: String },
    Connect,
}

enum Reply {
    Turn(Result<Turn>),
    Judge(Result<Verdict>),
    Connect(Result<Brain>),
}

pub struct App {
    cases: Vec<Arc<Case>>,
    tags: Vec<(String, usize)>,
    categories: Vec<String>,
    store: Store,
    config: Config,
    prompts: Arc<Prompts>,
    runtime: tokio::runtime::Handle,
    brain: Option<Arc<Brain>>,
    records: HashMap<String, Record>,
    filter: Filter,
    unsolved_only: bool,
    searching: bool,
    selected: usize,
    calm: bool,
    screen: Screen,
    popup: Option<Popup>,
    busy: Option<Busy>,
    /// Replies from before the last cancellation are ignored.
    epoch: u64,
    tx: Sender<(u64, Reply)>,
    rx: Receiver<(u64, Reply)>,
    toast: Option<(String, Instant)>,
    started: Instant,
    last_tick: Instant,
    last_save: Instant,
    quit: bool,
}

impl App {
    pub fn new(
        cases: Vec<Case>,
        store: Store,
        config: Config,
        prompts: Prompts,
        runtime: tokio::runtime::Handle,
        filter: Filter,
        calm: bool,
    ) -> Result<Self> {
        let (tx, rx) = channel();
        let now = Instant::now();
        Ok(Self {
            tags: tag_counts(&cases),
            categories: categories(&cases),
            cases: cases.into_iter().map(Arc::new).collect(),
            records: store.records()?,
            store,
            config,
            prompts: Arc::new(prompts),
            runtime,
            brain: None,
            filter,
            unsolved_only: false,
            searching: false,
            selected: 0,
            calm,
            screen: Screen::Browse,
            popup: None,
            busy: None,
            epoch: 0,
            tx,
            rx,
            toast: None,
            started: now,
            last_tick: now,
            last_save: now,
            quit: false,
        })
    }

    pub fn run(mut self) -> Result<()> {
        let mut terminal = ratatui::init();
        let _ = execute!(std::io::stdout(), EnableBracketedPaste);
        let result = self.event_loop(&mut terminal);
        let _ = execute!(std::io::stdout(), DisableBracketedPaste);
        ratatui::restore();
        self.save_session();
        result
    }

    /// Jump straight into a case, for `heisenbug play <id>`.
    pub fn open(&mut self, id: &str) -> Result<()> {
        let index = self
            .visible()
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| anyhow::anyhow!("no case called `{id}`; try `heisenbug list`"))?;
        self.selected = index;
        self.start(false);
        Ok(())
    }

    fn event_loop(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        while !self.quit {
            terminal.draw(|frame| self.draw(frame))?;
            if event::poll(Duration::from_millis(100))? {
                match event::read()? {
                    Event::Key(key) if key.kind != KeyEventKind::Release => self.key(key),
                    Event::Paste(text) => {
                        if let Some(input) = self.active_input() {
                            input.insert(&text);
                        }
                    }
                    _ => {}
                }
            }
            while let Ok((epoch, reply)) = self.rx.try_recv() {
                if epoch == self.epoch {
                    self.reply(reply);
                }
            }
            self.tick();
        }
        Ok(())
    }

    // ---- time -----------------------------------------------------------

    fn tick(&mut self) {
        let seconds = self.last_tick.elapsed().as_secs();
        if seconds > 0 {
            self.last_tick += Duration::from_secs(seconds);
            // The model's thinking time is free, and so is a laptop that slept.
            if self.busy.is_none()
                && seconds <= 10
                && let Screen::Play(play) = &mut self.screen
                && play.accepted
                && play.session.tick(&play.case, seconds)
            {
                play.alarm = Some(Instant::now());
                if self.config.bell {
                    print!("\x07");
                }
            }
        }
        if self.last_save.elapsed() > Duration::from_secs(15) {
            self.last_save = Instant::now();
            self.save_session();
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(8))
        {
            self.toast = None;
        }
    }

    fn save_session(&mut self) {
        let saved = match &self.screen {
            Screen::Play(play) if play.session.active() && play.accepted => {
                self.store.save(&play.session)
            }
            _ => Ok(()),
        };
        if let Err(e) = saved {
            self.say(format!("Could not save: {e:#}"));
        }
    }

    fn say(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    // ---- browsing -------------------------------------------------------

    fn visible(&self) -> Vec<Arc<Case>> {
        self.cases
            .iter()
            .filter(|c| self.filter.matches(c))
            .filter(|c| !self.unsolved_only || !self.records.get(&c.id).is_some_and(|r| r.solved))
            .cloned()
            .collect()
    }

    fn start(&mut self, over: bool) {
        let Some(case) = self.visible().get(self.selected).cloned() else {
            return;
        };
        if self.brain.is_none() {
            if self.config.model.trim().is_empty() {
                self.open_settings();
                self.say("Choose an AI model first. It plays the client and grades your answer.");
                return;
            }
            match Brain::connect(&self.config, self.prompts.clone()) {
                Ok(brain) => self.brain = Some(Arc::new(brain)),
                Err(e) => {
                    self.open_settings();
                    self.say(format!("{e:#}"));
                    return;
                }
            }
        }
        let saved = if over {
            None
        } else {
            match self.store.resume(&case.id) {
                Ok(saved) => saved,
                Err(e) => return self.say(format!("Could not load the saved game: {e:#}")),
            }
        };
        let resumed = saved.is_some();
        let session = saved.unwrap_or_else(|| Session::new(&case, self.calm));
        self.screen = Screen::Play(Box::new(Play {
            case,
            session,
            input: Input::default(),
            scroll: 0,
            board_focus: false,
            board: 0,
            recall: 0,
            alarm: None,
            accepted: resumed,
        }));
        self.popup = (!resumed).then_some(Popup::Briefing);
        self.last_tick = Instant::now();
    }

    /// Prefer cases that have not been solved, then anything else on screen.
    fn pick_random(&mut self) {
        let visible = self.visible();
        let solved = |c: &Arc<Case>| self.records.get(&c.id).is_some_and(|r| r.solved);
        let mut pool: Vec<usize> = (0..visible.len())
            .filter(|i| !solved(&visible[*i]))
            .collect();
        if pool.is_empty() {
            pool = (0..visible.len()).collect();
        }
        if pool.is_empty() {
            return;
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_micros() as usize);
        self.selected = pool[seed % pool.len()];
        self.start(false);
    }

    fn open_settings(&mut self) {
        let c = &self.config;
        self.popup = Some(Popup::Settings {
            fields: [&c.model, &c.judge_model, &c.base_url, &c.api_key_env].map(|s| Input::new(s)),
            focus: 0,
        });
    }

    fn leave_case(&mut self) {
        self.save_session();
        self.cancel();
        self.screen = Screen::Browse;
        self.popup = None;
        self.refresh();
    }

    fn refresh(&mut self) {
        match self.store.records() {
            Ok(records) => self.records = records,
            Err(e) => self.say(format!("Could not read history: {e:#}")),
        }
        self.selected = self.selected.min(self.visible().len().saturating_sub(1));
    }

    // ---- talking to the model -------------------------------------------

    fn cancel(&mut self) {
        self.epoch += 1;
        self.busy = None;
    }

    fn send(&mut self, message: String) {
        let (Some(brain), Screen::Play(play)) = (self.brain.clone(), &mut self.screen) else {
            return;
        };
        play.scroll = 0;
        play.recall = 0;
        let (case, session) = (play.case.clone(), play.session.clone());
        let (tx, epoch) = (self.tx.clone(), self.epoch);
        self.busy = Some(Busy::Turn(message.clone()));
        self.runtime.spawn(async move {
            let _ = tx.send((
                epoch,
                Reply::Turn(brain.turn(&case, &session, &message).await),
            ));
        });
    }

    fn submit(&mut self, cause: String, fix: String) {
        let (Some(brain), Screen::Play(play)) = (self.brain.clone(), &self.screen) else {
            return;
        };
        let (case, session) = (play.case.clone(), play.session.clone());
        let (tx, epoch) = (self.tx.clone(), self.epoch);
        self.busy = Some(Busy::Judge {
            cause: cause.clone(),
            fix: fix.clone(),
        });
        self.runtime.spawn(async move {
            let _ = tx.send((
                epoch,
                Reply::Judge(brain.judge(&case, &session, &cause, &fix).await),
            ));
        });
    }

    fn save_settings(&mut self, values: [String; 4]) {
        let [model, judge_model, base_url, api_key_env] = values.map(|v| v.trim().to_owned());
        let config = Config {
            model,
            judge_model,
            base_url,
            api_key_env,
            ..self.config.clone()
        };
        if let Err(e) = config.save() {
            return self.say(format!("Could not save settings: {e:#}"));
        }
        self.config = config;
        self.brain = None;
        match Brain::connect(&self.config, self.prompts.clone()) {
            Err(e) => self.say(format!("{e:#}")),
            Ok(brain) => {
                let (tx, epoch) = (self.tx.clone(), self.epoch);
                self.busy = Some(Busy::Connect);
                self.runtime.spawn(async move {
                    let result = brain.ping().await.map(|()| brain);
                    let _ = tx.send((epoch, Reply::Connect(result)));
                });
            }
        }
    }

    fn reply(&mut self, reply: Reply) {
        // Time spent waiting does not count, including the current second.
        self.last_tick = Instant::now();
        let busy = self.busy.take();
        match (reply, busy) {
            (Reply::Connect(Ok(brain)), _) => {
                self.brain = Some(Arc::new(brain));
                self.popup = None;
                self.say(format!("Connected to {}", self.config.model));
            }
            (Reply::Connect(Err(e)), _) => self.say(format!("{e:#}")),
            (Reply::Turn(Ok(turn)), Some(Busy::Turn(message))) => {
                if let Screen::Play(play) = &mut self.screen {
                    play.session.apply(message, turn);
                    play.scroll = 0;
                }
                self.save_session();
            }
            (Reply::Turn(Err(e)), Some(Busy::Turn(message))) => {
                if let Screen::Play(play) = &mut self.screen
                    && play.input.is_empty()
                {
                    play.input.set(&message);
                }
                self.say(format!("{e:#}"));
            }
            (Reply::Judge(Ok(verdict)), Some(Busy::Judge { cause, fix })) => {
                self.popup = None;
                if let Screen::Play(play) = &mut self.screen {
                    play.session.submit(cause, fix, verdict);
                    play.scroll = 0;
                }
                self.finish_if_over();
            }
            (Reply::Judge(Err(e)), _) => self.say(format!("{e:#}")),
            _ => {}
        }
    }

    fn finish_if_over(&mut self) {
        self.save_session();
        let Screen::Play(play) = &self.screen else {
            return;
        };
        if play.session.active() {
            return;
        }
        let score = play.session.score(&play.case);
        if let Err(e) = self.store.finish(&play.session, score) {
            self.say(format!("Could not save the result: {e:#}"));
        }
        if let Screen::Play(mut play) = std::mem::replace(&mut self.screen, Screen::Browse) {
            play.scroll = 0;
            self.screen = Screen::Debrief(play);
        }
        self.popup = None;
        self.refresh();
    }

    // ---- keys -----------------------------------------------------------

    fn active_input(&mut self) -> Option<&mut Input> {
        match &mut self.popup {
            Some(Popup::Solve { fields, focus }) => return fields.get_mut(*focus),
            Some(Popup::Settings { fields, focus }) => return fields.get_mut(*focus),
            Some(_) => return None,
            None => {}
        }
        match &mut self.screen {
            Screen::Play(play) if !play.board_focus => Some(&mut play.input),
            _ => None,
        }
    }

    fn key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        if self.popup.is_some() {
            return self.popup_key(key);
        }
        match &self.screen {
            Screen::Browse => self.browse_key(key),
            Screen::Play(_) => self.play_key(key),
            Screen::Debrief(_) => self.debrief_key(key),
        }
    }

    fn browse_key(&mut self, key: KeyEvent) {
        if self.searching {
            match key.code {
                KeyCode::Esc => {
                    self.filter.text.clear();
                    self.searching = false;
                }
                KeyCode::Enter | KeyCode::Down => self.searching = false,
                KeyCode::Backspace => {
                    self.filter.text.pop();
                }
                KeyCode::Char(c) => self.filter.text.push(c),
                _ => {}
            }
            self.selected = 0;
            return;
        }
        let last = self.visible().len().saturating_sub(1);
        match key.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Esc => {
                self.filter = Filter::default();
                self.unsolved_only = false;
                self.selected = 0;
            }
            KeyCode::Down | KeyCode::Char('j') => self.selected = (self.selected + 1).min(last),
            KeyCode::Up | KeyCode::Char('k') => self.selected = self.selected.saturating_sub(1),
            KeyCode::PageDown => self.selected = (self.selected + 10).min(last),
            KeyCode::PageUp => self.selected = self.selected.saturating_sub(10),
            KeyCode::Home | KeyCode::Char('g') => self.selected = 0,
            KeyCode::End | KeyCode::Char('G') => self.selected = last,
            KeyCode::Enter => self.start(false),
            KeyCode::Char('n') => self.start(true),
            KeyCode::Char('r') => self.pick_random(),
            KeyCode::Char('/') => self.searching = true,
            KeyCode::Char('t') => self.popup = Some(Popup::Tags { cursor: 0 }),
            KeyCode::Char('m') => self.open_settings(),
            KeyCode::Char('s') => self.popup = Some(Popup::Stats),
            KeyCode::Char('?') | KeyCode::F(1) => self.popup = Some(Popup::Help),
            KeyCode::Char('z') => self.calm = !self.calm,
            KeyCode::Char('c') => {
                self.filter.category = next(&self.categories, self.filter.category.take());
                self.selected = 0;
            }
            KeyCode::Char('d') => {
                self.filter.difficulty = next(&Difficulty::ALL, self.filter.difficulty);
                self.selected = 0;
            }
            KeyCode::Char('u') => {
                self.unsolved_only = !self.unsolved_only;
                self.selected = 0;
            }
            _ => {}
        }
    }

    fn play_key(&mut self, key: KeyEvent) {
        let busy = self.busy.is_some();
        let Screen::Play(play) = &mut self.screen else {
            return;
        };
        match key.code {
            KeyCode::Esc if play.board_focus => play.board_focus = false,
            KeyCode::Esc => self.leave_case(),
            KeyCode::F(1) => self.popup = Some(Popup::Help),
            KeyCode::F(2) => self.popup = Some(Popup::Ticket),
            KeyCode::Tab if play.session.revealed.is_empty() => {
                self.say("No evidence yet. Ask to look at something first.");
            }
            KeyCode::Tab => play.board_focus = !play.board_focus,
            KeyCode::PageUp => play.scroll += 10,
            KeyCode::PageDown => play.scroll = play.scroll.saturating_sub(10),
            KeyCode::Down if play.board_focus => {
                play.board = (play.board + 1).min(play.session.revealed.len().saturating_sub(1));
            }
            KeyCode::Up if play.board_focus => play.board = play.board.saturating_sub(1),
            KeyCode::Enter if play.board_focus => {
                if let Some(id) = play.session.revealed.get(play.board) {
                    self.popup = Some(Popup::Evidence {
                        id: id.clone(),
                        scroll: 0,
                    });
                }
            }
            _ if play.board_focus => {}
            KeyCode::Up | KeyCode::Down => {
                let mine: Vec<&String> = play
                    .session
                    .entries
                    .iter()
                    .rev()
                    .filter_map(|e| match e {
                        Entry::Player(text) => Some(text),
                        _ => None,
                    })
                    .collect();
                play.recall = match key.code {
                    KeyCode::Up => (play.recall + 1).min(mine.len()),
                    _ => play.recall.saturating_sub(1),
                };
                let text = play.recall.checked_sub(1).and_then(|i| mine.get(i));
                play.input.set(text.map_or("", |t| t.as_str()));
            }
            KeyCode::Enter => {
                let text = play.input.text().trim().to_owned();
                if text.is_empty() {
                    return;
                }
                // Paths such as /var/log are messages, not commands.
                if let Some(command) = text.strip_prefix('/')
                    && command.chars().all(|c| c.is_ascii_alphabetic())
                {
                    play.input.take();
                    return self.command(command);
                }
                if busy {
                    return self.say("Still waiting for the last answer.");
                }
                play.input.take();
                self.send(text);
            }
            _ => edit(&mut play.input, key),
        }
    }

    fn command(&mut self, command: &str) {
        let busy = self.busy.is_some();
        let Screen::Play(play) = &mut self.screen else {
            return;
        };
        match command {
            "help" => self.popup = Some(Popup::Help),
            "ticket" => self.popup = Some(Popup::Ticket),
            "quit" | "exit" | "q" => self.leave_case(),
            "hint" | "solve" | "giveup" if busy => self.say("Still waiting for the last answer."),
            "hint" => {
                play.scroll = 0;
                if play.session.hint(&play.case).is_none() {
                    self.say("No more hints. You have everything you need.");
                }
            }
            "solve" => {
                self.popup = Some(Popup::Solve {
                    fields: Default::default(),
                    focus: 0,
                });
            }
            "giveup" => self.popup = Some(Popup::GiveUp),
            other => self.say(format!("Unknown command /{other}. Try {COMMANDS}")),
        }
    }

    fn debrief_key(&mut self, key: KeyEvent) {
        let Screen::Debrief(play) = &mut self.screen else {
            return;
        };
        match key.code {
            KeyCode::Down | KeyCode::Char('j') => play.scroll += 1,
            KeyCode::Up | KeyCode::Char('k') => play.scroll = play.scroll.saturating_sub(1),
            KeyCode::PageDown | KeyCode::Char(' ') => play.scroll += 15,
            KeyCode::PageUp => play.scroll = play.scroll.saturating_sub(15),
            KeyCode::Home | KeyCode::Char('g') => play.scroll = 0,
            KeyCode::Enter | KeyCode::Esc | KeyCode::Char('q') => self.leave_case(),
            _ => {}
        }
    }

    fn popup_key(&mut self, key: KeyEvent) {
        let busy = self.busy.is_some();
        let ctrl_s =
            key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s');
        let Some(popup) = &mut self.popup else { return };
        match popup {
            Popup::Briefing => match key.code {
                KeyCode::Enter => {
                    if let Screen::Play(play) = &mut self.screen {
                        play.accepted = true;
                    }
                    self.popup = None;
                    self.last_tick = Instant::now();
                    self.save_session();
                }
                KeyCode::Char('z') => {
                    self.calm = !self.calm;
                    if let Screen::Play(play) = &mut self.screen {
                        play.session.calm = self.calm;
                    }
                }
                KeyCode::Esc | KeyCode::Char('q') => self.leave_case(),
                _ => {}
            },
            Popup::GiveUp => match key.code {
                KeyCode::Char('y') => {
                    if let Screen::Play(play) = &mut self.screen {
                        play.session.give_up();
                    }
                    self.finish_if_over();
                }
                _ => self.popup = None,
            },
            Popup::Tags { cursor } => match key.code {
                KeyCode::Down | KeyCode::Char('j') => {
                    *cursor = (*cursor + 1).min(self.tags.len().saturating_sub(1));
                }
                KeyCode::Up | KeyCode::Char('k') => *cursor = cursor.saturating_sub(1),
                KeyCode::PageDown => {
                    *cursor = (*cursor + 10).min(self.tags.len().saturating_sub(1))
                }
                KeyCode::PageUp => *cursor = cursor.saturating_sub(10),
                KeyCode::Char(' ') => {
                    if let Some((tag, _)) = self.tags.get(*cursor)
                        && !self.filter.tags.remove(tag)
                    {
                        self.filter.tags.insert(tag.clone());
                    }
                    self.selected = 0;
                }
                KeyCode::Char('x') => {
                    self.filter.tags.clear();
                    self.selected = 0;
                }
                KeyCode::Enter | KeyCode::Esc | KeyCode::Char('t' | 'q') => self.popup = None,
                _ => {}
            },
            Popup::Evidence { scroll, .. } => match key.code {
                KeyCode::Down | KeyCode::Char('j') => *scroll += 1,
                KeyCode::Up | KeyCode::Char('k') => *scroll = scroll.saturating_sub(1),
                KeyCode::PageDown | KeyCode::Char(' ') => *scroll += 10,
                KeyCode::PageUp => *scroll = scroll.saturating_sub(10),
                KeyCode::Enter | KeyCode::Esc | KeyCode::Char('q') => self.popup = None,
                _ => {}
            },
            Popup::Solve { fields, focus } => match key.code {
                KeyCode::Esc => {
                    if matches!(self.busy, Some(Busy::Judge { .. })) {
                        self.cancel();
                    }
                    self.popup = None;
                }
                _ if busy => {}
                KeyCode::Tab | KeyCode::BackTab => *focus = 1 - *focus,
                KeyCode::Up => *focus = 0,
                KeyCode::Down => *focus = 1,
                KeyCode::Enter if *focus == 0 => *focus = 1,
                _ if ctrl_s || key.code == KeyCode::Enter => {
                    let [cause, fix] = [0, 1].map(|i| fields[i].text().trim().to_owned());
                    if cause.is_empty() || fix.is_empty() {
                        *focus = usize::from(!cause.is_empty());
                        return self.say("Fill in both the root cause and the fix.");
                    }
                    self.submit(cause, fix);
                }
                _ => edit(&mut fields[*focus], key),
            },
            Popup::Settings { fields, focus } => match key.code {
                KeyCode::Esc => {
                    self.cancel();
                    self.popup = None;
                }
                _ if busy => {}
                KeyCode::Tab | KeyCode::Down => *focus = (*focus + 1) % fields.len(),
                KeyCode::BackTab | KeyCode::Up => {
                    *focus = (*focus + fields.len() - 1) % fields.len()
                }
                _ if ctrl_s || key.code == KeyCode::Enter => {
                    let values = [0, 1, 2, 3].map(|i| fields[i].text());
                    self.save_settings(values);
                }
                _ => edit(&mut fields[*focus], key),
            },
            Popup::Help | Popup::Stats | Popup::Ticket => self.popup = None,
        }
    }
}

fn next<T: Clone + PartialEq>(all: &[T], current: Option<T>) -> Option<T> {
    match current {
        None => all.first().cloned(),
        Some(c) => all.iter().skip_while(|x| **x != c).nth(1).cloned(),
    }
}

fn edit(input: &mut Input, key: KeyEvent) {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Char('w') if ctrl => input.delete_word(),
        KeyCode::Char('u') if ctrl => input.delete_to_start(),
        KeyCode::Char('a') if ctrl => input.home(),
        KeyCode::Char('e') if ctrl => input.end(),
        KeyCode::Char(_) if ctrl => {}
        KeyCode::Char(c) => input.insert(c.encode_utf8(&mut [0; 4])),
        KeyCode::Backspace => input.backspace(),
        KeyCode::Delete => input.delete(),
        KeyCode::Left => input.left(),
        KeyCode::Right => input.right(),
        KeyCode::Home => input.home(),
        KeyCode::End => input.end(),
        _ => {}
    }
}

#[cfg(test)]
mod tests;
