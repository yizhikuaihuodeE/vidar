//! 官方未修改 CLI 异步流式执行器（tokio::process）。
//!
//! 特性：
//! - 支持自选模型（--model / -m）与推理强度（--effort / model#variant）。
//! - 默认不强制超时（timeout_sec == 0），支持用户随时一键取消并清理整个子进程树。
//! - 默认不自动刷屏留快照，改为按需留存或由用户显式开启。
//! - 策划模式自动解析可读的「预期效果 & 策划建议」提案卡，同时静默提取 TASK.md。
//! - 命中风控关键词立即熔断，绝不自动重试。

use crate::config::resolve_provider_executable;
use crate::context_packer::pack_worker_context;
use crate::guardrails::GuardrailManager;
use crate::models::{
    CliMode, CrossReviewFinding, CrossReviewResult, EffortStyle, GitDiffInfo, PackedContext,
    PlanProposal, ProviderConfig, RoleSlotConfig, StreamLogEvent, SwarmLaneResult, SwarmRunResult,
    SwarmStreamEvent, WorkerRunResult,
};
use crate::workspace::{
    create_git_snapshot, ensure_workspace_initialized, get_git_diff, get_git_status_files,
    save_run_log, write_handoff, write_state_file,
};
use chrono::Local;
use regex::Regex;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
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
            if line.contains("预期效果") || line.to_ascii_lowercase().contains("expected") {
                section = Some("outcomes");
                continue;
            } else if line.contains("策划建议") || line.contains("建议") || line.to_ascii_lowercase().contains("suggestion") {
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
    context_files: &[String],
    extra_instruction: &str,
    diff_info: Option<&GitDiffInfo>,
    include_review: bool,
    update_handoff: bool,
    auto_snapshot_before_run: bool,
    planner_memory_context: Option<&str>,
    guardrails: &GuardrailManager,
    circuit_breaker_keywords: &[String],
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

    emit_status("正在按白名单拼装干净任务包…");
    let packed = pack_worker_context(
        project_dir,
        role,
        context_files,
        extra_instruction,
        diff_info,
        include_review,
        planner_memory_context,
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

    let (argv, stdin_payload) = match build_cli_invocation(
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
    emit_status(&format!(
        "正在启动 {}（{}）…",
        provider.display_name, model_hint
    ));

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

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let err = format!("启动官方 CLI 失败：{e}");
            return make_fail(err.clone(), "spawn error", err, false, false);
        }
    };

    if let (Some(mut child_stdin), Some(payload)) = (child.stdin.take(), stdin_payload) {
        let _ = child_stdin.write_all(payload.as_bytes()).await;
        let _ = child_stdin.shutdown().await;
    }

    let stdout_pipe = child.stdout.take().expect("stdout piped");
    let stderr_pipe = child.stderr.take().expect("stderr piped");

    let run_id_out = run_id.clone();
    let prov_out = provider.id.clone();
    let role_out = role.to_string();
    let emit_out = emitter.clone();

    let stdout_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stdout_pipe).lines();
        let mut buf = String::new();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(ref cb) = emit_out {
                cb(StreamLogEvent {
                    run_id: run_id_out.clone(),
                    provider: prov_out.clone(),
                    role: role_out.clone(),
                    stream: "stdout".into(),
                    line: line.clone(),
                });
            }
            buf.push_str(&line);
            buf.push('\n');
        }
        buf
    });

    let run_id_err = run_id.clone();
    let prov_err = provider.id.clone();
    let role_err = role.to_string();
    let emit_err = emitter.clone();

    let stderr_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr_pipe).lines();
        let mut buf = String::new();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(ref cb) = emit_err {
                cb(StreamLogEvent {
                    run_id: run_id_err.clone(),
                    provider: prov_err.clone(),
                    role: role_err.clone(),
                    stream: "stderr".into(),
                    line: line.clone(),
                });
            }
            buf.push_str(&line);
            buf.push('\n');
        }
        buf
    });

    // 等待子进程完成：默认 timeout_sec == 0（不强制超时）；支持用户手动随时停止
    let mut exit_code: Option<i32> = None;
    let mut timed_out = false;
    let mut cancelled = false;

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

    let stdout_text = stdout_task.await.unwrap_or_default();
    let stderr_text = stderr_task.await.unwrap_or_default();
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
            output_preview: String::new(),
            plan_proposal: None,
        };
    }

    let (summary, verification, how_to_use, mut open_risks) =
        extract_handoff_fields(&stdout_text, &stderr_text, 280);
    let changed_files = get_git_status_files(project_dir);
    let ok = exit_code == Some(0);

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
    base_ref: &str,
    extra_instruction: &str,
    guardrails: &GuardrailManager,
    circuit_breaker_keywords: &[String],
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
        &[],
        &instruction,
        Some(&diff_info),
        false,
        false,
        false,
        None,
        guardrails,
        circuit_breaker_keywords,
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

/// 生成 2~4 条并行专业分工通道，优先分散路由到本机所有可用官方 CLI 以实现真并发且规避单账号风控。
pub fn plan_swarm_lanes(
    lane_count: usize,
    base_instruction: &str,
    primary_builder: &RoleSlotConfig,
    all_providers: &[ProviderConfig],
    guardrails: &GuardrailManager,
) -> Result<Vec<SwarmLaneSpec>, String> {
    let clamped = lane_count.clamp(2, 4);
    let cb_map = guardrails.all_circuit_breakers();

    let available: Vec<ProviderConfig> = all_providers
        .iter()
        .filter(|p| {
            p.enabled
                && resolve_provider_executable(p).is_some()
                && !cb_map.get(&p.id).map(|c| c.tripped).unwrap_or(false)
        })
        .cloned()
        .collect();

    if available.is_empty() {
        return Err("未检测到可用的本机官方 CLI（或已全部处于熔断状态），无法启动蜂群执行。".into());
    }

    // 优先把用户配置的执行人排在首位，其余可用 CLI 依次轮转分散负载
    let mut ordered = Vec::new();
    if let Some(p) = available.iter().find(|p| p.id == primary_builder.provider_id) {
        ordered.push(p.clone());
    }
    for p in &available {
        if !ordered.iter().any(|x| x.id == p.id) {
            ordered.push(p.clone());
        }
    }

    let templates: [(&str, &str, &str); 4] = [
        (
            "主力攻坚 · 核心落地",
            "implement",
            "你负责蜂群第 1 通道【核心落地】：聚焦完成最关键的代码实现或主文档正文修改，确保交付可用且简洁。",
        ),
        (
            "边界加固 · 质量校验",
            "implement",
            "你负责蜂群第 2 通道【测试与边界加固】：围绕本轮目标补充边界校验、异常处理或针对性测试，不要推翻核心主逻辑。",
        ),
        (
            "体验与文档 · 成果整理",
            "plan",
            "你负责蜂群第 3 通道【成果梳理与文档建议】：以只读视角核对当前项目结构与交付目标，输出面向用户的清晰成果要点与可立即落地的体验优化建议。",
        ),
        (
            "独立审计 · 风险扫描",
            "review",
            "你负责蜂群第 4 通道【并发风险审计】：以只读视角快速扫描潜在 Bug、遗漏边界与安全/合规隐患，给出简明结论。",
        ),
    ];

    let mut lanes = Vec::with_capacity(clamped);
    for idx in 0..clamped {
        let (title, role, directive) = templates[idx];
        let provider = ordered[idx % ordered.len()].clone();
        let (model, effort) = if idx == 0 && provider.id == primary_builder.provider_id {
            (primary_builder.model.clone(), primary_builder.effort.clone())
        } else {
            (String::new(), String::new())
        };
        let focus_prompt = format!("{directive}\n\n本轮总目标：\n{base_instruction}");
        lanes.push(SwarmLaneSpec {
            lane_id: idx + 1,
            title: title.to_string(),
            role,
            focus_prompt,
            provider,
            model,
            effort,
        });
    }

    Ok(lanes)
}

/// Swarm It：并发调度多通道子代理协作冲锋，实时推送各通道进度并汇总为一份统一交付汇报。
#[allow(clippy::too_many_arguments)]
pub async fn run_swarm(
    project_dir: &Path,
    lane_count: usize,
    instruction: &str,
    context_files: &[String],
    primary_builder: &RoleSlotConfig,
    all_providers: &[ProviderConfig],
    auto_snapshot_before_run: bool,
    guardrails: &GuardrailManager,
    circuit_breaker_keywords: &[String],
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

    // 先广播全部通道初始排队态，让前端蜂群面板瞬间点亮
    if let Some(ref emit) = swarm_emitter {
        for lane in &lanes {
            emit(SwarmStreamEvent {
                swarm_id: swarm_id.clone(),
                lane_id: lane.lane_id,
                lane_title: lane.title.clone(),
                provider: lane.provider.id.clone(),
                status: "queued".into(),
                line: format!("通道 #{} 已分配给 {}，准备并发启动…", lane.lane_id, lane.provider.display_name),
                lines_count: 0,
                duration_sec: 0.0,
            });
        }
    }

    let mut handles = Vec::with_capacity(total_lanes);
    for lane in lanes {
        let proj = project_dir.to_path_buf();
        let ctx_files = context_files.to_vec();
        let gr = guardrails.clone();
        let kws = circuit_breaker_keywords.to_vec();
        let rx = cancel_rx.clone();
        let s_emit = swarm_emitter.clone();
        let sid = swarm_id.clone();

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
                    line: format!("{} 火力全开执行中…", lane.provider.display_name),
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
                &proj,
                &lane.provider,
                lane.role,
                &lane.model,
                &lane.effort,
                &ctx_files,
                &lane.focus_prompt,
                None,
                true,
                false,
                false,
                None,
                &gr,
                &kws,
                Some(rx),
                per_lane_emitter,
            )
            .await;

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
}
