//! The rules: what a session remembers, how time passes and how it scores.

use serde::{Deserialize, Serialize};

use crate::{
    ai::{CauseGrade, FixGrade, Turn, Verdict},
    case::{Case, Role},
};

pub const MAX_ATTEMPTS: usize = 3;
const HINT_COST: u32 = 10;
const ATTEMPT_COST: u32 = 15;
const MISSED_KEY_COST: u32 = 5;
const BREACH_COST: u32 = 10;
const MAX_LATE_COST: u32 = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Entry {
    Player(String),
    Client(String),
    /// Output of the evidence with this id.
    Evidence(String),
    Pager {
        from: String,
        text: String,
    },
    Hint(String),
    Note(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Active,
    Solved,
    Failed,
    GaveUp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attempt {
    pub cause: String,
    pub fix: String,
    pub verdict: Verdict,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub case_id: String,
    pub entries: Vec<Entry>,
    pub revealed: Vec<String>,
    pub hints_used: usize,
    pub attempts: Vec<Attempt>,
    pub status: Status,
    /// Seconds on the clock. Time spent waiting for the model is not counted.
    pub elapsed: u64,
    beats_fired: usize,
    breached: bool,
    /// No interruptions and no time penalty, for learning at your own pace.
    pub calm: bool,
}

impl Session {
    pub fn new(case: &Case, calm: bool) -> Self {
        Self {
            case_id: case.id.clone(),
            entries: Vec::new(),
            revealed: Vec::new(),
            hints_used: 0,
            attempts: Vec::new(),
            status: Status::Active,
            elapsed: 0,
            beats_fired: 0,
            breached: false,
            calm,
        }
    }

    pub fn active(&self) -> bool {
        self.status == Status::Active
    }

    /// Advance the clock. Returns true when somebody interrupted.
    pub fn tick(&mut self, case: &Case, seconds: u64) -> bool {
        if !self.active() {
            return false;
        }
        self.elapsed += seconds;
        if self.calm {
            return false;
        }
        let before = self.entries.len();
        while let Some(beat) = case.impact.beats.get(self.beats_fired) {
            if self.elapsed < u64::from(beat.minute) * 60 {
                break;
            }
            self.beats_fired += 1;
            self.entries.push(Entry::Pager {
                from: beat.from.clone(),
                text: beat.text.clone(),
            });
        }
        if !self.breached && self.elapsed >= u64::from(case.impact.sla_minutes) * 60 {
            self.breached = true;
            self.entries.push(Entry::Pager {
                from: "PAGER".into(),
                text: format!(
                    "SLA BREACHED. {} minutes without a resolution. A post-incident review is now mandatory.",
                    case.impact.sla_minutes
                ),
            });
        }
        self.entries.len() > before
    }

    pub fn apply(&mut self, message: String, turn: Turn) {
        self.entries.push(Entry::Player(message));
        for id in turn.evidence {
            if !self.revealed.contains(&id) {
                self.revealed.push(id.clone());
            }
            self.entries.push(Entry::Evidence(id));
        }
        for what in turn.unavailable {
            self.entries.push(Entry::Note(format!(
                "Nothing on file for: {what}. Try being more specific, or look elsewhere."
            )));
        }
        if let Some(reply) = turn.reply {
            self.entries.push(Entry::Client(reply));
        }
    }

    /// Reveal the next hint, or `None` when there are no more.
    pub fn hint(&mut self, case: &Case) -> Option<()> {
        let hint = case.hints.get(self.hints_used)?;
        self.hints_used += 1;
        self.entries.push(Entry::Hint(hint.clone()));
        Some(())
    }

    pub fn submit(&mut self, cause: String, fix: String, verdict: Verdict) {
        let solved = verdict.root_cause == CauseGrade::Correct && verdict.fix == FixGrade::Good;
        let (c, f) = (verdict.root_cause, verdict.fix);
        self.attempts.push(Attempt {
            cause,
            fix,
            verdict,
        });
        if solved {
            self.status = Status::Solved;
            return;
        }
        if self.attempts.len() >= MAX_ATTEMPTS {
            self.status = Status::Failed;
            return;
        }
        // Grades only: the judge's feedback could give the answer away.
        let cause = match c {
            CauseGrade::Correct => "the root cause is right",
            CauseGrade::Partial => "you're close on the root cause, but it isn't the whole story",
            CauseGrade::Wrong => "that isn't the root cause",
        };
        let fix = match f {
            FixGrade::Good => "the fix would hold",
            FixGrade::Partial => "the fix would only relieve the symptom",
            FixGrade::Harmful => "the fix could make things worse",
            FixGrade::Wrong => "the fix wouldn't resolve it",
        };
        let left = MAX_ATTEMPTS - self.attempts.len();
        self.entries.push(Entry::Note(format!(
            "Submission reviewed: {cause}, and {fix}. {left} attempt{} left.",
            if left == 1 { "" } else { "s" }
        )));
    }

    pub fn give_up(&mut self) {
        self.status = Status::GaveUp;
    }

    pub fn score(&self, case: &Case) -> Score {
        let missed = case
            .evidence
            .iter()
            .filter(|e| e.role == Role::Key && !self.revealed.contains(&e.id))
            .count() as u32;
        let sla = u64::from(case.impact.sla_minutes) * 60;
        let late = if self.calm || self.elapsed < sla {
            0
        } else {
            let minutes = u32::try_from((self.elapsed - sla) / 60).unwrap_or(u32::MAX);
            BREACH_COST.saturating_add(minutes).min(MAX_LATE_COST)
        };
        let hints = self.hints_used as u32 * HINT_COST;
        let attempts = (self.attempts.len() as u32).saturating_sub(1) * ATTEMPT_COST;
        let missed_key = missed * MISSED_KEY_COST;
        let total = if self.status == Status::Solved {
            100u32
                .saturating_sub(hints + attempts + missed_key + late)
                .max(10)
        } else {
            0
        };
        Score {
            total,
            hints,
            attempts,
            missed_key,
            late,
            xp: total * case.difficulty.weight(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Score {
    pub total: u32,
    pub hints: u32,
    pub attempts: u32,
    pub missed_key: u32,
    pub late: u32,
    pub xp: u32,
}

pub fn clock(seconds: u64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case() -> Case {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("cases");
        crate::case::load_all(&dir).unwrap().remove(0)
    }

    fn verdict(root_cause: CauseGrade, fix: FixGrade) -> Verdict {
        Verdict {
            root_cause,
            fix,
            feedback: "SECRET".into(),
        }
    }

    fn solve(case: &Case, s: &mut Session) -> Score {
        s.submit(
            "c".into(),
            "f".into(),
            verdict(CauseGrade::Correct, FixGrade::Good),
        );
        s.score(case)
    }

    #[test]
    fn perfect_run_scores_full_marks() {
        let case = case();
        let mut s = Session::new(&case, false);
        s.revealed = case.evidence.iter().map(|e| e.id.clone()).collect();
        assert_eq!(solve(&case, &mut s).total, 100);
        assert_eq!(s.status, Status::Solved);
    }

    #[test]
    fn hints_and_lateness_cost_points() {
        let case = case();
        let mut s = Session::new(&case, false);
        s.revealed = case.evidence.iter().map(|e| e.id.clone()).collect();
        s.hint(&case).unwrap();
        s.tick(&case, u64::from(case.impact.sla_minutes) * 60 + 120);
        let score = solve(&case, &mut s);
        assert_eq!((score.hints, score.late, score.total), (10, 12, 78));
    }

    #[test]
    fn interruptions_fire_once_and_never_in_calm_mode() {
        let case = case();
        let long = 60 * 60 * 5;
        let mut s = Session::new(&case, false);
        assert!(s.tick(&case, long));
        assert_eq!(s.entries.len(), case.impact.beats.len() + 1);
        assert!(!s.tick(&case, 60));
        let mut calm = Session::new(&case, true);
        assert!(!calm.tick(&case, long));
        assert!(calm.entries.is_empty());
        assert_eq!(calm.score(&case).late, 0);
    }

    #[test]
    fn wrong_answers_end_the_case_without_leaking_feedback_early() {
        let case = case();
        let mut s = Session::new(&case, false);
        for _ in 0..MAX_ATTEMPTS {
            assert!(s.active());
            s.submit(
                "x".into(),
                "y".into(),
                verdict(CauseGrade::Wrong, FixGrade::Harmful),
            );
        }
        assert_eq!(s.status, Status::Failed);
        assert_eq!(s.score(&case).total, 0);
        assert!(!format!("{:?}", s.entries).contains("SECRET"));
    }
}
