//! 零大模型 Token 本地项目代码地图（PROJECT_MAP）生成器。
//!
//! 解决“每次开空白对话都要花几轮 ls/find/grep 摸索项目”的冷启动浪费问题：
//! - 纯 Rust 本地毫秒级扫描（< 30ms），不消耗任何大模型额度；
//! - 自动识别技术栈、关键入口文件、真实构建/测试命令（package.json / Cargo.toml / pyproject.toml）；
//! - 对包含上千资源文件的目录（如贴图/媒体目录）自动折叠为单行计数，严格控制在 3,200 字符以内，
//!   既让 Agent 第一秒掌握项目全貌，又不污染上下文或破坏 Prompt Cache。

use crate::models::ProjectMapInfo;
use chrono::Local;
use serde_json::Value;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

const IGNORED_DIRS: &[&str] = &[
    ".git",
    ".agent",
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    ".next",
    ".nuxt",
    ".venv",
    "venv",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".cache",
    ".idea",
    ".vscode",
    "vendor",
    "coverage",
    ".gradle",
    "Pods",
];

const MAX_MAP_CHARS: usize = 3_200;
const MAX_CHILDREN_PER_DIR: usize = 16;
const MAX_TREE_LINES: usize = 65;

fn project_map_cache_path(state_dir: &Path, project_dir: &Path) -> PathBuf {
    let dir = state_dir.join("project_maps");
    let _ = fs::create_dir_all(&dir);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    project_dir
        .to_string_lossy()
        .to_lowercase()
        .replace('\\', "/")
        .hash(&mut hasher);
    dir.join(format!("{:016x}.md", hasher.finish()))
}

fn detect_stack_and_commands(project_dir: &Path) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut stack = Vec::new();
    let mut commands = Vec::new();
    let mut key_files = Vec::new();

    // 1. Node / TypeScript / Frontend
    let pkg_path = project_dir.join("package.json");
    if pkg_path.is_file() {
        key_files.push("package.json".to_string());
        if let Ok(raw) = fs::read_to_string(&pkg_path) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                let mut tags = vec!["Node.js"];
                let deps = v.get("dependencies").and_then(|d| d.as_object());
                let dev_deps = v.get("devDependencies").and_then(|d| d.as_object());
                let has_dep = |k: &str| {
                    deps.map(|m| m.contains_key(k)).unwrap_or(false)
                        || dev_deps.map(|m| m.contains_key(k)).unwrap_or(false)
                };
                if has_dep("typescript") {
                    tags.push("TypeScript");
                }
                if has_dep("react") {
                    tags.push("React");
                }
                if has_dep("vue") {
                    tags.push("Vue");
                }
                if has_dep("next") {
                    tags.push("Next.js");
                }
                if has_dep("vite") {
                    tags.push("Vite");
                }
                if has_dep("@tauri-apps/api") {
                    tags.push("Tauri 2");
                }
                stack.push(tags.join(" / "));

                if let Some(scripts) = v.get("scripts").and_then(|s| s.as_object()) {
                    for name in ["dev", "typecheck", "lint", "test", "build"] {
                        if let Some(val) = scripts.get(name).and_then(|x| x.as_str()) {
                            commands.push(format!("`npm run {name}` ({})", val.chars().take(48).collect::<String>()));
                        }
                    }
                }
            }
        }
    }

    // 2. Rust / Tauri backend
    let cargo_candidates = [
        ("Cargo.toml", ""),
        ("src-tauri/Cargo.toml", " --manifest-path src-tauri/Cargo.toml"),
    ];
    for (rel, flag) in cargo_candidates {
        let p = project_dir.join(rel);
        if p.is_file() {
            key_files.push(rel.to_string());
            if !stack.iter().any(|s| s.contains("Rust")) {
                stack.push("Rust (Cargo)".to_string());
            }
            commands.push(format!("`cargo test{flag}`"));
            commands.push(format!("`cargo clippy{flag} --all-targets -- -D warnings`"));
        }
    }

    // 3. Python
    let pyproj = project_dir.join("pyproject.toml");
    let reqs = project_dir.join("requirements.txt");
    if pyproj.is_file() || reqs.is_file() {
        stack.push("Python".to_string());
        if pyproj.is_file() {
            key_files.push("pyproject.toml".to_string());
        } else {
            key_files.push("requirements.txt".to_string());
        }
        commands.push("`pytest`".to_string());
    }

    // 4. Go / CMake / Godot / Unity
    if project_dir.join("go.mod").is_file() {
        stack.push("Go".to_string());
        key_files.push("go.mod".to_string());
        commands.push("`go test ./...`".to_string());
    }
    if project_dir.join("CMakeLists.txt").is_file() {
        stack.push("C/C++ (CMake)".to_string());
        key_files.push("CMakeLists.txt".to_string());
    }
    if project_dir.join("project.godot").is_file() {
        stack.push("Godot Engine".to_string());
        key_files.push("project.godot".to_string());
    }

    // 5. 常见核心文档与规则入口
    for doc in ["AGENTS.md", "README.md", "CLAUDE.md", "src-tauri/tauri.conf.json"] {
        if project_dir.join(doc).is_file() {
            key_files.push(doc.to_string());
        }
    }

    (stack, commands, key_files)
}

fn count_immediate_entries(dir: &Path) -> usize {
    fs::read_dir(dir)
        .map(|it| it.flatten().count())
        .unwrap_or(0)
}

fn walk_compact_tree(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    lines: &mut Vec<String>,
    total_files_seen: &mut usize,
) {
    if depth > max_depth || lines.len() >= MAX_TREE_LINES {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };

    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    let mut files: Vec<String> = Vec::new();

    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') && name != ".github" && name != ".agents" {
            continue;
        }
        let p = entry.path();
        if p.is_dir() {
            if IGNORED_DIRS.contains(&name.as_str()) {
                continue;
            }
            dirs.push((name, p));
        } else {
            *total_files_seen += 1;
            files.push(name);
        }
    }

    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    files.sort();

    let indent = "  ".repeat(depth);

    // 大资源目录智能折叠（例如包含 1369 张贴图的目录直接压成一行，绝不撑爆上下文）
    if files.len() > MAX_CHILDREN_PER_DIR {
        let sample: Vec<&str> = files.iter().take(3).map(|s| s.as_str()).collect();
        lines.push(format!(
            "{indent}- ({} 个文件，示例：{}, …)",
            files.len(),
            sample.join(", ")
        ));
    } else {
        for f in files.iter().take(MAX_CHILDREN_PER_DIR) {
            if lines.len() >= MAX_TREE_LINES {
                break;
            }
            lines.push(format!("{indent}- {f}"));
        }
    }

    for (shown_dirs, (name, p)) in dirs.iter().enumerate() {
        if lines.len() >= MAX_TREE_LINES {
            break;
        }
        if shown_dirs >= MAX_CHILDREN_PER_DIR {
            lines.push(format!("{indent}- …（其余 {} 个子目录已折叠）", dirs.len() - shown_dirs));
            break;
        }
        let child_cnt = count_immediate_entries(p);
        if child_cnt > 40 {
            lines.push(format!("{indent}- {name}/ （约 {child_cnt} 项，大目录已折叠）"));
        } else {
            lines.push(format!("{indent}- {name}/"));
            walk_compact_tree(p, depth + 1, max_depth, lines, total_files_seen);
        }
    }
}

/// 扫描项目生成精简的零 Token 项目地图并缓存在 Vidar 本地状态目录（绝不污染项目仓库）。
pub fn generate_project_map(state_dir: &Path, project_dir: &Path) -> ProjectMapInfo {
    let project_name = project_dir
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| project_dir.to_string_lossy().to_string());

    let (stack, commands, key_files) = detect_stack_and_commands(project_dir);
    let mut tree_lines = Vec::new();
    let mut files_scanned = 0usize;
    walk_compact_tree(project_dir, 0, 2, &mut tree_lines, &mut files_scanned);

    let mut md = format!("# 项目代码地图：{project_name}（零 Token 自动生成）\n");
    if !stack.is_empty() {
        md.push_str(&format!("- **技术栈**：{}\n", stack.join(" + ")));
    }
    if !key_files.is_empty() {
        md.push_str(&format!(
            "- **关键入口文件**：{}\n",
            key_files
                .iter()
                .map(|f| format!("`{f}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !commands.is_empty() {
        md.push_str(&format!(
            "- **验证与构建命令**：{}\n",
            commands.into_iter().take(6).collect::<Vec<_>>().join(" | ")
        ));
    }
    if !tree_lines.is_empty() {
        md.push_str("\n### 核心目录结构\n```text\n");
        md.push_str(&tree_lines.join("\n"));
        md.push_str("\n```\n");
    }

    let bounded = if md.chars().count() > MAX_MAP_CHARS {
        let clipped: String = md.chars().take(MAX_MAP_CHARS - 20).collect();
        format!("{clipped}\n…（地图已按预算截断）")
    } else {
        md
    };

    let cache_path = project_map_cache_path(state_dir, project_dir);
    let _ = fs::write(&cache_path, &bounded);

    ProjectMapInfo {
        project_name,
        stack,
        key_files,
        files_scanned,
        generated_at: Local::now().format("%Y-%m-%d %H:%M").to_string(),
        markdown: bounded,
    }
}

/// 读取缓存的项目地图；若尚无缓存或要求强制刷新则立即毫秒级重新生成。
pub fn get_or_build_project_map(
    state_dir: &Path,
    project_dir: &Path,
    force_refresh: bool,
) -> ProjectMapInfo {
    if !force_refresh {
        let cache = project_map_cache_path(state_dir, project_dir);
        if let Ok(meta) = fs::metadata(&cache) {
            if let Ok(modified) = meta.modified() {
                if modified.elapsed().map(|d| d.as_secs() < 180).unwrap_or(false) {
                    if let Ok(cached_md) = fs::read_to_string(&cache) {
                        if !cached_md.trim().is_empty() {
                            let (stack, _, key_files) = detect_stack_and_commands(project_dir);
                            let project_name = project_dir
                                .file_name()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_default();
                            return ProjectMapInfo {
                                project_name,
                                stack,
                                key_files,
                                files_scanned: 0,
                                generated_at: "本地缓存".into(),
                                markdown: cached_md,
                            };
                        }
                    }
                }
            }
        }
    }
    generate_project_map(state_dir, project_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn generates_compact_map_and_folds_large_asset_dirs() {
        let root = tempdir().unwrap();
        let state = root.path().join("state");
        let proj = root.path().join("demo-app");
        fs::create_dir_all(proj.join("src")).unwrap();
        fs::create_dir_all(proj.join("resources/sprites")).unwrap();

        fs::write(
            proj.join("package.json"),
            r#"{"name":"demo","scripts":{"typecheck":"tsc --noEmit","test":"vitest run"},"dependencies":{"react":"^19.0.0"},"devDependencies":{"typescript":"^5.8.0"}}"#,
        )
        .unwrap();
        fs::write(proj.join("src/App.tsx"), "export const App = () => null;").unwrap();
        for i in 0..60 {
            fs::write(proj.join(format!("resources/sprites/p_{i}.png")), b"x").unwrap();
        }

        let info = generate_project_map(&state, &proj);
        assert!(info.markdown.contains("React"));
        assert!(info.markdown.contains("npm run test"));
        assert!(info.markdown.contains("App.tsx"));
        assert!(info.markdown.contains("大目录已折叠"));
        assert!(info.markdown.chars().count() <= MAX_MAP_CHARS);
    }
}
