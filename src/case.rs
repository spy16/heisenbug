//! Case files: the fixed truth behind every incident.
//!
//! A case is written before anyone plays it, so the AI never gets to invent
//! evidence. `validate` keeps cases playable and free of accidental spoilers.

use std::{collections::HashSet, fmt, fs, path::Path};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize, clap::ValueEnum,
)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Linux,
    Network,
    Data,
    Containers,
}

impl Category {
    pub const ALL: [Self; 4] = [Self::Linux, Self::Network, Self::Data, Self::Containers];

    pub fn label(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::Network => "network",
            Self::Data => "data",
            Self::Containers => "containers",
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize, clap::ValueEnum,
)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
    Expert,
}

impl Difficulty {
    pub const ALL: [Self; 4] = [Self::Easy, Self::Medium, Self::Hard, Self::Expert];

    pub fn label(self) -> &'static str {
        match self {
            Self::Easy => "easy",
            Self::Medium => "medium",
            Self::Hard => "hard",
            Self::Expert => "expert",
        }
    }

    /// XP multiplier applied to the score of a solved case.
    pub fn weight(self) -> u32 {
        match self {
            Self::Easy => 1,
            Self::Medium => 2,
            Self::Hard => 3,
            Self::Expert => 5,
        }
    }
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.label())
    }
}

impl fmt::Display for Difficulty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.label())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub id: String,
    pub title: String,
    pub category: Category,
    pub difficulty: Difficulty,
    /// Topics, shown before play. They must not give the cause away.
    pub tags: Vec<String>,
    pub ticket: Ticket,
    pub impact: Impact,
    pub client: Client,
    pub evidence: Vec<Evidence>,
    /// Ordered from a nudge to nearly the answer.
    pub hints: Vec<String>,
    pub truth: Truth,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ticket {
    pub from: String,
    pub body: String,
}

/// What the outage is doing to people while the player thinks.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Impact {
    pub summary: String,
    pub sla_minutes: u32,
    pub metrics: Vec<Metric>,
    pub beats: Vec<Beat>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metric {
    pub label: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub suffix: String,
    pub start: f64,
    pub per_minute: f64,
    /// Where the number stops moving, such as 100 for a percentage.
    pub limit: Option<f64>,
}

impl Metric {
    pub fn at(&self, seconds: u64) -> f64 {
        let value = self.start + self.per_minute * seconds as f64 / 60.0;
        match self.limit {
            Some(limit) if self.per_minute >= 0.0 => value.min(limit),
            Some(limit) => value.max(limit),
            None => value,
        }
    }

    pub fn show(&self, seconds: u64) -> String {
        let value = self.at(seconds).round() as i64;
        let digits = value.unsigned_abs().to_string();
        let mut grouped = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                grouped.push(',');
            }
            grouped.push(c);
        }
        let sign = if value < 0 { "-" } else { "" };
        format!("{sign}{}{grouped}{}", self.prefix, self.suffix)
    }
}

/// Somebody interrupting the player at a given minute.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Beat {
    pub minute: u32,
    pub from: String,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Client {
    pub persona: String,
    pub environment: String,
    /// Facts the client reveals when asked about them.
    pub knows: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Key,
    Supporting,
    RedHerring,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub id: String,
    pub title: String,
    pub command: String,
    /// Plain-language ways a player might ask for this.
    pub asks: Vec<String>,
    pub output: String,
    pub role: Role,
    /// What it meant. Shown only in the debrief.
    pub note: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Truth {
    pub root_cause: String,
    pub chain: Vec<String>,
    pub fixes: Vec<String>,
    pub bad_fixes: Vec<BadFix>,
    pub lesson: String,
    /// Phrases that would give the answer away if shown before the debrief.
    pub spoilers: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BadFix {
    pub fix: String,
    pub why: String,
}

impl Case {
    pub fn evidence(&self, id: &str) -> Option<&Evidence> {
        self.evidence.iter().find(|e| e.id == id)
    }

    pub fn parse(text: &str) -> Result<Self> {
        let case: Case = toml::from_str(text)?;
        let problems = case.problems();
        if !problems.is_empty() {
            bail!("{}", problems.join("; "));
        }
        Ok(case)
    }

    /// Everything that makes this case unfair, broken or spoiled.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut need = |ok: bool, message: String| {
            if !ok {
                out.push(message);
            }
        };
        let slug = |s: &str| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        };
        need(slug(&self.id), format!("id `{}` is not a slug", self.id));
        need(self.tags.len() >= 2, "needs at least 2 tags".into());
        for tag in &self.tags {
            need(slug(tag), format!("tag `{tag}` is not a slug"));
        }

        let mut ids = HashSet::new();
        for e in &self.evidence {
            need(slug(&e.id), format!("evidence id `{}` is not a slug", e.id));
            need(ids.insert(&e.id), format!("duplicate evidence `{}`", e.id));
            need(
                !e.asks.is_empty(),
                format!("evidence `{}` has no asks", e.id),
            );
            for (name, text) in [
                ("title", &e.title),
                ("command", &e.command),
                ("output", &e.output),
                ("note", &e.note),
            ] {
                need(
                    !text.trim().is_empty(),
                    format!("evidence `{}` has an empty {name}", e.id),
                );
            }
        }
        let count = |role| self.evidence.iter().filter(|e| e.role == role).count();
        need(self.evidence.len() >= 6, "needs at least 6 evidence".into());
        need(
            count(Role::Key) >= 2,
            "needs at least 2 key evidence".into(),
        );
        need(count(Role::RedHerring) >= 1, "needs a red herring".into());
        need(self.hints.len() >= 3, "needs at least 3 hints".into());
        need(
            self.client.knows.len() >= 3,
            "client knows too little".into(),
        );
        need(
            self.truth.chain.len() >= 2,
            "causal chain is too short".into(),
        );
        need(!self.truth.fixes.is_empty(), "needs an accepted fix".into());
        need(!self.truth.bad_fixes.is_empty(), "needs a bad fix".into());
        need(
            !self.truth.spoilers.is_empty(),
            "needs spoiler phrases".into(),
        );
        need(
            self.impact.sla_minutes >= 5,
            "SLA is under 5 minutes".into(),
        );
        need(
            self.impact.metrics.len() >= 2,
            "needs 2 impact metrics".into(),
        );
        need(self.impact.beats.len() >= 2, "needs 2 impact beats".into());
        need(
            self.impact.beats.is_sorted_by_key(|b| b.minute),
            "impact beats are out of order".into(),
        );

        // Everything the player or the client model can see up front.
        let mut public = vec![
            ("title", self.title.as_str()),
            ("ticket", &self.ticket.body),
            ("persona", &self.client.persona),
            ("environment", &self.client.environment),
            ("impact", &self.impact.summary),
        ];
        public.extend(self.tags.iter().map(|t| ("tags", t.as_str())));
        public.extend(
            self.client
                .knows
                .iter()
                .map(|k| ("client.knows", k.as_str())),
        );
        public.extend(
            self.impact
                .metrics
                .iter()
                .map(|m| ("metrics", m.label.as_str())),
        );
        public.extend(self.impact.beats.iter().map(|b| ("beats", b.text.as_str())));
        public.extend(
            self.evidence
                .iter()
                .map(|e| ("evidence title", e.title.as_str())),
        );
        for spoiler in &self.truth.spoilers {
            let needle = spoiler.to_lowercase();
            need(!needle.trim().is_empty(), "empty spoiler phrase".into());
            for (place, text) in &public {
                need(
                    needle.trim().is_empty() || !text.to_lowercase().contains(&needle),
                    format!("{place} gives away `{spoiler}`"),
                );
            }
        }
        out
    }
}

/// Load every case under `dir`, reporting all broken files at once.
pub fn load_all(dir: &Path) -> Result<Vec<Case>> {
    let mut files = Vec::new();
    collect(dir, &mut files).with_context(|| format!("cannot read cases in {}", dir.display()))?;
    files.sort();
    let (mut cases, mut errors, mut ids) = (Vec::new(), Vec::new(), HashSet::new());
    for path in files {
        let loaded = fs::read_to_string(&path)
            .map_err(Into::into)
            .and_then(|text| Case::parse(&text));
        match loaded {
            Ok(case) => {
                if path.file_stem().and_then(|s| s.to_str()) != Some(&case.id) {
                    errors.push(format!("{}: file name must match id", path.display()));
                }
                if !ids.insert(case.id.clone()) {
                    errors.push(format!("{}: duplicate id", path.display()));
                }
                cases.push(case);
            }
            Err(e) => errors.push(format!("{}: {e:#}", path.display())),
        }
    }
    if !errors.is_empty() {
        bail!(
            "{} broken case file(s):\n{}",
            errors.len(),
            errors.join("\n")
        );
    }
    if cases.is_empty() {
        bail!("no cases found in {}", dir.display());
    }
    cases.sort_by(|a, b| (a.difficulty, &a.title).cmp(&(b.difficulty, &b.title)));
    Ok(cases)
}

fn collect(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "toml") {
            out.push(path);
        }
    }
    Ok(())
}

/// Which cases to offer. Tags match if a case has any of them.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub text: String,
    pub category: Option<Category>,
    pub difficulty: Option<Difficulty>,
    pub tags: std::collections::BTreeSet<String>,
}

impl Filter {
    pub fn matches(&self, case: &Case) -> bool {
        self.category.is_none_or(|c| c == case.category)
            && self.difficulty.is_none_or(|d| d == case.difficulty)
            && (self.tags.is_empty() || case.tags.iter().any(|t| self.tags.contains(t)))
            && self.text.to_lowercase().split_whitespace().all(|word| {
                case.title.to_lowercase().contains(word)
                    || case.id.contains(word)
                    || case.category.label().contains(word)
                    || case.difficulty.label().contains(word)
                    || case.tags.iter().any(|t| t.contains(word))
            })
    }
}

/// Every tag with how many cases carry it, most common first.
pub fn tag_counts(cases: &[Case]) -> Vec<(String, usize)> {
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    for tag in cases.iter().flat_map(|c| &c.tags) {
        *counts.entry(tag).or_default() += 1;
    }
    let mut out: Vec<_> = counts.into_iter().map(|(t, n)| (t.to_owned(), n)).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}
