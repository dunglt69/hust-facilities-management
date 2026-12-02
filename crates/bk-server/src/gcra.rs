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
        let cell = self.get_or_create_cell(key);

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

    fn get_or_create_cell(&self, key: &str) -> Arc<AtomicU64> {
        if let Ok(guard) = self.entries.read()
            && let Some(cell) = guard.get(key)
        {
            return cell.clone();
        }
        if let Ok(mut guard) = self.entries.write() {
            if guard.len() >= self.max_keys {
                let now_ms = u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX);
                guard.retain(|_, v| v.load(Ordering::Relaxed) > now_ms);
                if guard.len() >= self.max_keys {
                    guard.clear();
                }
            }
            return guard
                .entry(key.to_owned())
                .or_insert_with(|| Arc::new(AtomicU64::new(0)))
                .clone();
        }
        Arc::new(AtomicU64::new(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
