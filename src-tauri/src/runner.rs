//! 官方未修改 CLI 异步流式执行器（tokio::process）。
//!
//! 特性：
//! - 支持自选模型（--model / -m）与推理强度（--effort / model#variant）。
//! - 默认不强制超时（timeout_sec == 0），支持用户随时一键取消并清理整个子进程树。
//! - 默认不自动刷屏留快照，改为按需留存或由用户显式开启。
//! - 策划模式自动解析可读的「预期效果 & 策划建议」提案卡，同时静默提取 TASK.md。
//! - 命中风控关键词立即熔断，绝不自动重试。

use crate::config::{resolve_provider_executable, strip_ansi_codes};
use crate::context_packer::pack_worker_context;
use crate::guardrails::GuardrailManager;
use crate::models::{
    CliMode, CrossReviewFinding, CrossReviewResult, EffortStyle, ExperienceMode, GitDiffInfo,
    PackedContext, PlanProposal, ProviderConfig, RoleSlotConfig, StreamLogEvent, SwarmLaneResult,
    SwarmRunResult, SwarmStreamEvent, WorkerRunResult,
};
use crate::workspace::{
    create_git_snapshot, ensure_workspace_initialized, get_git_diff, get_git_status_files,
    save_run_log, write_handoff, write_state_file,
};
use crate::worktree_swarm::{
    can_use_git_worktree, cleanup_swarm_worktrees, create_swarm_worktrees,
    merge_lane_into_main_workspace, IsolatedLaneWorktree,
};
use chrono::Local;
use regex::Regex;
use std::collections::HashSet;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::watch;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const WINDOWS_CREATEPROCESS_SAFE_LIMIT: usize = 24_000;
const WINDOWS_ARG_SAFE_LIMIT: usize = 4_000;

pub type LogEmitter = Arc<dyn Fn(StreamLogEvent) + Send + Sync>;
pub type SwarmEmitter = Arc<dyn Fn(SwarmStreamEvent) + Send + Sync>;
pub type SpillTaskpackFn<'a> = &'a dyn Fn(&str) -> Result<String, String>;

/// 清洗终端控制序列（ANSI CSI/OSC、\r 进度覆盖、退格符），根治 OpenCode 等 CLI 日志框花屏。
pub fn clean_terminal_line(raw: &str) -> Option<String> {
    let resolved_cr = raw.rsplit('\r').next().unwrap_or(raw);
    let no_ansi = strip_ansi_codes(resolved_cr);
    let cleaned: String = no_ansi
        .chars()
        .filter(|&c| c == '\t' || (!c.is_control()))
        .collect();
    let trimmed = cleaned.trim_end();
    // 跳过纯旋转动画字符或无意义空白帧
    let core = trimmed.trim();
    if core.is_empty()
        || matches!(
            core,
            "⠋" | "⠙" | "⠹" | "⠸" | "⠼" | "⠴" | "⠦" | "⠧" | "⠇" | "⠏" | "|" | "/" | "-" | "\\"
        )
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// 识别上游瞬时网络断流（绝不包含 403/429/ToS 等账号风控词），用于提示「一键断点续跑」或受控退避重试。
pub fn is_transient_network_error(output: &str) -> bool {
    let low = output.to_ascii_lowercase();
    const PATTERNS: &[&str] = &[
        "no response.create frame",
        "connection reset",
        "econnreset",
        "etimedout",
        "econnrefused",
        "unexpected eof",
        "broken pipe",
        "socket hang up",
        "stream disconnected",
        "502 bad gateway",
        "503 service unavailable",
        "504 gateway timeout",
        "overloaded_error",
        "upstream connect error",
    ];
    PATTERNS.iter().any(|p| low.contains(p))
}

#[allow(clippy::too_many_arguments)]
pub fn build_cli_invocation(
    provider: &ProviderConfig,
    executable: &str,
    role: &str,
    model: &str,
    effort: &str,
    prompt: &str,
    spill_taskpack_fn: Option<SpillTaskpackFn<'_>>,
) -> Result<(Vec<String>, Option<String>), String> {
    let mut argv = vec![executable.to_string()];
    if provider.command.len() > 1 {
        argv.extend(provider.command[1..].iter().cloned());
    }
    if let Some(flags) = provider.role_args.get(role) {
        argv.extend(flags.iter().cloned());
    }

    let clean_model = model.trim();
    let clean_effort = effort.trim();

    // 注入用户自选模型与推理强度（在 -p / prompt 之前，确保参数位置合法）
    match provider.effort_style {
        EffortStyle::Flag => {
            if !clean_model.is_empty() {
                if let Some(flag) = &provider.model_flag {
                    argv.push(flag.clone());
                    argv.push(clean_model.to_string());
                }
            }
            if !clean_effort.is_empty() {
                if let Some(flag) = &provider.effort_flag {
                    argv.push(flag.clone());
                    argv.push(clean_effort.to_string());
                }
            }
        }
        EffortStyle::ModelHash => {
            if !clean_model.is_empty() {
                if let Some(flag) = &provider.model_flag {
                    let combined = if !clean_effort.is_empty() && !clean_model.contains('#') {
                        format!("{clean_model}#{clean_effort}")
                    } else {
                        clean_model.to_string()
                    };
                    argv.push(flag.clone());
                    argv.push(combined);
                }
            }
        }
        EffortStyle::None => {
            if !clean_model.is_empty() {
                if let Some(flag) = &provider.model_flag {
                    argv.push(flag.clone());
                    argv.push(clean_model.to_string());
                }
            }
        }
    }

    match provider.mode {
        CliMode::Stdin => Ok((argv, Some(prompt.to_string()))),
        CliMode::StdinWithArg => {
            if let Some(flag) = &provider.stdin_prompt_flag {
                argv.push(flag.clone());
                let text = if provider.stdin_prompt_text.trim().is_empty() {
                    "请严格按照标准输入（stdin）中的任务包执行。".to_string()
                } else {
                    provider.stdin_prompt_text.clone()
                };
                argv.push(text);
            }
            Ok((argv, Some(prompt.to_string())))
        }
        CliMode::Arg => {
            let mut effective = prompt.to_string();
            if cfg!(windows) && prompt.len() > WINDOWS_CREATEPROCESS_SAFE_LIMIT {
                if let Some(spill) = spill_taskpack_fn {
                    let rel = spill(prompt)?;
                    effective = format!(
                        "任务包较长，已写入 `{rel}`。请仅读取该文件中的任务包并按其中指令执行，不要读取 .agent/runs/ 下的其他历史文件。"
                    );
                }
            }
            if let Some(flag) = &provider.prompt_flag {
                argv.push(flag.clone());
            }
            argv.push(effective);
            Ok((argv, None))
        }
        CliMode::StdinOrArg => {
            if cfg!(windows) || prompt.len() > WINDOWS_ARG_SAFE_LIMIT {
                Ok((argv, Some(prompt.to_string())))
            } else {
                if let Some(flag) = &provider.prompt_flag {
                    argv.push(flag.clone());
                }
                argv.push(prompt.to_string());
                Ok((argv, None))
            }
        }
    }
}

/// 解析策划师输出为面向普通用户的「预期效果 & 策划建议」提案卡 + 静默 TASK.md。
pub fn parse_plan_proposal(stdout_text: &str) -> PlanProposal {
    let task_re = Regex::new(r"(?is)<!--\s*TASK_MD_START\s*-->(.*?)<!--\s*TASK_MD_END\s*-->")
        .expect("valid task block re");
    let task_markdown = task_re
        .captures(stdout_text)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .unwrap_or_default();

    // 剔除隐藏 TASK_MD 块和 HANDOFF SUMMARY 块后解析人类可读章节
    let cleaned = task_re.replace_all(stdout_text, "").to_string();
    let handoff_re = Regex::new(r"(?is)###\s*HANDOFF SUMMARY.*").expect("valid handoff re");
    let human_body = handoff_re.replace_all(&cleaned, "").to_string();

    let mut expected_outcomes = Vec::new();
    let mut suggestions = Vec::new();
    let mut scope_lines = Vec::new();
    let mut section: Option<&str> = None;

    for raw in human_body.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("```") {
            continue;
        }
        if line.starts_with('#') || line.starts_with("**") {
            if line.contains("预期效果")
                || line.contains("方案要点")
                || line.to_ascii_lowercase().contains("expected")
            {
                section = Some("outcomes");
                continue;
            } else if line.contains("策划建议")
                || line.contains("风险与取舍")
                || line.contains("建议")
                || line.to_ascii_lowercase().contains("suggestion")
            {
                section = Some("suggestions");
                continue;
            } else if line.contains("涉及范围") || line.contains("改动范围") || line.to_ascii_lowercase().contains("scope") {
                section = Some("scope");
                continue;
            }
        }

        let item = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| {
                // 处理 "1. xxx" 编号列表
                let num_re = Regex::new(r"^\d+[\.、]\s*(.+)$").expect("valid num re");
                num_re
                    .captures(line)
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().trim().to_string())
                    .unwrap_or_else(|| line.to_string())
            });

        match section {
            Some("outcomes") => expected_outcomes.push(item),
            Some("suggestions") => suggestions.push(item),
            Some("scope") => scope_lines.push(item),
            _ => {}
        }
    }

    // 兜底：若模型输出未严格按标题分节，抽取前 3 条清晰句子作为预期效果，绝不向用户展示杂乱原始文本
    if expected_outcomes.is_empty() && suggestions.is_empty() {
        for line in human_body.lines() {
            let trimmed = line.trim().trim_start_matches(['-', '*', '#']).trim();
            if trimmed.chars().count() >= 6 && expected_outcomes.len() < 3 {
                expected_outcomes.push(trimmed.to_string());
            }
        }
    }

    let scope_summary = scope_lines.join(" ");
    let fallback_task = if task_markdown.is_empty() {
        human_body.trim().to_string()
    } else {
        task_markdown
    };

    PlanProposal {
        expected_outcomes,
        suggestions,
        scope_summary,
        task_markdown: fallback_task,
    }
}

pub fn extract_handoff_fields(
    stdout_text: &str,
    stderr_text: &str,
    max_summary_chars: usize,
) -> (String, String, String, String) {
    let mut verification = "not reported".to_string();
    let mut summary = String::new();
    let mut how_to_use_lines: Vec<String> = Vec::new();
    let mut open_risks = "None".to_string();

    let block_re = Regex::new(r"(?is)###\s*HANDOFF SUMMARY\s*(.*)").expect("valid summary regex");
    if let Some(cap) = block_re.captures(stdout_text) {
        let block = cap
            .get(1)
            .map(|m| m.as_str())
            .unwrap_or("")
            .replace("```text", "")
            .replace("```", "");
        fn split_val(raw: &str) -> &str {
            raw.split_once(':')
                .or_else(|| raw.split_once('：'))
                .map(|(_, r)| r.trim())
                .unwrap_or("")
        }
        let mut active_field = "";
        for line in block.lines() {
            let s = line.trim();
            if s.is_empty() {
                continue;
            }
            let low = s.to_ascii_lowercase();
            if low.starts_with("verification:") || s.starts_with("验证:") || s.starts_with("验证：") {
                active_field = "verification";
                let v = split_val(s);
                if !v.is_empty() {
                    verification = v.to_string();
                }
            } else if low.starts_with("summary:") || s.starts_with("总结:") || s.starts_with("总结：") {
                active_field = "summary";
                summary = split_val(s).to_string();
            } else if low.starts_with("how to use:")
                || s.starts_with("怎么用:")
                || s.starts_with("怎么用：")
                || s.starts_with("使用方式:")
                || s.starts_with("使用方式：")
                || s.starts_with("使用方法:")
                || s.starts_with("使用方法：")
            {
                active_field = "how_to_use";
                let v = split_val(s);
                if !v.is_empty() {
                    how_to_use_lines.push(v.to_string());
                }
            } else if low.starts_with("open risks:") || s.starts_with("风险:") || s.starts_with("风险：") {
                active_field = "open_risks";
                let r = split_val(s);
                if !r.is_empty() {
                    open_risks = r.to_string();
                }
            } else if active_field == "how_to_use" {
                how_to_use_lines.push(s.to_string());
            } else if active_field == "summary" && !summary.is_empty() {
                summary.push(' ');
                summary.push_str(s);
            }
        }
    }

    if summary.is_empty() {
        let source = if !stdout_text.trim().is_empty() {
            stdout_text
        } else {
            stderr_text
        };
        let picked: Vec<&str> = source
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty() && !l.starts_with("```") && !l.starts_with("<!--"))
            .take(5)
            .collect();
        summary = picked.join(" ");
    }

    let flat: String = summary.split_whitespace().collect::<Vec<_>>().join(" ");
    let bounded = if flat.chars().count() > max_summary_chars {
        let clipped: String = flat
            .chars()
            .take(max_summary_chars.saturating_sub(1).max(1))
            .collect();
        format!("{}…", clipped.trim_end())
    } else if flat.is_empty() {
        "执行已完成，详见原始归档日志。".into()
    } else {
        flat
    };

    let raw_usage = how_to_use_lines.join("\n").trim().to_string();
    let bounded_usage = if raw_usage.chars().count() > 500 {
        let clipped: String = raw_usage.chars().take(499).collect();
        format!("{}…", clipped.trim_end())
    } else {
        raw_usage
    };

    (bounded, verification, bounded_usage, open_risks)
}

pub fn parse_cross_review_findings(report: &str) -> Vec<CrossReviewFinding> {
    let mut findings = Vec::new();
    let mut current: Option<&str> = None;

    for raw in report.lines() {
        let line = raw.trim();
        let low = line.to_ascii_lowercase();
        if line.starts_with('#') || line.starts_with("**") {
            if low.contains("blocker") || line.contains("阻塞") || line.contains("必须修") {
                current = Some("blocker");
                continue;
            } else if low.contains("suggestion") || line.contains("优化") || line.contains("建议") {
                current = Some("suggestion");
                continue;
            } else if low.contains("verified") || line.contains("已验证") || line.contains("达标") {
                current = Some("verified");
                continue;
            } else if low.contains("handoff summary") {
                current = None;
                continue;
            }
        }

        if let Some(sev) = current {
            let item = line
                .strip_prefix("- ")
                .or_else(|| line.strip_prefix("* "))
                .map(|s| s.trim());
            if let Some(text) = item {
                if !text.is_empty() && text != "无" && !text.eq_ignore_ascii_case("none") {
                    findings.push(CrossReviewFinding {
                        severity: sev.to_string(),
                        text: text.to_string(),
                    });
                }
            }
        }
    }
    findings
}

/// OpenCode 强制使用独立私有服务（--standalone），禁止附着桌面端共享后台服务。
/// 否则 CLI 退出后，共享服务里派生的子代理仍会继续运行，导致急停失效与幽灵循环。
pub fn enforce_opencode_standalone(provider_id: &str, argv: &mut Vec<String>) {
    if provider_id != "opencode" || argv.is_empty() {
        return;
    }
    if argv.iter().any(|a| a == "--standalone" || a == "--server") {
        return;
    }
    argv.insert(1, "--standalone".into());
}

/// 同步强制终结指定 PID 及其全部子孙进程树（供窗口关闭退出钩子与急停双保险调用）。
pub fn kill_pid_tree_sync(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill")
            .args(["-9", &format!("-{pid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

pub fn kill_all_tracked_pids(active_pids: &Arc<Mutex<HashSet<u32>>>) {
    let pids: Vec<u32> = if let Ok(mut guard) = active_pids.lock() {
        guard.drain().collect()
    } else {
        Vec::new()
    };
    for pid in pids {
        kill_pid_tree_sync(pid);
    }
}

async fn kill_child_process_tree(child: &mut tokio::process::Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        let mut tk = Command::new("taskkill");
        tk.args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        let _ = tk.status().await;
    }
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        let _ = Command::new("kill")
            .args(["-9", &format!("-{pid}")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    let _ = child.kill().await;
}

#[allow(clippy::too_many_arguments)]
fn format_run_log(
    run_id: &str,
    provider: &str,
    model: &str,
    effort: &str,
    role: &str,
    project_dir: &Path,
    argv_preview: &[String],
    packed: &PackedContext,
    exit_code: Option<i32>,
    duration_sec: f64,
    stdout_text: &str,
    stderr_text: &str,
    note: &str,
) -> String {
    let included = if packed.included_files.is_empty() {
        "- 无".to_string()
    } else {
        packed
            .included_files
            .iter()
            .map(|f| format!("- `{f}`"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let skipped = if packed.skipped_files.is_empty() {
        "- 无".to_string()
    } else {
        packed
            .skipped_files
            .iter()
            .map(|s| format!("- `{}`: {}", s.path, s.reason))
            .collect::<Vec<_>>()
            .join("\n")
    };

    format!(
        "# Vidar Worker Run Log: `{run_id}`\n\n\
         - **Timestamp**: {}\n\
         - **Provider**: `{provider}` (model=`{}`, effort=`{}`)\n\
         - **Role**: `{role}`\n\
         - **Project Dir**: `{}`\n\
         - **Command**: `{:?}`\n\
         - **Exit Code**: `{:?}`\n\
         - **Duration**: `{duration_sec:.2}s`\n\
         - **Prompt Chars / Est. Tokens**: `{}` / `~{}`\n\
         {}\n\
         ## Included Whitelist Files\n{included}\n\n\
         ## Skipped / Blocked Files\n{skipped}\n\n\
         ## Raw STDOUT\n```text\n{}\n```\n\n\
         ## Raw STDERR\n```text\n{}\n```\n",
        Local::now().format("%Y-%m-%d %H:%M:%S"),
        if model.is_empty() { "default" } else { model },
        if effort.is_empty() { "default" } else { effort },
        project_dir.display(),
        argv_preview,
        exit_code,
        packed.char_count,
        packed.estimated_tokens,
        if note.is_empty() {
            String::new()
        } else {
            format!("- **Note**: {note}\n")
        },
        if stdout_text.is_empty() {
            "(empty)"
        } else {
            stdout_text
        },
        if stderr_text.is_empty() {
            "(empty)"
        } else {
            stderr_text
        }
    )
}

#[allow(clippy::too_many_arguments)]
pub async fn dispatch_worker(
    project_dir: &Path,
    provider: &ProviderConfig,
    role: &str,
    model: &str,
    effort: &str,
    experience_mode: &ExperienceMode,
    context_files: &[String],
    extra_instruction: &str,
    diff_info: Option<&GitDiffInfo>,
    include_review: bool,
    update_handoff: bool,
    auto_snapshot_before_run: bool,
    auto_retry_transient: bool,
    opencode_clean_config_dir: Option<&Path>,
    project_map_context: Option<&str>,
    warm_handoff_context: Option<&str>,
    planner_memory_context: Option<&str>,
    shared_skills_context: Option<&str>,
    mounted_skills: Vec<String>,
    guardrails: &GuardrailManager,
    circuit_breaker_keywords: &[String],
    active_pids: Option<Arc<Mutex<HashSet<u32>>>>,
    mut cancel_rx: Option<watch::Receiver<bool>>,
    emitter: Option<LogEmitter>,
) -> WorkerRunResult {
    let run_id = format!("{}-{}-{}", Local::now().format("%Y%m%d-%H%M%S"), role, provider.id);
    let started = Instant::now();

    let emit_status = |msg: &str| {
        if let Some(ref cb) = emitter {
            cb(StreamLogEvent {
                run_id: run_id.clone(),
                provider: provider.id.clone(),
                role: role.to_string(),
                stream: "status".into(),
                line: msg.to_string(),
            });
        }
    };

    let make_fail = |summary: String,
                     verification: &str,
                     error: String,
                     cb_tripped: bool,
                     cancelled: bool| WorkerRunResult {
        ok: false,
        cancelled,
        run_id: run_id.clone(),
        provider: provider.id.clone(),
        model_used: model.to_string(),
        effort_used: effort.to_string(),
        role: role.to_string(),
        exit_code: None,
        duration_sec: (started.elapsed().as_secs_f64() * 100.0).round() / 100.0,
        summary,
        how_to_use: String::new(),
        verification: verification.to_string(),
        open_risks: error.clone(),
        changed_files: get_git_status_files(project_dir),
        run_log_path: String::new(),
        handoff_path: String::new(),
        snapshot_ref: None,
        prompt_char_count: 0,
        estimated_tokens: 0,
        error: Some(error),
        circuit_breaker_tripped: cb_tripped,
        transient_disconnect: false,
        mounted_skills: mounted_skills.clone(),
        output_preview: String::new(),
        plan_proposal: None,
    };

    if let Err(cb_err) = guardrails.check_circuit_breaker(&provider.id) {
        return make_fail(
            format!("Provider '{}' 处于熔断保护状态，已拒绝派发。", provider.id),
            "blocked by circuit breaker",
            cb_err,
            true,
            false,
        );
    }

    let Some(exec_path) = resolve_provider_executable(provider) else {
        let missing = provider
            .command
            .first()
            .cloned()
            .unwrap_or_else(|| provider.id.clone());
        let err = format!(
            "未在本机找到官方 CLI '{}'（{}）。请先安装该官方 CLI 或在角色设置中指定正确路径。",
            missing, provider.display_name
        );
        return make_fail(err.clone(), "cli not found", err, false, false);
    };

    if let Err(e) = ensure_workspace_initialized(project_dir) {
        return make_fail(e.clone(), "init error", e, false, false);
    }

    // 仅在用户显式启用「执行前自动快照」时才自动留存，默认不刷屏留快照
    let pre_snapshot = if role == "implement" && auto_snapshot_before_run {
        emit_status("正在按设置创建执行前轻量快照…");
        create_git_snapshot(project_dir, &format!("执行前快照 ({})", provider.id))
    } else {
        None
    };

    emit_status("正在按白名单拼装干净任务包（附零 Token 项目地图）…");
    let packed = pack_worker_context(
        project_dir,
        role,
        experience_mode,
        context_files,
        extra_instruction,
        diff_info,
        include_review,
        project_map_context,
        warm_handoff_context,
        planner_memory_context,
        shared_skills_context,
        120_000,
        30_000,
    );

    let spill_fn = |full_prompt: &str| -> Result<String, String> {
        let p = save_run_log(project_dir, &format!("{run_id}-taskpack"), full_prompt)?;
        Ok(p.strip_prefix(project_dir)
            .unwrap_or(&p)
            .to_string_lossy()
            .replace('\\', "/"))
    };

    let (mut argv, stdin_payload) = match build_cli_invocation(
        provider,
        &exec_path.to_string_lossy(),
        role,
        model,
        effort,
        &packed.prompt,
        Some(&spill_fn),
    ) {
        Ok(v) => v,
        Err(e) => return make_fail(e.clone(), "build command error", e, false, false),
    };
    enforce_opencode_standalone(&provider.id, &mut argv);

    let mut argv_preview = argv.clone();
    if stdin_payload.is_none() && !argv_preview.is_empty() {
        if let Some(last) = argv_preview.last_mut() {
            *last = "<prompt>".into();
        }
    }

    let model_hint = if model.trim().is_empty() {
        "默认模型".to_string()
    } else if effort.trim().is_empty() {
        model.trim().to_string()
    } else {
        format!("{} · {}", model.trim(), effort.trim())
    };
    let max_attempts: usize = if auto_retry_transient { 3 } else { 1 };
    let mut exit_code: Option<i32> = None;
    let mut timed_out = false;
    let mut cancelled = false;
    let mut stdout_text = String::new();
    let mut stderr_text = String::new();

    for attempt in 1..=max_attempts {
        if attempt == 1 {
            emit_status(&format!(
                "正在启动 {}（{}）…",
                provider.display_name, model_hint
            ));
        } else {
            let backoff_sec = (attempt as u64) * 3;
            emit_status(&format!(
                "检测到上游瞬时网络断流，等待 {backoff_sec}s 后进行第 {attempt}/{max_attempts} 次温和续跑…"
            ));
            tokio::time::sleep(Duration::from_secs(backoff_sec)).await;
        }

        let _slot = match guardrails
            .acquire_slot(&provider.id, provider.max_concurrency, provider.cooldown_sec)
            .await
        {
            Ok(s) => s,
            Err(err) => return make_fail(err.clone(), "blocked by guardrail", err, true, false),
        };

        let mut cmd = Command::new(&argv[0]);
        if argv.len() > 1 {
            cmd.args(&argv[1..]);
        }
        cmd.current_dir(project_dir)
            .stdin(if stdin_payload.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        #[cfg(unix)]
        {
            cmd.process_group(0);
        }
        if provider.id == "opencode" {
            if let Some(clean_dir) = opencode_clean_config_dir {
                cmd.env("OPENCODE_CONFIG_DIR", clean_dir);
            }
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let err = format!("启动官方 CLI 失败：{e}");
                return make_fail(err.clone(), "spawn error", err, false, false);
            }
        };
        let spawned_pid = child.id();
        if let (Some(pid), Some(pid_set)) = (spawned_pid, active_pids.as_ref()) {
            if let Ok(mut g) = pid_set.lock() {
                g.insert(pid);
            }
        }

        if let (Some(mut child_stdin), Some(payload)) = (child.stdin.take(), stdin_payload.as_ref()) {
            let _ = child_stdin.write_all(payload.as_bytes()).await;
            let _ = child_stdin.shutdown().await;
        }

        let stdout_pipe = child.stdout.take().expect("stdout piped");
        let stderr_pipe = child.stderr.take().expect("stderr piped");

        let run_id_out = run_id.clone();
        let prov_out = provider.id.clone();
        let role_out = role.to_string();
        let emit_out = emitter.clone();

        let mut stdout_task = tokio::spawn(async move {
            let mut lines = BufReader::new(stdout_pipe).lines();
            let mut buf = String::new();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(clean) = clean_terminal_line(&line) {
                    if let Some(ref cb) = emit_out {
                        cb(StreamLogEvent {
                            run_id: run_id_out.clone(),
                            provider: prov_out.clone(),
                            role: role_out.clone(),
                            stream: "stdout".into(),
                            line: clean.clone(),
                        });
                    }
                    buf.push_str(&clean);
                    buf.push('\n');
                }
            }
            buf
        });

        let run_id_err = run_id.clone();
        let prov_err = provider.id.clone();
        let role_err = role.to_string();
        let emit_err = emitter.clone();

        let mut stderr_task = tokio::spawn(async move {
            let mut lines = BufReader::new(stderr_pipe).lines();
            let mut buf = String::new();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(clean) = clean_terminal_line(&line) {
                    if let Some(ref cb) = emit_err {
                        cb(StreamLogEvent {
                            run_id: run_id_err.clone(),
                            provider: prov_err.clone(),
                            role: role_err.clone(),
                            stream: "stderr".into(),
                            line: clean.clone(),
                        });
                    }
                    buf.push_str(&clean);
                    buf.push('\n');
                }
            }
            buf
        });

        exit_code = None;
        timed_out = false;
        cancelled = false;

        let cancel_fut = async {
            if let Some(ref mut rx) = cancel_rx {
                if *rx.borrow() {
                    return;
                }
                while rx.changed().await.is_ok() {
                    if *rx.borrow() {
                        return;
                    }
                }
            }
            std::future::pending::<()>().await;
        };

        if provider.timeout_sec > 0 {
            let timeout_fut = tokio::time::sleep(Duration::from_secs(provider.timeout_sec));
            tokio::select! {
                status_res = child.wait() => {
                    if let Ok(status) = status_res {
                        exit_code = status.code();
                    }
                }
                _ = cancel_fut => {
                    cancelled = true;
                    kill_child_process_tree(&mut child).await;
                }
                _ = timeout_fut => {
                    timed_out = true;
                    kill_child_process_tree(&mut child).await;
                }
            }
        } else {
            tokio::select! {
                status_res = child.wait() => {
                    if let Ok(status) = status_res {
                        exit_code = status.code();
                    }
                }
                _ = cancel_fut => {
                    cancelled = true;
                    kill_child_process_tree(&mut child).await;
                }
            }
        }

        if let (Some(pid), Some(pid_set)) = (spawned_pid, active_pids.as_ref()) {
            if let Ok(mut g) = pid_set.lock() {
                g.remove(&pid);
            }
        }

        // 急停后进程树可能已被终止，但仍有孙进程短暂持有 stdout/stderr 管道句柄；
        // 给收尾读取设上限，避免 UI 卡在“正在停止”永远不返回。
        let joined_readers = tokio::time::timeout(Duration::from_secs(5), async {
            let out = (&mut stdout_task).await.unwrap_or_default();
            let err = (&mut stderr_task).await.unwrap_or_default();
            (out, err)
        })
        .await;
        match joined_readers {
            Ok((out, err)) => {
                stdout_text = out;
                stderr_text = err;
            }
            Err(_) => {
                stdout_task.abort();
                stderr_task.abort();
                stdout_text.clear();
                stderr_text.clear();
            }
        }

        if cancelled || timed_out || exit_code == Some(0) {
            break;
        }

        // 先检查是否命中风控词：若命中风控绝不重试，直接跳出进入熔断流程
        let probe_combined = format!("{stdout_text}\n{stderr_text}");
        let hit_cb_keyword = circuit_breaker_keywords
            .iter()
            .any(|kw| !kw.trim().is_empty() && probe_combined.to_ascii_lowercase().contains(&kw.to_ascii_lowercase()));
        if hit_cb_keyword || !is_transient_network_error(&probe_combined) || attempt >= max_attempts {
            break;
        }
    }
    let duration_sec = (started.elapsed().as_secs_f64() * 100.0).round() / 100.0;

    let status_note = if cancelled {
        "任务已由你手动停止。".to_string()
    } else if timed_out {
        format!(
            "执行达到自定义上限（{} 秒），子进程已停止。",
            provider.timeout_sec
        )
    } else {
        String::new()
    };

    let log_content = format_run_log(
        &run_id,
        &provider.id,
        model,
        effort,
        role,
        project_dir,
        &argv_preview,
        &packed,
        exit_code,
        duration_sec,
        &stdout_text,
        &stderr_text,
        &status_note,
    );
    let log_path = save_run_log(project_dir, &run_id, &log_content)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();

    if cancelled || timed_out {
        return WorkerRunResult {
            ok: false,
            cancelled,
            run_id,
            provider: provider.id.clone(),
            model_used: model.to_string(),
            effort_used: effort.to_string(),
            role: role.to_string(),
            exit_code: None,
            duration_sec,
            summary: status_note.clone(),
            how_to_use: String::new(),
            verification: if cancelled {
                "cancelled by user".into()
            } else {
                format!("timeout ({}s)", provider.timeout_sec)
            },
            open_risks: if cancelled {
                "None".into()
            } else {
                status_note.clone()
            },
            changed_files: get_git_status_files(project_dir),
            run_log_path: log_path,
            handoff_path: String::new(),
            snapshot_ref: pre_snapshot.map(|s| s.snapshot_ref),
            prompt_char_count: packed.char_count,
            estimated_tokens: packed.estimated_tokens,
            error: if cancelled { None } else { Some(status_note) },
            circuit_breaker_tripped: false,
            transient_disconnect: false,
            mounted_skills: mounted_skills.clone(),
            output_preview: stdout_text.chars().take(4000).collect(),
            plan_proposal: None,
        };
    }

    // 风控关键词立即熔断检测（严禁自动重试）
    let combined = format!("{stdout_text}\n{stderr_text}");
    if let Err(cb_rec) = guardrails.inspect_output_and_trip(
        &provider.id,
        &combined,
        circuit_breaker_keywords,
        Some(log_path.clone()),
    ) {
        let err = format!(
            "[触发风控熔断 — 已立即停止且禁止重试] 命中关键词 '{}'。\n原始报错节选：{}",
            cb_rec.matched_keyword, cb_rec.raw_excerpt
        );
        return WorkerRunResult {
            ok: false,
            cancelled: false,
            run_id,
            provider: provider.id.clone(),
            model_used: model.to_string(),
            effort_used: effort.to_string(),
            role: role.to_string(),
            exit_code,
            duration_sec,
            summary: format!("触发风控熔断（{}），已停止且未重试。", cb_rec.matched_keyword),
            how_to_use: String::new(),
            verification: "circuit breaker tripped".into(),
            open_risks: err.clone(),
            changed_files: get_git_status_files(project_dir),
            run_log_path: log_path,
            handoff_path: String::new(),
            snapshot_ref: pre_snapshot.map(|s| s.snapshot_ref),
            prompt_char_count: packed.char_count,
            estimated_tokens: packed.estimated_tokens,
            error: Some(err),
            circuit_breaker_tripped: true,
            transient_disconnect: false,
            mounted_skills: mounted_skills.clone(),
            output_preview: String::new(),
            plan_proposal: None,
        };
    }

    let (summary, verification, how_to_use, mut open_risks) =
        extract_handoff_fields(&stdout_text, &stderr_text, 280);
    let changed_files = get_git_status_files(project_dir);
    let ok = exit_code == Some(0);
    let transient_disconnect = !ok && is_transient_network_error(&combined);

    let plan_proposal = if ok && role == "plan" {
        let proposal = parse_plan_proposal(&stdout_text);
        if !proposal.task_markdown.trim().is_empty() {
            let _ = write_state_file(project_dir, "TASK.md", &proposal.task_markdown);
        }
        Some(proposal)
    } else {
        None
    };

    let error_msg = if ok {
        None
    } else {
        let tail_src = if !stderr_text.trim().is_empty() {
            stderr_text.trim()
        } else {
            stdout_text.trim()
        };
        let tail: String = tail_src.chars().take(420).collect();
        let msg = format!("CLI 退出码非 0（{exit_code:?}）：{tail}");
        if open_risks == "None" {
            open_risks = msg.clone();
        }
        Some(msg)
    };

    let handoff_path = if update_handoff {
        write_handoff(
            project_dir,
            &run_id,
            &format!("{}-{role}", provider.id),
            &changed_files,
            if ok { &verification } else { "failed" },
            &summary,
            &how_to_use,
            &open_risks,
            280,
        )
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
    } else {
        String::new()
    };

    let preview: String = stdout_text.trim().chars().take(8000).collect();

    WorkerRunResult {
        ok,
        cancelled: false,
        run_id,
        provider: provider.id.clone(),
        model_used: model.to_string(),
        effort_used: effort.to_string(),
        role: role.to_string(),
        exit_code,
        duration_sec,
        summary,
        how_to_use,
        verification: if ok {
            verification
        } else {
            format!("failed ({exit_code:?})")
        },
        open_risks,
        changed_files,
        run_log_path: log_path,
        handoff_path,
        snapshot_ref: pre_snapshot.map(|s| s.snapshot_ref),
        prompt_char_count: packed.char_count,
        estimated_tokens: packed.estimated_tokens,
        error: error_msg,
        circuit_breaker_tripped: false,
        transient_disconnect,
        mounted_skills,
        output_preview: preview,
        plan_proposal,
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn run_cross_review(
    project_dir: &Path,
    provider: &ProviderConfig,
    model: &str,
    effort: &str,
    experience_mode: &ExperienceMode,
    base_ref: &str,
    extra_instruction: &str,
    auto_retry_transient: bool,
    opencode_clean_config_dir: Option<&Path>,
    guardrails: &GuardrailManager,
    circuit_breaker_keywords: &[String],
    active_pids: Option<Arc<Mutex<HashSet<u32>>>>,
    cancel_rx: Option<watch::Receiver<bool>>,
    emitter: Option<LogEmitter>,
) -> CrossReviewResult {
    let diff_info = get_git_diff(project_dir, base_ref, 40_000);
    let instruction = if extra_instruction.trim().is_empty() {
        "请只读审查以上代码或文档改动，严格按 Blockers / Suggestions / Verified 三个小节给出结论。"
            .to_string()
    } else {
        format!(
            "请只读审查以上改动并按 Blockers / Suggestions / Verified 分级输出。补充关注点：{}",
            extra_instruction.trim()
        )
    };

    let run = dispatch_worker(
        project_dir,
        provider,
        "review",
        model,
        effort,
        experience_mode,
        &[],
        &instruction,
        Some(&diff_info),
        false,
        false,
        false,
        auto_retry_transient,
        opencode_clean_config_dir,
        None,
        None,
        None,
        None,
        Vec::new(),
        guardrails,
        circuit_breaker_keywords,
        active_pids,
        cancel_rx,
        emitter,
    )
    .await;

    let report = if !run.output_preview.is_empty() {
        run.output_preview.clone()
    } else {
        run.summary.clone()
    };
    let findings = parse_cross_review_findings(&report);

    CrossReviewResult {
        run,
        base_ref: diff_info
            .effective_base_ref
            .unwrap_or_else(|| base_ref.to_string()),
        diff_stat: diff_info.stat,
        diff_truncated: diff_info.truncated,
        findings,
        report_markdown: report,
    }
}

pub struct SwarmLaneSpec {
    lane_id: usize,
    title: String,
    role: &'static str,
    focus_prompt: String,
    provider: ProviderConfig,
    model: String,
    effort: String,
}

/// 将本轮目标/TASK.md 拆分为 N 个互不重叠的纯执行子任务（全员 implement 施工，绝不混入 plan/review）。
pub fn split_swarm_subtasks(base_instruction: &str, lane_count: usize) -> Vec<(String, String)> {
    let clamped = lane_count.clamp(2, 4);
    let bullet_re = Regex::new(r"^(?:[-*•]|\d+[\.、\)])\s+(.+)$").expect("valid bullet re");

    // 优先抽取 TASK.md 或用户指令中已列出的要点/子项做均匀切分
    let extracted_items: Vec<String> = base_instruction
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("<!--"))
        .filter_map(|l| bullet_re.captures(l).map(|c| c[1].trim().to_string()))
        .filter(|item| {
            let low = item.to_ascii_lowercase();
            !low.starts_with("**goal**")
                && !low.starts_with("**scope")
                && !low.starts_with("**acceptance")
                && item.chars().count() >= 5
        })
        .collect();

    if extracted_items.len() >= clamped {
        let mut buckets: Vec<Vec<String>> = vec![Vec::new(); clamped];
        for (i, item) in extracted_items.into_iter().enumerate() {
            buckets[i % clamped].push(item);
        }
        return buckets
            .into_iter()
            .enumerate()
            .map(|(idx, items)| {
                let first_preview: String = items[0].chars().take(18).collect();
                let title = format!("子任务 #{} · {}", idx + 1, first_preview);
                let list_md = items
                    .iter()
                    .map(|x| format!("- {x}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                let prompt = format!(
                    "你是 Swarm 并发执行团队的【子代理 #{}/{}】（纯执行施工角色）。\n\
                     防打架硬规矩：\n\
                     1. 其他子代理正在并行开发其余模块，请**严格只修改你负责的子任务文件范围**，不要改写无关模块或公共入口；\n\
                     2. **严禁启动 GUI 桌面窗口自动化测试、截屏循环或常驻后台服务**（避免多子代理抢占窗口焦点与端口，GUI/端到端验证统一留待合并后执行一次）；仅运行快速单测或静态编译检查即可。\n\n\
                     ### 你专属负责的子任务\n{list_md}\n\n\
                     ### 全局目标背景（只读参考）\n{base_instruction}",
                    idx + 1,
                    clamped
                );
                (title, prompt)
            })
            .collect();
    }

    // 兜底：若目标为单句大需求，按工程职责横向切分为 N 个互补且低冲突的执行分片
    let slice_templates: [(&str, &str); 4] = [
        (
            "子任务 #1 · 核心逻辑与数据层实现",
            "聚焦完成核心业务逻辑、数据结构或后端接口实现，确保代码干净、可编译并导出清晰接口给其他模块调用。",
        ),
        (
            "子任务 #2 · 交互界面与集成适配",
            "聚焦完成前端页面/组件、命令行入口或外部模块集成适配，严格复用核心接口，不要重复实现或覆盖核心层内部逻辑。",
        ),
        (
            "子任务 #3 · 单元测试与边界校验",
            "聚焦补充针对性的单元测试、空值/异常边界防护与构建验证脚本，确保改动零回归且不破坏现有接口。",
        ),
        (
            "子任务 #4 · 配置清理与使用文档",
            "聚焦完善配置文件、错误提示文案与 README/使用说明文档，清晰写出 How To Use，绝不修改核心业务源码。",
        ),
    ];

    (0..clamped)
        .map(|idx| {
            let (title, directive) = slice_templates[idx];
            let prompt = format!(
                "你是 Swarm 并发执行团队的【子代理 #{}/{}】（纯执行施工角色）。\n\
                 防打架硬规矩：\n\
                 1. 为了避免并发写冲突，请严格聚焦你专属的分工切面，不要触碰无关模块：\n\
                    {}\n\
                 2. **严禁启动 GUI 窗口自动化测试、截屏循环或常驻后台服务**（统一留待合并后单次验收），仅运行快速单测或静态检查。\n\n\
                 ### 本轮总目标\n{base_instruction}",
                idx + 1,
                clamped,
                directive
            );
            (title.to_string(), prompt)
        })
        .collect()
}

/// 生成 N 条并发执行通道：先按任务拆分子任务，再全部派发给用户选定的执行人 CLI（绝不擅自调用未选中的第三方 CLI）。
pub fn plan_swarm_lanes(
    lane_count: usize,
    base_instruction: &str,
    primary_builder: &RoleSlotConfig,
    all_providers: &[ProviderConfig],
    guardrails: &GuardrailManager,
) -> Result<Vec<SwarmLaneSpec>, String> {
    let clamped = lane_count.clamp(2, 4);
    let cb_map = guardrails.all_circuit_breakers();

    let mut builder_provider = all_providers
        .iter()
        .find(|p| p.id == primary_builder.provider_id)
        .cloned()
        .ok_or_else(|| {
            format!(
                "未找到选定的执行人 CLI '{}'，请在「角色模型与偏好」中检查配置。",
                primary_builder.provider_id
            )
        })?;

    if cb_map
        .get(&builder_provider.id)
        .map(|c| c.tripped)
        .unwrap_or(false)
    {
        return Err(format!(
            "执行人 '{}' 当前处于风控熔断状态，已拒绝启动 Swarm 并发。",
            builder_provider.display_name
        ));
    }
    if resolve_provider_executable(&builder_provider).is_none() {
        return Err(format!(
            "本机未检测到执行人 CLI '{}'，无法启动 Swarm 并发。",
            builder_provider.display_name
        ));
    }

    // 在 Swarm 模式下为选定执行人放开受控并发槽位（2..=4），让 N 个独立进程真正并行施工
    builder_provider.max_concurrency = builder_provider.max_concurrency.max(clamped);

    let subtasks = split_swarm_subtasks(base_instruction, clamped);
    let lanes = subtasks
        .into_iter()
        .enumerate()
        .map(|(idx, (title, focus_prompt))| SwarmLaneSpec {
            lane_id: idx + 1,
            title,
            role: "implement",
            focus_prompt,
            provider: builder_provider.clone(),
            model: primary_builder.model.clone(),
            effort: primary_builder.effort.clone(),
        })
        .collect();

    Ok(lanes)
}

/// Swarm It：先将任务拆分为 N 个独立执行子任务，在 Git 项目下自动启用独立 Worktree 物理隔离防打架，
/// 并行施工结束后安全合并回主工作区并彻底清理临时工作树。
#[allow(clippy::too_many_arguments)]
pub async fn run_swarm(
    state_dir: &Path,
    project_dir: &Path,
    lane_count: usize,
    instruction: &str,
    context_files: &[String],
    primary_builder: &RoleSlotConfig,
    all_providers: &[ProviderConfig],
    auto_snapshot_before_run: bool,
    opencode_clean_config_dir: Option<&Path>,
    project_map_context: Option<&str>,
    guardrails: &GuardrailManager,
    circuit_breaker_keywords: &[String],
    active_pids: Option<Arc<Mutex<HashSet<u32>>>>,
    cancel_rx: watch::Receiver<bool>,
    swarm_emitter: Option<SwarmEmitter>,
) -> Result<SwarmRunResult, String> {
    ensure_workspace_initialized(project_dir)?;
    let swarm_id = format!("swarm-{}", Local::now().format("%Y%m%d-%H%M%S"));
    let started = Instant::now();

    if auto_snapshot_before_run {
        let _ = create_git_snapshot(project_dir, "Swarm 执行前快照");
    }

    let lanes = plan_swarm_lanes(
        lane_count,
        instruction,
        primary_builder,
        all_providers,
        guardrails,
    )?;
    let total_lanes = lanes.len();

    // Git 仓库自动开启 Worktree 物理隔离：每个子代理在独立目录施工，物理杜绝写覆盖打架
    let worktrees: Vec<IsolatedLaneWorktree> = if can_use_git_worktree(project_dir) {
        create_swarm_worktrees(state_dir, project_dir, &swarm_id, total_lanes).unwrap_or_default()
    } else {
        Vec::new()
    };
    let isolated_worktree = worktrees.len() == total_lanes;

    // 内部联锁取消通道：任意一路命中风控熔断或外部点击急停，立即同时中止全部并发子进程
    let (internal_cancel_tx, internal_cancel_rx) = watch::channel(false);
    {
        let mut ext_rx = cancel_rx.clone();
        let tx_fwd = internal_cancel_tx.clone();
        tokio::spawn(async move {
            if *ext_rx.borrow() {
                let _ = tx_fwd.send(true);
                return;
            }
            while ext_rx.changed().await.is_ok() {
                if *ext_rx.borrow() {
                    let _ = tx_fwd.send(true);
                    break;
                }
            }
        });
    }

    // 先广播全部拆好的子任务通道，让前端蜂群面板瞬间展示每路分工与隔离模式
    if let Some(ref emit) = swarm_emitter {
        let iso_tag = if isolated_worktree {
            "独立 Git Worktree 物理隔离"
        } else {
            "目录软隔离（非 Git 仓库）"
        };
        for lane in &lanes {
            emit(SwarmStreamEvent {
                swarm_id: swarm_id.clone(),
                lane_id: lane.lane_id,
                lane_title: lane.title.clone(),
                provider: lane.provider.id.clone(),
                status: "queued".into(),
                line: format!(
                    "[{iso_tag}] 已拆分「{}」→ 派发给 {} 准备并发施工…",
                    lane.title, lane.provider.display_name
                ),
                lines_count: 0,
                duration_sec: 0.0,
            });
        }
    }

    let mut handles = Vec::with_capacity(total_lanes);
    for (idx, lane) in lanes.into_iter().enumerate() {
        let lane_exec_dir = if isolated_worktree {
            worktrees[idx].worktree_path.clone()
        } else {
            project_dir.to_path_buf()
        };
        let ctx_files = context_files.to_vec();
        let gr = guardrails.clone();
        let kws = circuit_breaker_keywords.to_vec();
        let rx = internal_cancel_rx.clone();
        let cancel_on_cb = internal_cancel_tx.clone();
        let s_emit = swarm_emitter.clone();
        let sid = swarm_id.clone();
        let clean_oc = opencode_clean_config_dir.map(|p| p.to_path_buf());
        let map_ctx = project_map_context.map(|s| s.to_string());
        let pids_ref = active_pids.clone();

        handles.push(tokio::spawn(async move {
            let lane_start = Instant::now();
            let line_counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let lc_inner = line_counter.clone();
            let title_inner = lane.title.clone();
            let prov_inner = lane.provider.id.clone();
            let sid_inner = sid.clone();
            let lane_id = lane.lane_id;

            if let Some(ref emit) = s_emit {
                emit(SwarmStreamEvent {
                    swarm_id: sid.clone(),
                    lane_id,
                    lane_title: lane.title.clone(),
                    provider: lane.provider.id.clone(),
                    status: "running".into(),
                    line: format!("{} 独立子代理正在并行施工…", lane.provider.display_name),
                    lines_count: 0,
                    duration_sec: 0.0,
                });
            }

            let per_lane_emitter: Option<LogEmitter> = s_emit.as_ref().map(|emit| {
                let emit_cloned = emit.clone();
                Arc::new(move |ev: StreamLogEvent| {
                    let count = lc_inner.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    emit_cloned(SwarmStreamEvent {
                        swarm_id: sid_inner.clone(),
                        lane_id,
                        lane_title: title_inner.clone(),
                        provider: prov_inner.clone(),
                        status: "running".into(),
                        line: ev.line,
                        lines_count: count,
                        duration_sec: (lane_start.elapsed().as_secs_f64() * 10.0).round() / 10.0,
                    });
                }) as LogEmitter
            });

            let res = dispatch_worker(
                &lane_exec_dir,
                &lane.provider,
                lane.role,
                &lane.model,
                &lane.effort,
                &ExperienceMode::Developer,
                &ctx_files,
                &lane.focus_prompt,
                None,
                true,
                false,
                false,
                false,
                clean_oc.as_deref(),
                map_ctx.as_deref(),
                None,
                None,
                None,
                Vec::new(),
                &gr,
                &kws,
                pids_ref,
                Some(rx),
                per_lane_emitter,
            )
            .await;

            if res.circuit_breaker_tripped {
                let _ = cancel_on_cb.send(true);
            }

            let final_status = if res.ok {
                "done"
            } else if res.cancelled {
                "cancelled"
            } else {
                "error"
            };
            if let Some(ref emit) = s_emit {
                emit(SwarmStreamEvent {
                    swarm_id: sid,
                    lane_id,
                    lane_title: lane.title.clone(),
                    provider: lane.provider.id.clone(),
                    status: final_status.into(),
                    line: res.summary.clone(),
                    lines_count: line_counter.load(std::sync::atomic::Ordering::Relaxed),
                    duration_sec: res.duration_sec,
                });
            }

            SwarmLaneResult {
                lane_id,
                lane_title: lane.title,
                provider: lane.provider.id,
                model_used: lane.model,
                effort_used: lane.effort,
                ok: res.ok,
                cancelled: res.cancelled,
                duration_sec: res.duration_sec,
                summary: res.summary,
                how_to_use: res.how_to_use,
                error: res.error,
                run_log_path: res.run_log_path,
            }
        }));
    }

    let mut lane_results = Vec::with_capacity(total_lanes);
    for h in handles {
        if let Ok(r) = h.await {
            lane_results.push(r);
        }
    }
    lane_results.sort_by_key(|r| r.lane_id);

    let succeeded_lanes = lane_results.iter().filter(|r| r.ok).count();
    let any_cancelled = lane_results.iter().any(|r| r.cancelled);

    // 若启用了 Git Worktree 物理隔离：顺序安全合并成功通道的改动回主工作区，随后彻底清理全部临时 worktree
    let mut merge_notes = Vec::new();
    if isolated_worktree {
        if !any_cancelled {
            for wt in &worktrees {
                let lane_ok = lane_results
                    .iter()
                    .find(|r| r.lane_id == wt.lane_id)
                    .map(|r| r.ok)
                    .unwrap_or(false);
                if lane_ok {
                    let outcome = merge_lane_into_main_workspace(project_dir, &swarm_id, wt);
                    merge_notes.push(outcome.note);
                }
            }
        } else {
            merge_notes.push("任务已手动急停，已丢弃隔离工作树中的半成品改动，主工作区保持干净。".into());
        }
        cleanup_swarm_worktrees(project_dir, &worktrees);
    } else {
        merge_notes.push("非 Git 目录未使用 Worktree 物理隔离；建议开启「本地版本保护」获得物理级防冲突合并。".into());
    }

    let total_duration_sec = (started.elapsed().as_secs_f64() * 100.0).round() / 100.0;
    let changed_files = get_git_status_files(project_dir);

    let highlights: Vec<String> = lane_results
        .iter()
        .map(|l| {
            let status_tag = if l.ok {
                "已完成"
            } else if l.cancelled {
                "已停止"
            } else {
                "异常"
            };
            format!("【{} · {} ({})】{}", l.lane_title, l.provider, status_tag, l.summary)
        })
        .collect();

    let combined_summary = if any_cancelled {
        format!(
            "蜂群任务已手动停止（已完成 {succeeded_lanes}/{total_lanes} 条通道，总耗时 {total_duration_sec:.1}s）。"
        )
    } else if succeeded_lanes == total_lanes {
        format!(
            "蜂群 {total_lanes} 条子代理全部协同完成（总耗时 {total_duration_sec:.1}s），共涉及 {} 个项目文件改动。",
            changed_files.len()
        )
    } else if succeeded_lanes > 0 {
        format!(
            "蜂群已完成 {succeeded_lanes}/{total_lanes} 条通道（总耗时 {total_duration_sec:.1}s），部分通道有报错请注意查看下方详情。"
        )
    } else {
        "蜂群各通道均未成功完成，请检查各通道报错或 CLI 登录状态。".into()
    };

    let swarm_how_to_use: String = lane_results
        .iter()
        .filter(|l| l.ok && !l.how_to_use.trim().is_empty())
        .map(|l| l.how_to_use.trim())
        .take(2)
        .collect::<Vec<_>>()
        .join("\n");

    let _ = write_handoff(
        project_dir,
        &swarm_id,
        &format!("swarm-x{total_lanes}"),
        &changed_files,
        &format!("{succeeded_lanes}/{total_lanes} lanes ok"),
        &combined_summary,
        &swarm_how_to_use,
        if succeeded_lanes < total_lanes {
            "部分蜂群通道未完成"
        } else {
            "None"
        },
        280,
    );

    Ok(SwarmRunResult {
        swarm_id,
        ok: succeeded_lanes > 0 && !any_cancelled,
        cancelled: any_cancelled,
        total_duration_sec,
        succeeded_lanes,
        total_lanes,
        isolated_worktree,
        merge_notes,
        combined_summary,
        how_to_use: swarm_how_to_use,
        highlights,
        changed_files,
        lanes: lane_results,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn opencode_command_is_forced_to_standalone() {
        let mut argv = vec!["opencode".into(), "run".into(), "--archived".into()];
        enforce_opencode_standalone("opencode", &mut argv);
        assert_eq!(argv[0], "opencode");
        assert_eq!(argv[1], "--standalone");
        assert_eq!(argv[2], "run");
        // 幂等：已经有 --standalone 时不重复插入
        enforce_opencode_standalone("opencode", &mut argv);
        assert_eq!(argv.iter().filter(|a| *a == "--standalone").count(), 1);
        // 显式 --server 模式保持原样
        let mut custom = vec!["opencode".into(), "--server".into(), "http://127.0.0.1:1".into(), "run".into()];
        enforce_opencode_standalone("opencode", &mut custom);
        assert_eq!(custom[1], "--server");
        // 其他 provider 不受影响
        let mut other = vec!["codex".into(), "exec".into()];
        enforce_opencode_standalone("codex", &mut other);
        assert_eq!(other, vec!["codex", "exec"]);
    }

    #[test]
    fn invocation_injects_model_and_effort_for_agy_and_opencode() {
        let mut roles = HashMap::new();
        roles.insert("plan".into(), vec!["--mode".into(), "plan".into()]);
        let agy = ProviderConfig {
            id: "agy".into(),
            display_name: "agy".into(),
            description: String::new(),
            command: vec!["agy".into(), "--output-format".into(), "text".into()],
            mode: CliMode::Arg,
            prompt_flag: Some("-p".into()),
            stdin_prompt_flag: None,
            stdin_prompt_text: String::new(),
            model_flag: Some("--model".into()),
            effort_flag: Some("--effort".into()),
            effort_style: EffortStyle::Flag,
            supported_efforts: vec!["low".into(), "high".into()],
            role_args: roles,
            max_concurrency: 1,
            cooldown_sec: 0.0,
            timeout_sec: 0,
            enabled: true,
            builtin: true,
        };

        let (argv, stdin) =
            build_cli_invocation(&agy, "agy.exe", "plan", "gemini-4-neon-xhigh", "xhigh", "hi", None)
                .unwrap();
        assert!(stdin.is_none());
        assert_eq!(
            argv,
            vec![
                "agy.exe",
                "--output-format",
                "text",
                "--mode",
                "plan",
                "--model",
                "gemini-4-neon-xhigh",
                "--effort",
                "xhigh",
                "-p",
                "hi"
            ]
        );

        let oc = ProviderConfig {
            id: "opencode".into(),
            display_name: "OpenCode".into(),
            description: String::new(),
            command: vec!["opencode".into(), "run".into(), "--archived".into()],
            mode: CliMode::Arg,
            prompt_flag: None,
            stdin_prompt_flag: None,
            stdin_prompt_text: String::new(),
            model_flag: Some("-m".into()),
            effort_flag: None,
            effort_style: EffortStyle::ModelHash,
            supported_efforts: vec!["low".into(), "high".into()],
            role_args: HashMap::new(),
            max_concurrency: 1,
            cooldown_sec: 0.0,
            timeout_sec: 0,
            enabled: true,
            builtin: true,
        };
        let (oc_argv, _) = build_cli_invocation(
            &oc,
            "opencode-cli.exe",
            "implement",
            "opencode-go/deepseek-v4.1-flash",
            "high",
            "do work",
            None,
        )
        .unwrap();
        assert_eq!(
            oc_argv,
            vec![
                "opencode-cli.exe",
                "run",
                "--archived",
                "-m",
                "opencode-go/deepseek-v4.1-flash#high",
                "do work"
            ]
        );
    }

    #[test]
    fn plan_proposal_parser_extracts_outcomes_suggestions_and_task_md() {
        let raw = "\
## 预期效果
- 打开设置即可为策划师与执行人分别指定模型与推理强度
- 非 Git 文件夹也能一键开启本地版本保护

## 策划建议
- 策划师优先用高推理模型，执行人用高性价比模型以节省额度
- 建议取消默认强制超时，改由用户随时手动停止

## 涉及范围
仅修改配置、执行器与前端设置弹窗，不改动底层记忆数据库格式。

<!-- TASK_MD_START -->
# Current Task
- **Goal**: 支持模型与推理强度自选
<!-- TASK_MD_END -->
";
        let proposal = parse_plan_proposal(raw);
        assert_eq!(proposal.expected_outcomes.len(), 2);
        assert_eq!(proposal.suggestions.len(), 2);
        assert!(proposal.scope_summary.contains("不改动底层记忆"));
        assert!(proposal.task_markdown.contains("支持模型与推理强度自选"));
    }

    #[test]
    fn cross_review_parser_extracts_all_three_severities() {
        let md = "\
## Blockers
- 空数组输入会导致除零异常
## Suggestions
- 建议抽离公共格式化函数
## Verified
- 已遵守 D-001 决策约束
";
        let findings = parse_cross_review_findings(md);
        assert_eq!(findings.len(), 3);
        assert_eq!(findings[0].severity, "blocker");
        assert_eq!(findings[1].severity, "suggestion");
        assert_eq!(findings[2].severity, "verified");
    }

    #[test]
    fn handoff_extractor_parses_how_to_use_guide() {
        let out = "\
已完成开发。
### HANDOFF SUMMARY
Verification: pytest 6/6 passed
Summary: 新增批量重命名脚本 rename_tool.py。
How To Use: 在项目目录打开终端运行 `python rename_tool.py ./photos`，按提示输入前缀即可批量重命名。
Open Risks: None
";
        let (summary, verification, how_to_use, risks) = extract_handoff_fields(out, "", 280);
        assert!(summary.contains("rename_tool.py"));
        assert_eq!(verification, "pytest 6/6 passed");
        assert!(how_to_use.contains("python rename_tool.py ./photos"));
        assert_eq!(risks, "None");
    }

    #[test]
    fn terminal_cleaner_strips_ansi_and_resolves_cr_overwrites() {
        assert_eq!(
            clean_terminal_line("\x1b[32m⠋ loading...\r\x1b[36mDone building target\x1b[0m"),
            Some("Done building target".to_string())
        );
        assert_eq!(clean_terminal_line("\x1b[2K\r   ⠋   "), None);
        assert!(is_transient_network_error("Error: Stream closed: No response.create frame"));
        assert!(!is_transient_network_error("HTTP 403 Forbidden: Terms of Service"));
    }

    #[test]
    fn swarm_splitter_partitions_bullets_into_pure_implement_subtasks() {
        let task = "# Current Task\n\
            - **Goal**: 重构工作台\n\
            - 实现用户认证中间件\n\
            - 编写订单支付状态机\n\
            - 补充端到端集成测试\n\
            - 更新部署脚本与环境变量示例\n";
        let parts = split_swarm_subtasks(task, 3);
        assert_eq!(parts.len(), 3);
        assert!(parts[0].1.contains("实现用户认证中间件"));
        assert!(parts[1].1.contains("编写订单支付状态机"));
        assert!(parts[2].1.contains("补充端到端集成测试"));
    }
}
