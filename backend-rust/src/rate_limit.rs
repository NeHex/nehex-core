use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

use tokio::sync::Mutex;

struct FailureRecord {
    failures: VecDeque<Instant>,
    blocked_until: Option<Instant>,
}

pub struct LoginRateLimiter {
    max_records: usize,
    max_failures: usize,
    window: Duration,
    block_duration: Duration,
    records: Mutex<HashMap<String, FailureRecord>>,
}

impl LoginRateLimiter {
    pub fn new(max_failures: usize, window_seconds: u64, block_seconds: u64) -> Self {
        Self {
            max_records: 10_000,
            max_failures: max_failures.max(1),
            window: Duration::from_secs(window_seconds.max(1)),
            block_duration: Duration::from_secs(block_seconds.max(1)),
            records: Mutex::new(HashMap::new()),
        }
    }

    pub async fn check(&self, key: &str) -> Result<(), u64> {
        let now = Instant::now();
        let mut records = self.records.lock().await;
        let Some(record) = records.get_mut(key) else {
            return Ok(());
        };

        if let Some(blocked_until) = record.blocked_until {
            if blocked_until > now {
                return Err(blocked_until.duration_since(now).as_secs().max(1));
            }
            record.blocked_until = None;
            record.failures.clear();
        }

        prune_failures(&mut record.failures, now, self.window);
        Ok(())
    }

    pub async fn record_failure(&self, key: &str) -> Option<u64> {
        let now = Instant::now();
        let mut records = self.records.lock().await;
        if records.len() >= self.max_records && !records.contains_key(key) {
            records.retain(|_, record| {
                record.blocked_until.is_some_and(|until| until > now)
                    || record.failures.back().is_some_and(|timestamp| {
                        now.duration_since(*timestamp) < self.window
                    })
            });
            if records.len() >= self.max_records {
                if let Some(key_to_evict) = records.keys().next().cloned() {
                    records.remove(&key_to_evict);
                }
            }
        }
        let record = records.entry(key.to_string()).or_insert_with(|| FailureRecord {
            failures: VecDeque::new(),
            blocked_until: None,
        });

        if let Some(blocked_until) = record.blocked_until {
            if blocked_until > now {
                return Some(blocked_until.duration_since(now).as_secs().max(1));
            }
            record.blocked_until = None;
            record.failures.clear();
        }

        prune_failures(&mut record.failures, now, self.window);
        record.failures.push_back(now);
        if record.failures.len() < self.max_failures {
            return None;
        }

        let blocked_until = now + self.block_duration;
        record.blocked_until = Some(blocked_until);
        Some(self.block_duration.as_secs().max(1))
    }

    pub async fn clear(&self, key: &str) {
        let mut records = self.records.lock().await;
        records.remove(key);
    }
}

fn prune_failures(failures: &mut VecDeque<Instant>, now: Instant, window: Duration) {
    while failures
        .front()
        .is_some_and(|timestamp| now.duration_since(*timestamp) >= window)
    {
        failures.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::LoginRateLimiter;

    #[tokio::test]
    async fn blocks_after_configured_failures_and_clears() {
        let limiter = LoginRateLimiter::new(2, 60, 60);

        assert!(limiter.check("account:admin").await.is_ok());
        assert!(limiter.record_failure("account:admin").await.is_none());
        assert!(limiter.record_failure("account:admin").await.is_some());
        assert!(limiter.check("account:admin").await.is_err());

        limiter.clear("account:admin").await;
        assert!(limiter.check("account:admin").await.is_ok());
    }

    #[tokio::test]
    async fn different_keys_are_isolated() {
        let limiter = LoginRateLimiter::new(1, 60, 60);

        assert!(limiter.record_failure("account:one").await.is_some());
        assert!(limiter.check("account:two").await.is_ok());
    }
}
