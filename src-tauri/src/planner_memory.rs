//! 策划师（Planner）独立长期记忆库、本机环境画像与历史项目全景模块。
//!
//! 职责边界：
//! - 仅注入给「策划师（Planner）」，让总设计师拥有跨项目长期记忆、用户个人习惯与本机软硬件上下文；
//! - 执行人（Builder）依然保持阅后即焚与项目目录白名单隔离，互不污染；
//! - 严格只采集非敏感本机环境元信息（OS/架构/开发运行时版本/可用 CLI），绝不读取任何凭证或隐私文件。

use crate::config::resolve_provider_executable;
use crate::memory::MemoryStore;
use crate::models::{
    AppSettings, MachineProfile, PlannerMemoryBundle, PlannerNote, ProjectHistoryItem,
};
use crate::workspace::{parse_decisions, read_state_file};
use chrono::Local;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct PlannerMemoryDisk {
    notes: Vec<PlannerNote>,
    cached_profile: Option<MachineProfile>,
}

#[derive(Debug, Clone)]
pub struct PlannerMemoryStore {
    file_path: PathBuf,
    io_lock: Arc<Mutex<()>>,
}

fn probe_version_line(program: &str, args: &[&str], label: &str) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next().unwrap_or("").trim();
    if first.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        let first_err = err.lines().next().unwrap_or("").trim();
        if first_err.is_empty() {
            return None;
        }
        return Some(format!("{label}: {first_err}"));
    }
    Some(format!("{label}: {first}"))
}

pub fn detect_machine_profile(settings: &AppSettings) -> MachineProfile {
    let mut runtimes = Vec::new();
    for (bin, args, label) in [
        ("python", &["--version"][..], "Python"),
        ("node", &["-v"][..], "Node.js"),
        ("rustc", &["--version"][..], "Rust"),
        ("git", &["--version"][..], "Git"),
    ] {
        if let Some(v) = probe_version_line(bin, args, label) {
            runtimes.push(v);
        }
    }

    let available_clis = settings
        .providers
        .iter()
        .filter(|p| resolve_provider_executable(p).is_some())
        .map(|p| format!("{} ({})", p.display_name, p.id))
        .collect();

    MachineProfile {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        runtimes,
        available_clis,
        detected_at: Local::now().format("%Y-%m-%d %H:%M").to_string(),
    }
}

pub fn build_project_history(recent_projects: &[String]) -> Vec<ProjectHistoryItem> {
    let sum_re = Regex::new(r"(?i)-\s*\*\*Summary\*\*\s*:\s*(.+)").expect("valid summary re");
    let mut items = Vec::new();

    for dir_str in recent_projects.iter().take(10) {
        let dir = Path::new(dir_str);
        if !dir.is_dir() {
            continue;
        }
        let project_name = dir
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| dir_str.clone());
        let decisions_md = read_state_file(dir, "DECISIONS.md");
        let decision_count = parse_decisions(&decisions_md).len();
        let handoff_md = read_state_file(dir, "HANDOFF.md");
        let latest_summary = sum_re
            .captures(&handoff_md)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_else(|| "尚无交付记录".into());

        items.push(ProjectHistoryItem {
            project_name,
            project_dir: dir_str.clone(),
            decision_count,
            latest_summary,
        });
    }
    items
}

impl PlannerMemoryStore {
    pub fn new(state_dir: &Path) -> Self {
        let _ = fs::create_dir_all(state_dir);
        Self {
            file_path: state_dir.join("planner_memory.json"),
            io_lock: Arc::new(Mutex::new(())),
        }
    }

    fn read_disk(&self) -> PlannerMemoryDisk {
        let _g = self.io_lock.lock().expect("planner memory lock poisoned");
        let Ok(raw) = fs::read_to_string(&self.file_path) else {
            return PlannerMemoryDisk {
                notes: vec![PlannerNote {
                    id: "PM-001".into(),
                    category: "表达偏好".into(),
                    title: "方案面向人阅读".into(),
                    content: "给用户汇报方案时优先使用通俗简体中文，讲清做完后的实际效果与关键建议，少堆砌底层术语。".into(),
                    updated_at: Local::now().format("%Y-%m-%d").to_string(),
                }],
                cached_profile: None,
            };
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    fn write_disk(&self, disk: &PlannerMemoryDisk) -> Result<(), String> {
        let _g = self.io_lock.lock().expect("planner memory lock poisoned");
        if let Some(parent) = self.file_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建策划记忆目录失败：{e}"))?;
        }
        let text = serde_json::to_string_pretty(disk).map_err(|e| e.to_string())?;
        fs::write(&self.file_path, text).map_err(|e| format!("保存策划记忆失败：{e}"))
    }

    pub fn get_bundle(
        &self,
        settings: &AppSettings,
        force_refresh_profile: bool,
    ) -> Result<PlannerMemoryBundle, String> {
        let mut disk = self.read_disk();
        let profile = if force_refresh_profile || disk.cached_profile.is_none() {
            let detected = detect_machine_profile(settings);
            disk.cached_profile = Some(detected.clone());
            let _ = self.write_disk(&disk);
            detected
        } else {
            disk.cached_profile.clone().unwrap()
        };

        Ok(PlannerMemoryBundle {
            machine_profile: profile,
            notes: disk.notes,
            project_history: build_project_history(&settings.recent_projects),
        })
    }

    pub fn add_note(
        &self,
        category: &str,
        title: &str,
        content: &str,
    ) -> Result<PlannerNote, String> {
        let clean_title = title.trim();
        let clean_content = content.trim();
        if clean_title.is_empty() || clean_content.is_empty() {
            return Err("记忆标题和内容均不能为空。".into());
        }
        let mut disk = self.read_disk();
        let id_re = Regex::new(r"PM-(\d+)").expect("valid pm id re");
        let max_id = disk
            .notes
            .iter()
            .filter_map(|n| id_re.captures(&n.id)?.get(1)?.as_str().parse::<usize>().ok())
            .max()
            .unwrap_or(0);
        let note = PlannerNote {
            id: format!("PM-{:03}", max_id + 1),
            category: if category.trim().is_empty() {
                "长期偏好".into()
            } else {
                category.trim().to_string()
            },
            title: clean_title.to_string(),
            content: clean_content.to_string(),
            updated_at: Local::now().format("%Y-%m-%d").to_string(),
        };
        disk.notes.insert(0, note.clone());
        self.write_disk(&disk)?;
        Ok(note)
    }

    pub fn delete_note(&self, note_id: &str) -> Result<bool, String> {
        let mut disk = self.read_disk();
        let before = disk.notes.len();
        disk.notes.retain(|n| n.id != note_id);
        let removed = disk.notes.len() < before;
        if removed {
            self.write_disk(&disk)?;
        }
        Ok(removed)
    }

    /// 拼装专供策划师使用的精简背景上下文（本机画像 + 独立长期记忆 + 历史项目 + 关联决策召回）。
    pub fn build_planner_context_block(
        &self,
        settings: &AppSettings,
        memory_store: &MemoryStore,
        user_goal: &str,
    ) -> String {
        let Ok(bundle) = self.get_bundle(settings, false) else {
            return String::new();
        };

        let mut parts = Vec::new();

        // 1. 本机环境画像
        let runtimes_str = if bundle.machine_profile.runtimes.is_empty() {
            "未探测到开发运行时".to_string()
        } else {
            bundle.machine_profile.runtimes.join(" | ")
        };
        let clis_str = if bundle.machine_profile.available_clis.is_empty() {
            "无".to_string()
        } else {
            bundle.machine_profile.available_clis.join(", ")
        };
        parts.push(format!(
            "### 本机环境画像（非敏感只读信息）\n\
             - 操作系统：{}/{}\n\
             - 已安装运行时：{runtimes_str}\n\
             - 本机可用 Agent CLI：{clis_str}",
            bundle.machine_profile.os, bundle.machine_profile.arch
        ));

        // 2. 策划师独立长期记忆
        if !bundle.notes.is_empty() {
            let note_lines: Vec<String> = bundle
                .notes
                .iter()
                .take(15)
                .map(|n| format!("- **[{} · {}] {}**：{}", n.id, n.category, n.title, n.content))
                .collect();
            parts.push(format!("### 策划师独立长期记忆\n{}", note_lines.join("\n")));
        }

        // 3. 近期历史项目全景
        if !bundle.project_history.is_empty() {
            let hist_lines: Vec<String> = bundle
                .project_history
                .iter()
                .take(6)
                .map(|h| {
                    format!(
                        "- `{}`（已拍板 {} 条决策）：{}",
                        h.project_name, h.decision_count, h.latest_summary
                    )
                })
                .collect();
            parts.push(format!("### 历史项目概览\n{}", hist_lines.join("\n")));
        }

        // 4. 跨项目长期经验关联召回（SQLite FTS5）
        if !user_goal.trim().is_empty() {
            if let Ok(recalled) = memory_store.recall(user_goal, None, None, 5) {
                if !recalled.is_empty() {
                    let rec_lines: Vec<String> = recalled
                        .iter()
                        .map(|m| {
                            format!(
                                "- [{} · {}] **{}**：{}",
                                m.project_name,
                                if m.doc_type == "decision" { "决策" } else { "交付" },
                                m.title,
                                m.body.chars().take(180).collect::<String>()
                            )
                        })
                        .collect();
                    parts.push(format!("### 关联的历史跨项目经验\n{}", rec_lines.join("\n")));
                }
            }
        }

        let block = parts.join("\n\n");
        if block.chars().count() > 4500 {
            let clipped: String = block.chars().take(4450).collect();
            format!("{clipped}\n…（策划记忆已按预算截断）")
        } else {
            block
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_settings;
    use tempfile::tempdir;

    #[test]
    fn planner_memory_add_delete_and_context_build() {
        let dir = tempdir().unwrap();
        let store = PlannerMemoryStore::new(dir.path());
        let mem = MemoryStore::new(dir.path().join("mem.db")).unwrap();
        let settings = default_settings();

        let added = store
            .add_note("个人偏好", "偏好轻量化方案", "尽量不引入重型第三方依赖")
            .unwrap();
        assert_eq!(added.id, "PM-002");

        let ctx = store.build_planner_context_block(&settings, &mem, "设计轻量化桌面端");
        assert!(ctx.contains("本机环境画像"));
        assert!(ctx.contains("偏好轻量化方案"));

        assert!(store.delete_note(&added.id).unwrap());
        let bundle = store.get_bundle(&settings, false).unwrap();
        assert!(!bundle.notes.iter().any(|n| n.id == added.id));
    }
}
