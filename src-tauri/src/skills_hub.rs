//! 统一 Skills 中心、跨 Agent 同步（优先软链、Windows 自动降级受管复制）与 Hermes 式 Router 懒加载模块。

use crate::models::{
    ChatMessage, SkillDraftResult, SkillEntry, SkillSyncResult, SkillTargetInfo, SkillsHubState,
};
use crate::session_ingest::tokenize_cjk_bigram;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

fn home_or_fallback() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// 返回本机主流 Agent 的全局 Skills 目录目标清单。
pub fn discover_agent_skill_targets() -> Vec<SkillTargetInfo> {
    let home = home_or_fallback();
    let specs: [(&str, &str, PathBuf); 5] = [
        ("universal", "通用标准库 (~/.agents/skills)", home.join(".agents").join("skills")),
        (
            "agy",
            "Antigravity (~/.gemini/antigravity/skills)",
            home.join(".gemini").join("antigravity").join("skills"),
        ),
        ("claude", "Claude Code (~/.claude/skills)", home.join(".claude").join("skills")),
        ("codex", "Codex CLI (~/.codex/skills)", home.join(".codex").join("skills")),
        (
            "opencode",
            "OpenCode (~/.config/opencode/skills)",
            home.join(".config").join("opencode").join("skills"),
        ),
    ];

    specs
        .into_iter()
        .map(|(agent_id, label, dir)| {
            let parent_exists = dir.parent().map(|p| p.is_dir()).unwrap_or(false) || dir.is_dir();
            SkillTargetInfo {
                agent_id: agent_id.to_string(),
                label: label.to_string(),
                skills_dir: dir.to_string_lossy().to_string(),
                available: agent_id == "universal" || parent_exists,
            }
        })
        .collect()
}

pub fn parse_skill_frontmatter(raw: &str, fallback_slug: &str) -> (String, String) {
    let mut name = fallback_slug.to_string();
    let mut desc = String::new();

    if let Some(rest) = raw.strip_prefix("---") {
        if let Some((fm, _)) = rest.split_once("\n---") {
            let name_re = Regex::new(r"(?m)^name:\s*(.+)$").expect("valid name re");
            let desc_re = Regex::new(r"(?m)^description:\s*(.+)$").expect("valid desc re");
            if let Some(cap) = name_re.captures(fm) {
                let v = cap[1].trim().trim_matches('"').trim_matches('\'');
                if !v.is_empty() {
                    name = v.to_string();
                }
            }
            if let Some(cap) = desc_re.captures(fm) {
                let v = cap[1].trim().trim_matches('"').trim_matches('\'');
                if !v.is_empty() && v != ">-" && v != "|" {
                    desc = v.to_string();
                } else {
                    // 支持 YAML 折叠多行 description: >-
                    let mut collected = Vec::new();
                    let mut in_desc = false;
                    for line in fm.lines() {
                        if line.trim_start().starts_with("description:") {
                            in_desc = true;
                            continue;
                        }
                        if in_desc {
                            if line.starts_with(' ') || line.starts_with('\t') {
                                collected.push(line.trim());
                            } else {
                                break;
                            }
                        }
                    }
                    desc = collected.join(" ");
                }
            }
        }
    }

    if desc.is_empty() {
        desc = raw
            .lines()
            .map(|l| l.trim())
            .find(|l| !l.is_empty() && !l.starts_with("---") && !l.starts_with('#'))
            .unwrap_or("可复用技能规范")
            .chars()
            .take(140)
            .collect();
    }

    (name, desc)
}

fn scan_skills_root(
    root: &Path,
    source_agent: &str,
    scope: &str,
    out: &mut Vec<SkillEntry>,
) {
    if !root.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let skill_md = dir.join("SKILL.md");
        if !skill_md.is_file() {
            continue;
        }
        let slug = dir
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "skill".into());
        let Ok(content) = fs::read_to_string(&skill_md) else {
            continue;
        };
        let (name, description) = parse_skill_frontmatter(&content, &slug);
        out.push(SkillEntry {
            id: format!("{scope}:{source_agent}:{slug}"),
            slug,
            name,
            description,
            source_agent: source_agent.to_string(),
            scope: scope.to_string(),
            path: skill_md.to_string_lossy().to_string(),
            content,
            synced_targets: Vec::new(),
        });
    }
}

/// 聚合扫描本机多 Agent 全局 Skills 与当前项目 `.agents/skills/`，并标注已同步到哪些 Agent。
pub fn scan_skills_hub(project_dir: Option<&Path>) -> SkillsHubState {
    let targets = discover_agent_skill_targets();
    let mut raw_skills: Vec<SkillEntry> = Vec::new();

    // 1. 当前项目级 Skills
    if let Some(proj) = project_dir {
        scan_skills_root(&proj.join(".agents").join("skills"), "project", "project", &mut raw_skills);
    }

    // 2. 各 Agent 全局 Skills
    for t in &targets {
        scan_skills_root(Path::new(&t.skills_dir), &t.agent_id, "global", &mut raw_skills);
    }

    // 3. 统计每个 slug 已存在于哪些 Agent 目标中，便于 UI 一眼看出同步状态
    let mut slug_presence: HashMap<String, HashSet<String>> = HashMap::new();
    for s in &raw_skills {
        slug_presence
            .entry(s.slug.clone())
            .or_default()
            .insert(s.source_agent.clone());
    }

    // 合并同 slug 全局技能（优先展示 universal -> project -> 其他），保留所有已同步目标列表
    let mut dedup: Vec<SkillEntry> = Vec::new();
    let mut seen_slugs: HashSet<String> = HashSet::new();
    raw_skills.sort_by_key(|s| match s.source_agent.as_str() {
        "project" => 0,
        "universal" => 1,
        "agy" => 2,
        "claude" => 3,
        "codex" => 4,
        _ => 5,
    });

    for mut s in raw_skills {
        if seen_slugs.insert(s.slug.clone()) {
            let mut synced: Vec<String> = slug_presence
                .get(&s.slug)
                .map(|set| set.iter().cloned().collect())
                .unwrap_or_default();
            synced.sort();
            s.synced_targets = synced;
            dedup.push(s);
        }
    }

    SkillsHubState {
        skills: dedup,
        agent_targets: targets,
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("创建目标 Skill 目录失败：{e}"))?;
    let entries = fs::read_dir(src).map_err(|e| format!("读取源 Skill 目录失败：{e}"))?;
    for entry in entries.flatten() {
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_dir_recursive(&p, &target)?;
        } else {
            fs::copy(&p, &target).map_err(|e| format!("复制 Skill 文件失败：{e}"))?;
        }
    }
    Ok(())
}

/// 将指定 Skill 同步到目标 Agent 目录：Unix/macOS 优先符号链接，Windows 无符号链接权限时自动降级为受管复制。
pub fn sync_skill_to_agent(
    skill_md_path: &Path,
    slug: &str,
    target_agent: &str,
) -> Result<SkillSyncResult, String> {
    let source_dir = skill_md_path
        .parent()
        .ok_or_else(|| "无法定位源 Skill 目录".to_string())?;
    if !source_dir.is_dir() {
        return Err(format!("源 Skill 目录不存在：{}", source_dir.display()));
    }

    let targets = discover_agent_skill_targets();
    let target_info = targets
        .iter()
        .find(|t| t.agent_id == target_agent)
        .ok_or_else(|| format!("未知目标 Agent：{target_agent}"))?;

    let target_root = PathBuf::from(&target_info.skills_dir);
    fs::create_dir_all(&target_root).map_err(|e| format!("创建目标 Agent Skills 根目录失败：{e}"))?;
    let dst_dir = target_root.join(slug);

    // 若源与目标相同，直接返回已同步
    if fs::canonicalize(source_dir).ok() == fs::canonicalize(&dst_dir).ok() {
        return Ok(SkillSyncResult {
            skill_slug: slug.to_string(),
            target_agent: target_agent.to_string(),
            method: "native".into(),
            target_path: dst_dir.to_string_lossy().to_string(),
            ok: true,
            message: "该 Skill 已位于目标目录中。".into(),
        });
    }

    // 清理旧目标（若是旧符号链接或受管副本）
    if dst_dir.symlink_metadata().is_ok() {
        if dst_dir.is_symlink() {
            let _ = fs::remove_dir(&dst_dir).or_else(|_| fs::remove_file(&dst_dir));
        } else {
            let _ = fs::remove_dir_all(&dst_dir);
        }
    }

    // 优先尝试符号链接
    let symlink_res: std::io::Result<()> = {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(source_dir, &dst_dir)
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_dir(source_dir, &dst_dir)
        }
    };

    if symlink_res.is_ok() {
        return Ok(SkillSyncResult {
            skill_slug: slug.to_string(),
            target_agent: target_agent.to_string(),
            method: "symlink".into(),
            target_path: dst_dir.to_string_lossy().to_string(),
            ok: true,
            message: format!("已通过符号链接同步至 {}（修改源 Skill 即全端生效）。", target_info.label),
        });
    }

    // 降级为受管镜像复制
    copy_dir_recursive(source_dir, &dst_dir)?;
    let meta = serde_json::json!({
        "managedBy": "vidar",
        "origin": source_dir.to_string_lossy(),
        "slug": slug,
    });
    let _ = fs::write(dst_dir.join(".vidar-skill-origin.json"), meta.to_string());

    Ok(SkillSyncResult {
        skill_slug: slug.to_string(),
        target_agent: target_agent.to_string(),
        method: "copy".into(),
        target_path: dst_dir.to_string_lossy().to_string(),
        ok: true,
        message: format!("已通过受管镜像复制同步至 {}。", target_info.label),
    })
}

/// 保存新建或编辑后的 Skill，并可选同步到多个 Agent。
pub fn save_skill_entry(
    slug_raw: &str,
    name: &str,
    description: &str,
    body: &str,
    scope: &str,
    project_dir: Option<&Path>,
    sync_targets: &[String],
) -> Result<(SkillEntry, Vec<SkillSyncResult>), String> {
    let slug: String = slug_raw
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let final_slug = if slug.is_empty() {
        "custom-skill".to_string()
    } else {
        slug
    };

    let base_dir = if scope == "project" {
        let proj = project_dir.ok_or_else(|| "项目级 Skill 需要先打开项目文件夹。".to_string())?;
        proj.join(".agents").join("skills").join(&final_slug)
    } else {
        home_or_fallback()
            .join(".agents")
            .join("skills")
            .join(&final_slug)
    };

    fs::create_dir_all(&base_dir).map_err(|e| format!("创建 Skill 目录失败：{e}"))?;
    let skill_md = base_dir.join("SKILL.md");

    let clean_content = if body.trim_start().starts_with("---") {
        body.to_string()
    } else {
        let clean_name = if name.trim().is_empty() {
            final_slug.as_str()
        } else {
            name.trim()
        };
        let clean_desc = if description.trim().is_empty() {
            "由 Vidar 沉淀的可复用技能规范"
        } else {
            description.trim()
        };
        format!(
            "---\nname: {clean_name}\ndescription: \"{clean_desc}\"\n---\n\n{}\n",
            body.trim()
        )
    };

    fs::write(&skill_md, &clean_content).map_err(|e| format!("写入 SKILL.md 失败：{e}"))?;

    let mut sync_results = Vec::new();
    for target in sync_targets {
        if target == "universal" || target == "project" {
            continue;
        }
        if let Ok(res) = sync_skill_to_agent(&skill_md, &final_slug, target) {
            sync_results.push(res);
        }
    }

    let (parsed_name, parsed_desc) = parse_skill_frontmatter(&clean_content, &final_slug);
    let entry = SkillEntry {
        id: format!("{scope}:universal:{final_slug}"),
        slug: final_slug,
        name: parsed_name,
        description: parsed_desc,
        source_agent: if scope == "project" {
            "project".into()
        } else {
            "universal".into()
        },
        scope: scope.to_string(),
        path: skill_md.to_string_lossy().to_string(),
        content: clean_content,
        synced_targets: sync_results
            .iter()
            .filter(|r| r.ok)
            .map(|r| r.target_agent.clone())
            .collect(),
    };
    Ok((entry, sync_results))
}

/// Hermes Router 懒加载匹配：根据当前任务关键词，仅挑选最相关的 Top 1~2 条 Skill 注入上下文，保护 Prompt Cache。
pub fn route_relevant_skills(
    query: &str,
    project_dir: Option<&Path>,
    max_count: usize,
) -> (Vec<String>, String) {
    if query.trim().is_empty() || max_count == 0 {
        return (Vec::new(), String::new());
    }
    let hub = scan_skills_hub(project_dir);
    if hub.skills.is_empty() {
        return (Vec::new(), String::new());
    }

    let q_tokens: HashSet<String> = tokenize_cjk_bigram(query)
        .split_whitespace()
        .filter(|t| t.chars().count() >= 2)
        .map(|s| s.to_string())
        .collect();
    if q_tokens.is_empty() {
        return (Vec::new(), String::new());
    }

    let mut scored: Vec<(usize, &SkillEntry)> = hub
        .skills
        .iter()
        .filter_map(|s| {
            let hay = tokenize_cjk_bigram(&format!("{} {} {}", s.slug, s.name, s.description));
            let hay_set: HashSet<&str> = hay.split_whitespace().collect();
            let hits = q_tokens
                .iter()
                .filter(|t| hay_set.contains(t.as_str()))
                .count();
            if hits >= 2 {
                Some((hits, s))
            } else {
                None
            }
        })
        .collect();

    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    let picked: Vec<&SkillEntry> = scored.into_iter().take(max_count).map(|(_, s)| s).collect();
    if picked.is_empty() {
        return (Vec::new(), String::new());
    }

    let names: Vec<String> = picked.iter().map(|s| s.name.clone()).collect();
    let body = picked
        .iter()
        .map(|s| {
            let clipped: String = s.content.chars().take(2400).collect();
            format!("### Skill: {} (`{}`)\n{}", s.name, s.slug, clipped)
        })
        .collect::<Vec<_>>()
        .join("\n\n");

    (names, body)
}

/// Hermes 自进化闭环：从已完成会话快速提炼规范的 `SKILL.md` 草稿，供用户审阅后一键保存全端复用。
pub fn distill_skill_draft_from_messages(
    title: &str,
    messages: &[ChatMessage],
    changed_files: &[String],
) -> SkillDraftResult {
    let clean_title = if title.trim().is_empty() {
        "可复用工程规范"
    } else {
        title.trim()
    };
    let slug_ascii: String = clean_title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == ' ')
        .map(|c| if c == ' ' { '-' } else { c })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let slug = if slug_ascii.len() >= 3 {
        slug_ascii.chars().take(32).collect()
    } else {
        format!("vidar-skill-{}", chrono::Local::now().format("%m%d-%H%M"))
    };

    let user_reqs: Vec<String> = messages
        .iter()
        .filter(|m| m.role == "user")
        .map(|m| format!("- {}", m.content.lines().next().unwrap_or("").trim().chars().take(120).collect::<String>()))
        .take(4)
        .collect();

    let key_steps: Vec<String> = messages
        .iter()
        .filter(|m| m.role != "user" && !m.content.trim().is_empty())
        .map(|m| {
            let first = m
                .content
                .lines()
                .map(|l| l.trim())
                .find(|l| l.chars().count() >= 6 && !l.starts_with("```"))
                .unwrap_or("")
                .chars()
                .take(160)
                .collect::<String>();
            format!("- [{}] {}", m.stage, first)
        })
        .filter(|l| l.len() > 10)
        .take(6)
        .collect();

    let files_block = if changed_files.is_empty() {
        "- 按项目具体模块定位".to_string()
    } else {
        changed_files
            .iter()
            .take(12)
            .map(|f| format!("- `{f}`"))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let description = format!("沉淀自 Vidar 实战任务「{clean_title}」的可复用流程与避坑清单。");
    let content = format!(
        "---\nname: {slug}\ndescription: \"{description}\"\n---\n\n\
         # {clean_title}\n\n\
         ## 适用场景\n{}\n\n\
         ## 关键实现与排错路径\n{}\n\n\
         ## 涉及核心文件\n{}\n\n\
         ## 验收检查\n- 执行项目对应的类型检查、单元测试与构建验证。\n",
        if user_reqs.is_empty() {
            "- 处理类似架构改造或问题排查时触发".to_string()
        } else {
            user_reqs.join("\n")
        },
        if key_steps.is_empty() {
            "- 结合当前代码结构按模块最小改动落地并验证".to_string()
        } else {
            key_steps.join("\n")
        },
        files_block
    );

    SkillDraftResult {
        slug,
        name: clean_title.to_string(),
        description,
        content,
        used_llm: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parses_frontmatter_and_routes_relevant_project_skill() {
        let dir = tempdir().unwrap();
        let skill_dir = dir.path().join(".agents").join("skills").join("tauri-dark-theme");
        fs::create_dir_all(&skill_dir).unwrap();
        fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: tauri-dark-theme\ndescription: \"修复 Tauri Linux WebKitGTK 暗色模式白底白字下拉框问题\"\n---\n\n# 暗色模式规范\n设置 color-scheme: dark。\n",
        )
        .unwrap();

        let (names, body) = route_relevant_skills("帮我修一下暗色模式白底白字下拉框", Some(dir.path()), 2);
        assert!(names.iter().any(|n| n == "tauri-dark-theme"));
        assert!(body.contains("color-scheme: dark"));
    }
}
