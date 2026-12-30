//! Tauri IPC Command 注册层：将前端操作安全桥接到 Rust 内核模块。

use crate::config::{list_provider_models_async, probe_provider_statuses, save_settings};
use crate::guardrails::GuardrailManager;
use crate::memory::MemoryStore;
use crate::models::{
    AppSettings, BootstrapState, CrossReviewResult, DecisionEntry, GitDiffInfo, HistoryRecord,
    MemoryMatch, PlannerMemoryBundle, PlannerNote, ProviderConfig, ProviderModelOption,
    RevisionPrepared, RoleAssignment, SnapshotRecord, StreamLogEvent, SwarmRunResult,
    SwarmStreamEvent, WorkerRunResult, WorkflowMode, WorkspaceState,
};
use crate::planner_memory::PlannerMemoryStore;
use crate::runner::{self, LogEmitter, SwarmEmitter};
use crate::workspace::{
    accept_current_delivery, append_history_record, create_git_snapshot, delete_history_record,
    get_git_diff, init_git_repository, inspect_workspace_state, mark_history_accepted,
    open_folder_in_explorer, prepare_clean_revision, read_workspace_text_file, record_decision,
    resolve_project_dir, restore_git_snapshot, toggle_history_pin, write_state_file,
};
use chrono::Local;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};
use tokio::sync::watch;

pub struct AppState {
    pub state_dir: PathBuf,
    pub settings: Mutex<AppSettings>,
    pub guardrails: GuardrailManager,
    pub memory: MemoryStore,
    pub planner_memory: PlannerMemoryStore,
    pub active_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub models_cache: Mutex<HashMap<String, Vec<ProviderModelOption>>>,
}

fn find_provider(settings: &AppSettings, provider_id: &str) -> Result<ProviderConfig, String> {
    settings
        .providers
        .iter()
        .find(|p| p.id == provider_id)
        .cloned()
        .ok_or_else(|| format!("未找到 Provider '{provider_id}'，请在角色设置中检查配置。"))
}

fn make_emitter(app: AppHandle) -> LogEmitter {
    Arc::new(move |ev: StreamLogEvent| {
        let _ = app.emit("vidar://worker-log", ev);
    })
}

fn make_swarm_emitter(app: AppHandle) -> SwarmEmitter {
    Arc::new(move |ev: SwarmStreamEvent| {
        let _ = app.emit("vidar://swarm-event", ev);
    })
}

fn register_cancel_channel(state: &AppState) -> watch::Receiver<bool> {
    let (tx, rx) = watch::channel(false);
    if let Ok(mut guard) = state.active_cancel.lock() {
        *guard = Some(tx);
    }
    rx
}

fn clear_cancel_channel(state: &AppState) {
    if let Ok(mut guard) = state.active_cancel.lock() {
        *guard = None;
    }
}

#[tauri::command]
pub fn get_bootstrap_state(state: State<'_, AppState>) -> Result<BootstrapState, String> {
    let settings = state
        .settings
        .lock()
        .map_err(|_| "配置锁异常".to_string())?
        .clone();
    let provider_statuses = probe_provider_statuses(&settings, &state.guardrails);
    Ok(BootstrapState {
        settings,
        provider_statuses,
        state_dir: state.state_dir.to_string_lossy().to_string(),
    })
}

#[tauri::command]
pub fn update_preferences(
    roles: RoleAssignment,
    workflow_mode: WorkflowMode,
    theme: String,
    auto_snapshot_before_run: Option<bool>,
    state: State<'_, AppState>,
) -> Result<BootstrapState, String> {
    let mut settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
    settings.roles = roles;
    settings.workflow_mode = workflow_mode;
    settings.theme = if theme == "dark" {
        "dark".into()
    } else {
        "light".into()
    };
    if let Some(auto_snap) = auto_snapshot_before_run {
        settings.auto_snapshot_before_run = auto_snap;
    }
    save_settings(&state.state_dir, &settings)?;
    let snapshot = settings.clone();
    drop(settings);

    let provider_statuses = probe_provider_statuses(&snapshot, &state.guardrails);
    Ok(BootstrapState {
        settings: snapshot,
        provider_statuses,
        state_dir: state.state_dir.to_string_lossy().to_string(),
    })
}

#[tauri::command]
pub fn dismiss_tip(tip_id: String, state: State<'_, AppState>) -> Result<BootstrapState, String> {
    let clean = tip_id.trim().to_string();
    if !clean.is_empty() {
        let mut settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
        if !settings.dismissed_tips.contains(&clean) {
            settings.dismissed_tips.push(clean);
            save_settings(&state.state_dir, &settings)?;
        }
    }
    get_bootstrap_state(state)
}

/// 异步拉取并缓存本机官方 CLI 的可用模型列表（完全在后台 tokio 线程执行，绝不卡死 UI）。
#[tauri::command]
pub async fn fetch_provider_models(
    provider_id: String,
    force_refresh: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Vec<ProviderModelOption>, String> {
    if !force_refresh.unwrap_or(false) {
        if let Ok(cache) = state.models_cache.lock() {
            if let Some(hit) = cache.get(&provider_id) {
                return Ok(hit.clone());
            }
        }
    }

    let provider = {
        let settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
        find_provider(&settings, &provider_id)?
    };
    let models = list_provider_models_async(&provider).await?;
    if let Ok(mut cache) = state.models_cache.lock() {
        cache.insert(provider_id, models.clone());
    }
    Ok(models)
}

#[tauri::command]
pub fn open_project_in_explorer(project_dir: String) -> Result<(), String> {
    let resolved = resolve_project_dir(&project_dir)?;
    open_folder_in_explorer(&resolved)
}

fn make_short_title(instruction: &str, fallback: &str) -> String {
    let first_line = instruction
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or(fallback);
    let chars: Vec<char> = first_line.chars().collect();
    if chars.len() > 36 {
        format!("{}…", chars[..35].iter().collect::<String>())
    } else if chars.is_empty() {
        fallback.to_string()
    } else {
        first_line.to_string()
    }
}

#[tauri::command]
pub fn accept_delivery(
    project_dir: String,
    note: Option<String>,
    history_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    let msg = accept_current_delivery(&resolved, note.as_deref().unwrap_or(""))?;
    let _ = mark_history_accepted(&resolved, history_id.as_deref());
    let _ = state.memory.index_project(&resolved);
    Ok(msg)
}

#[tauri::command]
pub fn toggle_workspace_history_pin(
    project_dir: String,
    record_id: String,
) -> Result<Vec<HistoryRecord>, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    toggle_history_pin(&resolved, &record_id)
}

#[tauri::command]
pub fn delete_workspace_history_record(
    project_dir: String,
    record_id: String,
) -> Result<Vec<HistoryRecord>, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    delete_history_record(&resolved, &record_id)
}

#[tauri::command]
pub fn cancel_active_run(state: State<'_, AppState>) -> Result<bool, String> {
    let guard = state
        .active_cancel
        .lock()
        .map_err(|_| "任务取消锁异常".to_string())?;
    if let Some(tx) = guard.as_ref() {
        let _ = tx.send(true);
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub fn upsert_provider(
    provider: ProviderConfig,
    state: State<'_, AppState>,
) -> Result<BootstrapState, String> {
    if provider.id.trim().is_empty() || provider.command.is_empty() {
        return Err("Provider ID 与启动命令不能为空。".into());
    }
    let mut settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
    if let Some(existing) = settings.providers.iter_mut().find(|p| p.id == provider.id) {
        *existing = provider;
    } else {
        settings.providers.push(provider);
    }
    save_settings(&state.state_dir, &settings)?;
    let snapshot = settings.clone();
    drop(settings);

    let provider_statuses = probe_provider_statuses(&snapshot, &state.guardrails);
    Ok(BootstrapState {
        settings: snapshot,
        provider_statuses,
        state_dir: state.state_dir.to_string_lossy().to_string(),
    })
}

#[tauri::command]
pub fn delete_custom_provider(
    provider_id: String,
    state: State<'_, AppState>,
) -> Result<BootstrapState, String> {
    let mut settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
    if let Some(p) = settings.providers.iter().find(|p| p.id == provider_id) {
        if p.builtin {
            return Err("内置官方适配器不可删除。".into());
        }
    }
    settings.providers.retain(|p| p.id != provider_id);
    save_settings(&state.state_dir, &settings)?;
    let snapshot = settings.clone();
    drop(settings);

    let provider_statuses = probe_provider_statuses(&snapshot, &state.guardrails);
    Ok(BootstrapState {
        settings: snapshot,
        provider_statuses,
        state_dir: state.state_dir.to_string_lossy().to_string(),
    })
}

#[tauri::command]
pub fn reset_circuit_breaker(
    provider_id: String,
    state: State<'_, AppState>,
) -> Result<BootstrapState, String> {
    state.guardrails.reset_circuit_breaker(&provider_id);
    get_bootstrap_state(state)
}

#[tauri::command]
pub fn open_workspace(
    project_dir: String,
    state: State<'_, AppState>,
) -> Result<WorkspaceState, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    let resolved_str = resolved.to_string_lossy().to_string();

    {
        let mut settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
        settings.recent_projects.retain(|p| p != &resolved_str);
        settings.recent_projects.insert(0, resolved_str);
        settings.recent_projects.truncate(10);
        let _ = save_settings(&state.state_dir, &settings);
    }

    let _ = state.memory.index_project(&resolved);
    Ok(inspect_workspace_state(&resolved))
}

#[tauri::command]
pub fn refresh_workspace(project_dir: String) -> Result<WorkspaceState, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    Ok(inspect_workspace_state(&resolved))
}

#[tauri::command]
pub fn enable_version_protection(project_dir: String) -> Result<String, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    init_git_repository(&resolved)
}

#[tauri::command]
pub fn create_manual_snapshot(
    project_dir: String,
    label: Option<String>,
) -> Result<SnapshotRecord, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    create_git_snapshot(&resolved, label.as_deref().unwrap_or("手动留存快照"))
        .ok_or_else(|| "当前目录未开启版本保护或尚无初始提交，无法创建快照。".into())
}

#[tauri::command]
pub fn save_task_markdown(
    project_dir: String,
    content: String,
) -> Result<WorkspaceState, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    write_state_file(&resolved, "TASK.md", &content)?;
    Ok(inspect_workspace_state(&resolved))
}

#[tauri::command]
pub fn read_workspace_file(project_dir: String, rel_path: String) -> Result<String, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    read_workspace_text_file(&resolved, &rel_path)
}

#[tauri::command]
pub fn get_workspace_diff(
    project_dir: String,
    base_ref: Option<String>,
) -> Result<GitDiffInfo, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    let target = base_ref
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "HEAD".into());
    Ok(get_git_diff(&resolved, &target, 40_000))
}

#[tauri::command]
pub fn record_workspace_decision(
    project_dir: String,
    title: String,
    decision: String,
    rationale: String,
    state: State<'_, AppState>,
) -> Result<DecisionEntry, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    let entry = record_decision(&resolved, &title, &decision, &rationale)?;
    let _ = state.memory.index_project(&resolved);
    Ok(entry)
}

#[tauri::command]
pub fn prepare_revision(
    project_dir: String,
    review_items: Vec<String>,
    keep_items: Vec<String>,
    suggestions: Vec<String>,
) -> Result<RevisionPrepared, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    prepare_clean_revision(&resolved, &review_items, &keep_items, &suggestions)
}

#[tauri::command]
pub fn restore_snapshot(project_dir: String, snapshot_ref: String) -> Result<String, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    restore_git_snapshot(&resolved, &snapshot_ref)
}

#[tauri::command]
pub fn recall_memory(
    query: String,
    project_dir: Option<String>,
    doc_type: Option<String>,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<MemoryMatch>, String> {
    state.memory.recall(
        &query,
        project_dir.as_deref(),
        doc_type.as_deref(),
        limit.unwrap_or(8),
    )
}

#[tauri::command]
pub fn get_planner_memory(
    refresh_profile: Option<bool>,
    state: State<'_, AppState>,
) -> Result<PlannerMemoryBundle, String> {
    let settings = state
        .settings
        .lock()
        .map_err(|_| "配置锁异常".to_string())?
        .clone();
    state
        .planner_memory
        .get_bundle(&settings, refresh_profile.unwrap_or(false))
}

#[tauri::command]
pub fn add_planner_note(
    category: String,
    title: String,
    content: String,
    state: State<'_, AppState>,
) -> Result<PlannerNote, String> {
    state.planner_memory.add_note(&category, &title, &content)
}

#[tauri::command]
pub fn delete_planner_note(note_id: String, state: State<'_, AppState>) -> Result<bool, String> {
    state.planner_memory.delete_note(&note_id)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn run_worker(
    app: AppHandle,
    project_dir: String,
    provider_id: String,
    model: Option<String>,
    effort: Option<String>,
    role: String,
    instruction: String,
    context_files: Vec<String>,
    include_review: bool,
    state: State<'_, AppState>,
) -> Result<WorkerRunResult, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    let (settings_clone, provider, keywords, auto_snap) = {
        let settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
        let p = find_provider(&settings, &provider_id)?;
        (
            settings.clone(),
            p,
            settings.circuit_breaker_keywords.clone(),
            settings.auto_snapshot_before_run,
        )
    };

    // 策划师独享：自动注入本机画像 + 策划师长期记忆 + 历史项目与跨项目经验
    let planner_ctx = if role == "plan" {
        Some(state.planner_memory.build_planner_context_block(
            &settings_clone,
            &state.memory,
            &instruction,
        ))
    } else {
        None
    };

    let guardrails = state.guardrails.clone();
    let emitter = make_emitter(app);
    let cancel_rx = register_cancel_channel(&state);

    let result = runner::dispatch_worker(
        &resolved,
        &provider,
        &role,
        model.as_deref().unwrap_or(""),
        effort.as_deref().unwrap_or(""),
        &context_files,
        &instruction,
        None,
        include_review,
        role == "implement",
        auto_snap,
        planner_ctx.as_deref(),
        &guardrails,
        &keywords,
        Some(cancel_rx),
        Some(emitter),
    )
    .await;

    clear_cancel_channel(&state);

    let fallback_title = match role.as_str() {
        "plan" => "策划方案",
        "review" => "独立交叉审查",
        _ => "单兵执行交付",
    };
    let highlights = result
        .plan_proposal
        .as_ref()
        .map(|p| p.expected_outcomes.clone())
        .unwrap_or_default();
    let _ = append_history_record(
        &resolved,
        HistoryRecord {
            id: result.run_id.clone(),
            timestamp: Local::now().format("%Y-%m-%d %H:%M").to_string(),
            kind: role.clone(),
            title: make_short_title(&instruction, fallback_title),
            goal: instruction.clone(),
            provider: result.provider.clone(),
            model_used: result.model_used.clone(),
            effort_used: result.effort_used.clone(),
            ok: result.ok,
            cancelled: result.cancelled,
            accepted: false,
            pinned: false,
            duration_sec: result.duration_sec,
            summary: result.summary.clone(),
            how_to_use: result.how_to_use.clone(),
            highlights,
            changed_files: result.changed_files.clone(),
            snapshot_ref: result.snapshot_ref.clone(),
            error: result.error.clone(),
            plan_proposal: result.plan_proposal.clone(),
            run_log_path: result.run_log_path.clone(),
        },
    );

    if result.ok {
        let _ = state.memory.index_project(&resolved);
    }
    Ok(result)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn run_cross_review(
    app: AppHandle,
    project_dir: String,
    provider_id: String,
    model: Option<String>,
    effort: Option<String>,
    base_ref: Option<String>,
    extra_instruction: Option<String>,
    state: State<'_, AppState>,
) -> Result<CrossReviewResult, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    let (provider, keywords) = {
        let settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
        let p = find_provider(&settings, &provider_id)?;
        (p, settings.circuit_breaker_keywords.clone())
    };

    let guardrails = state.guardrails.clone();
    let emitter = make_emitter(app);
    let cancel_rx = register_cancel_channel(&state);
    let target_ref = base_ref
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "HEAD".into());

    let res = runner::run_cross_review(
        &resolved,
        &provider,
        model.as_deref().unwrap_or(""),
        effort.as_deref().unwrap_or(""),
        &target_ref,
        extra_instruction.as_deref().unwrap_or(""),
        &guardrails,
        &keywords,
        Some(cancel_rx),
        Some(emitter),
    )
    .await;

    clear_cancel_channel(&state);

    let _ = append_history_record(
        &resolved,
        HistoryRecord {
            id: res.run.run_id.clone(),
            timestamp: Local::now().format("%Y-%m-%d %H:%M").to_string(),
            kind: "review".into(),
            title: make_short_title(extra_instruction.as_deref().unwrap_or(""), "独立交叉审查"),
            goal: extra_instruction.unwrap_or_default(),
            provider: res.run.provider.clone(),
            model_used: res.run.model_used.clone(),
            effort_used: res.run.effort_used.clone(),
            ok: res.run.ok,
            cancelled: res.run.cancelled,
            accepted: false,
            pinned: false,
            duration_sec: res.run.duration_sec,
            summary: res.run.summary.clone(),
            how_to_use: String::new(),
            highlights: res
                .findings
                .iter()
                .map(|f| format!("[{}] {}", f.severity, f.text))
                .collect(),
            changed_files: res.run.changed_files.clone(),
            snapshot_ref: None,
            error: res.run.error.clone(),
            plan_proposal: None,
            run_log_path: res.run.run_log_path.clone(),
        },
    );

    Ok(res)
}

#[tauri::command]
pub async fn run_swarm(
    app: AppHandle,
    project_dir: String,
    lane_count: usize,
    instruction: String,
    context_files: Vec<String>,
    state: State<'_, AppState>,
) -> Result<SwarmRunResult, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    let (builder_slot, providers, keywords, auto_snap) = {
        let settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
        (
            settings.roles.builder.clone(),
            settings.providers.clone(),
            settings.circuit_breaker_keywords.clone(),
            settings.auto_snapshot_before_run,
        )
    };

    let guardrails = state.guardrails.clone();
    let emitter = make_swarm_emitter(app);
    let cancel_rx = register_cancel_channel(&state);

    let res = runner::run_swarm(
        &resolved,
        lane_count,
        &instruction,
        &context_files,
        &builder_slot,
        &providers,
        auto_snap,
        &guardrails,
        &keywords,
        cancel_rx,
        Some(emitter),
    )
    .await;

    clear_cancel_channel(&state);

    if let Ok(ref ok_res) = res {
        let _ = append_history_record(
            &resolved,
            HistoryRecord {
                id: ok_res.swarm_id.clone(),
                timestamp: Local::now().format("%Y-%m-%d %H:%M").to_string(),
                kind: "swarm".into(),
                title: make_short_title(&instruction, "Swarm 蜂群并发交付"),
                goal: instruction.clone(),
                provider: format!("swarm ×{}", ok_res.total_lanes),
                model_used: String::new(),
                effort_used: String::new(),
                ok: ok_res.ok,
                cancelled: ok_res.cancelled,
                accepted: false,
                pinned: false,
                duration_sec: ok_res.total_duration_sec,
                summary: ok_res.combined_summary.clone(),
                how_to_use: ok_res.how_to_use.clone(),
                highlights: ok_res.highlights.clone(),
                changed_files: ok_res.changed_files.clone(),
                snapshot_ref: None,
                error: if ok_res.ok || ok_res.cancelled {
                    None
                } else {
                    Some(ok_res.combined_summary.clone())
                },
                plan_proposal: None,
                run_log_path: ok_res
                    .lanes
                    .first()
                    .map(|l| l.run_log_path.clone())
                    .unwrap_or_default(),
            },
        );
        if ok_res.ok {
            let _ = state.memory.index_project(&resolved);
        }
    }
    res
}
