use dashmap::DashMap;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[inline]
pub fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Debug)]
pub struct CachedSession {
    pub token_id: String,
    pub user_id: i64,
    pub dept_id: Option<i64>,
    pub username: String,
    pub nick_name: String,
    pub email: String,
    pub roles: HashSet<String>,
    pub permissions: HashSet<String>,
    pub remember_until_epoch: Option<u64>,
    pub expires_at_epoch: AtomicU64,
    pub last_touched_epoch: AtomicU64,
}

impl CachedSession {
    pub fn new(
        token_id: String,
        user_id: i64,
        dept_id: Option<i64>,
        username: String,
        nick_name: String,
        email: String,
        roles: HashSet<String>,
        permissions: HashSet<String>,
        remember_until_epoch: Option<u64>,
        expires_at_epoch: u64,
    ) -> Self {
        let now = now_epoch_secs();
        Self {
            token_id,
            user_id,
            dept_id,
            username,
            nick_name,
            email,
            roles,
            permissions,
            remember_until_epoch,
            expires_at_epoch: AtomicU64::new(expires_at_epoch),
            last_touched_epoch: AtomicU64::new(now),
        }
    }

    pub fn with_roles_perms(&self, roles: HashSet<String>, permissions: HashSet<String>) -> Self {
        Self {
            token_id: self.token_id.clone(),
            user_id: self.user_id,
            dept_id: self.dept_id,
            username: self.username.clone(),
            nick_name: self.nick_name.clone(),
            email: self.email.clone(),
            roles,
            permissions,
            remember_until_epoch: self.remember_until_epoch,
            expires_at_epoch: AtomicU64::new(self.expires_at_epoch.load(Ordering::Relaxed)),
            last_touched_epoch: AtomicU64::new(self.last_touched_epoch.load(Ordering::Relaxed)),
        }
    }
}

#[derive(Clone, Default)]
pub struct MemoryCache {
    sessions: Arc<DashMap<String, Arc<CachedSession>>>,
    captchas: Arc<DashMap<String, (String, u64)>>,
    jti_used: Arc<DashMap<String, u64>>,
    pwd_errors: Arc<DashMap<String, (u32, u64)>>,
}

impl MemoryCache {
    pub fn put_session(&self, data: CachedSession) {
        let key = data.token_id.clone();
        self.sessions.insert(key, Arc::new(data));
    }

    pub fn put_session_arc(&self, data: Arc<CachedSession>) {
        self.sessions.insert(data.token_id.clone(), data);
    }

    /// Lock-free / sharded read lookup with 60s-throttled atomic sliding TTL refresh.
    pub fn get_session(&self, token_id: &str) -> Option<Arc<CachedSession>> {
        let now = now_epoch_secs();
        if let Some(entry) = self.sessions.get(token_id) {
            let s = entry.value();
            let exp = s.expires_at_epoch.load(Ordering::Relaxed);
            if exp > now {
                let last = s.last_touched_epoch.load(Ordering::Relaxed);
                if now.saturating_sub(last) >= 60 {
                    let ttl_secs = match s.remember_until_epoch {
                        Some(until) if until > now => until - now,
                        _ => 30 * 60,
                    };
                    s.expires_at_epoch.store(now + ttl_secs, Ordering::Relaxed);
                    s.last_touched_epoch.store(now, Ordering::Relaxed);
                }
                return Some(Arc::clone(s));
            }
            drop(entry);
            self.sessions.remove(token_id);
        }
        None
    }

    pub fn remove_session(&self, token_id: &str) {
        self.sessions.remove(token_id);
    }

    pub fn revoke_user_sessions(&self, user_ids: &[i64]) {
        if user_ids.is_empty() {
            return;
        }
        self.sessions.retain(|_, v| !user_ids.contains(&v.user_id));
    }

    pub fn revoke_all_sessions(&self) {
        self.sessions.clear();
    }

    pub fn set_captcha(&self, uuid: String, answer: String, ttl: Duration) {
        self.captchas.insert(uuid, (answer, now_epoch_secs() + ttl.as_secs()));
    }

    pub fn take_captcha(&self, uuid: &str) -> Option<String> {
        let now = now_epoch_secs();
        self.captchas
            .remove(uuid)
            .and_then(|(_, (ans, exp))| if exp > now { Some(ans) } else { None })
    }

    pub fn reserve_jti(&self, jti: &str, ttl: Duration) -> bool {
        let now = now_epoch_secs();
        let exp_new = now + ttl.as_secs();
        use dashmap::mapref::entry::Entry;
        match self.jti_used.entry(jti.to_string()) {
            Entry::Occupied(mut occ) => {
                if *occ.get() > now {
                    false
                } else {
                    occ.insert(exp_new);
                    true
                }
            }
            Entry::Vacant(vac) => {
                vac.insert(exp_new);
                true
            }
        }
    }

    pub fn check_pwd_locked(&self, username: &str, max_retry: u32) -> bool {
        let key = username.trim().to_lowercase();
        let now = now_epoch_secs();
        if let Some(entry) = self.pwd_errors.get(&key) {
            let (cnt, exp) = *entry.value();
            if exp > now {
                return cnt >= max_retry;
            }
            drop(entry);
            self.pwd_errors.remove(&key);
        }
        false
    }

    pub fn record_pwd_error(&self, username: &str, lock_duration: Duration) -> u32 {
        let key = username.trim().to_lowercase();
        let now = now_epoch_secs();
        let exp = now + lock_duration.as_secs();
        let mut entry = self.pwd_errors.entry(key).or_insert((0, exp));
        if entry.1 <= now {
            entry.0 = 0;
        }
        entry.0 += 1;
        entry.1 = exp;
        entry.0
    }

    pub fn clear_pwd_error(&self, username: &str) {
        let key = username.trim().to_lowercase();
        self.pwd_errors.remove(&key);
    }

    /// Periodic background cleanup so request paths never do O(N) `retain`.
    pub fn sweep_expired(&self) {
        let now = now_epoch_secs();
        self.sessions
            .retain(|_, v| v.expires_at_epoch.load(Ordering::Relaxed) > now);
        self.captchas.retain(|_, (_, exp)| *exp > now);
        self.jti_used.retain(|_, exp| *exp > now);
        self.pwd_errors.retain(|_, (_, exp)| *exp > now);
    }
}
