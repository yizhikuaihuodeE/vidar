//! Swarm Git Worktree 物理隔离与安全 3-Way 合并管理器。
//!
//! 彻底根治“多个并发子代理在同一个项目目录里互相覆盖文件、抢构建锁或互相干扰”的打架问题：
//! - 对 Git 仓库：在 Vidar 本地状态目录 `state_dir/worktrees/<swarm_id>/lane-<n>` 为每个子代理创建独立工作树与分支；
//! - 并发施工期 100% 物理隔离；
//! - 全部完工后按顺序将各路已提交的改动安全合并回主工作区（不自动提交到用户主分支，保留在工作区供 Diff 审阅）；
//! - 若两路改动确实命中同一行产生 3-Way 冲突，自动中止冲突合并并将该路 patch 完整留存至 `.agent/runs/`，零静默覆盖丢代码；
//! - 无论成功、失败或急停，均自动清理全部临时 worktree 目录与临时分支。

use crate::workspace::{agent_dir, is_git_repo, runs_dir};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct IsolatedLaneWorktree {
    pub lane_id: usize,
    pub branch_name: String,
    pub worktree_path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct LaneMergeOutcome {
    pub lane_id: usize,
    pub had_changes: bool,
    pub merged_cleanly: bool,
    pub conflict_patch_path: Option<String>,
    pub note: String,
}

fn run_git(dir: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    let mut cmd = Command::new("git");
    cmd.args(args).current_dir(dir);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.output().map_err(|e| format!("执行 git 失败：{e}"))
}

/// 判断项目是否满足 Git Worktree 物理隔离条件（必须是有效 Git 仓库且已存在 HEAD 提交）。
pub fn can_use_git_worktree(project_dir: &Path) -> bool {
    if !is_git_repo(project_dir) {
        return false;
    }
    run_git(project_dir, &["rev-parse", "--verify", "--quiet", "HEAD"])
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// 为 Swarm 的 N 条执行通道创建物理隔离的 Git Worktree（全部位于 state_dir 下，绝不污染项目目录）。
pub fn create_swarm_worktrees(
    state_dir: &Path,
    project_dir: &Path,
    swarm_id: &str,
    lane_count: usize,
) -> Result<Vec<IsolatedLaneWorktree>, String> {
    if !can_use_git_worktree(project_dir) {
        return Err("当前目录不是已提交的 Git 仓库，跳过 Worktree 物理隔离。".into());
    }

    let safe_swarm: String = swarm_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' })
        .collect();
    let base_root = state_dir.join("worktrees").join(&safe_swarm);
    fs::create_dir_all(&base_root).map_err(|e| format!("创建 worktree 根目录失败：{e}"))?;

    // 先拷贝主工作区当前的 .agent/ 状态文件（TASK.md / DECISIONS.md / REVIEW.md），让子代理在隔离目录里能读到最新任务书
    let src_agent = agent_dir(project_dir);
    let mut created = Vec::with_capacity(lane_count);

    for idx in 0..lane_count {
        let lane_id = idx + 1;
        let branch_name = format!("vidar-swarm/{safe_swarm}-lane-{lane_id}");
        let wt_path = base_root.join(format!("lane-{lane_id}"));
        let wt_str = wt_path.to_string_lossy().to_string();

        let out = run_git(
            project_dir,
            &["worktree", "add", "-b", &branch_name, &wt_str, "HEAD"],
        )?;
        if !out.status.success() {
            // 失败时回滚已创建的 worktree
            cleanup_swarm_worktrees(project_dir, &created);
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!("创建隔离工作树 lane-{lane_id} 失败：{err}"));
        }

        // 将主工作区的 .agent/TASK.md、DECISIONS.md、REVIEW.md、.gitignore 同步到隔离工作树中
        let dst_agent = agent_dir(&wt_path);
        let _ = fs::create_dir_all(&dst_agent);
        for fname in [".gitignore", "TASK.md", "DECISIONS.md", "REVIEW.md"] {
            let src_f = src_agent.join(fname);
            if src_f.is_file() {
                let _ = fs::copy(&src_f, dst_agent.join(fname));
            }
        }

        created.push(IsolatedLaneWorktree {
            lane_id,
            branch_name,
            worktree_path: wt_path,
        });
    }

    Ok(created)
}

/// 在单个隔离 worktree 内将该通道的改动打包为一个独立临时提交，返回是否存在改动。
pub fn commit_lane_worktree_changes(lane: &IsolatedLaneWorktree) -> Result<bool, String> {
    // 确保 .agent/ 不会被提交进临时分支
    let wt_agent_gi = agent_dir(&lane.worktree_path).join(".gitignore");
    if !wt_agent_gi.is_file() {
        let _ = fs::create_dir_all(agent_dir(&lane.worktree_path));
        let _ = fs::write(&wt_agent_gi, "*\n");
    }

    let status_out = run_git(&lane.worktree_path, &["status", "--porcelain"])?;
    let status_text = String::from_utf8_lossy(&status_out.stdout);
    let has_real_changes = status_text.lines().any(|l| {
        let p = l.get(3..).unwrap_or("").trim().replace('\\', "/");
        !p.is_empty() && p != ".agent" && !p.starts_with(".agent/")
    });
    if !has_real_changes {
        return Ok(false);
    }

    let add_out = run_git(&lane.worktree_path, &["add", "-A"])?;
    if !add_out.status.success() {
        return Err(format!(
            "暂存 lane-{} 改动失败：{}",
            lane.lane_id,
            String::from_utf8_lossy(&add_out.stderr)
        ));
    }

    // 使用局部作者信息提交临时分支，不依赖全局 git config
    let commit_out = run_git(
        &lane.worktree_path,
        &[
            "-c",
            "user.name=Vidar Swarm",
            "-c",
            "user.email=swarm@vidar.local",
            "commit",
            "-m",
            &format!("vidar-swarm: lane-{} changes", lane.lane_id),
        ],
    )?;
    if !commit_out.status.success() {
        let stderr = String::from_utf8_lossy(&commit_out.stderr);
        if stderr.contains("nothing to commit") {
            return Ok(false);
        }
        return Err(format!("提交 lane-{} 临时分支失败：{stderr}", lane.lane_id));
    }
    Ok(true)
}

/// 将单条隔离通道的提交以 3-Way Patch 方式安全合并回主工作区（不自动创建提交，便于用户查看完整 Diff）。
/// 若遇真实冲突，绝不破坏主工作区，而是将完整 patch 保存到 `.agent/runs/` 供人工合并。
pub fn merge_lane_into_main_workspace(
    project_dir: &Path,
    swarm_id: &str,
    lane: &IsolatedLaneWorktree,
) -> LaneMergeOutcome {
    let had_changes = match commit_lane_worktree_changes(lane) {
        Ok(b) => b,
        Err(e) => {
            return LaneMergeOutcome {
                lane_id: lane.lane_id,
                had_changes: false,
                merged_cleanly: false,
                conflict_patch_path: None,
                note: format!("通道 #{} 收集改动异常：{e}", lane.lane_id),
            };
        }
    };

    if !had_changes {
        return LaneMergeOutcome {
            lane_id: lane.lane_id,
            had_changes: false,
            merged_cleanly: true,
            conflict_patch_path: None,
            note: format!("通道 #{} 无代码文件变动。", lane.lane_id),
        };
    }

    // 导出该通道相对基线 HEAD 的完整 binary-safe diff patch
    let diff_out = match run_git(
        project_dir,
        &["diff", "--binary", &format!("HEAD..{}", lane.branch_name)],
    ) {
        Ok(o) if o.status.success() => o.stdout,
        _ => {
            return LaneMergeOutcome {
                lane_id: lane.lane_id,
                had_changes: true,
                merged_cleanly: false,
                conflict_patch_path: None,
                note: format!("通道 #{} 导出改动补丁失败。", lane.lane_id),
            };
        }
    };

    if diff_out.is_empty() {
        return LaneMergeOutcome {
            lane_id: lane.lane_id,
            had_changes: false,
            merged_cleanly: true,
            conflict_patch_path: None,
            note: format!("通道 #{} 改动为空。", lane.lane_id),
        };
    }

    let r_dir = runs_dir(project_dir);
    let _ = fs::create_dir_all(&r_dir);
    let patch_path = r_dir.join(format!("{swarm_id}-lane-{}.patch", lane.lane_id));
    if let Err(e) = fs::write(&patch_path, &diff_out) {
        return LaneMergeOutcome {
            lane_id: lane.lane_id,
            had_changes: true,
            merged_cleanly: false,
            conflict_patch_path: None,
            note: format!("保存通道 #{} 补丁失败：{e}", lane.lane_id),
        };
    }

    let patch_str = patch_path.to_string_lossy().to_string();

    // 先用 git apply --check 做无副作用预检；通过才真正应用，冲突则绝不污染主工作区并完整保留 patch
    let check_ok = run_git(project_dir, &["apply", "--check", "--whitespace=nowarn", &patch_str])
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !check_ok {
        return LaneMergeOutcome {
            lane_id: lane.lane_id,
            had_changes: true,
            merged_cleanly: false,
            conflict_patch_path: Some(patch_str.clone()),
            note: format!(
                "通道 #{} 与其他通道改动命中同一文件区域，为防止覆盖已保留主工作区现状，该路完整补丁已保存至 `{}`。",
                lane.lane_id, patch_str
            ),
        };
    }

    let apply_out = run_git(project_dir, &["apply", "--whitespace=nowarn", &patch_str]);
    match apply_out {
        Ok(o) if o.status.success() => {
            // 合并成功后删除临时 patch 文件保持干净
            let _ = fs::remove_file(&patch_path);
            LaneMergeOutcome {
                lane_id: lane.lane_id,
                had_changes: true,
                merged_cleanly: true,
                conflict_patch_path: None,
                note: format!("通道 #{} 已从独立 Worktree 无冲突合并回主工作区。", lane.lane_id),
            }
        }
        Ok(o) => {
            let err_msg = String::from_utf8_lossy(&o.stderr).trim().to_string();
            LaneMergeOutcome {
                lane_id: lane.lane_id,
                had_changes: true,
                merged_cleanly: false,
                conflict_patch_path: Some(patch_str.clone()),
                note: format!(
                    "通道 #{} 与其他通道存在文件行冲突，未强行覆盖；完整补丁已安全保留在 `{}`（原因：{}）。",
                    lane.lane_id,
                    patch_str,
                    err_msg.chars().take(160).collect::<String>()
                ),
            }
        }
        Err(e) => LaneMergeOutcome {
            lane_id: lane.lane_id,
            had_changes: true,
            merged_cleanly: false,
            conflict_patch_path: Some(patch_str),
            note: format!("通道 #{} 合并失败：{e}", lane.lane_id),
        },
    }
}

/// 清理全部临时 Worktree 目录与临时分支，确保绝不留下孤儿工作树。
pub fn cleanup_swarm_worktrees(project_dir: &Path, lanes: &[IsolatedLaneWorktree]) {
    for lane in lanes {
        let wt_str = lane.worktree_path.to_string_lossy().to_string();
        let _ = run_git(project_dir, &["worktree", "remove", "--force", &wt_str]);
        let _ = fs::remove_dir_all(&lane.worktree_path);
        let _ = run_git(project_dir, &["branch", "-D", &lane.branch_name]);
    }
    let _ = run_git(project_dir, &["worktree", "prune"]);
    if let Some(first) = lanes.first() {
        if let Some(parent) = first.worktree_path.parent() {
            let _ = fs::remove_dir(parent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn init_repo(dir: &Path) {
        assert!(run_git(dir, &["init"]).unwrap().status.success());
        assert!(run_git(dir, &["config", "user.email", "dev@vidar.dev"]).unwrap().status.success());
        assert!(run_git(dir, &["config", "user.name", "Vidar Dev"]).unwrap().status.success());
        fs::write(dir.join("README.md"), "# Demo\n").unwrap();
        assert!(run_git(dir, &["add", "."]).unwrap().status.success());
        assert!(run_git(dir, &["commit", "-m", "init"]).unwrap().status.success());
    }

    #[test]
    fn parallel_worktrees_isolate_writes_merge_cleanly_and_cleanup() {
        let tmp = tempdir().unwrap();
        let state = tmp.path().join("state");
        let repo = tmp.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        init_repo(&repo);

        assert!(can_use_git_worktree(&repo));
        let lanes = create_swarm_worktrees(&state, &repo, "swarm-test-1", 2).unwrap();
        assert_eq!(lanes.len(), 2);

        // 模拟两路子代理各自在隔离目录同时写不同文件
        fs::write(lanes[0].worktree_path.join("module_a.txt"), "from lane 1\n").unwrap();
        fs::write(lanes[1].worktree_path.join("module_b.txt"), "from lane 2\n").unwrap();

        let m1 = merge_lane_into_main_workspace(&repo, "swarm-test-1", &lanes[0]);
        let m2 = merge_lane_into_main_workspace(&repo, "swarm-test-1", &lanes[1]);
        assert!(m1.had_changes && m1.merged_cleanly);
        assert!(m2.had_changes && m2.merged_cleanly);

        cleanup_swarm_worktrees(&repo, &lanes);

        // 主工作区同时拥有两路成果，且临时工作树已彻底清理
        assert_eq!(fs::read_to_string(repo.join("module_a.txt")).unwrap().trim(), "from lane 1");
        assert_eq!(fs::read_to_string(repo.join("module_b.txt")).unwrap().trim(), "from lane 2");
        assert!(!lanes[0].worktree_path.exists());
        assert!(!lanes[1].worktree_path.exists());
    }
}
