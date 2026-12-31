//! Vidar 静默工作台 Rust 内核库入口。

pub mod commands;
pub mod config;
pub mod context_packer;
pub mod guardrails;
pub mod memory;
pub mod models;
pub mod planner_memory;
pub mod project_map;
pub mod runner;
pub mod session_ingest;
pub mod skills_hub;
pub mod workspace;
pub mod worktree_swarm;

use commands::AppState;
use config::{default_state_dir, load_settings};
use guardrails::GuardrailManager;
use memory::MemoryStore;
use planner_memory::PlannerMemoryStore;
use session_ingest::CrossMemoryHub;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use tauri::{Manager, RunEvent};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let state_dir = default_state_dir();
    let settings = load_settings(&state_dir);
    let guardrails = GuardrailManager::new(state_dir.clone());
    let memory = MemoryStore::new(state_dir.join("memory.db"))
        .expect("failed to initialize Vidar SQLite FTS5 memory database");
    let planner_memory = PlannerMemoryStore::new(&state_dir);
    let cross_memory = CrossMemoryHub::new(state_dir.clone())
        .expect("failed to initialize Vidar Cross-Agent Memory Hub");

    // 启动时在后台非阻塞静默增量同步本机 Antigravity / OpenCode / Claude / Codex 历史，开箱即有跨端记忆
    {
        let bg_hub = cross_memory.clone();
        std::thread::spawn(move || {
            let _ = bg_hub.sync_all_sources();
        });
    }

    let app_state = AppState {
        state_dir,
        settings: Mutex::new(settings),
        guardrails,
        memory,
        planner_memory,
        cross_memory,
        active_cancel: Mutex::new(None),
        active_pids: Arc::new(Mutex::new(HashSet::new())),
        models_cache: Mutex::new(HashMap::new()),
    };

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap_state,
            commands::update_preferences,
            commands::dismiss_tip,
            commands::fetch_provider_models,
            commands::cancel_active_run,
            commands::upsert_provider,
            commands::delete_custom_provider,
            commands::reset_circuit_breaker,
            commands::open_workspace,
            commands::refresh_workspace,
            commands::get_project_map,
            commands::open_project_in_explorer,
            commands::accept_delivery,
            commands::toggle_workspace_history_pin,
            commands::delete_workspace_history_record,
            commands::enable_version_protection,
            commands::create_manual_snapshot,
            commands::save_task_markdown,
            commands::read_workspace_file,
            commands::get_workspace_diff,
            commands::record_workspace_decision,
            commands::prepare_revision,
            commands::restore_snapshot,
            commands::recall_memory,
            commands::get_planner_memory,
            commands::add_planner_note,
            commands::delete_planner_note,
            commands::run_worker,
            commands::run_cross_review,
            commands::run_swarm,
            commands::list_chat_sessions,
            commands::save_chat_session,
            commands::delete_chat_session,
            commands::toggle_chat_session_pin,
            commands::sync_cross_memory,
            commands::get_memory_hub_state,
            commands::search_cross_memory,
            commands::save_user_profile_md,
            commands::save_project_memory_md,
            commands::compact_cross_memory,
            commands::get_skills_hub,
            commands::sync_skill_to_target,
            commands::save_skill_item,
            commands::distill_skill_draft,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Vidar application");

    // 窗口关闭或应用退出时同步清理全部运行中的子进程树，彻底杜绝后台幽灵进程
    app.run(|app_handle, event| {
        if matches!(event, RunEvent::ExitRequested { .. } | RunEvent::Exit) {
            let state = app_handle.state::<AppState>();
            if let Ok(guard) = state.active_cancel.lock() {
                if let Some(tx) = guard.as_ref() {
                    let _ = tx.send(true);
                }
            }
            runner::kill_all_tracked_pids(&state.active_pids);
        }
    });
}
