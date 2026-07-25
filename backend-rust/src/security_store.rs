use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

use redis::Script;
use tokio::sync::Mutex;

use crate::error::{AppError, AppResult};

#[derive(Clone)]
pub struct SecurityStore {
    redis: Option<Arc<RedisSecurityBackend>>,
    memory: Arc<Mutex<MemorySecurityState>>,
    max_failures: usize,
    failure_window: Duration,
    block_duration: Duration,
}

#[derive(Default)]
struct MemorySecurityState {
    login: HashMap<String, FailureRecord>,
    rate_limits: HashMap<String, RateLimitRecord>,
    revoked_tokens: HashMap<String, Instant>,
    account_versions: HashMap<String, u64>,
}

struct FailureRecord {
    failures: VecDeque<Instant>,
    blocked_until: Option<Instant>,
}

struct RateLimitRecord {
    count: usize,
    expires_at: Instant,
}

struct RedisSecurityBackend {
    url: String,
    prefix: String,
    connect_timeout: Duration,
    response_timeout: Duration,
}

impl SecurityStore {
    pub fn new_memory(max_failures: usize, window_seconds: u64, block_seconds: u64) -> Self {
        Self::new(None, max_failures, window_seconds, block_seconds)
    }

    pub fn new_redis(
        url: String,
        prefix: String,
        max_failures: usize,
        window_seconds: u64,
        block_seconds: u64,
        connect_timeout_seconds: f64,
        response_timeout_seconds: f64,
    ) -> Self {
        Self::new(
            Some(RedisSecurityBackend {
                url,
                prefix,
                connect_timeout: Duration::from_secs_f64(connect_timeout_seconds.max(0.1)),
                response_timeout: Duration::from_secs_f64(response_timeout_seconds.max(0.1)),
            }),
            max_failures,
            window_seconds,
            block_seconds,
        )
    }

    fn new(
        redis: Option<RedisSecurityBackend>,
        max_failures: usize,
        window_seconds: u64,
        block_seconds: u64,
    ) -> Self {
        Self {
            redis: redis.map(Arc::new),
            memory: Arc::new(Mutex::new(MemorySecurityState::default())),
            max_failures: max_failures.max(1),
            failure_window: Duration::from_secs(window_seconds.max(1)),
            block_duration: Duration::from_secs(block_seconds.max(1)),
        }
    }

    pub async fn check_login(&self, keys: &[&str]) -> AppResult<()> {
        for key in keys {
            let retry_after = if let Some(redis) = &self.redis {
                redis.login_retry_after(key, self.max_failures).await?
            } else {
                self.memory_login_retry_after(key).await
            };
            if retry_after > 0 {
                return Err(AppError::TooManyRequests(format!(
                    "Too many login attempts. Retry after {retry_after} seconds."
                )));
            }
        }
        Ok(())
    }

    pub async fn record_login_failure(&self, keys: &[&str]) -> AppResult<()> {
        for key in keys {
            if let Some(redis) = &self.redis {
                redis
                    .record_login_failure(
                        key,
                        self.max_failures,
                        self.failure_window.as_secs(),
                        self.block_duration.as_secs(),
                    )
                    .await?;
            } else {
                self.memory_record_login_failure(key).await;
            }
        }
        Ok(())
    }

    pub async fn clear_login_failures(&self, keys: &[&str]) -> AppResult<()> {
        for key in keys {
            if let Some(redis) = &self.redis {
                redis.delete(&format!("login:{key}")).await?;
            } else {
                self.memory.lock().await.login.remove(*key);
            }
        }
        Ok(())
    }

    pub async fn consume_rate_limit(
        &self,
        key: &str,
        max_requests: usize,
        window_seconds: u64,
    ) -> AppResult<()> {
        let max_requests = max_requests.max(1);
        let window_seconds = window_seconds.max(1);
        let retry_after = if let Some(redis) = &self.redis {
            redis
                .consume_rate_limit(key, max_requests, window_seconds)
                .await?
        } else {
            let now = Instant::now();
            let mut state = self.memory.lock().await;
            state
                .rate_limits
                .retain(|_, record| record.expires_at > now);
            let record =
                state
                    .rate_limits
                    .entry(key.to_string())
                    .or_insert_with(|| RateLimitRecord {
                        count: 0,
                        expires_at: now + Duration::from_secs(window_seconds),
                    });
            if record.count >= max_requests {
                record.expires_at.duration_since(now).as_secs().max(1)
            } else {
                record.count += 1;
                0
            }
        };

        if retry_after > 0 {
            return Err(AppError::TooManyRequests(format!(
                "Too many requests. Retry after {retry_after} seconds."
            )));
        }
        Ok(())
    }

    pub async fn revoke_token(&self, jti: &str, ttl_seconds: u64) -> AppResult<()> {
        if jti.trim().is_empty() || ttl_seconds == 0 {
            return Ok(());
        }
        if let Some(redis) = &self.redis {
            redis
                .set_with_ttl(&format!("revoked:{jti}"), "1", ttl_seconds)
                .await
        } else {
            self.memory.lock().await.revoked_tokens.insert(
                jti.to_string(),
                Instant::now() + Duration::from_secs(ttl_seconds),
            );
            Ok(())
        }
    }

    pub async fn is_token_revoked(&self, jti: &str) -> AppResult<bool> {
        if let Some(redis) = &self.redis {
            redis.exists(&format!("revoked:{jti}")).await
        } else {
            let now = Instant::now();
            let mut state = self.memory.lock().await;
            state
                .revoked_tokens
                .retain(|_, expires_at| *expires_at > now);
            Ok(state.revoked_tokens.contains_key(jti))
        }
    }

    pub async fn account_version(&self, account: &str) -> AppResult<u64> {
        let key = account_key(account);
        if let Some(redis) = &self.redis {
            redis.get_u64(&format!("account-version:{key}")).await
        } else {
            Ok(*self
                .memory
                .lock()
                .await
                .account_versions
                .get(&key)
                .unwrap_or(&0))
        }
    }

    pub async fn bump_account_version(&self, account: &str) -> AppResult<u64> {
        let key = account_key(account);
        if let Some(redis) = &self.redis {
            redis.increment(&format!("account-version:{key}")).await
        } else {
            let mut state = self.memory.lock().await;
            let version = state.account_versions.entry(key).or_default();
            *version = version.saturating_add(1);
            Ok(*version)
        }
    }

    pub async fn issue_one_time_confirmation(
        &self,
        token_hash: &str,
        binding: &str,
        ttl_seconds: u64,
    ) -> AppResult<()> {
        if let Some(redis) = &self.redis {
            redis
                .set_with_ttl(&format!("confirmation:{token_hash}"), binding, ttl_seconds)
                .await
        } else {
            let key = format!("confirmation:{token_hash}");
            let mut state = self.memory.lock().await;
            state.account_versions.insert(key, binding_hash(binding));
            state.revoked_tokens.insert(
                format!("confirmation-expiry:{token_hash}"),
                Instant::now() + Duration::from_secs(ttl_seconds.max(1)),
            );
            Ok(())
        }
    }

    pub async fn consume_one_time_confirmation(
        &self,
        token_hash: &str,
        binding: &str,
    ) -> AppResult<bool> {
        if let Some(redis) = &self.redis {
            redis
                .consume_if_equal(&format!("confirmation:{token_hash}"), binding)
                .await
        } else {
            let key = format!("confirmation:{token_hash}");
            let expiry_key = format!("confirmation-expiry:{token_hash}");
            let mut state = self.memory.lock().await;
            let valid_expiry = state
                .revoked_tokens
                .remove(&expiry_key)
                .is_some_and(|expires_at| expires_at > Instant::now());
            let stored = state.account_versions.remove(&key);
            Ok(valid_expiry && stored == Some(binding_hash(binding)))
        }
    }

    async fn memory_login_retry_after(&self, key: &str) -> u64 {
        let now = Instant::now();
        let mut state = self.memory.lock().await;
        let Some(record) = state.login.get_mut(key) else {
            return 0;
        };
        if let Some(blocked_until) = record.blocked_until {
            if blocked_until > now {
                return blocked_until.duration_since(now).as_secs().max(1);
            }
            record.blocked_until = None;
            record.failures.clear();
        }
        prune_failures(&mut record.failures, now, self.failure_window);
        0
    }

    async fn memory_record_login_failure(&self, key: &str) {
        let now = Instant::now();
        let mut state = self.memory.lock().await;
        let record = state
            .login
            .entry(key.to_string())
            .or_insert_with(|| FailureRecord {
                failures: VecDeque::new(),
                blocked_until: None,
            });
        prune_failures(&mut record.failures, now, self.failure_window);
        record.failures.push_back(now);
        if record.failures.len() >= self.max_failures {
            record.blocked_until = Some(now + self.block_duration);
        }
    }
}

impl RedisSecurityBackend {
    async fn connection(&self) -> AppResult<redis::aio::MultiplexedConnection> {
        let client = redis::Client::open(self.url.clone()).map_err(redis_unavailable)?;
        let config = redis::AsyncConnectionConfig::new()
            .set_connection_timeout(self.connect_timeout)
            .set_response_timeout(self.response_timeout);
        client
            .get_multiplexed_async_connection_with_config(&config)
            .await
            .map_err(redis_unavailable)
    }

    fn key(&self, suffix: &str) -> String {
        format!("{}{}", self.prefix, suffix)
    }

    async fn login_retry_after(&self, key: &str, max_failures: usize) -> AppResult<u64> {
        let mut conn = self.connection().await?;
        let redis_key = self.key(&format!("login:{key}"));
        let (count, ttl) = redis::pipe()
            .cmd("GET")
            .arg(&redis_key)
            .cmd("TTL")
            .arg(&redis_key)
            .query_async::<(Option<usize>, i64)>(&mut conn)
            .await
            .map_err(redis_unavailable)?;
        if count.unwrap_or(0) < max_failures.max(1) {
            return Ok(0);
        }
        Ok(ttl.max(0) as u64)
    }

    async fn record_login_failure(
        &self,
        key: &str,
        max_failures: usize,
        window_seconds: u64,
        block_seconds: u64,
    ) -> AppResult<()> {
        const LUA: &str = r#"
local count = redis.call('INCR', KEYS[1])
if count == 1 then redis.call('EXPIRE', KEYS[1], ARGV[1]) end
if count >= tonumber(ARGV[2]) then redis.call('EXPIRE', KEYS[1], ARGV[3]) end
return count
"#;
        let mut conn = self.connection().await?;
        Script::new(LUA)
            .key(self.key(&format!("login:{key}")))
            .arg(window_seconds.max(1))
            .arg(max_failures.max(1))
            .arg(block_seconds.max(1))
            .invoke_async::<i64>(&mut conn)
            .await
            .map_err(redis_unavailable)?;
        Ok(())
    }

    async fn consume_rate_limit(
        &self,
        key: &str,
        max_requests: usize,
        window_seconds: u64,
    ) -> AppResult<u64> {
        const LUA: &str = r#"
local count = redis.call('INCR', KEYS[1])
if count == 1 then redis.call('EXPIRE', KEYS[1], ARGV[1]) end
if count > tonumber(ARGV[2]) then
  local ttl = redis.call('TTL', KEYS[1])
  if ttl < 1 then ttl = tonumber(ARGV[1]) end
  return ttl
end
return 0
"#;
        let mut conn = self.connection().await?;
        Script::new(LUA)
            .key(self.key(&format!("rate:{key}")))
            .arg(window_seconds.max(1))
            .arg(max_requests.max(1))
            .invoke_async::<u64>(&mut conn)
            .await
            .map_err(redis_unavailable)
    }

    async fn set_with_ttl(&self, key: &str, value: &str, ttl_seconds: u64) -> AppResult<()> {
        let mut conn = self.connection().await?;
        redis::cmd("SETEX")
            .arg(self.key(key))
            .arg(ttl_seconds.max(1))
            .arg(value)
            .query_async::<()>(&mut conn)
            .await
            .map_err(redis_unavailable)
    }

    async fn exists(&self, key: &str) -> AppResult<bool> {
        let mut conn = self.connection().await?;
        redis::cmd("EXISTS")
            .arg(self.key(key))
            .query_async::<bool>(&mut conn)
            .await
            .map_err(redis_unavailable)
    }

    async fn delete(&self, key: &str) -> AppResult<()> {
        let mut conn = self.connection().await?;
        redis::cmd("DEL")
            .arg(self.key(key))
            .query_async::<i64>(&mut conn)
            .await
            .map(|_| ())
            .map_err(redis_unavailable)
    }

    async fn get_u64(&self, key: &str) -> AppResult<u64> {
        let mut conn = self.connection().await?;
        let value = redis::cmd("GET")
            .arg(self.key(key))
            .query_async::<Option<u64>>(&mut conn)
            .await
            .map_err(redis_unavailable)?;
        Ok(value.unwrap_or(0))
    }

    async fn increment(&self, key: &str) -> AppResult<u64> {
        let mut conn = self.connection().await?;
        redis::cmd("INCR")
            .arg(self.key(key))
            .query_async::<u64>(&mut conn)
            .await
            .map_err(redis_unavailable)
    }

    async fn consume_if_equal(&self, key: &str, expected: &str) -> AppResult<bool> {
        const LUA: &str = r#"
local value = redis.call('GET', KEYS[1])
if value == ARGV[1] then
  redis.call('DEL', KEYS[1])
  return 1
end
return 0
"#;
        let mut conn = self.connection().await?;
        let consumed = Script::new(LUA)
            .key(self.key(key))
            .arg(expected)
            .invoke_async::<i64>(&mut conn)
            .await
            .map_err(redis_unavailable)?;
        Ok(consumed == 1)
    }
}

fn redis_unavailable(error: impl std::fmt::Display) -> AppError {
    AppError::ServiceUnavailable(format!("Security state storage is unavailable: {error}"))
}

fn account_key(account: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(account.trim().as_bytes()))
}

fn binding_hash(value: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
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
    use super::SecurityStore;

    #[tokio::test]
    async fn memory_login_limit_and_clear_are_consistent() {
        let store = SecurityStore::new_memory(2, 60, 60);
        store.record_login_failure(&["account:a"]).await.unwrap();
        assert!(store.check_login(&["account:a"]).await.is_ok());
        store.record_login_failure(&["account:a"]).await.unwrap();
        assert!(store.check_login(&["account:a"]).await.is_err());
        store.clear_login_failures(&["account:a"]).await.unwrap();
        assert!(store.check_login(&["account:a"]).await.is_ok());
    }

    #[tokio::test]
    async fn memory_revocation_and_account_versions_work() {
        let store = SecurityStore::new_memory(2, 60, 60);
        assert!(!store.is_token_revoked("jti").await.unwrap());
        store.revoke_token("jti", 60).await.unwrap();
        assert!(store.is_token_revoked("jti").await.unwrap());
        assert_eq!(store.account_version("admin").await.unwrap(), 0);
        assert_eq!(store.bump_account_version("admin").await.unwrap(), 1);
        assert_eq!(store.account_version("admin").await.unwrap(), 1);
    }

    #[tokio::test]
    async fn memory_fixed_window_rate_limit_rejects_excess_requests() {
        let store = SecurityStore::new_memory(2, 60, 60);
        assert!(store.consume_rate_limit("public:test", 2, 60).await.is_ok());
        assert!(store.consume_rate_limit("public:test", 2, 60).await.is_ok());
        assert!(
            store
                .consume_rate_limit("public:test", 2, 60)
                .await
                .is_err()
        );
        assert!(
            store
                .consume_rate_limit("public:other", 2, 60)
                .await
                .is_ok()
        );
    }
}
