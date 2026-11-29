import Database from 'better-sqlite3';
import os from 'os';
import path from 'path';
import fs from 'fs';
import { redactHistoryText } from '../history/redaction.js';

export interface CommandRecord {
  id: number;
  command: string;
  output: string;
  exit_code: number;
  cwd: string;
  timestamp: number; // unix ms
  embedding?: Buffer; // Store float32 array as BLOB
}

export interface MemoryEntry {
  id: number;
  command: string;
  error_output: string;
  fix_command: string | null;
  category: string;
  cwd: string;
  timestamp: number;
  hit_count: number;
}

export interface ProactiveSuggestion {
  trigger: RegExp;
  successOnly?: boolean;
  suggest: string;
  description: string;
}

const DB_PATH = path.join(os.homedir(), '.lens', 'history.db');

// Threshold for auto-cleaning old records
const MAX_RECORDS = 10_000;

export class LensDB {
  private db: Database.Database;

  constructor(databasePath = DB_PATH) {
    const directory = path.dirname(databasePath);
    const databaseExisted = databasePath !== ':memory:' && fs.existsSync(databasePath);
    fs.mkdirSync(directory, { recursive: true, mode: 0o700 });
    this.db = new Database(databasePath);
    if (databasePath !== ':memory:' && !databaseExisted) fs.chmodSync(databasePath, 0o600);
    this.db.pragma('journal_mode = WAL');
    this.init();
  }

  private init() {
    this.db.exec(`
      CREATE TABLE IF NOT EXISTS commands (
        id        INTEGER PRIMARY KEY AUTOINCREMENT,
        command   TEXT    NOT NULL,
        output    TEXT    NOT NULL DEFAULT '',
        exit_code INTEGER NOT NULL DEFAULT 0,
        cwd       TEXT    NOT NULL DEFAULT '',
        timestamp INTEGER NOT NULL,
        embedding BLOB
      );
      CREATE INDEX IF NOT EXISTS idx_commands_timestamp ON commands(timestamp DESC);
      CREATE INDEX IF NOT EXISTS idx_commands_command ON commands(command);

      CREATE TABLE IF NOT EXISTS memory_entries (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        command     TEXT    NOT NULL,
        error_output TEXT   NOT NULL DEFAULT '',
        fix_command TEXT,
        category    TEXT   NOT NULL DEFAULT 'ERROR',
        cwd         TEXT   NOT NULL DEFAULT '',
        timestamp   INTEGER NOT NULL,
        hit_count   INTEGER NOT NULL DEFAULT 1
      );
      CREATE INDEX IF NOT EXISTS idx_memory_command ON memory_entries(command);
      CREATE INDEX IF NOT EXISTS idx_memory_category ON memory_entries(category);
    `);

    // FTS5 full-text search index
    this.db.exec(`
      CREATE VIRTUAL TABLE IF NOT EXISTS commands_fts USING fts5(
        command, output,
        content='commands',
        content_rowid='id',
        tokenize='unicode61'
      );
    `);

    // Migration: Add embedding column if it doesn't exist
    const cols = this.db.prepare("PRAGMA table_info(commands)").all() as { name: string }[];
    if (!cols.some(c => c.name === 'embedding')) {
      this.db.exec("ALTER TABLE commands ADD COLUMN embedding BLOB");
    }
  }

  append(record: Omit<CommandRecord, 'id'>) {
    const command = redactHistoryText(record.command, true);
    if (command === '[REDACTED]') return;
    const output = redactHistoryText(record.output);
    this.db
      .prepare('INSERT INTO commands (command, output, exit_code, cwd, timestamp, embedding) VALUES (?, ?, ?, ?, ?, ?)')
      .run(command, output, record.exit_code, record.cwd, record.timestamp, record.embedding);

    // Sync FTS index
    this.db
      .prepare('INSERT INTO commands_fts (rowid, command, output) VALUES (last_insert_rowid(), ?, ?)')
      .run(command, output);

    // Auto-clean old records when above threshold
    this.cleanup();
  }

  /** Remove old records to keep DB small */
  private cleanup() {
    const count = this.db.prepare('SELECT COUNT(*) as cnt FROM commands').get() as { cnt: number };
    if (count.cnt > MAX_RECORDS) {
      const cutoff = count.cnt - MAX_RECORDS + 1000;
      const ids = this.db.prepare('SELECT id FROM commands ORDER BY timestamp ASC LIMIT ?').all(cutoff) as { id: number }[];
      if (ids.length > 0) {
        const idList = ids.map(r => r.id);
        this.db.prepare(`DELETE FROM commands WHERE id IN (${idList.join(',')})`).run();
        this.db.prepare(`DELETE FROM commands_fts WHERE rowid IN (${idList.join(',')})`).run();
      }
    }
  }

  withEmbeddings(limit = 1000): CommandRecord[] {
    return this.db
      .prepare('SELECT * FROM commands WHERE embedding IS NOT NULL ORDER BY timestamp DESC LIMIT ?')
      .all(limit) as CommandRecord[];
  }

  /** Recent N records, newest first */
  recent(n = 200): CommandRecord[] {
    return this.db
      .prepare('SELECT * FROM commands ORDER BY timestamp DESC LIMIT ?')
      .all(n) as CommandRecord[];
  }

  clearHistory(): void {
    this.db.transaction(() => {
      this.db.prepare('DELETE FROM commands_fts').run();
      this.db.prepare('DELETE FROM commands').run();
      this.db.prepare('DELETE FROM memory_entries').run();
    })();
  }

  /** LIKE-based search (fallback for simple queries) */
  search(query: string, limit = 50): CommandRecord[] {
    return this.db
      .prepare('SELECT * FROM commands WHERE command LIKE ? ORDER BY timestamp DESC LIMIT ?')
      .all(`%${query}%`, limit) as CommandRecord[];
  }

  /** FTS5 full-text search — fast, ranked by relevance */
  searchFts(query: string, limit = 50): CommandRecord[] {
    // Sanitize FTS5 query syntax
    const sanitized = query.replace(/[^\w\s-]/g, ' ').trim();
    if (!sanitized) return this.recent(limit);

    try {
      return this.db
        .prepare(`
          SELECT c.* FROM commands_fts f
          JOIN commands c ON c.id = f.rowid
          WHERE commands_fts MATCH ?
          ORDER BY rank
          LIMIT ?
        `)
        .all(sanitized, limit) as CommandRecord[];
    } catch {
      // Fallback to LIKE if FTS5 query fails
      return this.search(query, limit);
    }
  }

  /** Load all commands for fuzzy matching (capped to keep memory sane) */
  allCommands(limit = 5000): Pick<CommandRecord, 'id' | 'command' | 'exit_code' | 'timestamp'>[] {
    return this.db
      .prepare('SELECT id, command, exit_code, timestamp FROM commands ORDER BY timestamp DESC LIMIT ?')
      .all(limit) as Pick<CommandRecord, 'id' | 'command' | 'exit_code' | 'timestamp'>[];
  }

  /** Get full record by ID for preview */
  byId(id: number): CommandRecord | null {
    const row = this.db.prepare('SELECT * FROM commands WHERE id = ?').get(id) as CommandRecord | undefined;
    return row ?? null;
  }

  lastOutput(command: string): string | null {
    const row = this.db
      .prepare('SELECT output FROM commands WHERE command = ? ORDER BY timestamp DESC LIMIT 1')
      .get(command) as { output: string } | undefined;
    return row?.output ?? null;
  }

  // ────────────────────────────────────────────────────────────────────────────
  // MEMORY ENTRIES
  // ────────────────────────────────────────────────────────────────────────────

  /** Save a failed command + error to memory for future reference */
  saveMemory(entry: { command: string; error_output: string; fix_command?: string; category?: string; cwd: string }) {
    const command = redactHistoryText(entry.command, true);
    if (command === '[REDACTED]') return;
    this.db
      .prepare(`
        INSERT INTO memory_entries (command, error_output, fix_command, category, cwd, timestamp)
        VALUES (?, ?, ?, ?, ?, ?)
      `)
      .run(
        command,
        redactHistoryText(entry.error_output.slice(0, 2000)),
        entry.fix_command ? redactHistoryText(entry.fix_command, true) : null,
        entry.category ?? 'ERROR',
        entry.cwd,
        Date.now(),
      );
  }

  /** Find a memory match for a failed command by comparing command base + error overlap */
  findMemoryMatch(command: string, errorOutput: string): MemoryEntry | null {
    const base = command.split(/\s+/).slice(0, 2).join(' '); // first 2 tokens
    if (!base) return null;

    const candidates = this.db
      .prepare('SELECT * FROM memory_entries WHERE command LIKE ? ORDER BY hit_count DESC, timestamp DESC LIMIT 5')
      .all(`${base}%`) as MemoryEntry[];

    if (candidates.length === 0) return null;

    // Score each candidate by error text overlap
    const errorKeywords = errorOutput.toLowerCase().split(/\s+/).filter(w => w.length > 3);
    if (errorKeywords.length < 3) return candidates[0]; // not enough context, return most frequent

    let best: MemoryEntry | null = null;
    let bestScore = 0;

    for (const candidate of candidates) {
      const candidateLower = candidate.error_output.toLowerCase();
      let matches = 0;
      for (const kw of errorKeywords) {
        if (candidateLower.includes(kw)) matches++;
      }
      const score = matches / errorKeywords.length;
      if (score > bestScore) {
        bestScore = score;
        best = candidate;
      }
    }

    return bestScore > 0.15 ? best : null;
  }

  /** Increment hit count for a memory entry */
  bumpMemoryHit(id: number) {
    this.db.prepare('UPDATE memory_entries SET hit_count = hit_count + 1 WHERE id = ?').run(id);
  }

  close(): void {
    this.db.close();
  }
}

export const lensDB = new LensDB();

// ───────────────────────────────────────────────────────────────────────────────
// PROACTIVE SUGGESTIONS ENGINE
// ───────────────────────────────────────────────────────────────────────────────

export const PROACTIVE_SUGGESTIONS: ProactiveSuggestion[] = [
  { trigger: /^git\s+add\b/,                suggest: 'git commit',           description: 'Stage files → commit them' },
  { trigger: /^git\s+commit\b/,             suggest: 'git push',             description: 'Commit → push to remote' },
  { trigger: /^git\s+checkout\s+-b\b/,      suggest: 'git push -u origin',  description: 'New branch → push and set upstream' },
  { trigger: /^npm\s+test\b/,               successOnly: true, suggest: 'npm run build', description: 'Tests passed → build' },
  { trigger: /^npm\s+run\s+build\b/,        successOnly: true, suggest: 'npm run deploy', description: 'Build succeeded → deploy' },
  { trigger: /^docker\s+build\b/,           successOnly: true, suggest: 'docker push',    description: 'Image built → push to registry' },
  { trigger: /^pip\s+install\b/,            suggest: 'pip freeze > requirements.txt', description: 'Installed packages → freeze deps' },
  { trigger: /^go\s+mod\s+tidy\b/,          suggest: 'go test ./...',       description: 'Tidied modules → run tests' },
  { trigger: /^cargo\s+check\b/,            successOnly: true, suggest: 'cargo test',      description: 'Check passed → run tests' },
  { trigger: /^make\b/,                     successOnly: true, suggest: 'make test',        description: 'Build made → test it' },
  { trigger: /^ssh\b/,                      suggest: 'exit',                description: 'Connected via SSH → remember to exit' },
  { trigger: /^kubectl\s+apply\b/,          successOnly: true, suggest: 'kubectl rollout status', description: 'Applied config → check rollout' },
  { trigger: /^terraform\s+apply\b/,        successOnly: true, suggest: 'terraform output',   description: 'Applied infra → check outputs' },
  { trigger: /^docker-compose\s+up\b/,      suggest: 'docker-compose logs', description: 'Compose up → check logs' },
  { trigger: /^npx\s+create-next-app\b/,    suggest: 'npm run dev',         description: 'Scaffolded app → start dev server' },
  { trigger: /^cd\s+/,                      suggest: 'ls',                  description: 'Changed dir → list contents' },
  { trigger: /^mkdir\b/,                    suggest: 'cd',                  description: 'Created dir → enter it' },
];

/** Get a proactive suggestion for a successful command */
export function getProactiveSuggestion(command: string, exitCode: number): ProactiveSuggestion | null {
  for (const rule of PROACTIVE_SUGGESTIONS) {
    if (rule.trigger.test(command)) {
      if (rule.successOnly && exitCode !== 0) continue;
      return rule;
    }
  }
  return null;
}
