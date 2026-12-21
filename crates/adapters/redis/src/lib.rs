//! Redis/Valkey adapter with graceful degradation:
//! - ping / readiness probe (Redis down = `degraded`, never crashes app)
//! - epoch counter (`apiv2:epoch` / `ml:epoch`)
//! - TTL JSON string cache
//! - distributed L6 GCRA-style Lua rate limiter with automatic in-memory fallback
//! - session revocation check (`auth:revoked:<sid>` / `apiv2:revoked:<sid>`)
//! - Pub/Sub publish + reconnect-safe subscriber bridge (bound to `CancellationToken`)
//!   for multi-instance SSE (`/v1/ews/stream`, `/v1/ml/jobs/stream`)

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use kernel::KernelError;
use redis::AsyncCommands;
use redis::aio::ConnectionManager;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

/// Canonical Redis Pub/Sub channel for real-time EWS SSE events across `apiv2` instances.
pub const EWS_REDIS_CHANNEL: &str = "apiv2:ews:events";
/// Canonical Redis Pub/Sub channel for real-time ML job progress SSE events across `apiv2` instances.
pub const ML_JOBS_REDIS_CHANNEL: &str = "apiv2:ml:jobs";

const RATE_LIMIT_LUA: &str = r#"
local key = KEYS[1]
local limit = tonumber(ARGV[1])
local window = tonumber(ARGV[2])
local cur = redis.call('INCR', key)
if cur == 1 then
  redis.call('EXPIRE', key, window)
end
if cur > limit then
  local ttl = redis.call('TTL', key)
  if ttl < 1 then ttl = window end
  return {0, ttl}
end
return {1, 0}
"#;

#[derive(Clone)]
pub struct RedisAdapter {
    url: String,
    conn: ConnectionManager,
    pubsub_connected: Arc<AtomicBool>,
    fallback_revoked: Arc<RwLock<HashSet<String>>>,
    fallback_rate: Arc<Mutex<HashMap<String, (u64, Instant)>>>,
}

impl std::fmt::Debug for RedisAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RedisAdapter")
            .field("url", &"[REDACTED]")
            .field("connected", &true)
            .field("pubsub_connected", &self.pubsub_connected.load(Ordering::Relaxed))
            .finish()
    }
}

impl RedisAdapter {
    pub async fn connect(url: &str) -> Result<Self, KernelError> {
        let client = redis::Client::open(url)
            .map_err(|e| KernelError::Internal(format!("URL Redis tidak valid: {e}")))?;
        let conn = tokio::time::timeout(Duration::from_secs(3), ConnectionManager::new(client))
            .await
            .map_err(|_| KernelError::Internal("timeout koneksi Redis (>3s)".into()))?
            .map_err(|e| KernelError::Internal(format!("gagal koneksi Redis: {e}")))?;
        Ok(Self {
            url: url.to_string(),
            conn,
            pubsub_connected: Arc::new(AtomicBool::new(false)),
            fallback_revoked: Arc::new(RwLock::new(HashSet::new())),
            fallback_rate: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// Returns `true` when the background Pub/Sub subscriber task currently holds an active
    /// subscribed connection to Redis.
    pub fn is_pubsub_connected(&self) -> bool {
        self.pubsub_connected.load(Ordering::Relaxed)
    }

    /// Expose the shared Pub/Sub readiness flag for wiring into `spawn_pubsub_bridge`.
    pub fn pubsub_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.pubsub_connected)
    }

    /// Spawn a reconnect-safe Pub/Sub subscriber bound to `cancel` using this adapter's URL.
    pub fn spawn_pubsub_subscriber(
        &self,
        channels: Vec<(&'static str, broadcast::Sender<String>)>,
        cancel: CancellationToken,
    ) -> tokio::task::JoinHandle<()> {
        spawn_pubsub_bridge(
            self.url.clone(),
            channels,
            Arc::clone(&self.pubsub_connected),
            cancel,
        )
    }

    /// Distributed Lua rate limiter (L6). Automatically falls back to an in-memory fixed window
    /// if Redis is temporarily unreachable. Returns `Ok(())` when allowed or `Err(retry_after_secs)`.
    pub async fn check_rate_limit(&self, key: &str, max_requests: u64, window_secs: u64) -> Result<(), u64> {
        let mut c = self.conn.clone();
        let res: Result<Vec<i64>, _> = redis::Script::new(RATE_LIMIT_LUA)
            .key(key)
            .arg(max_requests)
            .arg(window_secs)
            .invoke_async(&mut c)
            .await;

        match res {
            Ok(arr) if arr.first() == Some(&1) => Ok(()),
            Ok(arr) => Err(arr
                .get(1)
                .copied()
                .map(|v| v.max(1) as u64)
                .unwrap_or(window_secs.max(1))),
            Err(e) => {
                tracing::warn!(key, error = %e, "redis rate limit degraded; using in-memory fallback");
                let now = Instant::now();
                let mut map = self.fallback_rate.lock().expect("fallback rate lock");
                let entry = map
                    .entry(key.to_string())
                    .or_insert((0, now + Duration::from_secs(window_secs)));
                if now >= entry.1 {
                    *entry = (0, now + Duration::from_secs(window_secs));
                }
                entry.0 += 1;
                if entry.0 > max_requests {
                    Err((entry.1 - now).as_secs().max(1))
                } else {
                    Ok(())
                }
            }
        }
    }

    /// Publish JSON event to a Redis Pub/Sub channel (SSE subscribers on `/v1/ews/stream`, `/v1/ml/jobs/stream`).
    pub async fn publish_event(&self, channel: &str, payload: &str) -> Result<(), KernelError> {
        let mut c = self.conn.clone();
        c.publish::<_, _, ()>(channel, payload)
            .await
            .map_err(|e| KernelError::Internal(format!("redis PUBLISH gagal: {e}")))
    }

    pub async fn ping(&self) -> Result<(), KernelError> {
        let mut c = self.conn.clone();
        let pong: String = redis::cmd("PING")
            .query_async(&mut c)
            .await
            .map_err(|e| KernelError::Internal(format!("Redis PING gagal: {e}")))?;
        if pong == "PONG" {
            Ok(())
        } else {
            Err(KernelError::Internal(format!("unexpected PING reply: {pong}")))
        }
    }

    pub async fn get_string(&self, key: &str) -> Option<String> {
        let mut c = self.conn.clone();
        match c.get::<_, Option<String>>(key).await {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(key, error = %e, "redis GET degraded (cache miss fallback)");
                None
            }
        }
    }

    pub async fn set_string_ex(&self, key: &str, value: &str, ttl_secs: u64) {
        let mut c = self.conn.clone();
        if let Err(e) = c.set_ex::<_, _, ()>(key, value, ttl_secs).await {
            tracing::warn!(key, error = %e, "redis SETEX degraded (ignored)");
        }
    }

    pub async fn get_epoch(&self, key: &str) -> u64 {
        self.get_string(key)
            .await
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0)
    }

    pub async fn incr_epoch(&self, key: &str) -> Result<u64, KernelError> {
        let mut c = self.conn.clone();
        c.incr(key, 1)
            .await
            .map_err(|e| KernelError::Internal(format!("redis INCR gagal: {e}")))
    }

    /// Check if session `sid` is revoked (Go writes `auth:revoked:<sid>` or `revoked:sid:<sid>`).
    /// Returns `Some(true)` if revoked, `Some(false)` if confirmed active in Redis, or `None` if
    /// Redis errored/unavailable (caller MUST fall back to PostgreSQL!).
    pub async fn try_is_session_revoked(&self, sid: &str) -> Option<bool> {
        if self
            .fallback_revoked
            .read()
            .expect("revoked rwlock")
            .contains(sid)
        {
            return Some(true);
        }
        let mut c = self.conn.clone();
        let key_go = format!("auth:revoked:{sid}");
        let key_v2 = format!("apiv2:revoked:{sid}");
        let r_go = c.get::<_, Option<String>>(&key_go).await;
        let r_v2 = c.get::<_, Option<String>>(&key_v2).await;
        match (r_go, r_v2) {
            (Ok(Some(_)), _) | (_, Ok(Some(_))) => Some(true),
            (Ok(None), Ok(None)) => Some(false),
            (Err(e), _) | (_, Err(e)) => {
                tracing::warn!(error = %e, "redis revocation check degraded; DB fallback required");
                None
            }
        }
    }

    /// Convenience wrapper kept for callers that only need a boolean.
    pub async fn is_session_revoked(&self, sid: &str) -> bool {
        self.try_is_session_revoked(sid).await.unwrap_or(false)
    }

    pub async fn mark_session_revoked(&self, sid: &str, ttl_secs: u64) {
        self.fallback_revoked
            .write()
            .expect("revoked rwlock")
            .insert(sid.to_string());
        let key = format!("apiv2:revoked:{sid}");
        self.set_string_ex(&key, "1", ttl_secs).await;
    }

    /// Short-TTL cache for active/ended impersonation sessions (`apiv2:imp:<sid>`).
    /// Returns `Some(true)` if cached active, `Some(false)` if cached ended, `None` on miss/degraded.
    pub async fn get_impersonation_status(&self, session_id: &str) -> Option<bool> {
        let key = format!("apiv2:imp:{session_id}");
        match self.get_string(&key).await.as_deref() {
            Some("1") => Some(true),
            Some("0") => Some(false),
            _ => None,
        }
    }

    pub async fn set_impersonation_status(&self, session_id: &str, active: bool, ttl_secs: u64) {
        let key = format!("apiv2:imp:{session_id}");
        self.set_string_ex(&key, if active { "1" } else { "0" }, ttl_secs.max(1))
            .await;
    }

    // ── Effective Permission Cache (TTL <= 15s + O(1) Epoch Invalidation) ──

    pub const PERM_CACHE_TTL_SECS: u64 = 15;
    const PERM_EPOCH_KEY: &'static str = "apiv2:perm_epoch";

    async fn perm_cache_key(&self, user_id: &str) -> String {
        let epoch = self.get_epoch(Self::PERM_EPOCH_KEY).await;
        format!("apiv2:perms:{epoch}:{user_id}")
    }

    pub async fn get_cached_permissions(&self, user_id: &str) -> Option<Vec<String>> {
        let key = self.perm_cache_key(user_id).await;
        let raw = self.get_string(&key).await?;
        serde_json::from_str::<Vec<String>>(&raw).ok()
    }

    pub async fn set_cached_permissions(&self, user_id: &str, perms: &[String]) {
        if let Ok(raw) = serde_json::to_string(perms) {
            let key = self.perm_cache_key(user_id).await;
            self.set_string_ex(&key, &raw, Self::PERM_CACHE_TTL_SECS)
                .await;
        }
    }

    pub async fn invalidate_user_permissions(&self, user_id: &str) {
        let key = self.perm_cache_key(user_id).await;
        let mut c = self.conn.clone();
        if let Err(e) = c.del::<_, ()>(&key).await {
            tracing::warn!(key, error = %e, "redis DEL perm cache degraded (expires <=15s)");
        }
    }

    /// O(1) invalidation for all users (used after `PUT /roles/{id}/permissions`).
    pub async fn invalidate_all_permissions(&self) {
        if let Err(e) = self.incr_epoch(Self::PERM_EPOCH_KEY).await {
            tracing::warn!(error = %e, "redis INCR perm_epoch degraded (expires <=15s)");
        }
    }
}

/// Reconnect-safe Redis Pub/Sub subscriber task bound to a `CancellationToken`.
///
/// Subscribes to every `(channel, broadcast::Sender)` pair on a dedicated Pub/Sub connection,
/// forwards incoming string payloads into the matching broadcast channel, flips `connected`
/// to `true` only while subscribed, and reconnects with exponential backoff (`200ms` → `10s`)
/// whenever Redis drops or is initially unavailable.
///
/// Shutting down `cancel` interrupts connect, subscribe, message reads, and backoff sleeps
/// immediately so no background task is leaked.
pub fn spawn_pubsub_bridge(
    url: String,
    channels: Vec<(&'static str, broadcast::Sender<String>)>,
    connected: Arc<AtomicBool>,
    cancel: CancellationToken,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let route_map: HashMap<&'static str, broadcast::Sender<String>> =
            channels.into_iter().collect();
        let mut backoff = Duration::from_millis(200);
        let max_backoff = Duration::from_secs(10);

        loop {
            connected.store(false, Ordering::SeqCst);
            if cancel.is_cancelled() {
                break;
            }

            let client = match redis::Client::open(url.as_str()) {
                Ok(c) => c,
                Err(e) => {
                    tracing::error!(error = %e, "redis pub/sub URL invalid; stopping subscriber");
                    break;
                }
            };

            let pubsub_res = tokio::select! {
                _ = cancel.cancelled() => break,
                res = tokio::time::timeout(Duration::from_secs(3), client.get_async_pubsub()) => res,
            };

            let mut pubsub = match pubsub_res {
                Ok(Ok(ps)) => ps,
                Ok(Err(e)) => {
                    tracing::warn!(error = %e, backoff_ms = backoff.as_millis() as u64, "redis pub/sub connect failed; retrying");
                    tokio::select! {
                        _ = cancel.cancelled() => break,
                        _ = tokio::time::sleep(backoff) => {}
                    }
                    backoff = (backoff * 2).min(max_backoff);
                    continue;
                }
                Err(_) => {
                    tracing::warn!(backoff_ms = backoff.as_millis() as u64, "redis pub/sub connect timeout; retrying");
                    tokio::select! {
                        _ = cancel.cancelled() => break,
                        _ = tokio::time::sleep(backoff) => {}
                    }
                    backoff = (backoff * 2).min(max_backoff);
                    continue;
                }
            };

            let mut sub_ok = true;
            for &ch in route_map.keys() {
                let res = tokio::select! {
                    _ = cancel.cancelled() => {
                        connected.store(false, Ordering::SeqCst);
                        return;
                    }
                    r = pubsub.subscribe(ch) => r,
                };
                if let Err(e) = res {
                    tracing::warn!(channel = ch, error = %e, "redis pub/sub SUBSCRIBE failed; reconnecting");
                    sub_ok = false;
                    break;
                }
            }
            if !sub_ok {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = tokio::time::sleep(backoff) => {}
                }
                backoff = (backoff * 2).min(max_backoff);
                continue;
            }

            backoff = Duration::from_millis(200);
            connected.store(true, Ordering::SeqCst);
            tracing::info!(
                channels = ?route_map.keys().copied().collect::<Vec<_>>(),
                "redis pub/sub subscriber connected"
            );

            let mut stream = pubsub.on_message();
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => {
                        connected.store(false, Ordering::SeqCst);
                        tracing::info!("redis pub/sub subscriber shutting down cleanly");
                        return;
                    }
                    maybe_msg = stream.next() => {
                        match maybe_msg {
                            Some(msg) => {
                                let ch = msg.get_channel_name();
                                if let Some(tx) = route_map.get(ch)
                                    && let Ok(payload) = msg.get_payload::<String>()
                                {
                                    let _ = tx.send(payload);
                                }
                            }
                            None => {
                                tracing::warn!("redis pub/sub stream ended; reconnecting");
                                break;
                            }
                        }
                    }
                }
            }

            connected.store(false, Ordering::SeqCst);
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(backoff) => {}
            }
            backoff = (backoff * 2).min(max_backoff);
        }

        connected.store(false, Ordering::SeqCst);
    })
}
