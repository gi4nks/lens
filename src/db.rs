use crate::safety::redact_secrets;
use rusqlite::{params, types::Value as SqlValue, Connection, Result};
use std::collections::HashMap;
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

#[derive(Debug, Default)]
pub struct HistoryFilter {
    pub query: Option<String>,
    pub failed_only: bool,
    pub cwd: Option<String>,
    pub since_secs: Option<i64>,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HistoryStats {
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub success_rate: f64,
    pub top_commands: Vec<(String, usize)>,
    pub alias_suggestions: Vec<(String, usize)>,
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
             PRAGMA busy_timeout = 3000;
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
    ) -> Result<i64> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        self.conn.execute(
            "INSERT INTO history (command, cwd, exit_code, duration_ms, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                redact_secrets(command),
                redact_secrets(cwd),
                exit_code,
                duration_ms,
                now
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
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

    pub fn prune(&self, max_rows: usize) -> Result<usize> {
        if max_rows == 0 {
            return Ok(0);
        }
        let deleted = self.conn.execute(
            "DELETE FROM history WHERE id NOT IN (SELECT id FROM history ORDER BY id DESC LIMIT ?1)",
            params![max_rows as i64],
        )?;
        Ok(deleted)
    }

    pub fn get_by_id(&self, id: i64) -> Result<Option<HistoryEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, command, cwd, exit_code, duration_ms, created_at
             FROM history WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map(params![id], map_row)?;
        match rows.next() {
            Some(row) => Ok(Some(row?)),
            None => Ok(None),
        }
    }

    pub fn query_history(&self, filter: &HistoryFilter) -> Result<Vec<HistoryEntry>> {
        let limit = if filter.limit == 0 { 20 } else { filter.limit };
        let mut sql = String::from(
            "SELECT h.id, h.command, h.cwd, h.exit_code, h.duration_ms, h.created_at FROM history h",
        );
        let mut conds: Vec<String> = Vec::new();
        let mut bind_vals: Vec<SqlValue> = Vec::new();

        if let Some(q) = filter
            .query
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let fts_query = q
                .split_whitespace()
                .map(|t| format!("\"{}\"*", t.replace('"', "")))
                .collect::<Vec<_>>()
                .join(" ");
            if !fts_query.is_empty() {
                sql.push_str(" JOIN history_fts f ON h.id = f.rowid");
                conds.push(format!("history_fts MATCH ?{}", bind_vals.len() + 1));
                bind_vals.push(SqlValue::Text(fts_query));
            }
        }
        if filter.failed_only {
            conds.push("h.exit_code != 0".to_string());
        }
        if let Some(ref cwd) = filter.cwd {
            conds.push(format!("h.cwd = ?{}", bind_vals.len() + 1));
            bind_vals.push(SqlValue::Text(cwd.clone()));
        }
        if let Some(since_secs) = filter.since_secs {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            conds.push(format!("h.created_at >= ?{}", bind_vals.len() + 1));
            bind_vals.push(SqlValue::Integer(now.saturating_sub(since_secs)));
        }

        if !conds.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conds.join(" AND "));
        }
        sql.push_str(&format!(
            " ORDER BY h.id DESC LIMIT ?{}",
            bind_vals.len() + 1
        ));
        bind_vals.push(SqlValue::Integer(limit as i64));

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(bind_vals), map_row)?;
        rows.collect()
    }

    pub fn stats(&self) -> Result<HistoryStats> {
        let mut stmt = self
            .conn
            .prepare("SELECT command, exit_code FROM history")?;
        let mut rows = stmt.query([])?;
        let mut total = 0usize;
        let mut succeeded = 0usize;
        let mut failed = 0usize;
        let mut counts: HashMap<String, usize> = HashMap::new();

        while let Some(row) = rows.next()? {
            let cmd: String = row.get(0)?;
            let code: i32 = row.get(1)?;
            total += 1;
            if code == 0 {
                succeeded += 1;
            } else {
                failed += 1;
            }
            *counts.entry(cmd).or_insert(0) += 1;
        }

        let success_rate = if total > 0 {
            (succeeded as f64 / total as f64) * 100.0
        } else {
            0.0
        };

        let mut sorted: Vec<(String, usize)> = counts.into_iter().collect();
        sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        let top_commands = sorted.iter().take(5).cloned().collect();
        let alias_suggestions = sorted
            .into_iter()
            .filter(|(cmd, cnt)| cmd.len() >= 12 && *cnt >= 3)
            .take(5)
            .collect();

        Ok(HistoryStats {
            total,
            succeeded,
            failed,
            success_rate,
            top_commands,
            alias_suggestions,
        })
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
        db.record_command("cargo test --release", "/tmp/repo", 101, 450)
            .unwrap();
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

    #[test]
    fn filters_prunes_fetches_by_id_and_computes_stats() {
        let tmp = tempdir().unwrap();
        let db = LensDb::open(&tmp.path().join("lens.db")).unwrap();

        for _ in 0..3 {
            db.record_command("cargo test --workspace", "/repo/a", 0, 100)
                .unwrap();
        }
        db.record_command("git push origin main", "/repo/b", 1, 250)
            .unwrap();
        db.record_command("ls -la", "/repo/a", 0, 5).unwrap();

        let filtered = db
            .query_history(&HistoryFilter {
                failed_only: true,
                cwd: Some("/repo/b".into()),
                limit: 10,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].command, "git push origin main");

        let by_id = db.get_by_id(filtered[0].id).unwrap().unwrap();
        assert_eq!(by_id.command, "git push origin main");

        let stats = db.stats().unwrap();
        assert_eq!(stats.total, 5);
        assert_eq!(stats.succeeded, 4);
        assert_eq!(stats.failed, 1);
        assert_eq!(stats.alias_suggestions[0].0, "cargo test --workspace");

        let pruned = db.prune(3).unwrap();
        assert_eq!(pruned, 2);
        assert_eq!(db.recent(10).unwrap().len(), 3);
    }

    #[test]
    fn redacts_secrets_in_command_and_cwd_at_record_boundary() {
        let cases = [
            (
                "sk-ant-api03-SuperSecretKeyValue1234567890",
                "SuperSecretKeyValue",
                "/work/api_key=sk-ant-api03-SuperSecretKeyValue1234567890",
                "curl -H 'X-Api-Key: sk-ant-api03-SuperSecretKeyValue1234567890' https://example.com/",
            ),
            (
                "Bearer eyJhbGciOiJIUzI1NiJ9.payload.signature",
                "eyJhbGciOiJIUzI1NiJ9",
                "/work/auth/Bearer eyJhbGciOiJIUzI1NiJ9.payload.signature",
                "curl -H 'Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.payload.signature' https://example.com/",
            ),
            (
                "s3cr3t-password-value",
                "s3cr3t",
                "/work/password=s3cr3t-password-value",
                "curl -d 'password=s3cr3t-password-value' https://example.com/",
            ),
        ];

        for (secret, fts_term, cwd, command) in cases {
            let tmp = tempdir().unwrap();
            let db = LensDb::open(&tmp.path().join("lens.db")).unwrap();
            let id = db.record_command(command, cwd, 0, 42).unwrap();

            let stored = db.get_by_id(id).unwrap().unwrap();
            assert!(!stored.command.contains(secret));
            assert!(!stored.cwd.contains(secret));
            assert!(stored.command.contains("[REDACTED]"));
            assert!(stored.cwd.contains("[REDACTED]"));

            assert!(db.search(fts_term, 10).unwrap().is_empty());
            let hits = db.search("curl", 10).unwrap();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].id, id);
            assert!(!hits[0].command.contains(secret));
            assert!(!hits[0].cwd.contains(secret));

            let filtered = db
                .query_history(&HistoryFilter {
                    query: Some("curl".into()),
                    limit: 10,
                    ..Default::default()
                })
                .unwrap();
            assert_eq!(filtered.len(), 1);
            assert!(!filtered[0].command.contains(secret));
            assert!(!filtered[0].cwd.contains(secret));
        }
    }
}
