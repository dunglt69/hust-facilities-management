use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;

/// Lock-free Generic Cell Rate Algorithm (GCRA) rate limiter using 8-byte atomic
/// Theoretical Arrival Time (TAT) cells per key.
#[derive(Clone)]
pub struct GcraRateLimiter {
    epoch: Instant,
    emission_interval_ms: u64,
    burst_tolerance_ms: u64,
    max_keys: usize,
    entries: Arc<RwLock<HashMap<String, Arc<AtomicU64>>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GcraDecision {
    pub allowed: bool,
    pub retry_after_secs: u64,
    pub remaining: u64,
}

impl GcraRateLimiter {
    #[must_use]
    pub fn new(emission_interval_ms: u64, burst_capacity: u64, max_keys: usize) -> Self {
        let interval = emission_interval_ms.max(1);
        let burst = burst_capacity.max(1);
        Self {
            epoch: Instant::now(),
            emission_interval_ms: interval,
            burst_tolerance_ms: interval.saturating_mul(burst),
            max_keys: max_keys.max(256),
            entries: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    #[must_use]
    pub fn check(&self, key: &str) -> GcraDecision {
        let now_ms = u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX);
        let Some(cell) = self.get_or_create_cell(key, now_ms) else {
            return GcraDecision {
                allowed: false,
                retry_after_secs: self.emission_interval_ms.div_ceil(1000),
                remaining: 0,
            };
        };

        let mut tat = cell.load(Ordering::Relaxed);
        loop {
            let new_tat = tat.max(now_ms).saturating_add(self.emission_interval_ms);
            let allow_at = new_tat.saturating_sub(self.burst_tolerance_ms);
            if now_ms < allow_at {
                let wait_ms = allow_at.saturating_sub(now_ms);
                let retry_after_secs = wait_ms.div_ceil(1000).max(1);
                return GcraDecision {
                    allowed: false,
                    retry_after_secs,
                    remaining: 0,
                };
            }
            match cell.compare_exchange_weak(tat, new_tat, Ordering::AcqRel, Ordering::Relaxed) {
                Ok(_) => {
                    let used_ms = new_tat.saturating_sub(now_ms);
                    let avail_ms = self.burst_tolerance_ms.saturating_sub(used_ms);
                    let remaining = avail_ms / self.emission_interval_ms;
                    return GcraDecision {
                        allowed: true,
                        retry_after_secs: 0,
                        remaining,
                    };
                }
                Err(actual) => tat = actual,
            }
        }
    }

    fn get_or_create_cell(&self, key: &str, now_ms: u64) -> Option<Arc<AtomicU64>> {
        if let Some(cell) = self.entries.read().ok()?.get(key) {
            return Some(cell.clone());
        }
        let mut entries = self.entries.write().ok()?;
        if let Some(cell) = entries.get(key) {
            return Some(cell.clone());
        }
        if entries.len() >= self.max_keys {
            entries.retain(|_, cell| {
                Arc::strong_count(cell) > 1 || cell.load(Ordering::Relaxed) > now_ms
            });
            if entries.len() >= self.max_keys {
                return None;
            }
        }
        let cell = Arc::new(AtomicU64::new(0));
        entries.insert(key.to_owned(), cell.clone());
        Some(cell)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_cells_free_space_without_displacing_active_cells() {
        let limiter = GcraRateLimiter::new(1_000, 1, 256);
        let occupied = limiter.get_or_create_cell("active", 0).unwrap();
        occupied.store(100, Ordering::Relaxed);
        for key in 0..255 {
            limiter.get_or_create_cell(&key.to_string(), 0).unwrap();
        }

        let new_cell = limiter.get_or_create_cell("new", 0).unwrap();
        let same_cell = limiter.get_or_create_cell("active", 0).unwrap();
        assert!(Arc::ptr_eq(&occupied, &same_cell));
        assert_eq!(same_cell.load(Ordering::Relaxed), 100);
        assert_eq!(new_cell.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn lab_reveal_gcra_allows_three_and_limits_fourth() {
        // 3 reveals / 15 min = 300_000 ms emission interval, burst 3
        let limiter = GcraRateLimiter::new(300_000, 3, 256);
        assert!(limiter.check("u1:lab1").allowed);
        assert!(limiter.check("u1:lab1").allowed);
        assert!(limiter.check("u1:lab1").allowed);
        let fourth = limiter.check("u1:lab1");
        assert!(!fourth.allowed);
        assert!(fourth.retry_after_secs >= 1);
    }
}
