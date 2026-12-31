//! 本地应用配置持久化、5 大官方 CLI 自动探测与可用模型实时探测模块。
//!
//! 严格遵守零凭证接触原则：只探测可执行文件位置、调用官方无头列表命令，
//! 绝不读取任何官方 CLI 的 OAuth Token 或 `~/.config` 认证文件。

use crate::guardrails::GuardrailManager;
use crate::models::{
    AppSettings, CliMode, EffortStyle, ProviderConfig, ProviderModelOption, ProviderStatus,
    RoleAssignment, RoleSlotConfig, WorkflowMode,
};
use regex::Regex;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command as TokioCommand;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn default_circuit_breaker_keywords() -> Vec<String> {
    vec![
        "violation of Terms of Service".to_string(),
        "Terms of Service".to_string(),
        "service has been disabled".to_string(),
        "account has been suspended".to_string(),
        "account has been disabled".to_string(),
        "403 Forbidden".to_string(),
        "429 Too Many Requests".to_string(),
        "rate limit exceeded".to_string(),
        "quota exceeded".to_string(),
        "authentication failed".to_string(),
        "invalid_grant".to_string(),
    ]
}

pub fn default_state_dir() -> PathBuf {
    if let Ok(custom) = env::var("VIDAR_STATE_DIR") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("vidar")
}

/// 在 PATH 与常见官方安装位置探测本机官方 CLI 可执行文件。
pub fn detect_cli_binary(binary_names: &[&str], extra_candidates: &[PathBuf]) -> Option<PathBuf> {
    for candidate in extra_candidates {
        if candidate.is_file() {
            return Some(candidate.clone());
        }
    }

    let path_var = env::var_os("PATH")?;
    let extensions: Vec<&str> = if cfg!(windows) {
        vec!["", ".exe", ".cmd", ".bat"]
    } else {
        vec![""]
    };

    for dir in env::split_paths(&path_var) {
        for name in binary_names {
            for ext in &extensions {
                let candidate = dir.join(format!("{name}{ext}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn extra_candidates_for(provider_id: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    #[cfg(windows)]
    {
        if let Ok(local_app) = env::var("LOCALAPPDATA") {
            let local = PathBuf::from(local_app);
            match provider_id {
                "agy" => paths.push(local.join("agy").join("bin").join("agy.exe")),
                "opencode" => paths.push(
                    local
                        .join("Programs")
                        .join("ai.opencode.desktop")
                        .join("opencode-cli.exe"),
                ),
                _ => {}
            }
        }
        if let Ok(app_data) = env::var("APPDATA") {
            let npm = PathBuf::from(app_data).join("npm");
            match provider_id {
                "codex" => paths.push(npm.join("codex.cmd")),
                "claude" => paths.push(npm.join("claude.cmd")),
                _ => {}
            }
        }
        if let Ok(profile) = env::var("USERPROFILE") {
            let home = PathBuf::from(profile);
            match provider_id {
                "opencode" => paths.push(home.join(".opencode").join("bin").join("opencode.exe")),
                "claude" => paths.push(home.join(".local").join("bin").join("claude.exe")),
                _ => {}
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = dirs::home_dir() {
            let local_bin = home.join(".local").join("bin");
            match provider_id {
                "agy" => paths.push(local_bin.join("agy")),
                "opencode" => {
                    paths.push(home.join(".opencode").join("bin").join("opencode"));
                    paths.push(local_bin.join("opencode"));
                }
                "claude" => paths.push(local_bin.join("claude")),
                _ => {}
            }
        }
    }
    paths
}

/// 为 OpenCode 准备独立纯净的配置目录（plugins: [] + mcp: {}），
/// 彻底屏蔽桌面端计划/护盾插件与重型 MCP，同时绝不触碰任何外部凭证文件。
pub fn ensure_opencode_clean_config_dir(state_dir: &Path) -> PathBuf {
    let dir = state_dir.join("opencode-clean");
    let _ = fs::create_dir_all(&dir);
    let cfg = dir.join("opencode.json");
    let clean_json = r#"{
  "$schema": "https://opencode.ai/config.json",
  "plugins": [],
  "mcp": {
    "servers": {}
  }
}
"#;
    if !cfg.is_file() {
        let _ = fs::write(&cfg, clean_json);
    }
    dir
}

pub fn builtin_providers() -> Vec<ProviderConfig> {
    let mut agy_roles = HashMap::new();
    agy_roles.insert("plan".into(), vec!["--mode".into(), "plan".into()]);
    agy_roles.insert("review".into(), vec!["--mode".into(), "plan".into()]);
    agy_roles.insert(
        "implement".into(),
        vec!["--mode".into(), "accept-edits".into()],
    );

    let mut opencode_roles = HashMap::new();
    opencode_roles.insert("plan".into(), vec!["--agent".into(), "plan".into()]);
    opencode_roles.insert("review".into(), vec!["--agent".into(), "plan".into()]);
    opencode_roles.insert(
        "implement".into(),
        vec!["--agent".into(), "build".into(), "--auto".into()],
    );

    let mut codex_roles = HashMap::new();
    codex_roles.insert("plan".into(), vec!["--sandbox".into(), "read-only".into()]);
    codex_roles.insert(
        "review".into(),
        vec!["--sandbox".into(), "read-only".into()],
    );
    codex_roles.insert("implement".into(), vec![]);

    let mut claude_roles = HashMap::new();
    claude_roles.insert(
        "plan".into(),
        vec!["--permission-mode".into(), "plan".into()],
    );
    claude_roles.insert(
        "review".into(),
        vec!["--permission-mode".into(), "plan".into()],
    );
    claude_roles.insert("implement".into(), vec![]);

    let opencode_efforts = vec![
        "low".into(),
        "medium".into(),
        "high".into(),
        "xhigh".into(),
    ];

    vec![
        ProviderConfig {
            id: "agy".into(),
            display_name: "Antigravity (agy)".into(),
            description: "Google Antigravity 官方 CLI，模型 ID 已内置思考强度（如 -high/-xhigh）".into(),
            command: vec!["agy".into(), "--output-format".into(), "text".into()],
            mode: CliMode::Arg,
            prompt_flag: Some("-p".into()),
            stdin_prompt_flag: None,
            stdin_prompt_text: String::new(),
            model_flag: Some("--model".into()),
            effort_flag: None,
            effort_style: EffortStyle::None,
            supported_efforts: Vec::new(),
            role_args: agy_roles,
            max_concurrency: 1,
            cooldown_sec: 4.0,
            timeout_sec: 0, // 0 = 不限时，由用户按需手动停止
            enabled: true,
            builtin: true,
        },
        ProviderConfig {
            id: "opencode".into(),
            display_name: "OpenCode CLI".into(),
            description: "OpenCode 独立沙箱模式（--standalone 可瞬间急停，默认屏蔽桌面插件防锁死）".into(),
            command: vec![
                "opencode".into(),
                "--standalone".into(),
                "run".into(),
                "--archived".into(),
                "--format".into(),
                "default".into(),
            ],
            mode: CliMode::Arg,
            prompt_flag: None,
            stdin_prompt_flag: None,
            stdin_prompt_text: String::new(),
            model_flag: Some("-m".into()),
            effort_flag: None,
            effort_style: EffortStyle::ModelHash,
            supported_efforts: opencode_efforts,
            role_args: opencode_roles,
            max_concurrency: 4, // 支持 Swarm It! 多路独立 --standalone 并发执行
            cooldown_sec: 2.0,
            timeout_sec: 0,
            enabled: true,
            builtin: true,
        },
        ProviderConfig {
            id: "codex".into(),
            display_name: "Codex CLI".into(),
            description: "OpenAI Codex 官方 CLI（codex exec），支持 -m 指定模型与只读审计".into(),
            command: vec!["codex".into(), "exec".into()],
            mode: CliMode::Stdin,
            prompt_flag: None,
            stdin_prompt_flag: None,
            stdin_prompt_text: String::new(),
            model_flag: Some("-m".into()),
            effort_flag: None,
            effort_style: EffortStyle::None,
            supported_efforts: vec!["low".into(), "medium".into(), "high".into()],
            role_args: codex_roles,
            max_concurrency: 2,
            cooldown_sec: 3.0,
            timeout_sec: 0,
            enabled: true,
            builtin: true,
        },
        ProviderConfig {
            id: "claude".into(),
            display_name: "Claude Code".into(),
            description: "Anthropic Claude Code 官方 CLI，支持 --model 指定模型与只读规划".into(),
            command: vec![
                "claude".into(),
                "-p".into(),
                "--output-format".into(),
                "text".into(),
            ],
            mode: CliMode::Stdin,
            prompt_flag: None,
            stdin_prompt_flag: None,
            stdin_prompt_text: String::new(),
            model_flag: Some("--model".into()),
            effort_flag: None,
            effort_style: EffortStyle::None,
            supported_efforts: Vec::new(),
            role_args: claude_roles,
            max_concurrency: 2,
            cooldown_sec: 3.0,
            timeout_sec: 0,
            enabled: true,
            builtin: true,
        },
    ]
}

/// 解析某个 Provider 实际可执行路径。
pub fn resolve_provider_executable(provider: &ProviderConfig) -> Option<PathBuf> {
    let first = provider.command.first()?;
    let direct = PathBuf::from(first);
    if direct.is_absolute() && direct.is_file() {
        return Some(direct);
    }

    let extra = extra_candidates_for(&provider.id);
    let mut names: Vec<&str> = vec![first.as_str()];
    if provider.id == "opencode" {
        names.push("opencode-cli");
    }
    detect_cli_binary(&names, &extra)
}

/// 异步实时探测指定 Provider 本机可用的模型列表（带 12 秒超时，绝不阻塞 UI 线程）。
pub async fn list_provider_models_async(
    provider: &ProviderConfig,
    state_dir: &Path,
    opencode_isolate_plugins: bool,
) -> Result<Vec<ProviderModelOption>, String> {
    let Some(exec_path) = resolve_provider_executable(provider) else {
        return Ok(Vec::new());
    };

    let args: &[&str] = match provider.id.as_str() {
        "agy" => &["models"],
        "opencode" => &["--standalone", "models"],
        _ => return Ok(Vec::new()),
    };

    let mut cmd = TokioCommand::new(&exec_path);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if provider.id == "opencode" && opencode_isolate_plugins {
        let clean_dir = ensure_opencode_clean_config_dir(state_dir);
        cmd.env("OPENCODE_CONFIG_DIR", clean_dir);
    }
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = tokio::time::timeout(Duration::from_secs(12), cmd.output())
        .await
        .map_err(|_| format!("查询 {} 模型列表超时（12秒），请直接手动输入模型名或稍后重试。", provider.display_name))?
        .map_err(|e| format!("查询 {} 模型列表失败：{e}", provider.display_name))?;

    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(parse_cli_models_output(&provider.id, &stdout))
}

pub fn strip_ansi_codes(input: &str) -> String {
    let re = Regex::new(r"\x1b(?:\[[0-9;?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\))")
        .expect("valid ansi regex");
    re.replace_all(input, "").to_string()
}

pub fn parse_cli_models_output(provider_id: &str, stdout: &str) -> Vec<ProviderModelOption> {
    let clean_stdout = strip_ansi_codes(stdout);
    let mut options = Vec::new();
    match provider_id {
        "agy" => {
            // 兼容 Windows Tab 分隔与 Linux/TTY 多空格列对齐（如 `gemini-4-neon-high         Gemini Neon (High)`）
            let col_sep = Regex::new(r"(?:\t+|\s{2,})").expect("valid agy col sep");
            let id_re = Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9._:/-]{1,}$").expect("valid agy id re");
            for line in clean_stdout.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty()
                    || trimmed.starts_with("Fetching")
                    || trimmed.starts_with("Available")
                    || trimmed.starts_with("MODEL")
                    || trimmed.starts_with("---")
                {
                    continue;
                }
                let mut parts = col_sep.splitn(trimmed, 2);
                let raw_id = parts.next().unwrap_or("").trim();
                let raw_label = parts.next().unwrap_or("").trim();
                if raw_id.is_empty() || !id_re.is_match(raw_id) {
                    continue;
                }
                options.push(ProviderModelOption {
                    id: raw_id.to_string(),
                    label: if raw_label.is_empty() {
                        raw_id.to_string()
                    } else {
                        format!("{raw_label} ({raw_id})")
                    },
                });
            }
        }
        "opencode" => {
            for line in clean_stdout.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.contains(' ') || !trimmed.contains('/') {
                    continue;
                }
                options.push(ProviderModelOption {
                    id: trimmed.to_string(),
                    label: trimmed.to_string(),
                });
            }
        }
        _ => {}
    }
    options
}

pub fn probe_provider_statuses(
    settings: &AppSettings,
    guardrails: &GuardrailManager,
) -> Vec<ProviderStatus> {
    let cb_map = guardrails.all_circuit_breakers();
    settings
        .providers
        .iter()
        .map(|p| {
            let resolved = resolve_provider_executable(p);
            let cb = cb_map.get(&p.id);
            let tripped = cb.map(|r| r.tripped).unwrap_or(false);
            ProviderStatus {
                id: p.id.clone(),
                display_name: p.display_name.clone(),
                description: p.description.clone(),
                available: resolved.is_some(),
                resolved_path: resolved.map(|path| path.to_string_lossy().to_string()),
                enabled: p.enabled,
                builtin: p.builtin,
                mode: p.mode.clone(),
                command: p.command.clone(),
                supports_model: p.model_flag.is_some(),
                supported_efforts: p.supported_efforts.clone(),
                timeout_sec: p.timeout_sec,
                circuit_breaker_tripped: tripped,
                circuit_breaker_reason: cb.and_then(|r| {
                    if r.tripped {
                        Some(format!(
                            "命中风控关键词 '{}'：{}",
                            r.matched_keyword, r.raw_excerpt
                        ))
                    } else {
                        None
                    }
                }),
                circuit_breaker_tripped_at: cb.and_then(|r| {
                    if r.tripped {
                        Some(r.tripped_at.clone())
                    } else {
                        None
                    }
                }),
            }
        })
        .collect()
}

pub fn default_settings() -> AppSettings {
    let providers = builtin_providers();
    let available_ids: Vec<String> = providers
        .iter()
        .filter(|p| resolve_provider_executable(p).is_some())
        .map(|p| p.id.clone())
        .collect();

    let pick = |preferred: &[&str], fallback: &str| -> String {
        for id in preferred {
            if available_ids.iter().any(|a| a == id) {
                return (*id).to_string();
            }
        }
        available_ids
            .first()
            .cloned()
            .unwrap_or_else(|| fallback.to_string())
    };

    let planner_id = pick(&["agy", "claude", "codex", "opencode"], "agy");
    let builder_id = pick(&["opencode", "codex", "agy", "claude"], "opencode");
    let reviewer_id = pick(&["codex", "agy", "claude", "opencode"], "agy");

    AppSettings {
        recent_projects: Vec::new(),
        roles: RoleAssignment {
            planner: RoleSlotConfig {
                provider_id: planner_id,
                model: String::new(),
                effort: String::new(),
            },
            builder: RoleSlotConfig {
                provider_id: builder_id,
                model: String::new(),
                effort: String::new(),
            },
            reviewer: RoleSlotConfig {
                provider_id: reviewer_id,
                model: String::new(),
                effort: String::new(),
            },
        },
        workflow_mode: WorkflowMode::Rigorous,
        theme: "system".into(),
        experience_mode: crate::models::ExperienceMode::Developer,
        auto_retry_transient: false,
        opencode_isolate_plugins: true,
        providers,
        circuit_breaker_keywords: default_circuit_breaker_keywords(),
        dismissed_tips: Vec::new(),
        auto_snapshot_before_run: false,
    }
}

pub fn settings_file_path(state_dir: &Path) -> PathBuf {
    state_dir.join("settings.json")
}

pub fn load_settings(state_dir: &Path) -> AppSettings {
    let path = settings_file_path(state_dir);
    if !path.is_file() {
        return default_settings();
    }
    let Ok(raw) = fs::read_to_string(&path) else {
        return default_settings();
    };
    let Ok(mut loaded) = serde_json::from_str::<AppSettings>(&raw) else {
        return default_settings();
    };

    // 彻底移除旧版内置的 gemini 适配器，并自动升级 agy / opencode 独立沙箱配置
    loaded.providers.retain(|p| !(p.builtin && p.id == "gemini"));

    for builtin in builtin_providers() {
        if let Some(existing) = loaded.providers.iter_mut().find(|p| p.id == builtin.id) {
            if existing.model_flag.is_none() {
                existing.model_flag = builtin.model_flag;
            }
            if existing.builtin && existing.id == "agy" {
                existing.effort_flag = None;
                existing.effort_style = EffortStyle::None;
                existing.supported_efforts.clear();
                existing.description = builtin.description;
            } else if existing.builtin && existing.id == "opencode" {
                existing.command = builtin.command;
                existing.role_args = builtin.role_args;
                existing.supported_efforts = builtin.supported_efforts;
                existing.max_concurrency = builtin.max_concurrency;
                existing.description = builtin.description;
            } else {
                if existing.effort_flag.is_none() {
                    existing.effort_flag = builtin.effort_flag;
                }
                if existing.effort_style == EffortStyle::None
                    && builtin.effort_style != EffortStyle::None
                {
                    existing.effort_style = builtin.effort_style;
                }
                if existing.supported_efforts.is_empty() && !builtin.supported_efforts.is_empty() {
                    existing.supported_efforts = builtin.supported_efforts;
                }
            }
            if existing.builtin && existing.timeout_sec == 300 {
                existing.timeout_sec = 0;
            }
        } else {
            loaded.providers.push(builtin);
        }
    }

    // 若旧配置中某个角色仍指向已移除的 gemini，自动平滑迁移到已就绪主力 CLI
    let fallback_id = loaded
        .providers
        .iter()
        .find(|p| resolve_provider_executable(p).is_some())
        .map(|p| p.id.clone())
        .unwrap_or_else(|| "agy".into());
    for slot in [
        &mut loaded.roles.planner,
        &mut loaded.roles.builder,
        &mut loaded.roles.reviewer,
    ] {
        if slot.provider_id == "gemini" {
            slot.provider_id = fallback_id.clone();
            slot.model.clear();
            slot.effort.clear();
        }
        if slot.provider_id == "agy" {
            slot.effort.clear();
        }
    }
    if loaded.circuit_breaker_keywords.is_empty() {
        loaded.circuit_breaker_keywords = default_circuit_breaker_keywords();
    }
    // 将迁移升级后的配置（如 OpenCode --standalone 与清理旧版 gemini）立即落盘，避免磁盘残留旧命令
    let _ = save_settings(state_dir, &loaded);
    loaded
}

pub fn save_settings(state_dir: &Path, settings: &AppSettings) -> Result<(), String> {
    fs::create_dir_all(state_dir).map_err(|e| format!("创建配置目录失败：{e}"))?;
    let path = settings_file_path(state_dir);
    let serialized =
        serde_json::to_string_pretty(settings).map_err(|e| format!("序列化配置失败：{e}"))?;
    fs::write(&path, serialized).map_err(|e| format!("写入配置文件失败：{e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn settings_roundtrip_and_legacy_role_compat() {
        let dir = tempdir().unwrap();
        // 模拟旧版 string 形式的角色配置，确保平滑升级不崩溃
        let legacy_json = r#"{
            "recentProjects": [],
            "roles": { "planner": "agy", "builder": "opencode", "reviewer": "gemini" },
            "workflowMode": "rigorous",
            "theme": "light",
            "providers": [],
            "circuitBreakerKeywords": []
        }"#;
        fs::write(settings_file_path(dir.path()), legacy_json).unwrap();
        let loaded = load_settings(dir.path());
        assert_eq!(loaded.roles.planner.provider_id, "agy");
        assert_eq!(loaded.roles.builder.provider_id, "opencode");
        assert!(!loaded.auto_snapshot_before_run);
        assert!(loaded.providers.iter().any(|p| p.id == "agy" && p.timeout_sec == 0));
    }

    #[test]
    fn parses_real_agy_and_opencode_model_lists() {
        // 同时测试 Windows Tab 格式与 Linux 多空格对齐 + ANSI 颜色码格式
        let agy_out = "Fetching available models...\n\
            gemini-4-neon-xhigh\tGemini Neon (XHigh)\n\
            \x1b[36mgemini-4-neon-high\x1b[0m         Gemini Neon (High)\n\
            claude-opus-5-5-high       Claude Opus 5.5 (High)\n\
            gemini-pro-orchestrator    Orchestrator (Carbon)\n";
        let agy = parse_cli_models_output("agy", agy_out);
        assert_eq!(agy.len(), 4);
        assert_eq!(agy[0].id, "gemini-4-neon-xhigh");
        assert_eq!(agy[1].id, "gemini-4-neon-high");
        assert_eq!(agy[1].label, "Gemini Neon (High) (gemini-4-neon-high)");
        assert_eq!(agy[3].id, "gemini-pro-orchestrator");

        let oc_out = "opencode-go/deepseek-v4.1-flash\nrivo/gpt-6.3-astra\n";
        let oc = parse_cli_models_output("opencode", oc_out);
        assert_eq!(oc.len(), 2);
        assert_eq!(oc[1].id, "rivo/gpt-6.3-astra");
    }
}
