//! 防风控运行时守卫（单 Provider 串行异步锁 + 跨进程文件锁、冷却控制、风控立即熔断）。
//!
//! 核心合规承诺：
//! - 同一 Provider 默认串行（max_concurrency = 1），避免高频并发轰炸订阅额度。
//! - 命中 ToS / 403 / 429 / 账号受限 / 认证失败关键词时立即持久化熔断并原样报错，严禁自动重试。

use crate::models::CircuitBreakerRecord;
use chrono::Local;
use fs2::FileExt;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

type SemaphoreRegistry = Arc<Mutex<HashMap<(String, usize), Arc<Semaphore>>>>;

#[derive(Debug, Clone)]
pub struct GuardrailManager {
    state_dir: PathBuf,
    locks_dir: PathBuf,
    cooldowns_dir: PathBuf,
    cb_path: PathBuf,
    semaphores: SemaphoreRegistry,
    io_lock: Arc<Mutex<()>>,
}

pub struct ProviderSlotGuard {
    provider: String,
    cooldowns_dir: PathBuf,
    file_lock: Option<File>,
    _permit: OwnedSemaphorePermit,
}

impl Drop for ProviderSlotGuard {
    fn drop(&mut self) {
        let now = unix_now_sec();
        let _ = write_last_finished(&self.cooldowns_dir, &self.provider, now);
        if let Some(ref f) = self.file_lock {
            let _ = f.unlock();
        }
    }
}

fn unix_now_sec() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn safe_filename(provider: &str) -> String {
    provider
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn read_last_finished(cooldowns_dir: &Path, provider: &str) -> Option<f64> {
    let p = cooldowns_dir.join(format!("{}.json", safe_filename(provider)));
    let raw = fs::read_to_string(p).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    val.get("last_finished")?.as_f64()
}

fn write_last_finished(cooldowns_dir: &Path, provider: &str, ts: f64) -> Result<(), String> {
    fs::create_dir_all(cooldowns_dir).map_err(|e| e.to_string())?;
    let p = cooldowns_dir.join(format!("{}.json", safe_filename(provider)));
    let payload = serde_json::json!({ "last_finished": ts }).to_string();
    fs::write(p, payload).map_err(|e| e.to_string())
}

pub fn detect_circuit_breaker_keyword<'a>(output: &str, keywords: &'a [String]) -> Option<&'a str> {
    if output.is_empty() || keywords.is_empty() {
        return None;
    }
    let lower = output.to_ascii_lowercase();
    for kw in keywords {
        let trimmed = kw.trim();
        if !trimmed.is_empty() && lower.contains(&trimmed.to_ascii_lowercase()) {
            return Some(trimmed);
        }
    }
    None
}

pub fn extract_error_excerpt(output: &str, keyword: &str, max_chars: usize) -> String {
    if output.trim().is_empty() {
        return "(无输出)".into();
    }
    let lower = output.to_ascii_lowercase();
    let kw_lower = keyword.to_ascii_lowercase();
    if let Some(byte_idx) = lower.find(&kw_lower) {
        let prefix_chars = output[..byte_idx].chars().count();
        let start_char = prefix_chars.saturating_sub(120);
        let excerpt: String = output
            .chars()
            .skip(start_char)
            .take(max_chars)
            .collect();
        let trimmed = excerpt.trim();
        if start_char > 0 {
            return format!("...{trimmed}");
        }
        return trimmed.to_string();
    }
    output.trim().chars().take(max_chars).collect()
}

impl GuardrailManager {
    pub fn new(state_dir: PathBuf) -> Self {
        let locks_dir = state_dir.join("locks");
        let cooldowns_dir = state_dir.join("cooldowns");
        let cb_path = state_dir.join("circuit_breaker.json");
        let _ = fs::create_dir_all(&locks_dir);
        let _ = fs::create_dir_all(&cooldowns_dir);
        Self {
            state_dir,
            locks_dir,
            cooldowns_dir,
            cb_path,
            semaphores: Arc::new(Mutex::new(HashMap::new())),
            io_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    fn semaphore_for(&self, provider: &str, max_concurrency: usize) -> Arc<Semaphore> {
        let cap = max_concurrency.max(1);
        let mut map = self.semaphores.lock().expect("semaphore registry poisoned");
        map.entry((provider.to_string(), cap))
            .or_insert_with(|| Arc::new(Semaphore::new(cap)))
            .clone()
    }

    pub fn all_circuit_breakers(&self) -> HashMap<String, CircuitBreakerRecord> {
        let _guard = self.io_lock.lock().expect("io_lock poisoned");
        let Ok(raw) = fs::read_to_string(&self.cb_path) else {
            return HashMap::new();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    fn write_cb_map(&self, map: &HashMap<String, CircuitBreakerRecord>) {
        let _guard = self.io_lock.lock().expect("io_lock poisoned");
        let _ = fs::create_dir_all(&self.state_dir);
        if let Ok(text) = serde_json::to_string_pretty(map) {
            let _ = fs::write(&self.cb_path, text);
        }
    }

    pub fn check_circuit_breaker(&self, provider: &str) -> Result<(), String> {
        let map = self.all_circuit_breakers();
        if let Some(rec) = map.get(provider) {
            if rec.tripped {
                return Err(format!(
                    "[熔断保护已开启] Provider '{}' 于 {} 命中风控关键词 '{}'，已停止调用且绝不自动重试。\
                     请先检查对应订阅账号状态，确认正常后在角色管理面板手动重置熔断。\n原始报错节选：{}",
                    provider, rec.tripped_at, rec.matched_keyword, rec.raw_excerpt
                ));
            }
        }
        Ok(())
    }

    pub fn trip_circuit_breaker(
        &self,
        provider: &str,
        matched_keyword: &str,
        raw_excerpt: &str,
        log_path: Option<String>,
    ) -> CircuitBreakerRecord {
        let record = CircuitBreakerRecord {
            tripped: true,
            provider: provider.to_string(),
            matched_keyword: matched_keyword.to_string(),
            raw_excerpt: raw_excerpt.to_string(),
            log_path,
            tripped_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        };
        let mut map = self.all_circuit_breakers();
        map.insert(provider.to_string(), record.clone());
        self.write_cb_map(&map);
        record
    }

    pub fn reset_circuit_breaker(&self, provider: &str) -> bool {
        let mut map = self.all_circuit_breakers();
        let existed = map.remove(provider).map(|r| r.tripped).unwrap_or(false);
        self.write_cb_map(&map);
        existed
    }

    pub fn inspect_output_and_trip(
        &self,
        provider: &str,
        combined_output: &str,
        keywords: &[String],
        log_path: Option<String>,
    ) -> Result<(), Box<CircuitBreakerRecord>> {
        if let Some(kw) = detect_circuit_breaker_keyword(combined_output, keywords) {
            let excerpt = extract_error_excerpt(combined_output, kw, 500);
            let rec = self.trip_circuit_breaker(provider, kw, &excerpt, log_path);
            return Err(Box::new(rec));
        }
        Ok(())
    }

    /// 异步获取 Provider 串行槽位 + 跨进程文件锁 + 强制冷却间隔。
    pub async fn acquire_slot(
        &self,
        provider: &str,
        max_concurrency: usize,
        cooldown_sec: f64,
    ) -> Result<ProviderSlotGuard, String> {
        self.check_circuit_breaker(provider)?;

        let sem = self.semaphore_for(provider, max_concurrency);
        let permit = sem
            .acquire_owned()
            .await
            .map_err(|_| format!("获取 Provider '{provider}' 并发锁失败"))?;

        let mut file_lock = None;
        if max_concurrency <= 1 {
            fs::create_dir_all(&self.locks_dir).map_err(|e| format!("创建锁目录失败：{e}"))?;
            let lock_path = self.locks_dir.join(format!("{}.lock", safe_filename(provider)));
            let file = OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .truncate(false)
                .open(&lock_path)
                .map_err(|e| format!("打开跨进程锁文件失败：{e}"))?;

            loop {
                match file.try_lock_exclusive() {
                    Ok(()) => {
                        file_lock = Some(file);
                        break;
                    }
                    Err(_) => {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }
            }
        }

        // 拿到锁后二次确认熔断状态（避免上一个排队任务刚刚触发熔断）
        if let Err(err) = self.check_circuit_breaker(provider) {
            if let Some(ref f) = file_lock {
                let _ = f.unlock();
            }
            return Err(err);
        }

        if cooldown_sec > 0.0 {
            if let Some(last) = read_last_finished(&self.cooldowns_dir, provider) {
                let elapsed = unix_now_sec() - last;
                let remaining = cooldown_sec - elapsed;
                if remaining > 0.01 {
                    tokio::time::sleep(Duration::from_secs_f64(remaining)).await;
                }
            }
        }

        Ok(ProviderSlotGuard {
            provider: provider.to_string(),
            cooldowns_dir: self.cooldowns_dir.clone(),
            file_lock,
            _permit: permit,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tempfile::tempdir;

    #[test]
    fn circuit_breaker_persists_and_resets_cleanly() {
        let dir = tempdir().unwrap();
        let mgr = GuardrailManager::new(dir.path().to_path_buf());
        let keywords = vec![
            "violation of Terms of Service".to_string(),
            "403 Forbidden".to_string(),
        ];

        assert!(mgr.check_circuit_breaker("agy").is_ok());
        let err = mgr
            .inspect_output_and_trip("agy", "HTTP 403 forbidden: blocked", &keywords, None)
            .unwrap_err();
        assert_eq!(err.matched_keyword, "403 Forbidden");

        // 新建实例同样立即拦截
        let mgr2 = GuardrailManager::new(dir.path().to_path_buf());
        assert!(mgr2.check_circuit_breaker("agy").is_err());

        assert!(mgr2.reset_circuit_breaker("agy"));
        assert!(mgr2.check_circuit_breaker("agy").is_ok());
    }

    #[tokio::test]
    async fn concurrency_serializes_same_provider() {
        let dir = tempdir().unwrap();
        let mgr = GuardrailManager::new(dir.path().to_path_buf());
        let active = Arc::new(AtomicUsize::new(0));
        let max_seen = Arc::new(AtomicUsize::new(0));

        let mut handles = Vec::new();
        for _ in 0..3 {
            let m = mgr.clone();
            let a = active.clone();
            let mx = max_seen.clone();
            handles.push(tokio::spawn(async move {
                let _slot = m.acquire_slot("agy", 1, 0.0).await.unwrap();
                let cur = a.fetch_add(1, Ordering::SeqCst) + 1;
                mx.fetch_max(cur, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(80)).await;
                a.fetch_sub(1, Ordering::SeqCst);
            }));
        }
        for h in handles {
            h.await.unwrap();
        }
        assert_eq!(max_seen.load(Ordering::SeqCst), 1);
    }
}
