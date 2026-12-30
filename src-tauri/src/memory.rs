//! SQLite FTS5 跨项目去噪长期记忆模块。
//!
//! 仅索引各项目 `.agent/DECISIONS.md` 与 `.agent/HANDOFF.md`，严格跳过 `.agent/runs/` 原始日志。
//! 内置中英文混合分词预处理（CJK 单字切分 + ASCII 词项保留），原生支持精准中文检索。

use crate::models::MemoryMatch;
use crate::workspace::parse_decisions;
use chrono::Local;
use regex::Regex;
use rusqlite::{params, Connection};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct MemoryStore {
    db_path: PathBuf,
    write_lock: Arc<Mutex<()>>,
}

pub fn tokenize_for_fts(text: &str) -> String {
    let re = Regex::new(r"[\u{3400}-\u{9FFF}\u{F900}-\u{FAFF}]|[A-Za-z0-9_]+")
        .expect("valid fts regex");
    let lower = text.to_lowercase();
    re.find_iter(&lower)
        .map(|m| m.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

fn build_fts_queries(raw_query: &str) -> Vec<String> {
    let re = Regex::new(r"[\u{3400}-\u{9FFF}\u{F900}-\u{FAFF}]|[A-Za-z0-9_]+")
        .expect("valid fts regex");
    let lower = raw_query.to_lowercase();
    let mut unique = Vec::new();
    let mut seen = HashSet::new();
    for m in re.find_iter(&lower) {
        let tok = m.as_str();
        if seen.insert(tok.to_string()) {
            unique.push(format!("\"{tok}\""));
        }
        if unique.len() >= 24 {
            break;
        }
    }
    if unique.is_empty() {
        return Vec::new();
    }
    let mut queries = vec![unique.join(" AND ")];
    if unique.len() > 1 {
        queries.push(unique.join(" OR "));
    }
    queries
}

impl MemoryStore {
    pub fn new(db_path: PathBuf) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建记忆库目录失败：{e}"))?;
        }
        let store = Self {
            db_path,
            write_lock: Arc::new(Mutex::new(())),
        };
        store.init_schema()?;
        Ok(store)
    }

    fn connect(&self) -> Result<Connection, String> {
        let conn = Connection::open(&self.db_path)
            .map_err(|e| format!("打开 SQLite 记忆库失败：{e}"))?;
        let _ = conn.busy_timeout(Duration::from_millis(5000));
        Ok(conn)
    }

    fn init_schema(&self) -> Result<(), String> {
        let _g = self.write_lock.lock().expect("memory write_lock poisoned");
        let conn = self.connect()?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS documents (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                project_name TEXT NOT NULL,
                project_dir TEXT NOT NULL,
                doc_type TEXT NOT NULL,
                entry_id TEXT NOT NULL,
                title TEXT NOT NULL,
                body TEXT NOT NULL,
                source_path TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                UNIQUE(project_dir, doc_type, entry_id)
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS documents_fts USING fts5(
                title_idx,
                body_idx,
                tokenize='unicode61'
            );
            ",
        )
        .map_err(|e| format!("初始化 FTS5 表结构失败：{e}"))?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn upsert_entry(
        conn: &Connection,
        project_name: &str,
        project_dir: &str,
        doc_type: &str,
        entry_id: &str,
        title: &str,
        body: &str,
        source_path: &str,
    ) -> Result<(), String> {
        let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let title_idx = tokenize_for_fts(&format!("{project_name} {entry_id} {title}"));
        let body_idx = tokenize_for_fts(body);

        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM documents WHERE project_dir = ?1 AND doc_type = ?2 AND entry_id = ?3",
                params![project_dir, doc_type, entry_id],
                |row| row.get(0),
            )
            .ok();

        if let Some(doc_id) = existing {
            conn.execute(
                "UPDATE documents SET project_name=?1, title=?2, body=?3, source_path=?4, updated_at=?5 WHERE id=?6",
                params![project_name, title, body, source_path, now, doc_id],
            )
            .map_err(|e| e.to_string())?;
            conn.execute("DELETE FROM documents_fts WHERE rowid=?1", params![doc_id])
                .map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO documents_fts(rowid, title_idx, body_idx) VALUES (?1, ?2, ?3)",
                params![doc_id, title_idx, body_idx],
            )
            .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                "INSERT INTO documents(project_name, project_dir, doc_type, entry_id, title, body, source_path, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    project_name,
                    project_dir,
                    doc_type,
                    entry_id,
                    title,
                    body,
                    source_path,
                    now
                ],
            )
            .map_err(|e| e.to_string())?;
            let doc_id = conn.last_insert_rowid();
            conn.execute(
                "INSERT INTO documents_fts(rowid, title_idx, body_idx) VALUES (?1, ?2, ?3)",
                params![doc_id, title_idx, body_idx],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// 仅索引项目的 `.agent/DECISIONS.md` 与 `.agent/HANDOFF.md`（绝不读取 `.agent/runs/`）。
    pub fn index_project(&self, project_dir: &Path) -> Result<(usize, usize), String> {
        let _g = self.write_lock.lock().expect("memory write_lock poisoned");
        let conn = self.connect()?;

        let project_name = project_dir
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| project_dir.to_string_lossy().to_string());
        let proj_str = project_dir.to_string_lossy().to_string();

        let agent_dir = project_dir.join(".agent");
        let decisions_path = agent_dir.join("DECISIONS.md");
        let handoff_path = agent_dir.join("HANDOFF.md");

        let mut dec_count = 0usize;
        let mut handoff_count = 0usize;

        if decisions_path.is_file() {
            let text = fs::read_to_string(&decisions_path).unwrap_or_default();
            for entry in parse_decisions(&text) {
                Self::upsert_entry(
                    &conn,
                    &project_name,
                    &proj_str,
                    "decision",
                    &entry.id,
                    &format!("[{}] {}", entry.id, entry.title),
                    &entry.body,
                    &decisions_path.to_string_lossy(),
                )?;
                dec_count += 1;
            }
        }

        if handoff_path.is_file() {
            let text = fs::read_to_string(&handoff_path).unwrap_or_default();
            let run_re = Regex::new(r"(?i)-\s*\*\*Run ID\*\*\s*:\s*`?([^`\n]+)`?")
                .expect("valid run id regex");
            let sum_re = Regex::new(r"(?i)-\s*\*\*Summary\*\*\s*:\s*(.+)").expect("valid sum regex");
            let run_id = run_re
                .captures(&text)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().trim().to_string())
                .unwrap_or_else(|| "latest".into());

            if !run_id.eq_ignore_ascii_case("init") && !text.trim().is_empty() {
                let title = sum_re
                    .captures(&text)
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().trim().chars().take(120).collect::<String>())
                    .unwrap_or_else(|| format!("Handoff {run_id}"));
                Self::upsert_entry(
                    &conn,
                    &project_name,
                    &proj_str,
                    "handoff",
                    &run_id,
                    &title,
                    text.trim(),
                    &handoff_path.to_string_lossy(),
                )?;
                handoff_count += 1;
            }
        }

        Ok((dec_count, handoff_count))
    }

    pub fn recall(
        &self,
        query: &str,
        project_dir: Option<&str>,
        doc_type: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MemoryMatch>, String> {
        let queries = build_fts_queries(query);
        if queries.is_empty() {
            return Ok(Vec::new());
        }
        let max_items = limit.clamp(1, 50);
        let conn = self.connect()?;
        let mut collected = Vec::new();
        let mut seen_ids = HashSet::new();

        for expr in queries {
            if collected.len() >= max_items {
                break;
            }

            let mut sql = String::from(
                "SELECT d.id, d.project_name, d.project_dir, d.doc_type, d.entry_id,
                        d.title, d.body, d.source_path, d.updated_at, bm25(documents_fts) AS score
                 FROM documents_fts
                 JOIN documents d ON d.id = documents_fts.rowid
                 WHERE documents_fts MATCH ?1",
            );

            let mut bound: Vec<String> = vec![expr];
            if let Some(proj) = project_dir.filter(|s| !s.trim().is_empty()) {
                bound.push(proj.to_string());
                sql.push_str(&format!(" AND d.project_dir = ?{}", bound.len()));
            }
            if let Some(dt) = doc_type.filter(|s| matches!(*s, "decision" | "handoff")) {
                bound.push(dt.to_string());
                sql.push_str(&format!(" AND d.doc_type = ?{}", bound.len()));
            }
            sql.push_str(&format!(" ORDER BY score ASC LIMIT {max_items}"));

            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(bound.iter()), |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        MemoryMatch {
                            project_name: row.get(1)?,
                            project_dir: row.get(2)?,
                            doc_type: row.get(3)?,
                            entry_id: row.get(4)?,
                            title: row.get(5)?,
                            body: row.get(6)?,
                            source_path: row.get(7)?,
                            updated_at: row.get(8)?,
                            score: row.get(9)?,
                        },
                    ))
                })
                .map_err(|e| e.to_string())?;

            for item in rows.flatten() {
                if seen_ids.insert(item.0) {
                    collected.push(item.1);
                    if collected.len() >= max_items {
                        break;
                    }
                }
            }
        }

        Ok(collected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::{ensure_workspace_initialized, record_decision, write_handoff};
    use tempfile::tempdir;

    #[test]
    fn fts5_recalls_chinese_and_english_and_skips_runs() {
        let root = tempdir().unwrap();
        let proj = root.path().join("alpha");
        fs::create_dir_all(&proj).unwrap();
        ensure_workspace_initialized(&proj).unwrap();

        record_decision(&proj, "熔断红线", "命中 403 立即熔断不重试", "保护消费级订阅").unwrap();
        write_handoff(
            &proj,
            "20261230-impl",
            "agy-implement",
            &["src/app.rs".into()],
            "cargo test passed",
            "完成 SQLite FTS5 中文检索引擎实现。",
            "运行 cargo test 即可验证检索功能。",
            "None",
            300,
        )
        .unwrap();
        fs::write(
            proj.join(".agent/runs/noise.md"),
            "FORBIDDEN_RUNS_POISON_98765 熔断堆栈",
        )
        .unwrap();

        let store = MemoryStore::new(root.path().join("memory.db")).unwrap();
        let (d, h) = store.index_project(&proj).unwrap();
        assert_eq!(d, 1);
        assert_eq!(h, 1);

        let zh = store.recall("熔断 订阅", None, None, 5).unwrap();
        assert!(!zh.is_empty());
        assert_eq!(zh[0].entry_id, "D-001");

        let en = store.recall("SQLite 中文", None, None, 5).unwrap();
        assert!(!en.is_empty());
        assert_eq!(en[0].doc_type, "handoff");

        let poison = store.recall("FORBIDDEN_RUNS_POISON_98765", None, None, 5).unwrap();
        assert!(poison.is_empty());
    }
}
