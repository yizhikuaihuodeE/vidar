//! 工作区外部状态机（.agent/ 懒初始化）与 Git Diff / 非破坏性快照 / 回滚模块。

use crate::models::{
    DecisionEntry, DocFileInfo, GitDiffInfo, HistoryRecord, RevisionPrepared, SnapshotRecord,
    WorkspaceState,
};
use chrono::Local;
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const AGENT_DIR: &str = ".agent";
pub const RUNS_DIR: &str = "runs";
const SNAPSHOTS_FILE: &str = "snapshots.json";
const HISTORY_FILE: &str = "history.json";
const GITIGNORE_RUNS_ENTRY: &str = ".agent/runs/";

const TASK_TEMPLATE: &str = "\
# Current Task
- **Goal**: [一句话描述本轮要交付的目标]
- **Scope (In)**: [允许改动的目录或文件]
- **Scope (Out)**: [明确禁止修改的部分]
- **Acceptance Criteria**:
  1. [可验证的验收标准 1]
  2. [可验证的验收标准 2]
";

const DECISIONS_TEMPLATE: &str = "\
# Architectural Decisions (Immutable Unless Explicitly Superseded)
<!-- 已拍板的约束与约定，防止后续工人反复推翻 -->
";

const REVIEW_TEMPLATE: &str = "\
# Review Round #0 (Base Commit: init)
- [x] **已确认保留**：初始化状态，等待首轮交付与评审。
";

const HANDOFF_TEMPLATE: &str = "\
# Latest Delivery Handoff
- **Run ID**: `init`
- **Worker**: `none`
- **Changed Files**: `none`
- **Verification**: `not run`
- **Summary**: 已就绪，等待首轮任务派发。
- **Open Risks**: None
";

pub fn resolve_project_dir(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("项目目录路径不能为空。".into());
    }
    let path = PathBuf::from(trimmed);
    let canonical = fs::canonicalize(&path)
        .map_err(|e| format!("无法访问项目目录 '{trimmed}'：{e}"))?;
    if !canonical.is_dir() {
        return Err(format!("目标路径不是目录：{}", canonical.display()));
    }
    Ok(strip_windows_verbatim_prefix(canonical))
}

/// 去除 Windows canonicalize 产生的 `\\?\` 前缀，便于 UI 展示与外部 CLI 兼容。
pub fn strip_windows_verbatim_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(stripped);
        }
    }
    path
}

pub fn agent_dir(project_dir: &Path) -> PathBuf {
    project_dir.join(AGENT_DIR)
}

pub fn runs_dir(project_dir: &Path) -> PathBuf {
    agent_dir(project_dir).join(RUNS_DIR)
}

/// 懒初始化 .agent/ 状态机，并幂等向 .gitignore 追加 .agent/runs/。
pub fn ensure_workspace_initialized(project_dir: &Path) -> Result<(), String> {
    let a_dir = agent_dir(project_dir);
    let r_dir = runs_dir(project_dir);
    fs::create_dir_all(&r_dir).map_err(|e| format!("创建 .agent/runs 目录失败：{e}"))?;

    let defaults = [
        ("TASK.md", TASK_TEMPLATE),
        ("DECISIONS.md", DECISIONS_TEMPLATE),
        ("REVIEW.md", REVIEW_TEMPLATE),
        ("HANDOFF.md", HANDOFF_TEMPLATE),
    ];
    for (file, content) in defaults {
        let p = a_dir.join(file);
        if !p.exists() {
            fs::write(&p, content).map_err(|e| format!("写入 .agent/{file} 失败：{e}"))?;
        }
    }

    ensure_gitignore_entry(project_dir)?;
    Ok(())
}

fn ensure_gitignore_entry(project_dir: &Path) -> Result<(), String> {
    let gi = project_dir.join(".gitignore");
    if gi.is_file() {
        let existing = fs::read_to_string(&gi).unwrap_or_default();
        let has_entry = existing
            .lines()
            .any(|l| l.trim() == GITIGNORE_RUNS_ENTRY || l.trim() == ".agent/runs");
        if has_entry {
            return Ok(());
        }
        let sep = if existing.is_empty() || existing.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        let next = format!("{existing}{sep}\n# Vidar 原始运行日志（不入库）\n{GITIGNORE_RUNS_ENTRY}\n");
        fs::write(&gi, next).map_err(|e| format!("更新 .gitignore 失败：{e}"))?;
    } else if is_git_repo(project_dir) {
        fs::write(
            &gi,
            format!("# Vidar 原始运行日志（不入库）\n{GITIGNORE_RUNS_ENTRY}\n"),
        )
        .map_err(|e| format!("创建 .gitignore 失败：{e}"))?;
    }
    Ok(())
}

pub fn read_state_file(project_dir: &Path, filename: &str) -> String {
    let p = agent_dir(project_dir).join(filename);
    fs::read_to_string(p).unwrap_or_default()
}

pub fn write_state_file(project_dir: &Path, filename: &str, content: &str) -> Result<PathBuf, String> {
    ensure_workspace_initialized(project_dir)?;
    let p = agent_dir(project_dir).join(filename);
    fs::write(&p, content).map_err(|e| format!("写入 .agent/{filename} 失败：{e}"))?;
    Ok(p)
}

pub fn save_run_log(project_dir: &Path, run_id: &str, content: &str) -> Result<PathBuf, String> {
    let r_dir = runs_dir(project_dir);
    fs::create_dir_all(&r_dir).map_err(|e| format!("创建 runs 目录失败：{e}"))?;
    let safe_id: String = run_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let filename = if safe_id.trim_matches('-').is_empty() {
        "run.md".to_string()
    } else {
        format!("{}.md", safe_id.trim_matches('-'))
    };
    let path = r_dir.join(filename);
    fs::write(&path, content).map_err(|e| format!("归档运行日志失败：{e}"))?;
    Ok(path)
}

fn run_git(project_dir: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    let mut cmd = Command::new("git");
    cmd.args(args).current_dir(project_dir);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.output().map_err(|e| format!("执行 git 失败：{e}"))
}

pub fn is_git_repo(project_dir: &Path) -> bool {
    match run_git(project_dir, &["rev-parse", "--is-inside-work-tree"]) {
        Ok(out) => {
            out.status.success()
                && String::from_utf8_lossy(&out.stdout)
                    .trim()
                    .eq_ignore_ascii_case("true")
        }
        Err(_) => false,
    }
}

pub fn get_git_branch(project_dir: &Path) -> String {
    if !is_git_repo(project_dir) {
        return "非 Git 目录".into();
    }
    if let Ok(out) = run_git(project_dir, &["rev-parse", "--abbrev-ref", "HEAD"]) {
        if out.status.success() {
            let b = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !b.is_empty() {
                return b;
            }
        }
    }
    "未提交分支".into()
}

pub fn get_git_head_short(project_dir: &Path) -> String {
    if !is_git_repo(project_dir) {
        return "no-git".into();
    }
    if let Ok(out) = run_git(project_dir, &["rev-parse", "--short", "HEAD"]) {
        if out.status.success() {
            let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !sha.is_empty() {
                return sha;
            }
        }
    }
    "no-commit".into()
}

pub fn get_git_status_files(project_dir: &Path) -> Vec<String> {
    if !is_git_repo(project_dir) {
        return Vec::new();
    }
    let Ok(out) = run_git(project_dir, &["status", "--porcelain"]) else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut files = Vec::new();
    for line in text.lines() {
        if line.len() < 4 {
            continue;
        }
        let mut entry = line[3..].trim();
        if let Some((_, rhs)) = entry.split_once(" -> ") {
            entry = rhs.trim();
        }
        let normalized = entry.trim_matches('"').replace('\\', "/");
        if normalized == ".agent/runs"
            || normalized.starts_with(".agent/runs/")
            || normalized == ".agent/snapshots.json"
            || normalized == ".agent/history.json"
        {
            continue;
        }
        if !normalized.is_empty() {
            files.push(normalized);
        }
    }
    files
}

pub fn get_git_diff(project_dir: &Path, base_ref: &str, max_chars: usize) -> GitDiffInfo {
    if !is_git_repo(project_dir) {
        return GitDiffInfo {
            is_git_repo: false,
            requested_base_ref: base_ref.to_string(),
            effective_base_ref: None,
            stat: String::new(),
            diff: String::new(),
            untracked_files: Vec::new(),
            truncated: false,
            total_chars: 0,
            note: "当前目录不是 Git 仓库，可切换至「文档预览视图」查看项目文件。".into(),
        };
    }

    let mut effective_ref = base_ref.to_string();
    let mut note = String::new();

    let verify_ok = run_git(project_dir, &["rev-parse", "--verify", "--quiet", base_ref])
        .map(|o| o.status.success())
        .unwrap_or(false);

    if !verify_ok {
        let head_ok = run_git(project_dir, &["rev-parse", "--verify", "--quiet", "HEAD"])
            .map(|o| o.status.success())
            .unwrap_or(false);
        if head_ok {
            effective_ref = "HEAD".into();
            note = format!("基线 '{base_ref}' 不存在，已自动回退到 'HEAD' 对比当前改动。");
        } else {
            effective_ref = "--cached".into();
            note = format!("基线 '{base_ref}' 与 HEAD 均不存在，已回退到暂存区（--cached）。");
        }
    }

    let stat = run_git(
        project_dir,
        &[
            "diff",
            "--stat",
            &effective_ref,
            "--",
            ".",
            ":(exclude).agent/runs",
            ":(exclude).agent/snapshots.json",
            ":(exclude).agent/history.json",
        ],
    )
    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    .unwrap_or_default();

    let raw_diff = run_git(
        project_dir,
        &[
            "diff",
            &effective_ref,
            "--",
            ".",
            ":(exclude).agent/runs",
            ":(exclude).agent/snapshots.json",
            ":(exclude).agent/history.json",
        ],
    )
    .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
    .unwrap_or_default();

    let total_chars = raw_diff.chars().count();
    let (diff, truncated) = if total_chars > max_chars {
        let notice = format!(
            "\n\n... [DIFF TRUNCATED: 原始 {total_chars} 字符，已按上限 {max_chars} 字符截断] ...\n"
        );
        let keep = max_chars.saturating_sub(notice.chars().count());
        let clipped: String = raw_diff.chars().take(keep).collect();
        (format!("{clipped}{notice}"), true)
    } else {
        (raw_diff, false)
    };

    let untracked_files = run_git(
        project_dir,
        &["ls-files", "--others", "--exclude-standard"],
    )
    .map(|o| {
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(|l| l.trim().replace('\\', "/"))
            .filter(|l| {
                !l.is_empty()
                    && !l.starts_with(".agent/runs")
                    && l != ".agent/snapshots.json"
                    && l != ".agent/history.json"
            })
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();

    GitDiffInfo {
        is_git_repo: true,
        requested_base_ref: base_ref.to_string(),
        effective_base_ref: Some(effective_ref),
        stat,
        diff,
        untracked_files,
        truncated,
        total_chars,
        note,
    }
}

pub fn load_snapshots(project_dir: &Path) -> Vec<SnapshotRecord> {
    let p = agent_dir(project_dir).join(SNAPSHOTS_FILE);
    let Ok(raw) = fs::read_to_string(p) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_snapshots(project_dir: &Path, snapshots: &[SnapshotRecord]) -> Result<(), String> {
    ensure_workspace_initialized(project_dir)?;
    let p = agent_dir(project_dir).join(SNAPSHOTS_FILE);
    let text = serde_json::to_string_pretty(snapshots).map_err(|e| e.to_string())?;
    fs::write(p, text).map_err(|e| format!("保存快照记录失败：{e}"))
}

/// 创建非破坏性轻量 Git 快照（不改动 HEAD 与工作区）并记录到快照时间线。
pub fn create_git_snapshot(project_dir: &Path, label: &str) -> Option<SnapshotRecord> {
    if !is_git_repo(project_dir) {
        return None;
    }
    let head = get_git_head_short(project_dir);
    if head == "no-git" || head == "no-commit" {
        return None;
    }

    let stash_out = run_git(project_dir, &["stash", "create", label]).ok()?;
    let stash_sha = if stash_out.status.success() {
        String::from_utf8_lossy(&stash_out.stdout).trim().to_string()
    } else {
        String::new()
    };

    let (snapshot_ref, kind) = if !stash_sha.is_empty() {
        (stash_sha.chars().take(12).collect::<String>(), "working-tree")
    } else {
        (head.clone(), "clean-head")
    };

    let record = SnapshotRecord {
        id: format!("snap-{}", Local::now().format("%Y%m%d-%H%M%S")),
        label: if label.trim().is_empty() {
            "自动快照".into()
        } else {
            label.to_string()
        },
        snapshot_ref,
        base_head: head,
        kind: kind.to_string(),
        created_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
    };

    let mut list = load_snapshots(project_dir);
    list.insert(0, record.clone());
    list.truncate(30);
    let _ = save_snapshots(project_dir, &list);
    Some(record)
}

/// 安全回滚到历史快照（回滚前先自动备份当前状态，避免误操作丢代码）。
pub fn restore_git_snapshot(project_dir: &Path, snapshot_ref: &str) -> Result<String, String> {
    if !is_git_repo(project_dir) {
        return Err("当前目录不是 Git 仓库，无法执行快照回滚。".into());
    }
    let clean_ref = snapshot_ref.trim();
    if clean_ref.is_empty() || !clean_ref.chars().all(|c| c.is_ascii_hexdigit() || c == '~' || c == '^' || c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("非法的快照引用格式。".into());
    }

    // 回滚前先打一个保护快照，让回滚动作本身也可撤回
    let _ = create_git_snapshot(project_dir, &format!("回滚前自动备份 ({clean_ref})"));

    let out = run_git(project_dir, &["checkout", clean_ref, "--", "."])?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("快照回滚失败：{stderr}"));
    }
    Ok(format!("已将已跟踪文件恢复至快照 {clean_ref}（回滚前已自动留存备份快照）。"))
}

/// 为尚未使用 Git 的普通文件夹一键开启本地版本保护（git init + 忽略日志 + 初始基线提交）。
pub fn init_git_repository(project_dir: &Path) -> Result<String, String> {
    if is_git_repo(project_dir) {
        return Ok("当前文件夹已开启本地版本保护，无需重复初始化。".into());
    }

    let init_out = run_git(project_dir, &["init"])?;
    if !init_out.status.success() {
        let stderr = String::from_utf8_lossy(&init_out.stderr);
        return Err(format!("初始化本地版本保护失败（请确认本机已安装 Git）：{stderr}"));
    }

    // 若本机未配置全局 Git 身份，仅在当前目录写入本地默认署名，避免普通用户卡在 Author identity 报错
    let has_name = run_git(project_dir, &["config", "user.name"])
        .map(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false);
    if !has_name {
        let _ = run_git(project_dir, &["config", "user.name", "Vidar User"]);
    }
    let has_email = run_git(project_dir, &["config", "user.email"])
        .map(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false);
    if !has_email {
        let _ = run_git(project_dir, &["config", "user.email", "vidar@local"]);
    }

    ensure_gitignore_entry(project_dir)?;
    let _ = run_git(project_dir, &["add", "."]);

    // 尝试建立初始基线（空目录允许 --allow-empty），这样改动对比与快照立刻可用
    let commit_out = run_git(
        project_dir,
        &[
            "commit",
            "--allow-empty",
            "-m",
            "Initial workspace baseline (Vidar)",
        ],
    )?;
    if !commit_out.status.success() {
        let stderr = String::from_utf8_lossy(&commit_out.stderr);
        return Err(format!("已初始化版本库，但创建初始基线失败：{stderr}"));
    }

    Ok("已成功开启本地版本保护！现在每次修改都能清晰查看改动对比，也可以随时留存快照并回滚。".into())
}

/// 在系统文件管理器中打开项目文件夹，方便用户直接查看交付产物。
pub fn open_folder_in_explorer(project_dir: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("explorer")
            .arg(project_dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败：{e}"))?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(project_dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败：{e}"))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(project_dir)
            .spawn()
            .map_err(|e| format!("打开文件夹失败：{e}"))?;
    }
    Ok(())
}

/// 用户确认对当前交付非常满意：写入验收结项标记并清理未决 REVIEW.md 清单。
pub fn accept_current_delivery(project_dir: &Path, note: &str) -> Result<String, String> {
    ensure_workspace_initialized(project_dir)?;
    let head = get_git_head_short(project_dir);
    let now = Local::now().format("%Y-%m-%d %H:%M").to_string();
    let review_done = format!(
        "# Review Accepted (Base Commit: {head})\n\
         - [x] **已确认满意结项（{now}）**：{}\n",
        if note.trim().is_empty() {
            "用户对本轮交付成果非常满意，无需进一步修改。"
        } else {
            note.trim()
        }
    );
    write_state_file(project_dir, "REVIEW.md", &review_done)?;
    Ok("已确认验收！本轮交付成果已归档至项目目录与长期记忆。".into())
}

pub fn parse_decisions(markdown: &str) -> Vec<DecisionEntry> {
    let re = Regex::new(r"^\s*-\s*\*\*\[(D-\d+)\]\s*([0-9-]+)?\s*[—–-]?\s*([^*]*?)\*\*\s*[:：]\s*(.+)$")
        .expect("valid decision regex");
    let mut entries = Vec::new();
    for line in markdown.lines() {
        if let Some(cap) = re.captures(line) {
            let id = cap.get(1).map(|m| m.as_str().trim()).unwrap_or("").to_string();
            let date = cap.get(2).map(|m| m.as_str().trim()).unwrap_or("").to_string();
            let title = cap.get(3).map(|m| m.as_str().trim()).unwrap_or("").to_string();
            let body = cap.get(4).map(|m| m.as_str().trim()).unwrap_or("").to_string();
            entries.push(DecisionEntry {
                id,
                date,
                title: if title.is_empty() { "技术决策".into() } else { title },
                body,
                raw: line.to_string(),
            });
        }
    }
    entries
}

pub fn record_decision(
    project_dir: &Path,
    title: &str,
    decision: &str,
    rationale: &str,
) -> Result<DecisionEntry, String> {
    ensure_workspace_initialized(project_dir)?;
    let clean_title = title.trim();
    let clean_decision = decision.trim();
    let clean_rationale = rationale.trim();
    if clean_title.is_empty() || clean_decision.is_empty() {
        return Err("决策标题与内容均不能为空。".into());
    }

    let existing = read_state_file(project_dir, "DECISIONS.md");
    let id_re = Regex::new(r"\[D-(\d+)\]").expect("valid id regex");
    let max_num = id_re
        .captures_iter(&existing)
        .filter_map(|c| c.get(1)?.as_str().parse::<usize>().ok())
        .max()
        .unwrap_or(0);
    let next_id = format!("D-{:03}", max_num + 1);
    let today = Local::now().format("%Y-%m-%d").to_string();
    let rationale_text = if clean_rationale.is_empty() {
        "已拍板约束"
    } else {
        clean_rationale
    };
    let line = format!(
        "- **[{next_id}] {today} — {clean_title}**: {clean_decision} — *原因：{rationale_text}*"
    );
    let sep = if existing.is_empty() || existing.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let updated = format!("{existing}{sep}{line}\n");
    write_state_file(project_dir, "DECISIONS.md", &updated)?;

    Ok(DecisionEntry {
        id: next_id,
        date: today,
        title: clean_title.to_string(),
        body: format!("{clean_decision} — *原因：{rationale_text}*"),
        raw: line,
    })
}

pub fn prepare_clean_revision(
    project_dir: &Path,
    review_items: &[String],
    keep_items: &[String],
    suggestions: &[String],
) -> Result<RevisionPrepared, String> {
    ensure_workspace_initialized(project_dir)?;

    let must_fix: Vec<String> = review_items
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let opt: Vec<String> = suggestions
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let keeps: Vec<String> = keep_items
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    if must_fix.is_empty() && opt.is_empty() {
        return Err("请至少填写一条需要修改或优化的意见。".into());
    }

    let existing = read_state_file(project_dir, "REVIEW.md");
    let round_re = Regex::new(r"(?i)#\s*Review Round\s*#(\d+)").expect("valid round regex");
    let round_number = round_re
        .captures(&existing)
        .and_then(|c| c.get(1)?.as_str().parse::<usize>().ok())
        .map(|n| n + 1)
        .unwrap_or(1);

    let base_commit = get_git_head_short(project_dir);
    let mut lines = vec![format!(
        "# Review Round #{round_number} (Base Commit: {base_commit})"
    )];
    for item in &must_fix {
        lines.push(format!("- [ ] **必须修改**：{item}"));
    }
    for item in &opt {
        lines.push(format!("- [ ] **优化建议**：{item}"));
    }
    for item in &keeps {
        lines.push(format!("- [x] **已确认保留**：{item}"));
    }
    let review_md = format!("{}\n", lines.join("\n"));
    let review_path = write_state_file(project_dir, "REVIEW.md", &review_md)?;

    let suggested_context_files = get_git_status_files(project_dir)
        .into_iter()
        .filter(|f| !f.starts_with(".agent/") && project_dir.join(f).is_file())
        .collect();

    Ok(RevisionPrepared {
        round_number,
        base_commit,
        review_path: review_path.to_string_lossy().to_string(),
        review_md,
        suggested_context_files,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn write_handoff(
    project_dir: &Path,
    run_id: &str,
    worker: &str,
    changed_files: &[String],
    verification: &str,
    summary: &str,
    how_to_use: &str,
    open_risks: &str,
    max_summary_chars: usize,
) -> Result<PathBuf, String> {
    let flat_summary: String = summary.split_whitespace().collect::<Vec<_>>().join(" ");
    let bounded_summary = if flat_summary.chars().count() > max_summary_chars {
        let kept: String = flat_summary
            .chars()
            .take(max_summary_chars.saturating_sub(1).max(1))
            .collect();
        format!("{}…", kept.trim_end())
    } else if flat_summary.is_empty() {
        "工人已执行完毕，详见原始归档日志。".into()
    } else {
        flat_summary
    };

    let files_str = if changed_files.is_empty() {
        "`none`".into()
    } else {
        changed_files
            .iter()
            .map(|f| format!("`{f}`"))
            .collect::<Vec<_>>()
            .join(", ")
    };

    let clean_usage = how_to_use.trim();
    let usage_line = if clean_usage.is_empty() {
        String::new()
    } else {
        format!("- **How To Use**: {}\n", clean_usage.replace('\n', " "))
    };

    let content = format!(
        "# Latest Delivery Handoff\n\
         - **Run ID**: `{run_id}`\n\
         - **Worker**: `{worker}`\n\
         - **Changed Files**: {files_str}\n\
         - **Verification**: {}\n\
         - **Summary**: {bounded_summary}\n\
         {usage_line}\
         - **Open Risks**: {}\n",
        if verification.trim().is_empty() {
            "not reported"
        } else {
            verification.trim()
        },
        if open_risks.trim().is_empty() {
            "None"
        } else {
            open_risks.trim()
        }
    );
    write_state_file(project_dir, "HANDOFF.md", &content)
}

/// 提取项目文件的可读中文标题或用途说明，避免满屏英文文件名让普通用户一头雾水。
fn infer_display_title(path: &Path, name: &str, ext: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let known = match lower.as_str() {
        "readme.md" => Some("项目说明文档"),
        "agents.md" => Some("Agent 协作规范"),
        "package.json" => Some("前端依赖与脚本配置"),
        "cargo.toml" => Some("Rust 工程配置"),
        "pyproject.toml" => Some("Python 项目配置"),
        "tsconfig.json" => Some("TypeScript 编译配置"),
        "index.html" => Some("页面入口文件"),
        "license" => Some("开源协议"),
        _ => None,
    };
    if let Some(hint) = known {
        return hint.to_string();
    }

    if let Ok(raw) = fs::read(path) {
        let head = String::from_utf8_lossy(&raw[..raw.len().min(2048)]);
        if ext == "md" || ext == "markdown" {
            for line in head.lines().take(20) {
                let s = line.trim();
                if let Some(title) = s.strip_prefix("# ") {
                    let clean = title.trim();
                    if !clean.is_empty() {
                        return clean.chars().take(36).collect();
                    }
                }
            }
            return "Markdown 文档".into();
        }
        for line in head.lines().take(12) {
            let s = line.trim();
            for prefix in ["//!", "///", "//", "# ", "\"\"\"", "/*"] {
                if let Some(rest) = s.strip_prefix(prefix) {
                    let clean = rest
                        .trim()
                        .trim_end_matches("*/")
                        .trim_end_matches("\"\"\"")
                        .trim_start_matches('*')
                        .trim();
                    if clean.chars().count() >= 4 && !clean.starts_with("http") {
                        return clean.chars().take(36).collect();
                    }
                }
            }
        }
    }

    match ext {
        "ts" | "tsx" => "前端界面/逻辑文件".into(),
        "js" | "jsx" => "JavaScript 脚本".into(),
        "rs" => "Rust 后端模块".into(),
        "py" => "Python 脚本".into(),
        "css" => "界面样式表".into(),
        "json" | "toml" | "yaml" | "yml" => "配置文件".into(),
        "txt" => "纯文本笔记".into(),
        _ => "项目文件".into(),
    }
}

/// 扫描项目中的文档与常见文本/源码文件（供文档预览视图与上下文勾选使用，跳过大依赖目录与 .agent/runs）。
pub fn scan_project_doc_files(project_dir: &Path, limit: usize) -> Vec<DocFileInfo> {
    let mut results = Vec::new();
    let skip_dirs = [
        ".git",
        "node_modules",
        "target",
        ".venv",
        "venv",
        "dist",
        "build",
        "__pycache__",
        ".next",
        ".pytest_cache",
    ];
    let allowed_exts = [
        "md", "markdown", "txt", "rs", "ts", "tsx", "js", "jsx", "py", "json", "toml", "yaml",
        "yml", "css", "html", "sql", "sh", "ps1",
    ];

    fn walk(
        root: &Path,
        current: &Path,
        depth: usize,
        skip_dirs: &[&str],
        allowed_exts: &[&str],
        out: &mut Vec<DocFileInfo>,
        limit: usize,
    ) {
        if depth > 4 || out.len() >= limit {
            return;
        }
        let Ok(entries) = fs::read_dir(current) else {
            return;
        };
        let mut items: Vec<_> = entries.filter_map(|e| e.ok()).collect();
        items.sort_by_key(|e| e.file_name());

        for entry in items {
            if out.len() >= limit {
                break;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if skip_dirs.contains(&name.as_str()) {
                    continue;
                }
                if name == "runs"
                    && current
                        .file_name()
                        .map(|n| n == AGENT_DIR)
                        .unwrap_or(false)
                {
                    continue;
                }
                walk(root, &path, depth + 1, skip_dirs, allowed_exts, out, limit);
            } else if path.is_file() {
                let ext = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                if !allowed_exts.contains(&ext.as_str()) {
                    continue;
                }
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                if rel == ".agent/snapshots.json" || rel == ".agent/history.json" {
                    continue;
                }
                let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                let display_title = infer_display_title(&path, &name, &ext);
                out.push(DocFileInfo {
                    rel_path: rel,
                    name,
                    display_title,
                    size_bytes,
                    is_markdown: ext == "md" || ext == "markdown",
                });
            }
        }
    }

    walk(
        project_dir,
        project_dir,
        0,
        &skip_dirs,
        &allowed_exts,
        &mut results,
        limit,
    );

    // Markdown 文件排在前面，方便文档预览视图直接展示
    results.sort_by(|a, b| {
        b.is_markdown
            .cmp(&a.is_markdown)
            .then_with(|| a.rel_path.cmp(&b.rel_path))
    });
    results
}

/// 安全读取项目目录内的单个文本/Markdown 文件（严格拦截路径越界与敏感凭证文件）。
pub fn read_workspace_text_file(project_dir: &Path, rel_path: &str) -> Result<String, String> {
    let target = project_dir.join(rel_path);
    let canonical = fs::canonicalize(&target)
        .map_err(|e| format!("无法读取文件 '{rel_path}'：{e}"))?;
    let root_canon = fs::canonicalize(project_dir).map_err(|e| e.to_string())?;
    if !canonical.starts_with(&root_canon) {
        return Err("安全拦截：禁止读取项目目录之外的文件。".into());
    }
    let rel_norm = canonical
        .strip_prefix(&root_canon)
        .unwrap_or(&canonical)
        .to_string_lossy()
        .replace('\\', "/");
    if crate::context_packer::is_sensitive_rel_path(&rel_norm) {
        return Err("安全拦截：禁止直接预览 .git/ 或敏感密钥/凭证文件。".into());
    }
    let bytes = fs::read(&canonical).map_err(|e| format!("读取文件失败：{e}"))?;
    if bytes.len() > 512 * 1024 {
        return Err("文件超过 512 KB 预览上限。".into());
    }
    if bytes.iter().take(4096).any(|&b| b == 0) {
        return Err("二进制文件不支持文本预览。".into());
    }
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

pub fn list_recent_runs(project_dir: &Path, limit: usize) -> Vec<String> {
    let r_dir = runs_dir(project_dir);
    let Ok(entries) = fs::read_dir(r_dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    names.sort_by(|a, b| b.cmp(a));
    names.truncate(limit);
    names
}

/// 读取当前项目的持久化任务历程（置顶记录优先，其次按最新时间倒序）。
/// 若尚无 history.json 但已有历史 HANDOFF.md，自动兜底迁移出最近一次交付记录。
pub fn load_history(project_dir: &Path) -> Vec<HistoryRecord> {
    let p = agent_dir(project_dir).join(HISTORY_FILE);
    if p.is_file() {
        if let Ok(raw) = fs::read_to_string(&p) {
            if let Ok(mut records) = serde_json::from_str::<Vec<HistoryRecord>>(&raw) {
                records.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| b.timestamp.cmp(&a.timestamp)));
                return records;
            }
        }
    }

    // 兼容旧版项目：若曾交付过 HANDOFF.md，自动提取为一条可回看的历程卡
    let handoff = read_state_file(project_dir, "HANDOFF.md");
    if handoff.trim().is_empty() {
        return Vec::new();
    }
    let run_re = Regex::new(r"(?i)-\s*\*\*Run ID\*\*\s*:\s*`?([^`\n]+)`?").expect("valid run re");
    let worker_re = Regex::new(r"(?i)-\s*\*\*Worker\*\*\s*:\s*`?([^`\n]+)`?").expect("valid worker re");
    let sum_re = Regex::new(r"(?i)-\s*\*\*Summary\*\*\s*:\s*(.+)").expect("valid sum re");
    let usage_re = Regex::new(r"(?i)-\s*\*\*How To Use\*\*\s*:\s*(.+)").expect("valid usage re");
    let files_re = Regex::new(r"(?i)-\s*\*\*Changed Files\*\*\s*:\s*(.+)").expect("valid files re");

    let run_id = run_re
        .captures(&handoff)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .unwrap_or_else(|| "init".into());
    if run_id.eq_ignore_ascii_case("init") {
        return Vec::new();
    }
    let worker = worker_re
        .captures(&handoff)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .unwrap_or_else(|| "worker".into());
    let summary = sum_re
        .captures(&handoff)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .unwrap_or_default();
    let how_to_use = usage_re
        .captures(&handoff)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .unwrap_or_default();
    let changed_files: Vec<String> = files_re
        .captures(&handoff)
        .and_then(|c| c.get(1))
        .map(|m| {
            m.as_str()
                .split(',')
                .map(|s| s.trim().trim_matches('`').to_string())
                .filter(|s| !s.is_empty() && s != "none")
                .collect()
        })
        .unwrap_or_default();

    vec![HistoryRecord {
        id: format!("migrated-{run_id}"),
        timestamp: Local::now().format("%Y-%m-%d %H:%M").to_string(),
        kind: if worker.contains("swarm") {
            "swarm".into()
        } else {
            "implement".into()
        },
        title: summary.chars().take(32).collect::<String>(),
        goal: summary.clone(),
        provider: worker,
        model_used: String::new(),
        effort_used: String::new(),
        ok: true,
        cancelled: false,
        accepted: false,
        pinned: false,
        duration_sec: 0.0,
        summary,
        how_to_use,
        highlights: Vec::new(),
        changed_files,
        snapshot_ref: None,
        error: None,
        plan_proposal: None,
        run_log_path: String::new(),
    }]
}

fn save_history(project_dir: &Path, records: &[HistoryRecord]) -> Result<(), String> {
    ensure_workspace_initialized(project_dir)?;
    let p = agent_dir(project_dir).join(HISTORY_FILE);
    let text = serde_json::to_string_pretty(records).map_err(|e| e.to_string())?;
    fs::write(p, text).map_err(|e| format!("保存任务历程失败：{e}"))
}

pub fn append_history_record(project_dir: &Path, record: HistoryRecord) -> Result<(), String> {
    let mut list = load_history(project_dir);
    list.retain(|r| r.id != record.id);
    list.insert(0, record);
    // 保留全部置顶条目 + 最近 60 条非置顶历程
    let mut unpinned_seen = 0usize;
    list.retain(|r| {
        if r.pinned {
            true
        } else {
            unpinned_seen += 1;
            unpinned_seen <= 60
        }
    });
    save_history(project_dir, &list)
}

pub fn mark_history_accepted(project_dir: &Path, record_id: Option<&str>) -> Result<(), String> {
    let mut list = load_history(project_dir);
    if list.is_empty() {
        return Ok(());
    }
    if let Some(target_id) = record_id.filter(|s| !s.trim().is_empty()) {
        if let Some(item) = list.iter_mut().find(|r| r.id == target_id) {
            item.accepted = true;
            return save_history(project_dir, &list);
        }
    }
    // 默认标记最新一条执行/蜂群记录为已验收
    if let Some(item) = list
        .iter_mut()
        .find(|r| matches!(r.kind.as_str(), "implement" | "swarm"))
    {
        item.accepted = true;
        save_history(project_dir, &list)?;
    }
    Ok(())
}

pub fn toggle_history_pin(project_dir: &Path, record_id: &str) -> Result<Vec<HistoryRecord>, String> {
    let mut list = load_history(project_dir);
    if let Some(item) = list.iter_mut().find(|r| r.id == record_id) {
        item.pinned = !item.pinned;
        save_history(project_dir, &list)?;
    }
    Ok(load_history(project_dir))
}

pub fn delete_history_record(project_dir: &Path, record_id: &str) -> Result<Vec<HistoryRecord>, String> {
    let mut list = load_history(project_dir);
    list.retain(|r| r.id != record_id);
    save_history(project_dir, &list)?;
    Ok(load_history(project_dir))
}

pub fn inspect_workspace_state(project_dir: &Path) -> WorkspaceState {
    let initialized = agent_dir(project_dir).is_dir();
    let task_md = read_state_file(project_dir, "TASK.md");
    let decisions_md = read_state_file(project_dir, "DECISIONS.md");
    let review_md = read_state_file(project_dir, "REVIEW.md");
    let handoff_md = read_state_file(project_dir, "HANDOFF.md");
    let decisions = parse_decisions(&decisions_md);

    let project_name = project_dir
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| project_dir.to_string_lossy().to_string());

    WorkspaceState {
        project_dir: project_dir.to_string_lossy().to_string(),
        project_name,
        initialized,
        is_git_repo: is_git_repo(project_dir),
        git_branch: get_git_branch(project_dir),
        git_head: get_git_head_short(project_dir),
        changed_files: get_git_status_files(project_dir),
        task_md,
        decisions_md,
        review_md,
        handoff_md,
        decisions,
        doc_files: scan_project_doc_files(project_dir, 120),
        recent_runs: list_recent_runs(project_dir, 12),
        snapshots: load_snapshots(project_dir),
        history: load_history(project_dir),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn init_git(repo: &Path) {
        assert!(run_git(repo, &["init"]).unwrap().status.success());
        assert!(run_git(repo, &["config", "user.email", "dev@vidar.dev"])
            .unwrap()
            .status
            .success());
        assert!(run_git(repo, &["config", "user.name", "Vidar Dev"])
            .unwrap()
            .status
            .success());
    }

    #[test]
    fn lazy_init_decisions_revision_and_snapshot_rollback() {
        let dir = tempdir().unwrap();
        init_git(dir.path());
        fs::write(dir.path().join("README.md"), "# Demo\nv1\n").unwrap();
        run_git(dir.path(), &["add", "."]).unwrap();
        run_git(dir.path(), &["commit", "-m", "init"]).unwrap();

        ensure_workspace_initialized(dir.path()).unwrap();
        assert!(dir.path().join(".agent/TASK.md").is_file());
        assert!(fs::read_to_string(dir.path().join(".gitignore"))
            .unwrap()
            .contains(".agent/runs/"));

        let d1 = record_decision(dir.path(), "纸感视觉", "默认采用暖白浅色主题", "降低阅读疲劳").unwrap();
        let d2 = record_decision(dir.path(), "零重试", "命中 403/429 立即熔断", "保护订阅账号").unwrap();
        assert_eq!(d1.id, "D-001");
        assert_eq!(d2.id, "D-002");

        // 修改 README 并留快照，随后再改坏并回滚
        fs::write(dir.path().join("README.md"), "# Demo\nv2-good\n").unwrap();
        let snap = create_git_snapshot(dir.path(), "v2-good").unwrap();
        assert_eq!(snap.kind, "working-tree");

        fs::write(dir.path().join("README.md"), "# Demo\nv3-broken\n").unwrap();
        restore_git_snapshot(dir.path(), &snap.snapshot_ref).unwrap();
        let restored = fs::read_to_string(dir.path().join("README.md")).unwrap();
        assert!(restored.contains("v2-good"));

        let rev = prepare_clean_revision(
            dir.path(),
            &["补充快速上手章节".into()],
            &["保留标题不变".into()],
            &[],
        )
        .unwrap();
        assert_eq!(rev.round_number, 1);
        assert!(rev.review_md.contains("补充快速上手章节"));
        assert!(rev.review_md.contains("已确认保留"));
    }

    #[test]
    fn one_click_init_git_repository_works_on_plain_folder() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("notes.md"), "# 我的工作文档\n第一版\n").unwrap();
        assert!(!is_git_repo(dir.path()));

        let msg = init_git_repository(dir.path()).unwrap();
        assert!(msg.contains("已成功开启"));
        assert!(is_git_repo(dir.path()));
        assert_ne!(get_git_head_short(dir.path()), "no-commit");

        // 开启后修改文档即可产生 Diff 并支持手动快照
        fs::write(dir.path().join("notes.md"), "# 我的工作文档\n第二版\n").unwrap();
        let diff = get_git_diff(dir.path(), "HEAD", 20_000);
        assert!(diff.diff.contains("第二版"));
    }

    #[test]
    fn history_record_persists_pins_accepts_and_deletes() {
        let dir = tempdir().unwrap();
        ensure_workspace_initialized(dir.path()).unwrap();

        let rec = HistoryRecord {
            id: "run-001".into(),
            timestamp: "2026-12-30 15:50".into(),
            kind: "swarm".into(),
            title: "实现路径校验与发布方案".into(),
            goal: "实现路径校验并更新发布文档".into(),
            provider: "swarm ×3".into(),
            model_used: String::new(),
            effort_used: String::new(),
            ok: true,
            cancelled: false,
            accepted: false,
            pinned: false,
            duration_sec: 12.4,
            summary: "蜂群 3 路协同完成改动。".into(),
            how_to_use: "在项目目录运行 npm run dev 即可体验。".into(),
            highlights: vec!["完成校验".into()],
            changed_files: vec!["src/validator.ts".into()],
            snapshot_ref: None,
            error: None,
            plan_proposal: None,
            run_log_path: String::new(),
        };
        append_history_record(dir.path(), rec).unwrap();

        let loaded = load_history(dir.path());
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "run-001");

        mark_history_accepted(dir.path(), Some("run-001")).unwrap();
        assert!(load_history(dir.path())[0].accepted);

        let pinned = toggle_history_pin(dir.path(), "run-001").unwrap();
        assert!(pinned[0].pinned);

        let after_del = delete_history_record(dir.path(), "run-001").unwrap();
        assert!(after_del.is_empty());
    }
}
