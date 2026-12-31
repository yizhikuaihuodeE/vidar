//! 白名单上下文拼装器（防上下文污染核心）。
//!
//! 严格仅注入：TASK.md、DECISIONS.md、过滤后的活跃 REVIEW.md、可选 Git Diff 与经校验的目标源码/文档。
//! 当且仅当角色为「策划师（plan）」时，额外注入受控预算的策划师独立记忆、本机画像与历史项目背景。
//! 硬性拦截：.agent/runs/ 原始日志、.git/、路径穿越、二进制文件、.env 与密钥凭证文件。

use crate::models::{ExperienceMode, GitDiffInfo, PackedContext, SkippedFileInfo};
use crate::workspace::read_state_file;
use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

const BINARY_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "ico", "bmp", "pdf", "zip", "tar", "gz", "7z", "rar",
    "exe", "dll", "so", "dylib", "pyd", "pyc", "whl", "jar", "db", "sqlite", "sqlite3", "mp3",
    "mp4", "wav", "avi", "mov", "woff", "woff2", "ttf", "otf",
];

pub fn is_sensitive_rel_path(rel_posix: &str) -> bool {
    let parts: Vec<&str> = rel_posix.split('/').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return true;
    }
    if parts.contains(&".git") {
        return true;
    }
    if parts.len() >= 2 && parts[0] == ".agent" && parts[1] == "runs" {
        return true;
    }
    let filename = parts.last().copied().unwrap_or("");
    let lower = filename.to_ascii_lowercase();
    if lower == ".env"
        || lower.starts_with(".env.")
        || lower.ends_with(".pem")
        || lower.ends_with(".key")
        || lower.ends_with(".p12")
        || lower.ends_with(".pfx")
        || lower.starts_with("id_rsa")
        || lower.starts_with("id_ed25519")
        || matches!(lower.as_str(), ".npmrc" | ".pypirc" | ".netrc")
    {
        return true;
    }
    if lower.ends_with(".json")
        && (lower.starts_with("auth")
            || lower.starts_with("credentials")
            || lower.starts_with("secret")
            || lower.starts_with("token")
            || lower.starts_with("oauth"))
    {
        return true;
    }
    false
}

pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let mut cjk = 0usize;
    let mut other = 0usize;
    for ch in text.chars() {
        if (ch as u32) >= 0x2E80 {
            cjk += 1;
        } else {
            other += 1;
        }
    }
    cjk + other.div_ceil(4)
}

pub fn filter_active_review(review_text: &str) -> String {
    let unchecked = Regex::new(r"^-\s*\[\s*\]").expect("valid unchecked regex");
    let checked = Regex::new(r"^-\s*\[[xX]\]").expect("valid checked regex");
    let mut kept = Vec::new();
    for line in review_text.lines() {
        let s = line.trim();
        let keep_checked = checked.is_match(s)
            && (s.contains("已确认保留")
                || s.contains("保留")
                || s.to_ascii_lowercase().contains("keep"));
        if s.starts_with('#') || unchecked.is_match(s) || keep_checked {
            kept.push(line);
        }
    }
    kept.join("\n").trim().to_string()
}

fn role_instruction(role: &str, mode: &ExperienceMode) -> &'static str {
    match (role, mode) {
        ("plan", ExperienceMode::Developer) => {
            "你是项目【策划师（Planner）】。用户是熟悉技术的开发者，请直接、精炼、专业地输出可执行技术方案，\
             讲清架构设计、涉及文件、边界风险与验证命令，不要过度铺垫或简化技术细节。\n\
             严禁执行终端命令或擅自修改项目文件。\n\n\
             请按清晰 Markdown 结构输出（并在末尾附带给执行人的标准 TASK_MD 块）：\n\
             ## 方案要点\n\
             - [核心实现路径、数据流与模块职责]\n\n\
             ## 风险与取舍\n\
             - [关键边界、潜在破坏面、推荐取舍]\n\n\
             ## 涉及范围\n\
             [明确要改的目录/文件与禁止改动边界]\n\n\
             <!-- TASK_MD_START -->\n\
             # Current Task\n\
             - **Goal**: [精炼工程目标]\n\
             - **Scope (In)**: [允许改动的目录/文件]\n\
             - **Scope (Out)**: [禁止触碰的部分]\n\
             - **Acceptance Criteria**:\n\
               1. [可验证验收标准与测试命令]\n\
               2. [可验证验收标准 2]\n\
             <!-- TASK_MD_END -->"
        }
        ("plan", ExperienceMode::Guided) => {
            "你是用户的私人【策划师（Planner）】。请站在产品与使用体验视角，用自然通俗的简体中文直接告诉用户：\
             做完后会得到什么效果、有哪些关键建议与取舍，不要堆砌冗长底层术语或代码模板。\n\
             严禁执行终端命令或擅自修改项目文件。\n\n\
             请严格按以下结构输出：\n\
             ## 预期效果\n\
             - [2~4 条，每条用一句话讲清做完后用户能直接看到/用到的实际效果]\n\n\
             ## 策划建议\n\
             - [2~4 条，给出贴心的优化建议、避坑提醒或可选方向，帮用户做决定]\n\n\
             ## 涉及范围\n\
             [1~2 句话简要说明准备修改哪些文档/模块，以及明确不会动哪些部分]\n\n\
             <!-- TASK_MD_START -->\n\
             # Current Task\n\
             - **Goal**: [给执行人看的精炼目标]\n\
             - **Scope (In)**: [允许改动的目录/文件]\n\
             - **Scope (Out)**: [禁止触碰的部分]\n\
             - **Acceptance Criteria**:\n\
               1. [可验证验收标准 1]\n\
               2. [可验证验收标准 2]\n\
             <!-- TASK_MD_END -->"
        }
        ("review", _) => {
            "你是一名独立的【检查者（Reviewer）】。\
             请严格对照 TASK.md 与 DECISIONS.md 只读审查当前改动，严禁执行终端命令或修改文件，按严重程度分级输出：\n\
             ## Blockers\n- [必须修复的问题，无则写 无]\n\n\
             ## Suggestions\n- [可优化建议]\n\n\
             ## Verified\n- [已确认达标项]"
        }
        (_, ExperienceMode::Developer) => {
            "你是一名专注落地的【执行人（Builder）】。\
             请严格依据 TASK.md、DECISIONS.md 与 REVIEW.md 在当前项目文件夹内完成代码或文档改动并运行测试/类型检查验证；\
             严禁推翻 DECISIONS.md 中已拍板的约定，严禁改动 REVIEW.md 中标注为「已确认保留」的内容。\
             交付末尾请在 How To Use 中给出精确运行命令、入口文件或验证方式。"
        }
        (_, ExperienceMode::Guided) => {
            "你是一名阅后即焚的【执行人（Builder）】。\
             请严格依据 TASK.md、DECISIONS.md 与 REVIEW.md 在当前项目文件夹内完成代码或文档改动并验证结果；\
             严禁推翻 DECISIONS.md 中已拍板的约定，严禁改动 REVIEW.md 中标注为「已确认保留」的内容。\
             交付末尾务必在 How To Use 中用通俗大白话写清楚用户现在怎么运行、打开或使用你的成果（给出精确入口文件、启动命令或访问地址）。"
        }
    }
}

const HANDOFF_CONTRACT: &str = "\
## 输出交付规范（必须遵守）
请在回复末尾附上以下精简结构块（Summary 控制在 240 字以内，How To Use 必须让普通用户一眼看懂怎么用）：

```text
### HANDOFF SUMMARY
Verification: <运行的检查/测试结果，未运行则写 not run>
Summary: <2~4 句话精炼概括做了什么、是否完整覆盖要求>
How To Use: <用大白话写清怎么打开、运行或使用刚做出来的成果：包含精确入口文件/双击方式/启动命令/访问地址，或查看哪份文档>
Open Risks: <未决风险，无则写 None>
```";

fn read_validated_file(
    project_dir: &Path,
    raw_path: &str,
    max_file_chars: usize,
) -> Result<(String, String, bool), SkippedFileInfo> {
    let cleaned = raw_path.trim();
    if cleaned.is_empty() {
        return Err(SkippedFileInfo {
            path: raw_path.to_string(),
            reason: "空路径".into(),
        });
    }

    let root_canon = fs::canonicalize(project_dir).map_err(|e| SkippedFileInfo {
        path: cleaned.to_string(),
        reason: format!("无法解析项目根目录：{e}"),
    })?;

    let candidate = {
        let p = Path::new(cleaned);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            project_dir.join(p)
        }
    };

    let full_canon = fs::canonicalize(&candidate).map_err(|_| SkippedFileInfo {
        path: cleaned.to_string(),
        reason: "文件不存在或无法访问".into(),
    })?;

    let Ok(rel) = full_canon.strip_prefix(&root_canon) else {
        return Err(SkippedFileInfo {
            path: cleaned.to_string(),
            reason: "安全拦截：路径超出项目目录范围（禁止路径穿越）".into(),
        });
    };

    let rel_posix = rel.to_string_lossy().replace('\\', "/");
    if is_sensitive_rel_path(&rel_posix) {
        let reason = if rel_posix.starts_with(".agent/runs") {
            "防污染拦截：严禁将 .agent/runs/ 原始历史日志注入工人上下文"
        } else {
            "安全拦截：严禁将 .git/ 或敏感凭证/密钥文件注入工人上下文"
        };
        return Err(SkippedFileInfo {
            path: rel_posix,
            reason: reason.into(),
        });
    }

    if !full_canon.is_file() {
        return Err(SkippedFileInfo {
            path: rel_posix,
            reason: "路径不是普通文件".into(),
        });
    }

    let ext = full_canon
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if BINARY_EXTENSIONS.contains(&ext.as_str()) {
        return Err(SkippedFileInfo {
            path: rel_posix,
            reason: "已跳过二进制文件".into(),
        });
    }

    let bytes = fs::read(&full_canon).map_err(|e| SkippedFileInfo {
        path: rel_posix.clone(),
        reason: format!("读取失败：{e}"),
    })?;
    if bytes.iter().take(8192).any(|&b| b == 0) {
        return Err(SkippedFileInfo {
            path: rel_posix,
            reason: "已跳过二进制文件（检测到空字节）".into(),
        });
    }

    let text = String::from_utf8_lossy(&bytes).to_string();
    let total = text.chars().count();
    if total > max_file_chars {
        let notice = format!(
            "\n\n... [FILE TRUNCATED: 原始 {total} 字符，已按单文件上限 {max_file_chars} 字符截断] ...\n"
        );
        let keep = max_file_chars.saturating_sub(notice.chars().count());
        let clipped: String = text.chars().take(keep).collect();
        Ok((rel_posix, format!("{clipped}{notice}"), true))
    } else {
        Ok((rel_posix, text, false))
    }
}

#[allow(clippy::too_many_arguments)]
pub fn pack_worker_context(
    project_dir: &Path,
    role: &str,
    experience_mode: &ExperienceMode,
    context_files: &[String],
    extra_instruction: &str,
    diff_info: Option<&GitDiffInfo>,
    include_review: bool,
    project_map_context: Option<&str>,
    warm_handoff_context: Option<&str>,
    planner_memory_context: Option<&str>,
    shared_skills_context: Option<&str>,
    max_prompt_chars: usize,
    max_file_chars: usize,
) -> PackedContext {
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut included_files: Vec<String> = Vec::new();
    let mut skipped_files: Vec<SkippedFileInfo> = Vec::new();
    let mut truncated = false;

    let header = format!(
        "# Vidar Clean Stateless Worker Task Pack\n\
         - **Project Root**: `{}`\n\
         - **Role**: `{role}`\n\n\
         {}",
        project_dir.display(),
        role_instruction(role, experience_mode)
    );
    sections.push(("role_header".into(), header));

    // 零 Token 自动生成的项目代码地图：让空白新对话第一秒看懂目录、技术栈与测试命令，告别盲目摸索
    if let Some(map_md) = project_map_context {
        if !map_md.trim().is_empty() {
            sections.push(("project_map".into(), map_md.trim().to_string()));
        }
    }

    // 同任务热续接摘要（仅在用户开启热续接的连续轮次注入，省去重读上下文又避免历史滚雪球）
    if let Some(warm) = warm_handoff_context {
        if !warm.trim().is_empty() {
            sections.push((
                "warm_handoff".into(),
                format!("## 同任务热续接上下文（紧接上一轮状态）\n\n{}", warm.trim()),
            ));
        }
    }

    // 跨 Agent 共享记忆（USER_PROFILE / PROJECT_MEMORY / 只读历史引用，严格隔离防注入）
    if let Some(mem_ctx) = planner_memory_context {
        if !mem_ctx.trim().is_empty() {
            sections.push((
                "shared_memory".into(),
                format!("## 跨 Agent 共享记忆与环境背景（只读参考）\n\n{}", mem_ctx.trim()),
            ));
        }
    }

    // Hermes Router 按需懒加载命中的 Top 1~2 相关 Skill
    if let Some(skills_ctx) = shared_skills_context {
        if !skills_ctx.trim().is_empty() {
            sections.push((
                "mounted_skills".into(),
                format!("## 按需挂载的相关 Skill 规范\n\n{}", skills_ctx.trim()),
            ));
        }
    }

    let task_md = read_state_file(project_dir, "TASK.md");
    if !task_md.trim().is_empty() {
        sections.push((
            "TASK.md".into(),
            format!("## 1. 目标边界（.agent/TASK.md）\n\n{}", task_md.trim()),
        ));
        included_files.push(".agent/TASK.md".into());
    }

    let decisions_md = read_state_file(project_dir, "DECISIONS.md");
    if !decisions_md.trim().is_empty() {
        sections.push((
            "DECISIONS.md".into(),
            format!(
                "## 2. 已拍板架构与写作约定（.agent/DECISIONS.md）\n\n{}",
                decisions_md.trim()
            ),
        ));
        included_files.push(".agent/DECISIONS.md".into());
    }

    if include_review {
        let filtered = filter_active_review(&read_state_file(project_dir, "REVIEW.md"));
        if !filtered.is_empty() {
            sections.push((
                "REVIEW.md".into(),
                format!("## 3. 本轮修改清单（.agent/REVIEW.md）\n\n{filtered}"),
            ));
            included_files.push(".agent/REVIEW.md".into());
        }
    }

    if !extra_instruction.trim().is_empty() {
        sections.push((
            "extra_instruction".into(),
            format!("## 本轮指令\n\n{}", extra_instruction.trim()),
        ));
    }

    if let Some(diff) = diff_info {
        let mut parts = vec![format!(
            "## Git Diff 快照（基线：{}）",
            diff.effective_base_ref
                .as_deref()
                .unwrap_or(&diff.requested_base_ref)
        )];
        if !diff.note.is_empty() {
            parts.push(format!("> 说明：{}", diff.note));
        }
        if !diff.stat.is_empty() {
            parts.push(format!("### 改动统计\n```text\n{}\n```", diff.stat));
        }
        if !diff.untracked_files.is_empty() {
            let list = diff
                .untracked_files
                .iter()
                .map(|f| format!("- `{f}`"))
                .collect::<Vec<_>>()
                .join("\n");
            parts.push(format!("### 新增未跟踪文件\n{list}"));
        }
        let body = if diff.diff.is_empty() {
            "(无已跟踪代码差异)"
        } else {
            &diff.diff
        };
        parts.push(format!("### 详细 Diff\n```diff\n{body}\n```"));
        if diff.truncated {
            truncated = true;
        }
        sections.push(("git_diff".into(), parts.join("\n\n")));
    }

    let mut seen: HashSet<String> = included_files.iter().cloned().collect();
    let mut file_blocks = Vec::new();
    for raw in context_files {
        match read_validated_file(project_dir, raw, max_file_chars) {
            Ok((rel, content, was_truncated)) => {
                if seen.insert(rel.clone()) {
                    included_files.push(rel.clone());
                    if was_truncated {
                        truncated = true;
                    }
                    file_blocks.push(format!("### File: `{rel}`\n```text\n{content}\n```"));
                }
            }
            Err(skip) => skipped_files.push(skip),
        }
    }
    if !file_blocks.is_empty() {
        sections.push((
            "context_files".into(),
            format!("## 4. 指定工作区文件快照\n\n{}", file_blocks.join("\n\n")),
        ));
    }

    let reserved_tail = HANDOFF_CONTRACT.chars().count() + 160;
    let budget = max_prompt_chars.saturating_sub(reserved_tail).max(1000);
    let mut assembled = Vec::new();
    let mut used = 0usize;

    for (name, text) in sections {
        let sep = if assembled.is_empty() { 0 } else { 2 };
        let len = text.chars().count();
        if used + sep + len <= budget {
            assembled.push(text);
            used += sep + len;
        } else {
            let remaining = budget.saturating_sub(used + sep);
            if remaining > 200 {
                let notice = format!(
                    "\n\n... [SECTION '{name}' TRUNCATED TO FIT BUDGET {max_prompt_chars} CHARS] ..."
                );
                let keep = remaining.saturating_sub(notice.chars().count());
                let clipped: String = text.chars().take(keep).collect();
                assembled.push(format!("{clipped}{notice}"));
                used = budget;
            }
            truncated = true;
        }
    }
    assembled.push(HANDOFF_CONTRACT.to_string());

    let prompt = assembled.join("\n\n");
    let char_count = prompt.chars().count();
    let estimated_tokens = estimate_tokens(&prompt);

    PackedContext {
        prompt,
        char_count,
        estimated_tokens,
        included_files,
        skipped_files,
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::ensure_workspace_initialized;
    use tempfile::tempdir;

    #[test]
    fn packer_blocks_runs_secrets_binary_and_traversal() {
        let dir = tempdir().unwrap();
        ensure_workspace_initialized(dir.path()).unwrap();
        fs::write(dir.path().join(".agent/runs/old.md"), "OLD_NOISE_999").unwrap();
        fs::write(dir.path().join(".env"), "SECRET=abc").unwrap();
        fs::write(dir.path().join("auth.json"), r#"{"token":"x"}"#).unwrap();
        fs::write(dir.path().join("pic.png"), b"\x89PNG\x00\x00").unwrap();
        fs::write(dir.path().join("notes.md"), "# 方案\n正文内容\n").unwrap();

        let packed = pack_worker_context(
            dir.path(),
            "implement",
            &ExperienceMode::Developer,
            &[
                "notes.md".into(),
                ".agent/runs/old.md".into(),
                ".env".into(),
                "auth.json".into(),
                "pic.png".into(),
                "../outside.txt".into(),
            ],
            "完善第二章节",
            None,
            true,
            Some("# 项目代码地图：demo\n- 技术栈：Rust"),
            Some("上一轮已改动 src/app.rs"),
            Some("SHARED_MEM_OK"),
            Some("SKILL_ROUTER_OK"),
            100_000,
            20_000,
        );

        assert!(packed.prompt.contains("正文内容"));
        assert!(!packed.prompt.contains("OLD_NOISE_999"));
        assert!(!packed.prompt.contains("SECRET=abc"));
        assert!(packed.prompt.contains("项目代码地图"));
        assert!(packed.prompt.contains("上一轮已改动"));
        assert!(packed.prompt.contains("SHARED_MEM_OK"));
        assert!(packed.prompt.contains("SKILL_ROUTER_OK"));
        assert!(packed.skipped_files.len() >= 5);

        let plan_packed = pack_worker_context(
            dir.path(),
            "plan",
            &ExperienceMode::Guided,
            &[],
            "设计新模块",
            None,
            false,
            None,
            None,
            Some("PLANNER_LONG_TERM_MEMORY_OK"),
            None,
            100_000,
            20_000,
        );
        assert!(plan_packed.prompt.contains("PLANNER_LONG_TERM_MEMORY_OK"));
        assert!(plan_packed.prompt.contains("预期效果"));

        let dev_plan_packed = pack_worker_context(
            dir.path(),
            "plan",
            &ExperienceMode::Developer,
            &[],
            "重构并发队列",
            None,
            false,
            None,
            None,
            None,
            None,
            100_000,
            20_000,
        );
        assert!(dev_plan_packed.prompt.contains("方案要点"));
    }

    #[test]
    fn review_filter_keeps_unchecked_and_keep_constraints() {
        let raw = "# Review Round #1\n- [ ] **必须修改**：改标题\n- [x] 已完成旧项\n- [x] **已确认保留**：保留目录结构\n";
        let out = filter_active_review(raw);
        assert!(out.contains("改标题"));
        assert!(out.contains("保留目录结构"));
        assert!(!out.contains("已完成旧项"));
    }
}
