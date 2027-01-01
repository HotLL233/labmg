use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct SessionData {
    pub token_id: String,
    pub user_id: i64,
    pub dept_id: Option<i64>,
    pub username: String,
    pub nick_name: String,
    pub email: String,
    pub roles: HashSet<String>,
    pub permissions: HashSet<String>,
    pub remember_until: Option<Instant>,
    pub expires_at: Instant,
}

#[derive(Clone, Default)]
pub struct MemoryCache {
    sessions: Arc<RwLock<HashMap<String, SessionData>>>,
    captchas: Arc<RwLock<HashMap<String, (String, Instant)>>>,
    jti_used: Arc<RwLock<HashMap<String, Instant>>>,
    pwd_errors: Arc<RwLock<HashMap<String, (u32, Instant)>>>,
}

impl MemoryCache {
    pub fn put_session(&self, data: SessionData) {
        let mut map = self.sessions.write().unwrap();
        let now = Instant::now();
        map.retain(|_, v| v.expires_at > now);
        map.insert(data.token_id.clone(), data);
    }

    pub fn get_session(&self, token_id: &str) -> Option<SessionData> {
        let mut map = self.sessions.write().unwrap();
        let now = Instant::now();
        if let Some(s) = map.get_mut(token_id) {
            if s.expires_at > now {
                let ttl = match s.remember_until {
                    Some(until) if until > now => until.duration_since(now),
                    _ => Duration::from_secs(30 * 60),
                };
                s.expires_at = now + ttl;
                return Some(s.clone());
            }
        }
        map.remove(token_id);
        None
    }

    pub fn remove_session(&self, token_id: &str) {
        self.sessions.write().unwrap().remove(token_id);
    }

    pub fn revoke_user_sessions(&self, user_ids: &[i64]) {
        if user_ids.is_empty() {
            return;
        }
        let mut map = self.sessions.write().unwrap();
        map.retain(|_, v| !user_ids.contains(&v.user_id));
    }

    pub fn set_captcha(&self, uuid: String, answer: String, ttl: Duration) {
        let mut map = self.captchas.write().unwrap();
        let now = Instant::now();
        map.retain(|_, (_, exp)| *exp > now);
        map.insert(uuid, (answer, now + ttl));
    }

    pub fn take_captcha(&self, uuid: &str) -> Option<String> {
        let mut map = self.captchas.write().unwrap();
        let now = Instant::now();
        map.remove(uuid).and_then(|(ans, exp)| if exp > now { Some(ans) } else { None })
    }

    pub fn reserve_jti(&self, jti: &str, ttl: Duration) -> bool {
        let mut map = self.jti_used.write().unwrap();
        let now = Instant::now();
        map.retain(|_, exp| *exp > now);
        if map.contains_key(jti) {
            return false;
        }
        map.insert(jti.to_string(), now + ttl);
        true
    }

    pub fn check_pwd_locked(&self, username: &str, max_retry: u32) -> bool {
        let mut map = self.pwd_errors.write().unwrap();
        let now = Instant::now();
        if let Some((cnt, exp)) = map.get(username) {
            if *exp > now {
                return *cnt >= max_retry;
            }
            map.remove(username);
        }
        false
    }

    pub fn record_pwd_error(&self, username: &str, lock_duration: Duration) -> u32 {
        let mut map = self.pwd_errors.write().unwrap();
        let now = Instant::now();
        let entry = map.entry(username.to_string()).or_insert((0, now + lock_duration));
        if entry.1 <= now {
            entry.0 = 0;
        }
        entry.0 += 1;
        entry.1 = now + lock_duration;
        entry.0
    }

    pub fn clear_pwd_error(&self, username: &str) {
        self.pwd_errors.write().unwrap().remove(username);
    }
}
