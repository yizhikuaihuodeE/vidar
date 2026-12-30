export type CliMode = "stdin" | "arg" | "stdin_with_arg" | "stdin_or_arg";
export type EffortStyle = "flag" | "model_hash" | "none";
export type WorkflowMode = "quick" | "rigorous";
export type ThemeMode = "light" | "dark";
export type WorkerRole = "plan" | "implement" | "review";

export interface ProviderConfig {
  id: string;
  displayName: string;
  description: string;
  command: string[];
  mode: CliMode;
  promptFlag: string | null;
  stdinPromptFlag: string | null;
  stdinPromptText: string;
  modelFlag: string | null;
  effortFlag: string | null;
  effortStyle: EffortStyle;
  supportedEfforts: string[];
  roleArgs: Record<string, string[]>;
  maxConcurrency: number;
  cooldownSec: number;
  /** 0 表示不限时 */
  timeoutSec: number;
  enabled: boolean;
  builtin: boolean;
}

export interface ProviderModelOption {
  id: string;
  label: string;
}

export interface ProviderStatus {
  id: string;
  displayName: string;
  description: string;
  available: boolean;
  resolvedPath: string | null;
  enabled: boolean;
  builtin: boolean;
  mode: CliMode;
  command: string[];
  supportsModel: boolean;
  supportedEfforts: string[];
  timeoutSec: number;
  circuitBreakerTripped: boolean;
  circuitBreakerReason: string | null;
  circuitBreakerTrippedAt: string | null;
}

export interface RoleSlotConfig {
  providerId: string;
  model: string;
  effort: string;
}

export interface RoleAssignment {
  planner: RoleSlotConfig;
  builder: RoleSlotConfig;
  reviewer: RoleSlotConfig;
}

export interface AppSettings {
  recentProjects: string[];
  roles: RoleAssignment;
  workflowMode: WorkflowMode;
  theme: ThemeMode;
  providers: ProviderConfig[];
  circuitBreakerKeywords: string[];
  dismissedTips: string[];
  autoSnapshotBeforeRun: boolean;
}

export interface BootstrapState {
  settings: AppSettings;
  providerStatuses: ProviderStatus[];
  stateDir: string;
}

export interface DecisionEntry {
  id: string;
  date: string;
  title: string;
  body: string;
  raw: string;
}

export interface SnapshotRecord {
  id: string;
  label: string;
  snapshotRef: string;
  baseHead: string;
  kind: string;
  createdAt: string;
}

export interface DocFileInfo {
  relPath: string;
  name: string;
  displayTitle: string;
  sizeBytes: number;
  isMarkdown: boolean;
}

export interface GitDiffInfo {
  isGitRepo: boolean;
  requestedBaseRef: string;
  effectiveBaseRef: string | null;
  stat: string;
  diff: string;
  untrackedFiles: string[];
  truncated: boolean;
  totalChars: number;
  note: string;
}

export interface HistoryRecord {
  id: string;
  timestamp: string;
  kind: "plan" | "implement" | "swarm" | "review" | string;
  title: string;
  goal: string;
  provider: string;
  modelUsed: string;
  effortUsed: string;
  ok: boolean;
  cancelled: boolean;
  accepted: boolean;
  pinned: boolean;
  durationSec: number;
  summary: string;
  howToUse: string;
  highlights: string[];
  changedFiles: string[];
  snapshotRef: string | null;
  error: string | null;
  planProposal: PlanProposal | null;
  runLogPath: string;
}

export interface WorkspaceState {
  projectDir: string;
  projectName: string;
  initialized: boolean;
  isGitRepo: boolean;
  gitBranch: string;
  gitHead: string;
  changedFiles: string[];
  taskMd: string;
  decisionsMd: string;
  reviewMd: string;
  handoffMd: string;
  decisions: DecisionEntry[];
  docFiles: DocFileInfo[];
  recentRuns: string[];
  snapshots: SnapshotRecord[];
  history: HistoryRecord[];
}

export interface PlanProposal {
  expectedOutcomes: string[];
  suggestions: string[];
  scopeSummary: string;
  taskMarkdown: string;
}

export interface WorkerRunResult {
  ok: boolean;
  cancelled: boolean;
  runId: string;
  provider: string;
  modelUsed: string;
  effortUsed: string;
  role: string;
  exitCode: number | null;
  durationSec: number;
  summary: string;
  howToUse: string;
  verification: string;
  openRisks: string;
  changedFiles: string[];
  runLogPath: string;
  handoffPath: string;
  snapshotRef: string | null;
  promptCharCount: number;
  estimatedTokens: number;
  error: string | null;
  circuitBreakerTripped: boolean;
  outputPreview: string;
  planProposal: PlanProposal | null;
}

export interface CrossReviewFinding {
  severity: "blocker" | "suggestion" | "verified" | string;
  text: string;
}

export interface CrossReviewResult {
  run: WorkerRunResult;
  baseRef: string;
  diffStat: string;
  diffTruncated: boolean;
  findings: CrossReviewFinding[];
  reportMarkdown: string;
}

export interface RevisionPrepared {
  roundNumber: number;
  baseCommit: string;
  reviewPath: string;
  reviewMd: string;
  suggestedContextFiles: string[];
}

export interface MemoryMatch {
  projectName: string;
  projectDir: string;
  docType: string;
  entryId: string;
  title: string;
  body: string;
  sourcePath: string;
  updatedAt: string;
  score: number;
}

export interface PlannerNote {
  id: string;
  category: string;
  title: string;
  content: string;
  updatedAt: string;
}

export interface MachineProfile {
  os: string;
  arch: string;
  runtimes: string[];
  availableClis: string[];
  detectedAt: string;
}

export interface ProjectHistoryItem {
  projectName: string;
  projectDir: string;
  decisionCount: number;
  latestSummary: string;
}

export interface PlannerMemoryBundle {
  machineProfile: MachineProfile;
  notes: PlannerNote[];
  projectHistory: ProjectHistoryItem[];
}

export interface StreamLogEvent {
  runId: string;
  provider: string;
  role: string;
  stream: "stdout" | "stderr" | "status" | string;
  line: string;
}

export interface SwarmStreamEvent {
  swarmId: string;
  laneId: number;
  laneTitle: string;
  provider: string;
  status: "queued" | "running" | "done" | "error" | "cancelled" | string;
  line: string;
  linesCount: number;
  durationSec: number;
}

export interface SwarmLaneResult {
  laneId: number;
  laneTitle: string;
  provider: string;
  modelUsed: string;
  effortUsed: string;
  ok: boolean;
  cancelled: boolean;
  durationSec: number;
  summary: string;
  howToUse: string;
  error: string | null;
  runLogPath: string;
}

export interface SwarmRunResult {
  swarmId: string;
  ok: boolean;
  cancelled: boolean;
  totalDurationSec: number;
  succeededLanes: number;
  totalLanes: number;
  combinedSummary: string;
  howToUse: string;
  highlights: string[];
  changedFiles: string[];
  lanes: SwarmLaneResult[];
}
