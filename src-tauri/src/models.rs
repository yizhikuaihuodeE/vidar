//! Vidar 前后端共享强类型数据模型（统一 camelCase JSON 序列化）。

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CliMode {
    Stdin,
    Arg,
    StdinWithArg,
    StdinOrArg,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum EffortStyle {
    /// 独立标志位，如 `--effort high`
    Flag,
    /// 拼接到模型名后缀，如 `-m provider/model#high`（OpenCode 规范）
    ModelHash,
    /// 不支持或由模型名本身决定
    #[default]
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub command: Vec<String>,
    pub mode: CliMode,
    pub prompt_flag: Option<String>,
    pub stdin_prompt_flag: Option<String>,
    pub stdin_prompt_text: String,
    #[serde(default)]
    pub model_flag: Option<String>,
    #[serde(default)]
    pub effort_flag: Option<String>,
    #[serde(default)]
    pub effort_style: EffortStyle,
    #[serde(default)]
    pub supported_efforts: Vec<String>,
    pub role_args: HashMap<String, Vec<String>>,
    pub max_concurrency: usize,
    pub cooldown_sec: f64,
    /// 0 表示不限时，等待任务自然完成（用户可随时手动停止）
    #[serde(default)]
    pub timeout_sec: u64,
    pub enabled: bool,
    pub builtin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderModelOption {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub available: bool,
    pub resolved_path: Option<String>,
    pub enabled: bool,
    pub builtin: bool,
    pub mode: CliMode,
    pub command: Vec<String>,
    pub supports_model: bool,
    pub supported_efforts: Vec<String>,
    pub timeout_sec: u64,
    pub circuit_breaker_tripped: bool,
    pub circuit_breaker_reason: Option<String>,
    pub circuit_breaker_tripped_at: Option<String>,
}

/// 单个角色的完整配置：提供方 CLI + 可选指定模型 + 可选推理强度。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RoleSlotConfig {
    pub provider_id: String,
    pub model: String,
    pub effort: String,
}

impl RoleSlotConfig {
    pub fn simple(provider_id: impl Into<String>) -> Self {
        Self {
            provider_id: provider_id.into(),
            model: String::new(),
            effort: String::new(),
        }
    }
}

/// 兼容旧版 settings.json（纯字符串 "agy"）与新版对象（{ providerId, model, effort }）。
impl<'de> Deserialize<'de> for RoleSlotConfig {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum RawSlot {
            Legacy(String),
            Full {
                #[serde(rename = "providerId")]
                provider_id: String,
                #[serde(default)]
                model: String,
                #[serde(default)]
                effort: String,
            },
        }
        match RawSlot::deserialize(deserializer)? {
            RawSlot::Legacy(id) => Ok(RoleSlotConfig::simple(id)),
            RawSlot::Full {
                provider_id,
                model,
                effort,
            } => Ok(RoleSlotConfig {
                provider_id,
                model,
                effort,
            }),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleAssignment {
    pub planner: RoleSlotConfig,
    pub builder: RoleSlotConfig,
    pub reviewer: RoleSlotConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowMode {
    Quick,
    Rigorous,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub recent_projects: Vec<String>,
    pub roles: RoleAssignment,
    pub workflow_mode: WorkflowMode,
    pub theme: String,
    pub providers: Vec<ProviderConfig>,
    pub circuit_breaker_keywords: Vec<String>,
    /// 用户主动关闭过的一次性提示 ID（如 "role_cost_tip"）
    #[serde(default)]
    pub dismissed_tips: Vec<String>,
    /// 是否在每次执行前自动打快照（默认关闭，改为按需手动留存快照）
    #[serde(default)]
    pub auto_snapshot_before_run: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
    pub settings: AppSettings,
    pub provider_statuses: Vec<ProviderStatus>,
    pub state_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionEntry {
    pub id: String,
    pub date: String,
    pub title: String,
    pub body: String,
    pub raw: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotRecord {
    pub id: String,
    pub label: String,
    pub snapshot_ref: String,
    pub base_head: String,
    pub kind: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocFileInfo {
    pub rel_path: String,
    pub name: String,
    pub display_title: String,
    pub size_bytes: u64,
    pub is_markdown: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffInfo {
    pub is_git_repo: bool,
    pub requested_base_ref: String,
    pub effective_base_ref: Option<String>,
    pub stat: String,
    pub diff: String,
    pub untracked_files: Vec<String>,
    pub truncated: bool,
    pub total_chars: usize,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRecord {
    pub id: String,
    pub timestamp: String,
    /// "plan" | "implement" | "swarm" | "review"
    pub kind: String,
    pub title: String,
    pub goal: String,
    pub provider: String,
    pub model_used: String,
    pub effort_used: String,
    pub ok: bool,
    pub cancelled: bool,
    pub accepted: bool,
    pub pinned: bool,
    pub duration_sec: f64,
    pub summary: String,
    #[serde(default)]
    pub how_to_use: String,
    pub highlights: Vec<String>,
    pub changed_files: Vec<String>,
    pub snapshot_ref: Option<String>,
    pub error: Option<String>,
    pub plan_proposal: Option<PlanProposal>,
    pub run_log_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceState {
    pub project_dir: String,
    pub project_name: String,
    pub initialized: bool,
    pub is_git_repo: bool,
    pub git_branch: String,
    pub git_head: String,
    pub changed_files: Vec<String>,
    pub task_md: String,
    pub decisions_md: String,
    pub review_md: String,
    pub handoff_md: String,
    pub decisions: Vec<DecisionEntry>,
    pub doc_files: Vec<DocFileInfo>,
    pub recent_runs: Vec<String>,
    pub snapshots: Vec<SnapshotRecord>,
    pub history: Vec<HistoryRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedFileInfo {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackedContext {
    pub prompt: String,
    pub char_count: usize,
    pub estimated_tokens: usize,
    pub included_files: Vec<String>,
    pub skipped_files: Vec<SkippedFileInfo>,
    pub truncated: bool,
}

/// 面向普通用户的可读策划提案（聚焦预期效果与实用建议，底层 TASK.md 静默同步落盘）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanProposal {
    pub expected_outcomes: Vec<String>,
    pub suggestions: Vec<String>,
    pub scope_summary: String,
    pub task_markdown: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerRunResult {
    pub ok: bool,
    pub cancelled: bool,
    pub run_id: String,
    pub provider: String,
    pub model_used: String,
    pub effort_used: String,
    pub role: String,
    pub exit_code: Option<i32>,
    pub duration_sec: f64,
    pub summary: String,
    #[serde(default)]
    pub how_to_use: String,
    pub verification: String,
    pub open_risks: String,
    pub changed_files: Vec<String>,
    pub run_log_path: String,
    pub handoff_path: String,
    pub snapshot_ref: Option<String>,
    pub prompt_char_count: usize,
    pub estimated_tokens: usize,
    pub error: Option<String>,
    pub circuit_breaker_tripped: bool,
    pub output_preview: String,
    pub plan_proposal: Option<PlanProposal>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossReviewFinding {
    pub severity: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossReviewResult {
    pub run: WorkerRunResult,
    pub base_ref: String,
    pub diff_stat: String,
    pub diff_truncated: bool,
    pub findings: Vec<CrossReviewFinding>,
    pub report_markdown: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisionPrepared {
    pub round_number: usize,
    pub base_commit: String,
    pub review_path: String,
    pub review_md: String,
    pub suggested_context_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryMatch {
    pub project_name: String,
    pub project_dir: String,
    pub doc_type: String,
    pub entry_id: String,
    pub title: String,
    pub body: String,
    pub source_path: String,
    pub updated_at: String,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannerNote {
    pub id: String,
    pub category: String,
    pub title: String,
    pub content: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineProfile {
    pub os: String,
    pub arch: String,
    pub runtimes: Vec<String>,
    pub available_clis: Vec<String>,
    pub detected_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectHistoryItem {
    pub project_name: String,
    pub project_dir: String,
    pub decision_count: usize,
    pub latest_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannerMemoryBundle {
    pub machine_profile: MachineProfile,
    pub notes: Vec<PlannerNote>,
    pub project_history: Vec<ProjectHistoryItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamLogEvent {
    pub run_id: String,
    pub provider: String,
    pub role: String,
    pub stream: String,
    pub line: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmStreamEvent {
    pub swarm_id: String,
    pub lane_id: usize,
    pub lane_title: String,
    pub provider: String,
    pub status: String,
    pub line: String,
    pub lines_count: usize,
    pub duration_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmLaneResult {
    pub lane_id: usize,
    pub lane_title: String,
    pub provider: String,
    pub model_used: String,
    pub effort_used: String,
    pub ok: bool,
    pub cancelled: bool,
    pub duration_sec: f64,
    pub summary: String,
    #[serde(default)]
    pub how_to_use: String,
    pub error: Option<String>,
    pub run_log_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmRunResult {
    pub swarm_id: String,
    pub ok: bool,
    pub cancelled: bool,
    pub total_duration_sec: f64,
    pub succeeded_lanes: usize,
    pub total_lanes: usize,
    pub combined_summary: String,
    #[serde(default)]
    pub how_to_use: String,
    pub highlights: Vec<String>,
    pub changed_files: Vec<String>,
    pub lanes: Vec<SwarmLaneResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CircuitBreakerRecord {
    pub tripped: bool,
    pub provider: String,
    pub matched_keyword: String,
    pub raw_excerpt: String,
    pub log_path: Option<String>,
    pub tripped_at: String,
}
