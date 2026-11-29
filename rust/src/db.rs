use rusqlite::{params, Connection, Result};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub id: i64,
    pub command: String,
    pub cwd: String,
    pub exit_code: i32,
    pub duration_ms: i64,
    pub created_at: i64,
}

pub struct LensDb {
    conn: Connection,
}

impl LensDb {
    pub fn open(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let conn = Connection::open(db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS history (
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               command TEXT NOT NULL,
               cwd TEXT NOT NULL,
               exit_code INTEGER NOT NULL,
               duration_ms INTEGER NOT NULL,
               created_at INTEGER NOT NULL
             );
             CREATE VIRTUAL TABLE IF NOT EXISTS history_fts USING fts5(
               command,
               cwd,
               content='history',
               content_rowid='id'
             );
             CREATE TRIGGER IF NOT EXISTS history_ai AFTER INSERT ON history BEGIN
               INSERT INTO history_fts(rowid, command, cwd) VALUES (new.id, new.command, new.cwd);
             END;
             CREATE TRIGGER IF NOT EXISTS history_ad AFTER DELETE ON history BEGIN
               INSERT INTO history_fts(history_fts, rowid, command, cwd) VALUES('delete', old.id, old.command, old.cwd);
             END;",
        )?;
        Ok(Self { conn })
    }

    pub fn record_command(
        &self,
        command: &str,
        cwd: &str,
        exit_code: i32,
        duration_ms: i64,
    ) -> Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        self.conn.execute(
            "INSERT INTO history (command, cwd, exit_code, duration_ms, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![command, cwd, exit_code, duration_ms, now],
        )?;
        Ok(())
    }

    pub fn recent(&self, limit: usize) -> Result<Vec<HistoryEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, command, cwd, exit_code, duration_ms, created_at
             FROM history ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], map_row)?;
        rows.collect()
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<HistoryEntry>> {
        let fts_query = query
            .split_whitespace()
            .map(|t| format!("\"{}\"*", t.replace('"', "")))
            .collect::<Vec<_>>()
            .join(" ");
        if fts_query.is_empty() {
            return self.recent(limit);
        }
        let mut stmt = self.conn.prepare(
            "SELECT h.id, h.command, h.cwd, h.exit_code, h.duration_ms, h.created_at
             FROM history_fts f
             JOIN history h ON h.id = f.rowid
             WHERE history_fts MATCH ?1
             ORDER BY h.id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![fts_query, limit as i64], map_row)?;
        rows.collect()
    }

    pub fn last_failed(&self) -> Result<Option<HistoryEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, command, cwd, exit_code, duration_ms, created_at
             FROM history WHERE exit_code != 0 ORDER BY id DESC LIMIT 1",
        )?;
        let mut rows = stmt.query_map([], map_row)?;
        match rows.next() {
            Some(row) => Ok(Some(row?)),
            None => Ok(None),
        }
    }

    pub fn clear(&self) -> Result<usize> {
        let deleted = self.conn.execute("DELETE FROM history", [])?;
        Ok(deleted)
    }
}

fn map_row(row: &rusqlite::Row<'_>) -> Result<HistoryEntry> {
    Ok(HistoryEntry {
        id: row.get(0)?,
        command: row.get(1)?,
        cwd: row.get(2)?,
        exit_code: row.get(3)?,
        duration_ms: row.get(4)?,
        created_at: row.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn records_searches_and_clears_fts5_history() {
        let tmp = tempdir().unwrap();
        let db = LensDb::open(&tmp.path().join("lens.db")).unwrap();

        db.record_command("git status", "/tmp/repo", 0, 12).unwrap();
        db.record_command("cargo test --release", "/tmp/repo", 101, 450).unwrap();
        db.record_command("ls -la", "/tmp", 0, 4).unwrap();

        let recent = db.recent(10).unwrap();
        assert_eq!(recent.len(), 3);
        assert_eq!(recent[0].command, "ls -la");

        let hits = db.search("cargo", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].exit_code, 101);

        let failed = db.last_failed().unwrap().unwrap();
        assert_eq!(failed.command, "cargo test --release");

        let cleared = db.clear().unwrap();
        assert_eq!(cleared, 3);
        assert!(db.recent(10).unwrap().is_empty());
    }
}
