//! Play history and unfinished sessions, in SQLite.

use std::{collections::HashMap, path::Path};

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};

use crate::game::{Score, Session, Status};

pub struct Store {
    db: Connection,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Record {
    pub solved: bool,
    pub plays: u32,
    pub best: u32,
    pub best_xp: u32,
    pub in_progress: bool,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let db =
            Connection::open(path).with_context(|| format!("cannot open {}", path.display()))?;
        Self::init(db)
    }

    fn init(db: Connection) -> Result<Self> {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS active (
                case_id TEXT PRIMARY KEY, session TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS plays (
                id INTEGER PRIMARY KEY, case_id TEXT NOT NULL, solved INTEGER NOT NULL,
                score INTEGER NOT NULL, xp INTEGER NOT NULL, session TEXT NOT NULL,
                finished_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
             CREATE INDEX IF NOT EXISTS plays_case ON plays(case_id);",
        )?;
        Ok(Self { db })
    }

    pub fn save(&self, session: &Session) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO active (case_id, session) VALUES (?1, ?2)",
            params![session.case_id, serde_json::to_string(session)?],
        )?;
        Ok(())
    }

    /// The unfinished session for a case. One saved by an incompatible older
    /// version is ignored rather than blocking the case.
    pub fn resume(&self, case_id: &str) -> Result<Option<Session>> {
        let json: Option<String> = self
            .db
            .query_row(
                "SELECT session FROM active WHERE case_id = ?1",
                [case_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(json.and_then(|j| serde_json::from_str(&j).ok()))
    }

    pub fn finish(&mut self, session: &Session, score: Score) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO plays (case_id, solved, score, xp, session) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                session.case_id,
                session.status == Status::Solved,
                score.total,
                score.xp,
                serde_json::to_string(session)?
            ],
        )?;
        tx.execute("DELETE FROM active WHERE case_id = ?1", [&session.case_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn records(&self) -> Result<HashMap<String, Record>> {
        let mut out = HashMap::<String, Record>::new();
        let mut plays = self.db.prepare(
            "SELECT case_id, MAX(solved), COUNT(*), MAX(score), MAX(xp) FROM plays GROUP BY case_id",
        )?;
        let rows = plays.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Record {
                    solved: r.get(1)?,
                    plays: r.get(2)?,
                    best: r.get(3)?,
                    best_xp: r.get(4)?,
                    in_progress: false,
                },
            ))
        })?;
        for row in rows {
            let (id, record) = row?;
            out.insert(id, record);
        }
        let mut active = self.db.prepare("SELECT case_id FROM active")?;
        for id in active.query_map([], |r| r.get::<_, String>(0))? {
            out.entry(id?).or_default().in_progress = true;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_resume_and_then_become_history() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("cases");
        let case = crate::case::load_all(&dir).unwrap().remove(0);
        let mut store = Store::init(Connection::open_in_memory().unwrap()).unwrap();
        let mut s = Session::new(&case, false);
        s.hint(&case);
        store.save(&s).unwrap();
        assert_eq!(store.resume(&case.id).unwrap().unwrap().hints_used, 1);
        assert!(store.records().unwrap()[&case.id].in_progress);

        s.status = Status::Solved;
        let score = s.score(&case);
        store.finish(&s, score).unwrap();
        assert!(store.resume(&case.id).unwrap().is_none());
        let record = &store.records().unwrap()[&case.id];
        assert!(record.solved && !record.in_progress);
        assert_eq!((record.plays, record.best), (1, score.total));
    }
}
