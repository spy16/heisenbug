//! The three AI roles. Each one sees only what it needs:
//! the dispatcher never writes prose, the client never learns the cause, and
//! only the judge gets the truth.

use std::{fmt::Write as _, future::Future, pin::Pin, sync::Arc, time::Duration};

use anyhow::{Context, Result, anyhow, bail};
use rig_core::{
    DynModel, catalog::Catalog, completion::CompletionRequest, operation::Completion,
    providers::registry::ConnectOptions,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    case::{Case, Evidence, Role},
    config::Config,
    game::{Entry, Session},
};

type Reply<'a> = Pin<Box<dyn Future<Output = Result<String>> + Send + 'a>>;

/// One prompt in, one text out. Kept this small so any provider, and the
/// fake one in tests, can implement it.
pub trait Llm: Send + Sync {
    fn ask<'a>(&'a self, system: &'a str, user: &'a str) -> Reply<'a>;
}

struct RigLlm {
    model: DynModel<Completion>,
    max_tokens: u64,
}

impl Llm for RigLlm {
    fn ask<'a>(&'a self, system: &'a str, user: &'a str) -> Reply<'a> {
        Box::pin(async move {
            let request = CompletionRequest::new(user)
                .preamble(system)
                .max_tokens(self.max_tokens);
            let response = tokio::time::timeout(Duration::from_secs(180), self.model.call(request))
                .await
                .context("the model took longer than 3 minutes")?
                .map_err(|e| anyhow!("{e}"))?;
            let text = response.text();
            if text.trim().is_empty() {
                bail!(
                    "the model returned no text ({:?})",
                    response.finish_reason()
                );
            }
            Ok(text)
        })
    }
}

pub struct Prompts {
    pub router: String,
    pub client: String,
    pub judge: String,
}

impl Prompts {
    pub fn load(dir: &std::path::Path) -> Result<Self> {
        let read = |name: &str| {
            let path = dir.join(name);
            std::fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", path.display()))
        };
        Ok(Self {
            router: read("router.md")?,
            client: read("client.md")?,
            judge: read("judge.md")?,
        })
    }
}

pub struct Brain {
    play: Arc<dyn Llm>,
    judge: Arc<dyn Llm>,
    prompts: Arc<Prompts>,
}

/// What a single player message led to.
#[derive(Debug, Default)]
pub struct Turn {
    pub evidence: Vec<String>,
    pub unavailable: Vec<String>,
    pub reply: Option<String>,
}

#[derive(Deserialize)]
struct Route {
    #[serde(default)]
    evidence: Vec<String>,
    #[serde(default)]
    ask_client: bool,
    #[serde(default)]
    unavailable: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CauseGrade {
    Correct,
    Partial,
    Wrong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FixGrade {
    Good,
    Partial,
    Harmful,
    Wrong,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Verdict {
    pub root_cause: CauseGrade,
    pub fix: FixGrade,
    pub feedback: String,
}

impl Brain {
    pub fn new(play: Arc<dyn Llm>, judge: Arc<dyn Llm>, prompts: Arc<Prompts>) -> Self {
        Self {
            play,
            judge,
            prompts,
        }
    }

    pub fn connect(config: &Config, prompts: Arc<Prompts>) -> Result<Self> {
        let play = connect(config, &config.model)?;
        let judge = match config.judge_model.trim() {
            "" => play.clone(),
            model => connect(config, model)?,
        };
        Ok(Self::new(play, judge, prompts))
    }

    /// Check that the configured models answer at all.
    pub async fn ping(&self) -> Result<()> {
        for llm in [&self.play, &self.judge] {
            llm.ask("You are a connection test.", "Reply with the word ready.")
                .await?;
            if Arc::ptr_eq(&self.play, &self.judge) {
                break;
            }
        }
        Ok(())
    }

    pub async fn turn(&self, case: &Case, session: &Session, message: &str) -> Result<Turn> {
        let user = route_input(case, session, message);
        let route: Route = ask_json(&*self.play, &self.prompts.router, &user).await?;

        let mut turn = Turn::default();
        for id in route.evidence {
            // Models occasionally invent ids; only real evidence gets through.
            if case.evidence(&id).is_some() && !turn.evidence.contains(&id) {
                turn.evidence.push(id);
            }
        }
        turn.evidence.truncate(3);
        turn.unavailable = route.unavailable.iter().map(|s| clean(s)).collect();
        turn.unavailable.retain(|s| !s.is_empty());

        if route.ask_client || (turn.evidence.is_empty() && turn.unavailable.is_empty()) {
            let user = client_input(case, session, &turn.evidence, message);
            turn.reply = Some(clean(&self.play.ask(&self.prompts.client, &user).await?));
        }
        Ok(turn)
    }

    pub async fn judge(
        &self,
        case: &Case,
        session: &Session,
        cause: &str,
        fix: &str,
    ) -> Result<Verdict> {
        let user = judge_input(case, session, cause, fix);
        let mut verdict: Verdict = ask_json(&*self.judge, &self.prompts.judge, &user).await?;
        verdict.feedback = clean(&verdict.feedback);
        Ok(verdict)
    }
}

fn connect(config: &Config, model: &str) -> Result<Arc<dyn Llm>> {
    if model.trim().is_empty() {
        bail!("no AI model configured");
    }
    let mut options = ConnectOptions::new();
    if !config.base_url.trim().is_empty() {
        options = options.base_url(config.base_url.trim());
    }
    if !config.api_key_env.trim().is_empty() {
        let name = config.api_key_env.trim();
        let key =
            std::env::var(name).map_err(|_| anyhow!("environment variable {name} is not set"))?;
        options = options.api_key(key);
    }
    let model = Catalog::builtin()
        .connect_with(model.trim(), options)
        .map_err(|e| anyhow!("{e}"))?;
    Ok(Arc::new(RigLlm {
        model,
        max_tokens: config.max_tokens,
    }))
}

/// Ask for JSON without provider-specific schema features, which many local
/// models lack. One retry shows the model its own mistake.
async fn ask_json<T: DeserializeOwned>(llm: &dyn Llm, system: &str, user: &str) -> Result<T> {
    let first = llm.ask(system, user).await?;
    let error = match parse_json(&first) {
        Ok(value) => return Ok(value),
        Err(e) => e,
    };
    let retry = format!(
        "{user}\n\n<previous_reply>\n{first}\n</previous_reply>\n\nThat reply could not be read: {error}. Reply again with only the JSON object."
    );
    parse_json(&llm.ask(system, &retry).await?)
        .context("the model did not return the JSON the game needs; a stronger model may help")
}

fn parse_json<T: DeserializeOwned>(text: &str) -> Result<T> {
    // Reasoning models may think aloud first, so try each opening brace.
    let mut error = anyhow!("no JSON object found");
    for (start, _) in text.match_indices('{') {
        let mut stream =
            serde_json::Deserializer::from_str(&text[start..]).into_iter::<serde_json::Value>();
        if let Some(Ok(value)) = stream.next() {
            match serde_json::from_value(value) {
                Ok(parsed) => return Ok(parsed),
                Err(e) => error = e.into(),
            }
        }
    }
    Err(error)
}

/// Model text goes straight to a terminal, so drop control characters.
fn clean(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect()
}

fn transcript(case: &Case, session: &Session, with_output: bool, last: usize) -> String {
    let skip = session.entries.len().saturating_sub(last);
    let mut out = String::new();
    for entry in &session.entries[skip..] {
        let _ = match entry {
            Entry::Player(text) => writeln!(out, "Player: {text}"),
            Entry::Client(text) => writeln!(out, "Client: {text}"),
            Entry::Pager { from, text } => writeln!(out, "Interruption from {from}: {text}"),
            Entry::Evidence(id) => match case.evidence(id) {
                Some(e) if with_output => writeln!(
                    out,
                    "[System output: {}]\n$ {}\n{}",
                    e.title,
                    e.command,
                    e.output.trim()
                ),
                Some(e) => writeln!(out, "[Evidence shown: {} ({})]", e.id, e.title),
                None => Ok(()),
            },
            Entry::Note(_) | Entry::Hint(_) => Ok(()),
        };
    }
    if out.is_empty() {
        out.push_str("(nothing yet)\n");
    }
    out
}

fn route_input(case: &Case, session: &Session, message: &str) -> String {
    let catalogue: Vec<_> = case
        .evidence
        .iter()
        .map(|e: &Evidence| {
            serde_json::json!({
                "id": e.id, "title": e.title, "command": e.command, "asks": e.asks,
                "revealed": session.revealed.contains(&e.id),
            })
        })
        .collect();
    format!(
        "<catalogue>\n{}\n</catalogue>\n\n<conversation>\n{}</conversation>\n\n<player_message>\n{message}\n</player_message>",
        serde_json::to_string_pretty(&catalogue).unwrap_or_default(),
        transcript(case, session, false, 12),
    )
}

/// Deliberately has no access to `case.truth`, roles, notes or hidden evidence.
fn client_input(case: &Case, session: &Session, just_shown: &[String], message: &str) -> String {
    let mut shown = String::new();
    for e in just_shown.iter().filter_map(|id| case.evidence(id)) {
        let _ = writeln!(
            shown,
            "[System output: {}]\n$ {}\n{}",
            e.title,
            e.command,
            e.output.trim()
        );
    }
    let facts: String = case
        .client
        .knows
        .iter()
        .map(|k| format!("- {k}\n"))
        .collect();
    format!(
        "<you>\n{}, {}\n</you>\n\n<ticket_you_sent>\n{}\n</ticket_you_sent>\n\n<environment>\n{}\n</environment>\n\n<facts_you_know>\n{facts}</facts_you_know>\n\n<conversation>\n{}</conversation>\n\n<player_message>\n{message}\n</player_message>\n\n<output_player_just_received>\n{shown}</output_player_just_received>\n\nReply to the player's message in character.",
        case.ticket.from,
        case.client.persona.trim(),
        case.ticket.body.trim(),
        case.client.environment.trim(),
        transcript(case, session, true, 40),
    )
}

fn judge_input(case: &Case, session: &Session, cause: &str, fix: &str) -> String {
    let t = &case.truth;
    let bullets = |items: &[String]| items.iter().map(|i| format!("- {i}\n")).collect::<String>();
    let bad: String = t
        .bad_fixes
        .iter()
        .map(|b| format!("- {} ({})\n", b.fix, b.why))
        .collect();
    let seen = |found: bool| -> String {
        let list: String = case
            .evidence
            .iter()
            .filter(|e| e.role == Role::Key && session.revealed.contains(&e.id) == found)
            .map(|e| format!("- {}: {}\n", e.title, e.note.trim()))
            .collect();
        if list.is_empty() {
            "- none\n".into()
        } else {
            list
        }
    };
    format!(
        "<incident>\n{}\n</incident>\n\n<truth>\nRoot cause: {}\n\nCausal chain:\n{}\nAccepted fixes:\n{}\nBad fixes:\n{bad}</truth>\n\n<key_evidence_found>\n{}</key_evidence_found>\n\n<key_evidence_missed>\n{}</key_evidence_missed>\n\n<submission>\nRoot cause: {cause}\n\nFix: {fix}\n</submission>",
        case.ticket.body.trim(),
        t.root_cause.trim(),
        bullets(&t.chain),
        bullets(&t.fixes),
        seen(true),
        seen(false),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake {
        replies: Mutex<Vec<&'static str>>,
        seen: Mutex<Vec<String>>,
    }

    impl Fake {
        /// Replies are given in order.
        fn new(mut replies: Vec<&'static str>) -> Arc<Self> {
            replies.reverse();
            Arc::new(Self {
                replies: Mutex::new(replies),
                seen: Mutex::default(),
            })
        }
    }

    impl Llm for Fake {
        fn ask<'a>(&'a self, system: &'a str, user: &'a str) -> Reply<'a> {
            self.seen.lock().unwrap().push(format!("{system}\n{user}"));
            let reply = self.replies.lock().unwrap().pop();
            Box::pin(async move { reply.map(str::to_owned).context("unexpected call") })
        }
    }

    fn setup(replies: Vec<&'static str>) -> (Arc<Fake>, Brain, Case, Session) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let fake = Fake::new(replies);
        let prompts = Arc::new(Prompts::load(&root.join("prompts")).unwrap());
        let case = crate::case::load_all(&root.join("cases"))
            .unwrap()
            .remove(0);
        let session = Session::new(&case, false);
        (
            fake.clone(),
            Brain::new(fake.clone(), fake, prompts),
            case,
            session,
        )
    }

    #[tokio::test]
    async fn invented_evidence_is_dropped() {
        let (_, brain, case, session) = setup(vec![
            r#"{"evidence": ["made-up"], "ask_client": false}"#,
            "No idea, sorry.",
        ]);
        let turn = brain.turn(&case, &session, "check it").await.unwrap();
        assert!(turn.evidence.is_empty());
        assert_eq!(turn.reply.as_deref(), Some("No idea, sorry."));
    }

    #[tokio::test]
    async fn client_never_sees_the_truth() {
        let (fake, brain, case, session) = setup(vec![r#"{"ask_client": true}"#, "Hm."]);
        brain.turn(&case, &session, "what changed?").await.unwrap();
        let seen = fake.seen.lock().unwrap();
        let client = &seen[1];
        assert!(!client.contains(case.truth.root_cause.trim()));
        for e in &case.evidence {
            assert!(!client.contains(e.output.trim()), "{} leaked", e.id);
            assert!(!client.contains(e.note.trim()), "{} note leaked", e.id);
        }
        // The dispatcher sees the catalogue, but no outputs either.
        for e in &case.evidence {
            assert!(!seen[0].contains(e.output.trim()));
        }
    }

    #[tokio::test]
    async fn bad_json_gets_one_retry() {
        let (fake, brain, case, session) = setup(vec![
            "I would say it is correct",
            "<think>{hmm}</think>```json\n{\"root_cause\":\"correct\",\"fix\":\"good\",\"feedback\":\"Yes\\u001b[2J.\"}\n```",
        ]);
        let v = brain.judge(&case, &session, "a", "b").await.unwrap();
        assert_eq!((v.root_cause, v.fix), (CauseGrade::Correct, FixGrade::Good));
        assert!(!v.feedback.contains('\u{1b}'));
        assert_eq!(fake.seen.lock().unwrap().len(), 2);
    }
}
