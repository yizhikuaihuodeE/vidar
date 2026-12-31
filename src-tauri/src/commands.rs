//! Tauri IPC Command 注册层：将前端操作安全桥接到 Rust 内核模块。

use crate::config::{
    ensure_opencode_clean_config_dir, list_provider_models_async, probe_provider_statuses,
    save_settings,
};
use crate::guardrails::GuardrailManager;
use crate::memory::MemoryStore;
use crate::models::{
    AppSettings, BootstrapState, ChatMessage, ChatSession, CompactionResult, CrossAgentMemoryHit,
    CrossReviewResult, DecisionEntry, ExperienceMode, GitDiffInfo, HistoryRecord, MemoryHubState,
    MemoryMatch, PlannerMemoryBundle, PlannerNote, ProjectMapInfo, ProviderConfig,
    ProviderModelOption, RevisionPrepared, RoleAssignment, SkillDraftResult, SkillEntry,
    SkillSyncResult, SkillsHubState, SnapshotRecord, StreamLogEvent, SwarmRunResult,
    SwarmStreamEvent, WorkerRunResult, WorkflowMode, WorkspaceState,
};
use crate::planner_memory::PlannerMemoryStore;
use crate::project_map;
use crate::runner::{self, LogEmitter, SwarmEmitter};
use crate::session_ingest::CrossMemoryHub;
use crate::skills_hub;
use crate::workspace::{
    accept_current_delivery, append_history_record, create_git_snapshot, delete_history_record,
    get_git_diff, init_git_repository, inspect_workspace_state, mark_history_accepted,
    open_folder_in_explorer, prepare_clean_revision, read_workspace_text_file, record_decision,
    resolve_project_dir, restore_git_snapshot, toggle_history_pin, write_state_file,
};
use chrono::Local;
use std::collections::{HashMap, HashSet};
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
    pub cross_memory: CrossMemoryHub,
    pub active_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub active_pids: Arc<Mutex<HashSet<u32>>>,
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
#[allow(clippy::too_many_arguments)]
pub fn update_preferences(
    roles: RoleAssignment,
    workflow_mode: WorkflowMode,
    theme: String,
    auto_snapshot_before_run: Option<bool>,
    experience_mode: Option<ExperienceMode>,
    auto_retry_transient: Option<bool>,
    opencode_isolate_plugins: Option<bool>,
    state: State<'_, AppState>,
) -> Result<BootstrapState, String> {
    let mut settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
    settings.roles = roles;
    settings.workflow_mode = workflow_mode;
    settings.theme = match theme.as_str() {
        "dark" => "dark".into(),
        "light" => "light".into(),
        _ => "system".into(),
    };
    if let Some(auto_snap) = auto_snapshot_before_run {
        settings.auto_snapshot_before_run = auto_snap;
    }
    if let Some(exp) = experience_mode {
        settings.experience_mode = exp;
    }
    if let Some(retry) = auto_retry_transient {
        settings.auto_retry_transient = retry;
    }
    if let Some(isolate) = opencode_isolate_plugins {
        if settings.opencode_isolate_plugins != isolate {
            // 切换隔离模式后清空 opencode 模型缓存，确保立刻拉到对应环境的模型列表
            if let Ok(mut cache) = state.models_cache.lock() {
                cache.remove("opencode");
            }
        }
        settings.opencode_isolate_plugins = isolate;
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

    let (provider, isolate_oc) = {
        let settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
        (
            find_provider(&settings, &provider_id)?,
            settings.opencode_isolate_plugins,
        )
    };
    let models = list_provider_models_async(&provider, &state.state_dir, isolate_oc).await?;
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
    let mut signalled = false;
    {
        let guard = state
            .active_cancel
            .lock()
            .map_err(|_| "任务取消锁异常".to_string())?;
        if let Some(tx) = guard.as_ref() {
            let _ = tx.send(true);
            signalled = true;
        }
    }
    // 双保险：立即同步终止全部登记中的子进程树，绝不遗留孤儿进程
    runner::kill_all_tracked_pids(&state.active_pids);
    Ok(signalled)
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
pub fn get_project_map(
    project_dir: String,
    force_refresh: Option<bool>,
    state: State<'_, AppState>,
) -> Result<ProjectMapInfo, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    Ok(project_map::get_or_build_project_map(
        &state.state_dir,
        &resolved,
        force_refresh.unwrap_or(false),
    ))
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
    warm_handoff: Option<String>,
    state: State<'_, AppState>,
) -> Result<WorkerRunResult, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    let (settings_clone, provider, keywords, auto_snap, exp_mode, auto_retry, isolate_oc) = {
        let settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
        let p = find_provider(&settings, &provider_id)?;
        (
            settings.clone(),
            p,
            settings.circuit_breaker_keywords.clone(),
            settings.auto_snapshot_before_run,
            settings.experience_mode.clone(),
            settings.auto_retry_transient,
            settings.opencode_isolate_plugins,
        )
    };
    let clean_oc_dir = if isolate_oc {
        Some(ensure_opencode_clean_config_dir(&state.state_dir))
    } else {
        None
    };

    // 跨 Agent 共享记忆（USER_PROFILE + PROJECT_MEMORY + 只读历史召回）+ 策划师本机画像
    let mut mem_blocks = Vec::new();
    let shared_mem = state
        .cross_memory
        .build_shared_context_block(Some(&resolved.to_string_lossy()), &instruction);
    if !shared_mem.trim().is_empty() {
        mem_blocks.push(shared_mem);
    }
    if role == "plan" {
        let planner_block = state.planner_memory.build_planner_context_block(
            &settings_clone,
            &state.memory,
            &instruction,
        );
        if !planner_block.trim().is_empty() {
            mem_blocks.push(planner_block);
        }
    }
    let merged_mem_ctx = if mem_blocks.is_empty() {
        None
    } else {
        Some(mem_blocks.join("\n\n"))
    };

    // Hermes Router 懒加载：仅按需挂载最相关的 Top 2 Skill（保护 Prompt Cache）
    let (mounted_skills, skills_block) =
        skills_hub::route_relevant_skills(&instruction, Some(&resolved), 2);
    let skills_opt = if skills_block.is_empty() {
        None
    } else {
        Some(skills_block)
    };

    // 零 Token 自动生成/读取精简项目代码地图（彻底省去空白新对话反复 ls/find 摸索的冷启动浪费）
    let proj_map = project_map::get_or_build_project_map(&state.state_dir, &resolved, false);

    let guardrails = state.guardrails.clone();
    let emitter = make_emitter(app);
    let cancel_rx = register_cancel_channel(&state);

    let result = runner::dispatch_worker(
        &resolved,
        &provider,
        &role,
        model.as_deref().unwrap_or(""),
        effort.as_deref().unwrap_or(""),
        &exp_mode,
        &context_files,
        &instruction,
        None,
        include_review,
        role == "implement",
        auto_snap,
        auto_retry,
        clean_oc_dir.as_deref(),
        Some(proj_map.markdown.as_str()),
        warm_handoff.as_deref(),
        merged_mem_ctx.as_deref(),
        skills_opt.as_deref(),
        mounted_skills,
        &guardrails,
        &keywords,
        Some(state.active_pids.clone()),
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
    let (provider, keywords, exp_mode, auto_retry, isolate_oc) = {
        let settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
        let p = find_provider(&settings, &provider_id)?;
        (
            p,
            settings.circuit_breaker_keywords.clone(),
            settings.experience_mode.clone(),
            settings.auto_retry_transient,
            settings.opencode_isolate_plugins,
        )
    };
    let clean_oc_dir = if isolate_oc {
        Some(ensure_opencode_clean_config_dir(&state.state_dir))
    } else {
        None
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
        &exp_mode,
        &target_ref,
        extra_instruction.as_deref().unwrap_or(""),
        auto_retry,
        clean_oc_dir.as_deref(),
        &guardrails,
        &keywords,
        Some(state.active_pids.clone()),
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
    let (builder_slot, providers, keywords, auto_snap, isolate_oc) = {
        let settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
        (
            settings.roles.builder.clone(),
            settings.providers.clone(),
            settings.circuit_breaker_keywords.clone(),
            settings.auto_snapshot_before_run,
            settings.opencode_isolate_plugins,
        )
    };
    let clean_oc_dir = if isolate_oc {
        Some(ensure_opencode_clean_config_dir(&state.state_dir))
    } else {
        None
    };

    let proj_map = project_map::get_or_build_project_map(&state.state_dir, &resolved, false);

    let guardrails = state.guardrails.clone();
    let emitter = make_swarm_emitter(app);
    let cancel_rx = register_cancel_channel(&state);

    let res = runner::run_swarm(
        &state.state_dir,
        &resolved,
        lane_count,
        &instruction,
        &context_files,
        &builder_slot,
        &providers,
        auto_snap,
        clean_oc_dir.as_deref(),
        Some(proj_map.markdown.as_str()),
        &guardrails,
        &keywords,
        Some(state.active_pids.clone()),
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

// ---------------- v0.2.0 对话会话持久化 Commands ----------------

#[tauri::command]
pub fn list_chat_sessions(
    project_dir: String,
    state: State<'_, AppState>,
) -> Result<Vec<ChatSession>, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    Ok(state.cross_memory.list_sessions(&resolved.to_string_lossy()))
}

#[tauri::command]
pub fn save_chat_session(
    mut session: ChatSession,
    state: State<'_, AppState>,
) -> Result<Vec<ChatSession>, String> {
    let resolved = resolve_project_dir(&session.project_dir)?;
    session.project_dir = resolved.to_string_lossy().to_string();
    state.cross_memory.save_session(session)
}

#[tauri::command]
pub fn delete_chat_session(
    project_dir: String,
    session_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<ChatSession>, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    state
        .cross_memory
        .delete_session(&resolved.to_string_lossy(), &session_id)
}

#[tauri::command]
pub fn toggle_chat_session_pin(
    project_dir: String,
    session_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<ChatSession>, String> {
    let resolved = resolve_project_dir(&project_dir)?;
    state
        .cross_memory
        .toggle_session_pin(&resolved.to_string_lossy(), &session_id)
}

// ---------------- v0.2.0 跨 Agent 记忆与压缩中心 Commands ----------------

#[tauri::command]
pub async fn sync_cross_memory(
    project_dir: Option<String>,
    state: State<'_, AppState>,
) -> Result<MemoryHubState, String> {
    let hub = state.cross_memory.clone();
    let proj_opt = project_dir
        .as_deref()
        .and_then(|p| resolve_project_dir(p).ok())
        .map(|p| p.to_string_lossy().to_string());
    tokio::task::spawn_blocking(move || {
        let _ = hub.sync_all_sources();
        hub.get_hub_state(proj_opt.as_deref())
    })
    .await
    .map_err(|e| format!("后台同步跨端记忆失败：{e}"))?
}

#[tauri::command]
pub fn get_memory_hub_state(
    project_dir: Option<String>,
    state: State<'_, AppState>,
) -> Result<MemoryHubState, String> {
    let proj_opt = project_dir
        .as_deref()
        .and_then(|p| resolve_project_dir(p).ok())
        .map(|p| p.to_string_lossy().to_string());
    state.cross_memory.get_hub_state(proj_opt.as_deref())
}

#[tauri::command]
pub fn search_cross_memory(
    query: String,
    source: Option<String>,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<CrossAgentMemoryHit>, String> {
    state
        .cross_memory
        .search_cross_memory(&query, source.as_deref(), limit.unwrap_or(15))
}

#[tauri::command]
pub fn save_user_profile_md(content: String, state: State<'_, AppState>) -> Result<(), String> {
    state.cross_memory.save_user_profile(&content)
}

#[tauri::command]
pub fn save_project_memory_md(
    project_dir: String,
    content: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let resolved = resolve_project_dir(&project_dir)?;
    state
        .cross_memory
        .save_project_memory(&resolved.to_string_lossy(), &content)
}

#[tauri::command]
pub async fn compact_cross_memory(
    project_dir: Option<String>,
    provider_id: Option<String>,
    model: Option<String>,
    use_llm: bool,
    state: State<'_, AppState>,
) -> Result<CompactionResult, String> {
    let proj_opt = project_dir
        .as_deref()
        .and_then(|p| resolve_project_dir(p).ok())
        .map(|p| p.to_string_lossy().to_string());

    let (provider_opt, isolate_oc) = {
        let settings = state.settings.lock().map_err(|_| "配置锁异常".to_string())?;
        let prov = if use_llm {
            let pid = provider_id
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| settings.roles.planner.provider_id.clone());
            settings.providers.iter().find(|p| p.id == pid).cloned()
        } else {
            None
        };
        (prov, settings.opencode_isolate_plugins)
    };
    let clean_oc = if isolate_oc {
        Some(ensure_opencode_clean_config_dir(&state.state_dir))
    } else {
        None
    };

    state
        .cross_memory
        .compact_memories(
            proj_opt.as_deref(),
            provider_opt.as_ref(),
            model.as_deref().unwrap_or(""),
            clean_oc.as_deref(),
        )
        .await
}

// ---------------- v0.2.0 统一 Skills 中心与自进化闭环 Commands ----------------

#[tauri::command]
pub fn get_skills_hub(project_dir: Option<String>) -> Result<SkillsHubState, String> {
    let resolved = project_dir
        .as_deref()
        .and_then(|p| resolve_project_dir(p).ok());
    Ok(skills_hub::scan_skills_hub(resolved.as_deref()))
}

#[tauri::command]
pub fn sync_skill_to_target(
    skill_path: String,
    slug: String,
    target_agent: String,
) -> Result<SkillSyncResult, String> {
    skills_hub::sync_skill_to_agent(std::path::Path::new(&skill_path), &slug, &target_agent)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn save_skill_item(
    slug: String,
    name: String,
    description: String,
    body: String,
    scope: String,
    project_dir: Option<String>,
    sync_targets: Vec<String>,
) -> Result<(SkillEntry, Vec<SkillSyncResult>), String> {
    let resolved = project_dir
        .as_deref()
        .and_then(|p| resolve_project_dir(p).ok());
    skills_hub::save_skill_entry(
        &slug,
        &name,
        &description,
        &body,
        &scope,
        resolved.as_deref(),
        &sync_targets,
    )
}

#[tauri::command]
pub fn distill_skill_draft(
    title: String,
    messages: Vec<ChatMessage>,
    changed_files: Vec<String>,
) -> Result<SkillDraftResult, String> {
    Ok(skills_hub::distill_skill_draft_from_messages(
        &title,
        &messages,
        &changed_files,
    ))
}
