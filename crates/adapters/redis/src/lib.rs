//! Redis/Valkey adapter with graceful degradation:
//! - ping / readiness probe (Redis down = `degraded`, never crashes app)
//! - epoch counter (`apiv2:epoch` / `ml:epoch`)
//! - TTL JSON string cache
//! - distributed L6 GCRA-style Lua rate limiter with automatic in-memory fallback
//! - session revocation check (`auth:revoked:<sid>` / `apiv2:revoked:<sid>`)
//! - Pub/Sub publish + reconnect-safe subscriber bridge (bound to `CancellationToken`)
//!   for multi-instance SSE (`/v1/ews/stream`, `/v1/ml/jobs/stream`)

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, Weak};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use kernel::KernelError;
use redis::{AsyncCommands, RedisError};
use redis::aio::{ConnectionManager, ConnectionManagerConfig};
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
local cost = tonumber(ARGV[3])
local cur = redis.call('INCRBY', key, cost)
if cur == cost then
  redis.call('EXPIRE', key, window)
end
if cur > limit then
  local ttl = redis.call('TTL', key)
  if ttl < 1 then ttl = window end
  if cost > 1 then redis.call('DECRBY', key, cost) end
  return {0, ttl}
end
return {1, limit - cur}
"#;

/// Longest a request waits for Redis. Every use has a fallback, so a late answer is worth less than a quick request.
const BATAS_PERINTAH: Duration = Duration::from_millis(250);
/// Pause between attempts to reach a Redis that is down.
const JEDA_PERIKSA: Duration = Duration::from_millis(500);
/// Addresses and accounts counted in memory before the expired ones are dropped.
const MAKS_FALLBACK: usize = 10_000;

/// Why a command has no answer.
#[derive(Debug)]
enum Gagal {
    /// Not tried: Redis was found unreachable and has not answered since.
    Terputus,
    Lambat,
    Redis(RedisError),
}

impl std::fmt::Display for Gagal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Terputus => f.write_str("Redis sedang tidak terjangkau"),
            Self::Lambat => write!(f, "Redis tidak menjawab dalam {} ms", BATAS_PERINTAH.as_millis()),
            Self::Redis(e) => e.fmt(f),
        }
    }
}

/// The connection: made later when Redis was down at the start, and made anew after every loss. A connection to a host
/// that vanished without a word would otherwise look open for many minutes after Redis is back.
#[derive(Clone)]
struct Sambungan {
    client: redis::Client,
    config: ConnectionManagerConfig,
    conn: Arc<RwLock<Option<ConnectionManager>>>,
}

impl Sambungan {
    fn baru(url: &str) -> Result<Self, KernelError> {
        let client = redis::Client::open(url)
            .map_err(|e| KernelError::Internal(format!("URL Redis tidak valid: {e}")))?;
        // Every command waits for a running reconnect, so it must not take long; `Pemutus` limits the wait further.
        let config = ConnectionManagerConfig::new()
            .set_number_of_retries(1)
            .set_max_delay(100)
            .set_connection_timeout(Duration::from_millis(500))
            .set_response_timeout(Duration::from_secs(2));
        Ok(Self { client, config, conn: Arc::default() })
    }

    fn ambil(&self) -> Option<ConnectionManager> {
        self.conn.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    async fn sambung(&self) -> Result<ConnectionManager, RedisError> {
        let mut conn = ConnectionManager::new_with_config(self.client.clone(), self.config.clone()).await?;
        redis::cmd("PING").query_async::<String>(&mut conn).await?;
        *self.conn.write().unwrap_or_else(PoisonError::into_inner) = Some(conn.clone());
        Ok(conn)
    }
}

/// A circuit breaker. The first command that finds Redis unreachable opens it; from then on commands fail at once and
/// a task in the background, not a request, waits for Redis to come back.
#[derive(Default)]
struct Pemutus {
    is_terbuka: AtomicBool,
    putus_total: AtomicU64,
    tanpa_redis_total: AtomicU64,
    /// Revocations Redis has not heard of, with the end of their use. Without them a session revoked while Redis was
    /// down would look active to the other services once it is back.
    pencabutan_tertunda: Mutex<Vec<(String, Instant)>>,
}

/// State of the breaker for the metrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeadaanRedis {
    pub is_terjangkau: bool,
    /// Times Redis was lost.
    pub putus_total: u64,
    /// Commands answered by a fallback.
    pub tanpa_redis_total: u64,
}

impl Pemutus {
    async fn kirim_pencabutan(&self, conn: &ConnectionManager) {
        let tertunda = std::mem::take(&mut *self.pencabutan_tertunda.lock().unwrap_or_else(PoisonError::into_inner));
        for (key, sampai) in tertunda {
            let sisa = sampai.saturating_duration_since(Instant::now()).as_secs();
            if sisa == 0 {
                continue;
            }
            let mut c = conn.clone();
            let kirim = c.set_ex::<_, _, ()>(&key, "1", sisa);
            if !matches!(tokio::time::timeout(BATAS_PERINTAH, kirim).await, Ok(Ok(()))) {
                self.pencabutan_tertunda.lock().unwrap_or_else(PoisonError::into_inner).push((key, sampai));
            }
        }
    }
}

/// Wait until Redis answers and close the breaker. Ends when the adapter is gone.
async fn tunggu_pulih(pemutus: Weak<Pemutus>, conn: Sambungan) {
    loop {
        tokio::time::sleep(JEDA_PERIKSA).await;
        let Some(p) = pemutus.upgrade() else { return };
        // Longer than a request would wait: connecting takes its own time.
        let Ok(Ok(conn)) = tokio::time::timeout(Duration::from_secs(2), conn.sambung()).await else { continue };
        p.kirim_pencabutan(&conn).await;
        p.is_terbuka.store(false, Ordering::Release);
        // Those that came in between.
        p.kirim_pencabutan(&conn).await;
        tracing::info!("Redis kembali terjangkau");
        return;
    }
}

#[derive(Clone)]
pub struct RedisAdapter {
    url: String,
    conn: Sambungan,
    pemutus: Arc<Pemutus>,
    pubsub_connected: Arc<AtomicBool>,
    fallback_revoked: Arc<RwLock<HashSet<String>>>,
    fallback_rate: Arc<Mutex<HashMap<String, (u64, Instant)>>>,
}

impl std::fmt::Debug for RedisAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RedisAdapter")
            .field("url", &"[REDACTED]")
            .field("keadaan", &self.keadaan())
            .field("pubsub_connected", &self.pubsub_connected.load(Ordering::Relaxed))
            .finish()
    }
}

impl RedisAdapter {
    fn baru(url: &str, conn: Sambungan) -> Self {
        Self {
            url: url.to_string(),
            conn,
            pemutus: Arc::default(),
            pubsub_connected: Arc::new(AtomicBool::new(false)),
            fallback_revoked: Arc::new(RwLock::new(HashSet::new())),
            fallback_rate: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Like [`Self::connect`], but a Redis that is down only means starting with the fallbacks. Without an adapter
    /// there would be no rate limit at all until the next start.
    pub async fn connect_atau_menunggu(url: &str) -> Result<Self, KernelError> {
        if let Ok(adapter) = Self::connect(url).await {
            return Ok(adapter);
        }
        let adapter = Self::baru(url, Sambungan::baru(url)?);
        adapter.putus(&"tidak terjangkau saat mulai");
        Ok(adapter)
    }

    pub async fn connect(url: &str) -> Result<Self, KernelError> {
        let conn = Sambungan::baru(url)?;
        let sambung = async {
            loop {
                match conn.sambung().await {
                    Ok(_) => break,
                    Err(e) => {
                        tracing::warn!(error = %e, "Redis belum bisa dihubungi");
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(3), sambung)
            .await
            .map_err(|_| KernelError::Internal("timeout koneksi Redis (>3s)".into()))?;
        Ok(Self::baru(url, conn))
    }

    pub fn keadaan(&self) -> KeadaanRedis {
        KeadaanRedis {
            is_terjangkau: !self.pemutus.is_terbuka.load(Ordering::Acquire),
            putus_total: self.pemutus.putus_total.load(Ordering::Relaxed),
            tanpa_redis_total: self.pemutus.tanpa_redis_total.load(Ordering::Relaxed),
        }
    }

    fn putus(&self, sebab: &dyn std::fmt::Display) {
        if self.pemutus.is_terbuka.swap(true, Ordering::AcqRel) {
            return;
        }
        self.pemutus.putus_total.fetch_add(1, Ordering::Relaxed);
        tracing::warn!(%sebab, "Redis tidak terjangkau; memakai cadangan sampai kembali");
        tokio::spawn(tunggu_pulih(Arc::downgrade(&self.pemutus), self.conn.clone()));
    }

    /// Run a command, or fail within [`BATAS_PERINTAH`].
    async fn perintah<T>(&self, f: impl AsyncFnOnce(&mut ConnectionManager) -> Result<T, RedisError>) -> Result<T, Gagal> {
        let hasil = match self.conn.ambil() {
            Some(mut c) if !self.pemutus.is_terbuka.load(Ordering::Acquire) => {
                match tokio::time::timeout(BATAS_PERINTAH, f(&mut c)).await {
                    Ok(Ok(v)) => Ok(v),
                    Ok(Err(e)) => Err(Gagal::Redis(e)),
                    Err(_) => Err(Gagal::Lambat),
                }
            }
            _ => Err(Gagal::Terputus),
        };
        if let Err(e) = &hasil {
            self.pemutus.tanpa_redis_total.fetch_add(1, Ordering::Relaxed);
            match e {
                Gagal::Terputus => {}
                // Redis is there and refused this command.
                Gagal::Redis(e) if !(e.is_io_error() || e.is_timeout() || e.is_connection_dropped()) => {
                    tracing::warn!(error = %e, "perintah Redis ditolak");
                }
                sebab => self.putus(sebab),
            }
        }
        hasil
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
    /// if Redis is temporarily unreachable. Returns the requests left when allowed or `Err(retry_after_secs)`.
    pub async fn check_rate_limit(&self, key: &str, max_requests: u64, window_secs: u64) -> Result<u64, u64> {
        self.check_rate_limit_cost(key, 1, max_requests, window_secs).await
    }

    /// One request that counts for `cost`. When it does not fit nothing is counted, so smaller ones still pass; a cost
    /// above the whole limit counts as the limit, or it could never pass.
    pub async fn check_rate_limit_cost(
        &self,
        key: &str,
        cost: u64,
        max_requests: u64,
        window_secs: u64,
    ) -> Result<u64, u64> {
        let cost = cost.min(max_requests).max(1);
        let res: Result<Vec<i64>, Gagal> = self
            .perintah(async |c| {
                redis::Script::new(RATE_LIMIT_LUA).key(key).arg(max_requests).arg(window_secs).arg(cost).invoke_async(c).await
            })
            .await;

        match res {
            Ok(arr) if arr.first() == Some(&1) => {
                Ok(arr.get(1).and_then(|n| u64::try_from(*n).ok()).unwrap_or(0))
            }
            Ok(arr) => Err(arr
                .get(1)
                .copied()
                .map(|v| v.max(1) as u64)
                .unwrap_or(window_secs.max(1))),
            Err(_) => {
                let now = Instant::now();
                let mut map = self.fallback_rate.lock().unwrap_or_else(PoisonError::into_inner);
                if map.len() >= MAKS_FALLBACK {
                    map.retain(|_, (_, sampai)| *sampai > now);
                }
                let entry = map
                    .entry(key.to_string())
                    .or_insert((0, now + Duration::from_secs(window_secs)));
                if now >= entry.1 {
                    *entry = (0, now + Duration::from_secs(window_secs));
                }
                if entry.0 + cost > max_requests {
                    Err((entry.1 - now).as_secs().max(1))
                } else {
                    entry.0 += cost;
                    Ok(max_requests - entry.0)
                }
            }
        }
    }

    /// Publish JSON event to a Redis Pub/Sub channel (SSE subscribers on `/v1/ews/stream`, `/v1/ml/jobs/stream`).
    pub async fn publish_event(&self, channel: &str, payload: &str) -> Result<(), KernelError> {
        self.perintah(async |c| c.publish::<_, _, ()>(channel, payload).await)
            .await
            .map_err(|e| KernelError::Internal(format!("redis PUBLISH gagal: {e}")))
    }

    pub async fn ping(&self) -> Result<(), KernelError> {
        let pong: String = self
            .perintah(async |c| redis::cmd("PING").query_async(c).await)
            .await
            .map_err(|e| KernelError::Internal(format!("Redis PING gagal: {e}")))?;
        if pong == "PONG" {
            Ok(())
        } else {
            Err(KernelError::Internal(format!("unexpected PING reply: {pong}")))
        }
    }

    pub async fn get_string(&self, key: &str) -> Option<String> {
        self.perintah(async |c| c.get::<_, Option<String>>(key).await).await.ok().flatten()
    }

    pub async fn set_string_ex(&self, key: &str, value: &str, ttl_secs: u64) {
        // Counted and logged where the command failed; a value that is not cached is only read again.
        let _ = self.perintah(async |c| c.set_ex::<_, _, ()>(key, value, ttl_secs).await).await;
    }

    pub async fn get_epoch(&self, key: &str) -> u64 {
        self.get_string(key)
            .await
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0)
    }

    pub async fn incr_epoch(&self, key: &str) -> Result<u64, KernelError> {
        self.perintah(async |c| c.incr(key, 1).await)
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
            .unwrap_or_else(PoisonError::into_inner)
            .contains(sid)
        {
            return Some(true);
        }
        let keys = [format!("auth:revoked:{sid}"), format!("apiv2:revoked:{sid}")];
        let ada: Result<Vec<Option<String>>, Gagal> = self.perintah(async |c| c.mget(&keys).await).await;
        ada.ok().map(|v| v.iter().any(Option::is_some))
    }

    /// Convenience wrapper kept for callers that only need a boolean.
    pub async fn is_session_revoked(&self, sid: &str) -> bool {
        self.try_is_session_revoked(sid).await.unwrap_or(false)
    }

    pub async fn mark_session_revoked(&self, sid: &str, ttl_secs: u64) {
        self.fallback_revoked
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(sid.to_string());
        let key = format!("apiv2:revoked:{sid}");
        if self.perintah(async |c| c.set_ex::<_, _, ()>(&key, "1", ttl_secs).await).await.is_err() {
            let sampai = Instant::now() + Duration::from_secs(ttl_secs);
            self.pemutus.pencabutan_tertunda.lock().unwrap_or_else(PoisonError::into_inner).push((key, sampai));
            // Redis may have come back since; its task has then sent the others already.
            if let Some(conn) = self.conn.ambil().filter(|_| self.keadaan().is_terjangkau) {
                self.pemutus.kirim_pencabutan(&conn).await;
            }
        }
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
        if let Err(e) = self.perintah(async |c| c.del::<_, ()>(&key).await).await {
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

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// What the server below was told, and whether it hangs: connected, but without an answer.
    #[derive(Default)]
    struct Palsu {
        kata: Mutex<String>,
        is_diam: AtomicBool,
    }

    /// Answers every command with a value that fits it.
    async fn redis_palsu(listener: TcpListener, palsu: Arc<Palsu>) {
        let mut klien = tokio::task::JoinSet::new();
        while let Ok((mut soket, _)) = listener.accept().await {
            let palsu = Arc::clone(&palsu);
            klien.spawn(async move {
                let mut buf = [0; 4096];
                while let Ok(n @ 1..) = soket.read(&mut buf).await {
                    let teks = String::from_utf8_lossy(&buf[..n]).into_owned();
                    if palsu.is_diam.load(Ordering::Acquire) {
                        continue;
                    }
                    palsu.kata.lock().unwrap().push_str(&teks);
                    let mut jawab = String::new();
                    for kepala in teks.split("\r\n") {
                        jawab += match kepala {
                            "PING" => "+PONG\r\n",
                            "MGET" => "*2\r\n$-1\r\n$-1\r\n",
                            "EVALSHA" => "*2\r\n:1\r\n:7\r\n",
                            "GET" => "$-1\r\n",
                            "SETEX" | "CLIENT" => "+OK\r\n",
                            _ => "",
                        };
                    }
                    if soket.write_all(jawab.as_bytes()).await.is_err() {
                        break;
                    }
                }
            });
        }
    }

    async fn tunggu(syarat: impl Fn() -> bool) {
        for _ in 0..100 {
            if syarat() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("tidak tercapai dalam 5 detik");
    }

    /// What one signed-in request asks of Redis.
    async fn satu_permintaan(r: &RedisAdapter) -> Duration {
        let mulai = Instant::now();
        assert!(r.check_rate_limit("ip", 1000, 60).await.is_ok());
        assert_eq!(r.try_is_session_revoked("sid").await, None, "the database has to be asked");
        assert_eq!(r.get_cached_permissions("u").await, None);
        r.set_cached_permissions("u", &["a".into()]).await;
        assert!(r.check_rate_limit("akun", 1000, 60).await.is_ok());
        assert_eq!(r.get_string("lapangan:acuan:v1").await, None);
        r.set_string_ex("lapangan:acuan:v1", "{}", 60).await;
        mulai.elapsed()
    }

    #[tokio::test]
    async fn a_lost_redis_costs_one_short_wait_and_comes_back_by_itself() {
        for is_diam in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let alamat = listener.local_addr().unwrap();
            let palsu = Arc::new(Palsu::default());
            let server = tokio::spawn(redis_palsu(listener, Arc::clone(&palsu)));
            let r = RedisAdapter::connect(&format!("redis://{alamat}")).await.unwrap();
            assert_eq!(r.try_is_session_revoked("sid").await, Some(false));
            assert_eq!(r.check_rate_limit("ip", 1000, 60).await, Ok(7));

            if is_diam {
                palsu.is_diam.store(true, Ordering::Release);
            } else {
                server.abort();
            }
            let pertama = satu_permintaan(&r).await;
            assert!(pertama < Duration::from_millis(400), "first request, silent={is_diam}: {pertama:?}");
            assert_eq!(pertama >= BATAS_PERINTAH, is_diam, "only a silent Redis takes the whole wait: {pertama:?}");
            let berikut = satu_permintaan(&r).await;
            assert!(berikut < Duration::from_millis(20), "next request, silent={is_diam}: {berikut:?}");
            println!("diam={is_diam}: pertama {pertama:?}, berikutnya {berikut:?}");
            let k = r.keadaan();
            assert_eq!((k.is_terjangkau, k.putus_total), (false, 1));
            assert!(k.tanpa_redis_total >= 14);

            // Limits still hold, and a session revoked now stays revoked.
            for sisa in (0..3).rev() {
                assert_eq!(r.check_rate_limit("ketat", 3, 60).await, Ok(sisa));
            }
            assert!(r.check_rate_limit("ketat", 3, 60).await.is_err());
            r.mark_session_revoked("dicabut", 900).await;
            assert_eq!(r.try_is_session_revoked("dicabut").await, Some(true));

            palsu.is_diam.store(false, Ordering::Release);
            let server = if is_diam {
                server
            } else {
                tokio::spawn(redis_palsu(TcpListener::bind(alamat).await.unwrap(), Arc::clone(&palsu)))
            };
            tunggu(|| r.keadaan().is_terjangkau).await;
            assert_eq!(r.check_rate_limit("ip", 1000, 60).await, Ok(7), "from Redis again");
            assert!(palsu.kata.lock().unwrap().contains("apiv2:revoked:dicabut"), "the other services are told");
            server.abort();
        }
    }

    #[tokio::test]
    async fn a_redis_that_is_down_at_the_start_still_leaves_limits() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let alamat = listener.local_addr().unwrap();
        drop(listener);
        let r = RedisAdapter::connect_atau_menunggu(&format!("redis://{alamat}")).await.unwrap();
        assert_eq!(r.check_rate_limit("ip", 1, 60).await, Ok(0));
        assert!(r.check_rate_limit("ip", 1, 60).await.is_err());
        assert!(!r.keadaan().is_terjangkau);
        let server = tokio::spawn(redis_palsu(TcpListener::bind(alamat).await.unwrap(), Arc::default()));
        tunggu(|| r.keadaan().is_terjangkau).await;
        assert_eq!(r.check_rate_limit("ip", 1, 60).await, Ok(7));
        server.abort();
        assert!(RedisAdapter::connect_atau_menunggu("bukan url").await.is_err());
    }
}
