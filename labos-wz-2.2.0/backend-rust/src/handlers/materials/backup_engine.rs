use crate::auth::AuthUser;
use crate::db::{audit_event, PgCached};
use crate::error::{ajax_ok, AppError};
use crate::handlers::materials::material_images::{dir_stats, images_root, safe_rel_join, MAX_IMAGE_BYTES};
use crate::handlers::materials::require_positive_id;
use crate::state::AppState;
use axum::{
    extract::{Multipart, Path, State},
    http::{header, HeaderValue, StatusCode},
    response::IntoResponse,
    Json,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Write};
use std::path::{Path as StdPath, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::sync::Mutex;
use zip::{write::FileOptions, CompressionMethod, ZipArchive, ZipWriter};

static BACKUP_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn backup_mutex() -> &'static Mutex<()> {
    BACKUP_LOCK.get_or_init(|| Mutex::new(()))
}

fn find_pg_tool(pg_bin_dir: &str, name: &str) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    let mut candidates = Vec::new();
    if !pg_bin_dir.trim().is_empty() {
        candidates.push(PathBuf::from(pg_bin_dir.trim()).join(&exe_name));
    }
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            candidates.push(dir.join("runtime").join("postgresql").join("bin").join(&exe_name));
            candidates.push(dir.join(&exe_name));
        }
    }
    for c in candidates {
        if c.is_file() {
            return Some(c);
        }
    }
    // Fall back to PATH
    if Command::new(&exe_name).arg("--version").output().map(|o| o.status.success()).unwrap_or(false) {
        return Some(PathBuf::from(exe_name));
    }
    None
}

fn mask_secret(s: &str) -> String {
    if s.is_empty() {
        return String::new();
    }
    let chs: Vec<char> = s.chars().collect();
    if chs.len() <= 4 {
        return "••••".into();
    }
    let tail: String = chs[chs.len() - 2..].iter().collect();
    format!("••••••{tail}")
}

fn is_unique_violation(e: &tokio_postgres::Error) -> bool {
    e.as_db_error().map(|d| d.code().code() == "23505").unwrap_or(false)
}

fn validate_http_url(raw: &str) -> Result<String, AppError> {
    let t = raw.trim().trim_end_matches('/').to_string();
    let lower = t.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(AppError::bad("WebDAV 地址须以 http:// 或 https:// 开头"));
    }
    let rest = t.split_once("://").map(|x| x.1).unwrap_or("");
    if rest.is_empty() || rest.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(AppError::bad("WebDAV 地址格式无效"));
    }
    Ok(t)
}

fn host_disk_free_bytes(path: &StdPath) -> Option<(u64, u64)> {
    let probe = if path.exists() { path.to_path_buf() } else { std::env::current_dir().ok()? };
    let abs_probe = std::fs::canonicalize(&probe).unwrap_or(probe);
    #[cfg(windows)]
    {
        let drive = abs_probe.to_string_lossy();
        let trimmed = drive.strip_prefix(r"\\?\").unwrap_or(&drive);
        let letter = trimmed.chars().next()?.to_ascii_uppercase();
        if !letter.is_ascii_alphabetic() {
            return None;
        }
        let out = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!("$d = Get-PSDrive -Name '{letter}'; \"$($d.Free),$($d.Used)\""),
            ])
            .output()
            .ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let (f, u) = s.split_once(',')?;
        let free = f.trim().parse::<u64>().ok()?;
        let used = u.trim().parse::<u64>().ok()?;
        return Some((free, free.saturating_add(used)));
    }
    #[cfg(not(windows))]
    {
        let out = Command::new("df").arg("-k").arg(&probe).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().nth(1)?;
        let cols: Vec<&str> = line.split_whitespace().collect();
        let total = cols.get(1)?.parse::<u64>().ok()? * 1024;
        let avail = cols.get(3)?.parse::<u64>().ok()? * 1024;
        Some((avail, total))
    }
}

#[derive(Clone, Debug)]
pub struct BackupConfig {
    pub auto_enabled: bool,
    pub full_interval_hours: i32,
    pub incr_interval_hours: i32,
    pub keep_full_count: i32,
    pub keep_incr_count: i32,
    pub last_full_at: Option<DateTime<Utc>>,
    pub last_incr_at: Option<DateTime<Utc>>,
    pub updated_by: String,
    pub updated_at: String,
}

impl Default for BackupConfig {
    fn default() -> Self {
        Self {
            auto_enabled: false,
            full_interval_hours: 168,
            incr_interval_hours: 24,
            keep_full_count: 4,
            keep_incr_count: 14,
            last_full_at: None,
            last_incr_at: None,
            updated_by: String::new(),
            updated_at: String::new(),
        }
    }
}

async fn load_backup_config<C: PgCached + Sync>(conn: &C) -> Result<BackupConfig, AppError> {
    let row = conn
        .query_opt_c(
            "SELECT auto_enabled, full_interval_hours, incr_interval_hours, keep_full_count, keep_incr_count, \
             last_full_at, last_incr_at, updated_by, to_char(updated_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI') \
             FROM lab_backup_config WHERE id = 1",
            &[],
        )
        .await?;
    Ok(match row {
        Some(r) => BackupConfig {
            auto_enabled: r.get(0),
            full_interval_hours: r.get(1),
            incr_interval_hours: r.get(2),
            keep_full_count: r.get(3),
            keep_incr_count: r.get(4),
            last_full_at: r.get(5),
            last_incr_at: r.get(6),
            updated_by: r.get(7),
            updated_at: r.get(8),
        },
        None => BackupConfig::default(),
    })
}

fn config_to_json(c: &BackupConfig) -> Value {
    json!({
        "autoEnabled": c.auto_enabled,
        "fullIntervalHours": c.full_interval_hours,
        "incrIntervalHours": c.incr_interval_hours,
        "keepFullCount": c.keep_full_count,
        "keepIncrCount": c.keep_incr_count,
        "lastFullAt": c.last_full_at.map(|d| d.to_rfc3339()),
        "lastIncrAt": c.last_incr_at.map(|d| d.to_rfc3339()),
        "updatedBy": c.updated_by,
        "updatedAt": c.updated_at,
    })
}

fn mode_label(mode: &str) -> &'static str {
    if mode == "incremental" { "增量" } else { "全量" }
}

fn trigger_label(t: &str) -> &'static str {
    if t == "auto" { "自动" } else { "手动" }
}

fn status_label(s: &str) -> &str {
    match s {
        "ok" => "正常",
        "failed" => "失败",
        "deleted" => "已清理",
        _ => s,
    }
}

fn collect_image_files(upload_dir: &StdPath) -> Result<HashMap<String, (String, u64)>, AppError> {
    let root = images_root(upload_dir);
    let mut out = HashMap::new();
    if !root.exists() {
        return Ok(out);
    }
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).map_err(AppError::internal)? {
            let entry = entry.map_err(AppError::internal)?;
            let meta = entry.metadata().map_err(AppError::internal)?;
            let path = entry.path();
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name.ends_with(".tmp") {
                    continue;
                }
                let rel = path
                    .strip_prefix(&root)
                    .map_err(AppError::internal)?
                    .to_string_lossy()
                    .replace('\\', "/");
                let bytes = std::fs::read(&path).map_err(AppError::internal)?;
                let sha = format!("{:x}", Sha256::digest(&bytes));
                out.insert(rel, (sha, bytes.len() as u64));
            }
        }
    }
    Ok(out)
}

fn run_pg_dump(state: &AppState, out_file: &StdPath) -> Result<u64, AppError> {
    let tool = find_pg_tool(&state.config.pg_bin_dir, "pg_dump")
        .ok_or_else(|| AppError::bad("未找到 pg_dump 工具，请在部署环境配置 LABOS_PG_BIN 或将 PostgreSQL bin 加入 PATH"))?;
    let user = std::env::var("LABOS_BACKUP_DB_USER").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| state.config.db_user.clone());
    let pass = std::env::var("LABOS_BACKUP_DB_PASSWORD").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| state.config.db_password.clone());
    let mut cmd = Command::new(tool);
    cmd.env("PGPASSWORD", &pass)
        .args([
            "-h", &state.config.db_host,
            "-p", &state.config.db_port.to_string(),
            "-U", &user,
            "-d", &state.config.db_name,
            "-Fc",
            "--no-owner",
            "--no-privileges",
            "-f", &out_file.to_string_lossy(),
        ]);
    let output = cmd.output().map_err(|e| AppError::internal(format!("执行 pg_dump 失败：{e}")))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).chars().take(400).collect::<String>();
        return Err(AppError::bad(format!("数据库导出失败：{err}")));
    }
    Ok(std::fs::metadata(out_file).map_err(AppError::internal)?.len())
}

fn run_pg_restore(state: &AppState, dump_file: &StdPath) -> Result<(), AppError> {
    let tool = find_pg_tool(&state.config.pg_bin_dir, "pg_restore")
        .ok_or_else(|| AppError::bad("未找到 pg_restore 工具，请在部署环境配置 LABOS_PG_BIN"))?;
    let user = std::env::var("LABOS_BACKUP_DB_USER").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| state.config.db_user.clone());
    let pass = std::env::var("LABOS_BACKUP_DB_PASSWORD").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| state.config.db_password.clone());
    let mut cmd = Command::new(tool);
    cmd.env("PGPASSWORD", &pass)
        .args([
            "-h", &state.config.db_host,
            "-p", &state.config.db_port.to_string(),
            "-U", &user,
            "-d", &state.config.db_name,
            "--single-transaction",
            "--exit-on-error",
            "--clean",
            "--if-exists",
            "--no-owner",
            "--no-privileges",
            &dump_file.to_string_lossy(),
        ]);
    let output = cmd.output().map_err(|e| AppError::internal(format!("执行 pg_restore 失败：{e}")))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).chars().take(500).collect::<String>();
        return Err(AppError::bad(format!("数据库恢复失败：{err}")));
    }
    Ok(())
}

async fn cumulative_image_state<C: PgCached + Sync>(conn: &C, base_full_id: i64) -> Result<HashMap<String, String>, AppError> {
    // Differential model: compare solely against base_full so pruning/deleting any intermediate incremental never breaks restores.
    let row = conn
        .query_opt_c(
            "SELECT manifest_json FROM lab_backup_record \
             WHERE status = 'ok' AND id = $1 AND backup_mode = 'full'",
            &[&base_full_id],
        )
        .await?;
    let mut state_map = HashMap::new();
    if let Some(r) = row {
        let manifest: Value = r.get(0);
        if let Some(files) = manifest.get("images").and_then(|v| v.as_object()) {
            for (rel, sha_v) in files {
                if let Some(sha) = sha_v.as_str() {
                    state_map.insert(rel.clone(), sha.to_string());
                }
            }
        }
    }
    Ok(state_map)
}

pub async fn execute_backup(
    state: &AppState,
    requested_mode: &str,
    trigger_kind: &str,
    actor_name: &str,
    note: &str,
) -> Result<Value, AppError> {
    let _guard = backup_mutex().lock().await;
    let backup_dir = state.config.backup_dir.clone();
    std::fs::create_dir_all(&backup_dir).map_err(AppError::internal)?;

    let conn = state.db.get().await?;
    let base_full = if requested_mode == "incremental" {
        conn.query_opt_c(
            "SELECT id, file_name FROM lab_backup_record WHERE status = 'ok' AND backup_mode = 'full' ORDER BY id DESC LIMIT 1",
            &[],
        )
        .await?
        .map(|r| (r.get::<_, i64>(0), r.get::<_, String>(1)))
    } else {
        None
    };

    let (actual_mode, base_id) = match base_full {
        Some((id, _)) => ("incremental", Some(id)),
        None => ("full", None),
    };

    let prev_images = if let Some(bid) = base_id {
        cumulative_image_state(&conn, bid).await?
    } else {
        HashMap::new()
    };

    let mat_cnt: i64 = conn.query_one_c("SELECT count(*) FROM lab_material", &[]).await?.get(0);
    let stock_cnt: i64 = conn.query_one_c("SELECT count(*) FROM lab_stock", &[]).await?.get(0);
    let req_cnt: i64 = conn.query_one_c("SELECT count(*) FROM lab_request", &[]).await?.get(0);
    let img_cnt_db: i64 = conn.query_one_c("SELECT count(*) FROM lab_material_image WHERE active = true", &[]).await?.get(0);

    let ts = Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let short = &uuid::Uuid::new_v4().simple().to_string()[..6];
    let file_name = format!("labos-{}-{ts}-{short}.zip", if actual_mode == "incremental" { "incr" } else { "full" });
    let zip_abs = safe_rel_join(&backup_dir, &file_name)?;
    let tmp_dump = backup_dir.join(format!(".dump-{ts}-{short}.dump"));
    let tmp_zip = zip_abs.with_extension("zip.tmp");

    let state_clone = state.clone();
    let upload_dir = state.config.upload_dir.clone();
    let dump_path = tmp_dump.clone();
    let zip_tmp_path = tmp_zip.clone();
    let actual_mode_s = actual_mode.to_string();
    let note_s = note.chars().take(400).collect::<String>();

    let (zip_size, zip_sha, db_dump_bytes, packed_imgs, deleted_imgs, manifest) =
        tokio::task::spawn_blocking(move || -> Result<_, AppError> {
            let db_bytes = run_pg_dump(&state_clone, &dump_path)?;
            let current_files = collect_image_files(&upload_dir)?;
            let mut included_map = serde_json::Map::new();
            let mut deleted_list = Vec::new();
            let mut to_pack: Vec<(String, String)> = Vec::new();

            for (rel, (sha, _sz)) in &current_files {
                let changed = if actual_mode_s == "incremental" {
                    prev_images.get(rel).map(|p| p != sha).unwrap_or(true)
                } else {
                    true
                };
                if changed {
                    included_map.insert(rel.clone(), Value::String(sha.clone()));
                    to_pack.push((rel.clone(), sha.clone()));
                }
            }
            if actual_mode_s == "incremental" {
                for old_rel in prev_images.keys() {
                    if !current_files.contains_key(old_rel) {
                        deleted_list.push(old_rel.clone());
                    }
                }
                deleted_list.sort();
            }

            let manifest = json!({
                "format": "labos-backup-v2",
                "mode": actual_mode_s,
                "baseBackupId": base_id,
                "createdAt": Utc::now().to_rfc3339(),
                "counts": {
                    "materials": mat_cnt,
                    "stocks": stock_cnt,
                    "requests": req_cnt,
                    "activeImages": img_cnt_db,
                    "packedImageFiles": to_pack.len(),
                    "deletedImageFiles": deleted_list.len(),
                },
                "dbDumpBytes": db_bytes,
                "images": Value::Object(included_map),
                "deletedImages": deleted_list,
                "note": note_s,
            });

            let f = std::fs::File::create(&zip_tmp_path).map_err(AppError::internal)?;
            let mut zip = ZipWriter::new(f);
            let stored = FileOptions::default().compression_method(CompressionMethod::Stored);
            let deflated = FileOptions::default().compression_method(CompressionMethod::Deflated);

            zip.start_file("manifest.json", deflated).map_err(AppError::internal)?;
            zip.write_all(serde_json::to_vec_pretty(&manifest).map_err(AppError::internal)?.as_slice())
                .map_err(AppError::internal)?;

            zip.start_file("db.dump", stored).map_err(AppError::internal)?;
            let mut df = std::fs::File::open(&dump_path).map_err(AppError::internal)?;
            std::io::copy(&mut df, &mut zip).map_err(AppError::internal)?;
            drop(df);

            let img_root = images_root(&upload_dir);
            for (rel, _) in &to_pack {
                if let Ok(abs) = safe_rel_join(&img_root, rel) {
                    if abs.is_file() {
                        zip.start_file(format!("material-images/{rel}"), stored).map_err(AppError::internal)?;
                        let mut imf = std::fs::File::open(&abs).map_err(AppError::internal)?;
                        std::io::copy(&mut imf, &mut zip).map_err(AppError::internal)?;
                    }
                }
            }
            zip.finish().map_err(AppError::internal)?;
            let _ = std::fs::remove_file(&dump_path);

            let mut zf = std::fs::File::open(&zip_tmp_path).map_err(AppError::internal)?;
            let mut hasher = Sha256::new();
            let mut buf = [0u8; 65536];
            let mut total = 0u64;
            loop {
                let n = zf.read(&mut buf).map_err(AppError::internal)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
                total += n as u64;
            }
            let sha = format!("{:x}", hasher.finalize());
            Ok((total, sha, db_bytes, to_pack.len() as i32, deleted_list.len() as i32, manifest))
        })
        .await
        .map_err(AppError::internal)??;

    if let Err(e) = std::fs::rename(&tmp_zip, &zip_abs) {
        let _ = std::fs::remove_file(&tmp_zip);
        return Err(AppError::internal(e));
    }

    let size_i64 = zip_size as i64;
    let dump_i64 = db_dump_bytes as i64;
    let rec_id: i64 = conn
        .query_one_c(
            "INSERT INTO lab_backup_record(backup_mode, trigger_kind, base_backup_id, file_name, file_rel_path, \
             file_size_bytes, sha256, db_dump_bytes, image_count, deleted_image_count, manifest_json, status, note, created_by) \
             VALUES($1, $2, $3, $4, $4, $5, $6, $7, $8, $9, $10, 'ok', $11, $12) RETURNING id",
            &[
                &actual_mode, &trigger_kind, &base_id, &file_name, &size_i64, &zip_sha,
                &dump_i64, &packed_imgs, &deleted_imgs, &manifest, &note, &actor_name,
            ],
        )
        .await?
        .get(0);

    if actual_mode == "full" {
        conn.execute_c(
            "INSERT INTO lab_backup_config(id, last_full_at, updated_at) VALUES(1, now(), now()) \
             ON CONFLICT (id) DO UPDATE SET last_full_at = now(), updated_at = now()",
            &[],
        )
        .await?;
    } else {
        conn.execute_c(
            "INSERT INTO lab_backup_config(id, last_incr_at, updated_at) VALUES(1, now(), now()) \
             ON CONFLICT (id) DO UPDATE SET last_incr_at = now(), updated_at = now()",
            &[],
        )
        .await?;
    }

    // Auto-push to enabled remote/netdisk targets
    let push_results = push_to_targets(state, &conn, rec_id, &file_name, &zip_abs, None, true).await;
    let _ = prune_old_backups(state, &conn).await;

    let actor_uid: i64 = conn
        .query_opt_c("SELECT user_id FROM sys_user WHERE user_name = $1 LIMIT 1", &[&actor_name])
        .await
        .ok()
        .flatten()
        .map(|r| r.get(0))
        .unwrap_or(1);
    let _ = audit_event(
        &conn,
        "CREATE",
        "backups",
        &rec_id.to_string(),
        actor_uid,
        actor_name,
        &format!("执行{}备份「{file_name}」（{}字节，打包照片 {packed_imgs} 张）", mode_label(actual_mode), zip_size),
    )
    .await;

    Ok(json!({
        "id": rec_id,
        "backupMode": actual_mode,
        "backupModeLabel": mode_label(actual_mode),
        "triggerKind": trigger_kind,
        "triggerKindLabel": trigger_label(trigger_kind),
        "baseBackupId": base_id,
        "fileName": file_name,
        "fileSizeBytes": zip_size,
        "sha256": zip_sha,
        "dbDumpBytes": db_dump_bytes,
        "imageCount": packed_imgs,
        "deletedImageCount": deleted_imgs,
        "pushResults": push_results,
        "status": "ok",
        "statusLabel": "正常",
    }))
}

async fn prune_old_backups<C: PgCached + Sync>(state: &AppState, conn: &C) -> Result<(), AppError> {
    let cfg = load_backup_config(conn).await?;
    // 1. Prune old incrementals first (keeping keep_incr_count newest)
    let incr_rows = conn
        .query_c(
            "SELECT id, file_rel_path FROM lab_backup_record WHERE status = 'ok' AND backup_mode = 'incremental' ORDER BY id DESC",
            &[],
        )
        .await?;
    let keep_incr = cfg.keep_incr_count.max(0) as usize;
    let mut kept_incr_ids = Vec::new();
    for (idx, r) in incr_rows.iter().enumerate() {
        let id: i64 = r.get(0);
        if idx < keep_incr {
            kept_incr_ids.push(id);
        } else {
            let rel: String = r.get(1);
            if let Ok(abs) = safe_rel_join(&state.config.backup_dir, &rel) {
                let _ = std::fs::remove_file(abs);
            }
            conn.execute_c("UPDATE lab_backup_record SET status = 'deleted' WHERE id = $1", &[&id]).await?;
        }
    }
    // 2. Collect base_backup_ids still pinned by kept incrementals
    let mut pinned_bases = HashSet::new();
    if !kept_incr_ids.is_empty() {
        let pin_rows = conn
            .query_c(
                "SELECT DISTINCT base_backup_id FROM lab_backup_record WHERE id = ANY($1) AND base_backup_id IS NOT NULL",
                &[&kept_incr_ids],
            )
            .await?;
        for r in pin_rows {
            pinned_bases.insert(r.get::<_, i64>(0));
        }
    }
    // 3. Prune old full backups (keep keep_full_count newest + pinned bases)
    let full_rows = conn
        .query_c(
            "SELECT id, file_rel_path FROM lab_backup_record WHERE status = 'ok' AND backup_mode = 'full' ORDER BY id DESC",
            &[],
        )
        .await?;
    let keep_full = cfg.keep_full_count.max(1) as usize;
    for (idx, r) in full_rows.iter().enumerate() {
        let id: i64 = r.get(0);
        if idx < keep_full || pinned_bases.contains(&id) {
            continue;
        }
        let rel: String = r.get(1);
        if let Ok(abs) = safe_rel_join(&state.config.backup_dir, &rel) {
            let _ = std::fs::remove_file(abs);
        }
        conn.execute_c("UPDATE lab_backup_record SET status = 'deleted' WHERE id = $1", &[&id]).await?;
    }
    Ok(())
}

async fn push_single_webdav(endpoint: &str, remote_dir: &str, username: &str, secret: &str, file_name: &str, abs_path: &StdPath) -> Result<String, String> {
    let base = endpoint.trim().trim_end_matches('/');
    let dir_clean = remote_dir.trim().trim_matches('/');
    if dir_clean.contains("..") || dir_clean.contains('#') || dir_clean.contains('?') || dir_clean.contains('\\') {
        return Err("WebDAV 远端目录包含非法路径字符".into());
    }
    let target_url = if dir_clean.is_empty() {
        format!("{base}/{file_name}")
    } else {
        format!("{base}/{dir_clean}/{file_name}")
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("构造网络客户端失败：{e}"))?;

    // Try creating nested folder if specified (ignore 405 already exists)
    if !dir_clean.is_empty() {
        let mut acc = base.to_string();
        for seg in dir_clean.split('/').filter(|s| !s.is_empty()) {
            acc.push('/');
            acc.push_str(seg);
            let mut mk = client.request(reqwest::Method::from_bytes(b"MKCOL").unwrap(), &acc);
            if !username.is_empty() || !secret.is_empty() {
                mk = mk.header("Authorization", format!("Basic {}", STANDARD.encode(format!("{username}:{secret}"))));
            }
            let _ = mk.send().await;
        }
    }

    let bytes = tokio::fs::read(abs_path).await.map_err(|e| format!("读取备份文件失败：{e}"))?;
    let mut put = client.put(&target_url).body(bytes);
    if !username.is_empty() || !secret.is_empty() {
        put = put.header("Authorization", format!("Basic {}", STANDARD.encode(format!("{username}:{secret}"))));
    }
    let resp = put.send().await.map_err(|e| format!("上传 WebDAV 失败：{e}"))?;
    let code = resp.status().as_u16();
    if !(200..300).contains(&code) {
        return Err(format!("WebDAV 返回 HTTP {code}"));
    }
    Ok(format!("已上传至 {target_url}"))
}

fn push_single_local_dir(dir_raw: &str, file_name: &str, abs_path: &StdPath) -> Result<String, String> {
    let dir = StdPath::new(dir_raw.trim());
    if !dir.is_absolute() {
        return Err("同步目录须为绝对路径".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("创建同步目录失败：{e}"))?;
    let dest = dir.join(file_name);
    let tmp = dest.with_extension("zip.tmp");
    std::fs::copy(abs_path, &tmp).map_err(|e| format!("写入同步目录失败：{e}"))?;
    std::fs::rename(&tmp, &dest).map_err(|e| format!("提交同步文件失败：{e}"))?;
    Ok(format!("已同步至 {}", dest.to_string_lossy()))
}

async fn push_to_targets<C: PgCached + Sync>(
    _state: &AppState,
    conn: &C,
    rec_id: i64,
    file_name: &str,
    abs_path: &StdPath,
    only_target_id: Option<i64>,
    auto_only: bool,
) -> Value {
    let rows = if let Some(tid) = only_target_id {
        conn.query_c(
            "SELECT id, name, kind, endpoint_url, remote_dir, username, secret FROM lab_backup_target WHERE id = $1",
            &[&tid],
        )
        .await
    } else if auto_only {
        conn.query_c(
            "SELECT id, name, kind, endpoint_url, remote_dir, username, secret FROM lab_backup_target WHERE enabled = true AND auto_upload = true ORDER BY id ASC",
            &[],
        )
        .await
    } else {
        conn.query_c(
            "SELECT id, name, kind, endpoint_url, remote_dir, username, secret FROM lab_backup_target WHERE enabled = true ORDER BY id ASC",
            &[],
        )
        .await
    };
    let Ok(targets) = rows else { return json!([]) };
    let mut results = Vec::new();
    for r in targets {
        let tid: i64 = r.get(0);
        let tname: String = r.get(1);
        let kind: String = r.get(2);
        let endpoint: String = r.get(3);
        let remote_dir: String = r.get(4);
        let username: String = r.get(5);
        let secret: String = r.get(6);
        let outcome = if kind == "webdav" {
            push_single_webdav(&endpoint, &remote_dir, &username, &secret, file_name, abs_path).await
        } else {
            let rd = remote_dir.clone();
            let fnm = file_name.to_string();
            let ap = abs_path.to_path_buf();
            tokio::task::spawn_blocking(move || push_single_local_dir(&rd, &fnm, &ap))
                .await
                .unwrap_or_else(|e| Err(format!("任务失败：{e}")))
        };
        let (ok, msg, st) = match outcome {
            Ok(m) => (true, m, "成功"),
            Err(m) => (false, m, "失败"),
        };
        let short_msg: String = msg.chars().take(380).collect();
        let _ = conn
            .execute_c(
                "UPDATE lab_backup_target SET last_status = $1, last_message = $2, last_pushed_at = now(), updated_at = now() WHERE id = $3",
                &[&st, &short_msg, &tid],
            )
            .await;
        results.push(json!({ "targetId": tid, "name": tname, "kind": kind, "ok": ok, "status": st, "message": short_msg }));
    }
    let val = Value::Array(results);
    let _ = conn
        .execute_c("UPDATE lab_backup_record SET push_results = $1 WHERE id = $2", &[&val, &rec_id])
        .await;
    val
}

static LAST_AUTO_FAIL: OnceLock<std::sync::Mutex<Option<DateTime<Utc>>>> = OnceLock::new();

pub async fn run_auto_backup_tick(state: &AppState) -> Result<(), AppError> {
    let last_fail = LAST_AUTO_FAIL
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
        .ok()
        .and_then(|g| *g);
    if let Some(t) = last_fail {
        if (Utc::now() - t).num_seconds() < 600 {
            return Ok(());
        }
    }
    let conn = state.db.get().await?;
    let cfg = load_backup_config(&conn).await?;
    if !cfg.auto_enabled {
        return Ok(());
    }
    let now = Utc::now();
    let full_due = match cfg.last_full_at {
        None => true,
        Some(t) => (now - t).num_minutes() >= (cfg.full_interval_hours.max(1) as i64) * 60,
    };
    if full_due {
        drop(conn);
        if let Err(e) = execute_backup(state, "full", "auto", "系统定时任务", "按配置周期自动全量备份").await {
            if let Ok(mut g) = LAST_AUTO_FAIL.get_or_init(|| std::sync::Mutex::new(None)).lock() {
                *g = Some(Utc::now());
            }
            return Err(e);
        }
        return Ok(());
    }
    if cfg.incr_interval_hours > 0 {
        let last_ref = match (cfg.last_incr_at, cfg.last_full_at) {
            (Some(i), Some(f)) => Some(i.max(f)),
            (Some(i), None) => Some(i),
            (None, Some(f)) => Some(f),
            _ => None,
        };
        let incr_due = match last_ref {
            None => true,
            Some(t) => (now - t).num_minutes() >= (cfg.incr_interval_hours as i64) * 60,
        };
        if incr_due {
            drop(conn);
            if let Err(e) = execute_backup(state, "incremental", "auto", "系统定时任务", "按配置周期自动增量备份").await {
                if let Ok(mut g) = LAST_AUTO_FAIL.get_or_init(|| std::sync::Mutex::new(None)).lock() {
                    *g = Some(Utc::now());
                }
                return Err(e);
            }
        }
    }
    Ok(())
}

// ============================================================================
// HTTP Handlers
// ============================================================================

pub async fn get_backup_status(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["backup:read", "backup:export"])?;
    let conn = state.db.get().await?;
    let cfg = load_backup_config(&conn).await?;
    let active_img_rows: i64 = conn.query_one_c("SELECT count(*) FROM lab_material_image WHERE active = true", &[]).await?.get(0);
    drop(conn);
    let upload_dir = state.config.upload_dir.clone();
    let backup_dir = state.config.backup_dir.clone();
    let pg_bin_dir = state.config.pg_bin_dir.clone();
    let (img_files, img_bytes, bk_files, bk_bytes, disk, pg_dump_ok, pg_restore_ok) =
        tokio::task::spawn_blocking(move || {
            let (if_, ib) = dir_stats(&images_root(&upload_dir));
            let (bf, bb) = dir_stats(&backup_dir);
            let d = host_disk_free_bytes(&backup_dir);
            let pd = find_pg_tool(&pg_bin_dir, "pg_dump").is_some();
            let pr = find_pg_tool(&pg_bin_dir, "pg_restore").is_some();
            (if_, ib, bf, bb, d, pd, pr)
        })
        .await
        .map_err(AppError::internal)?;

    Ok(ajax_ok(json!({
        "uploadDir": state.config.upload_dir.to_string_lossy(),
        "backupDir": state.config.backup_dir.to_string_lossy(),
        "imageFilesOnDisk": img_files,
        "imageBytesOnDisk": img_bytes,
        "activeImageRecords": active_img_rows,
        "backupFilesOnDisk": bk_files,
        "backupBytesOnDisk": bk_bytes,
        "diskFreeBytes": disk.map(|x| x.0),
        "diskTotalBytes": disk.map(|x| x.1),
        "maxImageUploadMb": MAX_IMAGE_BYTES / (1024 * 1024),
        "maxRequestBodyMb": 512,
        "pgDumpReady": pg_dump_ok,
        "pgRestoreReady": pg_restore_ok,
        "config": config_to_json(&cfg),
    })))
}

pub async fn update_backup_config(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let _guard = backup_mutex().lock().await;
    let auto_enabled = body.get("autoEnabled").and_then(|v| v.as_bool()).unwrap_or(false);
    let full_h = body.get("fullIntervalHours").and_then(|v| v.as_i64()).unwrap_or(168).clamp(1, 8760) as i32;
    let incr_h = body.get("incrIntervalHours").and_then(|v| v.as_i64()).unwrap_or(24).clamp(0, 8760) as i32;
    let keep_full = body.get("keepFullCount").and_then(|v| v.as_i64()).unwrap_or(4).clamp(1, 200) as i32;
    let keep_incr = body.get("keepIncrCount").and_then(|v| v.as_i64()).unwrap_or(14).clamp(0, 500) as i32;
    let actor = auth.username().to_string();
    let uid = auth.user_id();
    let conn = state.db.get().await?;
    conn.execute_c(
        "INSERT INTO lab_backup_config(id, auto_enabled, full_interval_hours, incr_interval_hours, keep_full_count, keep_incr_count, updated_by, updated_at) \
         VALUES(1, $1, $2, $3, $4, $5, $6, now()) \
         ON CONFLICT (id) DO UPDATE SET \
         auto_enabled = EXCLUDED.auto_enabled, full_interval_hours = EXCLUDED.full_interval_hours, \
         incr_interval_hours = EXCLUDED.incr_interval_hours, keep_full_count = EXCLUDED.keep_full_count, \
         keep_incr_count = EXCLUDED.keep_incr_count, updated_by = EXCLUDED.updated_by, updated_at = now()",
        &[&auto_enabled, &full_h, &incr_h, &keep_full, &keep_incr, &actor],
    )
    .await?;
    let _ = prune_old_backups(&state, &conn).await;
    let _ = audit_event(
        &conn,
        "UPDATE",
        "backup_config",
        "1",
        uid,
        &actor,
        &format!(
            "更新自动备份配置（启用={}，全量每{}小时保留{}份，增量每{}小时保留{}份）",
            if auto_enabled { "是" } else { "否" },
            full_h,
            keep_full,
            incr_h,
            keep_incr
        ),
    )
    .await;
    let cfg = load_backup_config(&conn).await?;
    Ok(ajax_ok(config_to_json(&cfg)))
}

pub async fn list_backup_targets(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT id, name, kind, endpoint_url, remote_dir, username, secret, auto_upload, enabled, \
             last_status, last_message, to_char(last_pushed_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI') \
             FROM lab_backup_target ORDER BY id DESC",
            &[],
        )
        .await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let kind: String = r.get(2);
            let sec: String = r.get(6);
            json!({
                "id": r.get::<_, i64>(0),
                "name": r.get::<_, String>(1),
                "kind": kind,
                "kindLabel": if kind == "webdav" { "WebDAV 网盘" } else { "本地/同步盘目录" },
                "endpointUrl": r.get::<_, String>(3),
                "remoteDir": r.get::<_, String>(4),
                "username": r.get::<_, String>(5),
                "secretConfigured": !sec.is_empty(),
                "secretMasked": mask_secret(&sec),
                "autoUpload": r.get::<_, bool>(7),
                "enabled": r.get::<_, bool>(8),
                "lastStatus": r.get::<_, String>(9),
                "lastMessage": r.get::<_, String>(10),
                "lastPushedAt": r.get::<_, Option<String>>(11).unwrap_or_default(),
            })
        })
        .collect();
    let total = items.len();
    Ok(ajax_ok(json!({ "items": items, "total": total })))
}

pub async fn save_backup_target(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let id = body.get("id").and_then(|v| v.as_i64()).filter(|v| *v > 0);
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 80)
        .ok_or_else(|| AppError::bad("请填写备份目标名称"))?
        .to_string();
    let kind = match body.get("kind").and_then(|v| v.as_str()).unwrap_or("webdav").trim() {
        "webdav" | "WebDAV 网盘" => "webdav",
        "local_dir" | "本地/同步盘目录" => "local_dir",
        _ => return Err(AppError::bad("备份目标类型须为 webdav 或 local_dir")),
    };
    let endpoint_url = if kind == "webdav" {
        validate_http_url(body.get("endpointUrl").and_then(|v| v.as_str()).unwrap_or(""))?
    } else {
        String::new()
    };
    let remote_dir = body.get("remoteDir").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if kind == "local_dir" && !StdPath::new(&remote_dir).is_absolute() {
        return Err(AppError::bad("同步盘目录须填写绝对路径，如 D:\\LabOS备份"));
    }
    let username = body.get("username").and_then(|v| v.as_str()).unwrap_or("").trim().chars().take(120).collect::<String>();
    let secret_in = body.get("secret").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let clear_secret = body.get("clearSecret").and_then(|v| v.as_bool()).unwrap_or(false);
    let auto_upload = body.get("autoUpload").and_then(|v| v.as_bool()).unwrap_or(true);
    let enabled = body.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
    let actor = auth.user_id();
    let conn = state.db.get().await?;

    let saved_id = if let Some(tid) = id {
        let cur_secret: String = conn
            .query_opt_c("SELECT secret FROM lab_backup_target WHERE id = $1", &[&tid])
            .await?
            .ok_or_else(|| AppError::not_found("备份目标不存在"))?
            .get(0);
        let final_secret = if clear_secret { String::new() } else if !secret_in.is_empty() { secret_in } else { cur_secret };
        conn.execute_c(
            "UPDATE lab_backup_target SET name=$1, kind=$2, endpoint_url=$3, remote_dir=$4, username=$5, secret=$6, \
             auto_upload=$7, enabled=$8, updated_at=now() WHERE id=$9",
            &[&name, &kind, &endpoint_url, &remote_dir, &username, &final_secret, &auto_upload, &enabled, &tid],
        )
        .await
        .map_err(|e| if is_unique_violation(&e) { AppError::conflict("同名备份目标已存在") } else { AppError::from(e) })?;
        tid
    } else {
        conn.query_one_c(
            "INSERT INTO lab_backup_target(name, kind, endpoint_url, remote_dir, username, secret, auto_upload, enabled, created_by) \
             VALUES($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
            &[&name, &kind, &endpoint_url, &remote_dir, &username, &secret_in, &auto_upload, &enabled, &actor],
        )
        .await
        .map_err(|e| if is_unique_violation(&e) { AppError::conflict("同名备份目标已存在") } else { AppError::from(e) })?
        .get(0)
    };
    Ok(ajax_ok(json!({ "ok": true, "id": saved_id })))
}

pub async fn delete_backup_target(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let id = require_positive_id(&id_raw, "备份目标")?;
    let conn = state.db.get().await?;
    conn.execute_c("DELETE FROM lab_backup_target WHERE id = $1", &[&id]).await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

pub async fn test_backup_target(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let id = require_positive_id(&id_raw, "备份目标")?;
    let conn = state.db.get().await?;
    let r = conn
        .query_opt_c(
            "SELECT kind, endpoint_url, remote_dir, username, secret FROM lab_backup_target WHERE id = $1",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("备份目标不存在"))?;
    let kind: String = r.get(0);
    let endpoint: String = r.get(1);
    let remote_dir: String = r.get(2);
    let username: String = r.get(3);
    let secret: String = r.get(4);

    let (ok, msg) = if kind == "webdav" {
        let base = endpoint.trim().trim_end_matches('/');
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(AppError::internal)?;
        let mut req = client.request(reqwest::Method::from_bytes(b"PROPFIND").unwrap(), base).header("Depth", "0");
        if !username.is_empty() || !secret.is_empty() {
            req = req.header("Authorization", format!("Basic {}", STANDARD.encode(format!("{username}:{secret}"))));
        }
        match req.send().await {
            Ok(resp) => {
                let c = resp.status().as_u16();
                if (200..300).contains(&c) || c == 207 {
                    (true, format!("WebDAV 连通正常（HTTP {c}）"))
                } else {
                    (false, format!("WebDAV 返回 HTTP {c}，请核对地址或账号密码"))
                }
            }
            Err(e) => (false, format!("连接 WebDAV 失败：{e}")),
        }
    } else {
        let p = PathBuf::from(remote_dir.trim());
        if !p.is_absolute() {
            (false, "同步目录须为绝对路径".into())
        } else {
            let test_file = p.join(".labos_write_probe");
            match std::fs::create_dir_all(&p).and_then(|_| std::fs::write(&test_file, b"ok")).and_then(|_| std::fs::remove_file(&test_file)) {
                Ok(_) => (true, "本地/同步目录可读写".into()),
                Err(e) => (false, format!("目录不可写：{e}")),
            }
        }
    };
    let st = if ok { "连通正常" } else { "连接失败" };
    let _ = conn
        .execute_c("UPDATE lab_backup_target SET last_status=$1, last_message=$2, updated_at=now() WHERE id=$3", &[&st, &msg, &id])
        .await;
    Ok(ajax_ok(json!({ "ok": ok, "message": msg })))
}

pub async fn list_backups(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["backup:read", "backup:export"])?;
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT id, backup_mode, trigger_kind, base_backup_id, file_name, file_size_bytes, btrim(sha256), \
             db_dump_bytes, image_count, deleted_image_count, push_results, status, note, created_by, \
             to_char(created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS') \
             FROM lab_backup_record WHERE status <> 'deleted' ORDER BY id DESC LIMIT 100",
            &[],
        )
        .await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let mode: String = r.get(1);
            let trig: String = r.get(2);
            let st: String = r.get(11);
            json!({
                "id": r.get::<_, i64>(0),
                "backupMode": mode,
                "backupModeLabel": mode_label(&mode),
                "triggerKind": trig,
                "triggerKindLabel": trigger_label(&trig),
                "baseBackupId": r.get::<_, Option<i64>>(3),
                "fileName": r.get::<_, String>(4),
                "fileSizeBytes": r.get::<_, i64>(5),
                "sha256": r.get::<_, String>(6),
                "dbDumpBytes": r.get::<_, i64>(7),
                "imageCount": r.get::<_, i32>(8),
                "deletedImageCount": r.get::<_, i32>(9),
                "pushResults": r.get::<_, Value>(10),
                "status": st,
                "statusLabel": status_label(&st),
                "note": r.get::<_, String>(12),
                "createdBy": r.get::<_, String>(13),
                "createdAt": r.get::<_, String>(14),
            })
        })
        .collect();
    let total = items.len();
    Ok(ajax_ok(json!({ "items": items, "total": total })))
}

pub async fn run_backup_handler(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let mode = match body.get("mode").and_then(|v| v.as_str()).unwrap_or("full").trim() {
        "incremental" | "incr" | "增量" => "incremental",
        _ => "full",
    };
    let note = body.get("note").and_then(|v| v.as_str()).unwrap_or("").trim();
    let res = execute_backup(&state, mode, "manual", auth.username(), note).await?;
    Ok(ajax_ok(res))
}

pub async fn download_backup_by_id(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    auth.require_admin()?;
    let id = require_positive_id(&id_raw, "备份编号")?;
    let conn = state.db.get().await?;
    let r = conn
        .query_opt_c("SELECT file_name, file_rel_path FROM lab_backup_record WHERE id = $1 AND status = 'ok'", &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("备份记录不存在"))?;
    let file_name: String = r.get(0);
    let rel: String = r.get(1);
    drop(conn);
    let abs = safe_rel_join(&state.config.backup_dir, &rel)?;
    let bytes = tokio::fs::read(&abs).await.map_err(|_| AppError::not_found("备份文件不存在"))?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("application/zip")),
            (header::CONTENT_DISPOSITION, HeaderValue::from_str(&format!("attachment; filename=\"{file_name}\"")).unwrap_or(HeaderValue::from_static("attachment"))),
        ],
        bytes,
    ))
}

pub async fn push_backup_by_id(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    body_raw: axum::body::Bytes,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let id = require_positive_id(&id_raw, "备份编号")?;
    let only_target = if body_raw.is_empty() {
        None
    } else {
        serde_json::from_slice::<Value>(&body_raw)
            .ok()
            .and_then(|j| j.get("targetId").and_then(|v| v.as_i64()))
            .filter(|v| *v > 0)
    };
    let conn = state.db.get().await?;
    let r = conn
        .query_opt_c("SELECT file_name, file_rel_path FROM lab_backup_record WHERE id = $1 AND status = 'ok'", &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("备份记录不存在"))?;
    let file_name: String = r.get(0);
    let rel: String = r.get(1);
    let abs = safe_rel_join(&state.config.backup_dir, &rel)?;
    let res = push_to_targets(&state, &conn, id, &file_name, &abs, only_target, false).await;
    Ok(ajax_ok(json!({ "ok": true, "results": res })))
}

pub async fn delete_backup_by_id(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let id = require_positive_id(&id_raw, "备份编号")?;
    let conn = state.db.get().await?;
    let deps: i64 = conn
        .query_one_c("SELECT count(*) FROM lab_backup_record WHERE base_backup_id = $1 AND status = 'ok'", &[&id])
        .await?
        .get(0);
    if deps > 0 {
        return Err(AppError::bad("仍有增量备份依赖该全量基线，请先删除对应增量备份"));
    }
    let row = conn
        .query_opt_c("UPDATE lab_backup_record SET status = 'deleted' WHERE id = $1 AND status = 'ok' RETURNING file_rel_path", &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("备份记录不存在"))?;
    let rel: String = row.get(0);
    if let Ok(abs) = safe_rel_join(&state.config.backup_dir, &rel) {
        let _ = std::fs::remove_file(abs);
    }
    Ok(ajax_ok(json!({ "ok": true })))
}

/// Legacy GET /api/lab/materials/backup — creates a real full ZIP backup and returns metadata + file download
pub async fn export_backup_legacy(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let res = execute_backup(&state, "full", "manual", auth.username(), "手动下载全量备份").await?;
    Ok(ajax_ok(res))
}

const MAX_BACKUP_ZIP_BYTES: usize = 512 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 20_000;
const MAX_ZIP_UNCOMPRESSED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

fn inspect_backup_zip(bytes: &[u8]) -> Result<Value, AppError> {
    if bytes.len() > MAX_BACKUP_ZIP_BYTES {
        return Err(AppError::bad("备份压缩包超过 512 MiB 上限"));
    }
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| AppError::bad("无法识别备份压缩包（须为 .zip）"))?;
    if zip.len() > MAX_ZIP_ENTRIES {
        return Err(AppError::bad("备份包内文件数量异常过多"));
    }
    let mut manifest_raw = String::new();
    zip.by_name("manifest.json")
        .map_err(|_| AppError::bad("备份包缺少 manifest.json 清单"))?
        .take(2 * 1024 * 1024)
        .read_to_string(&mut manifest_raw)
        .map_err(AppError::internal)?;
    let manifest: Value = serde_json::from_str(&manifest_raw).map_err(|_| AppError::bad("manifest.json 格式无效"))?;
    let has_dump = zip.by_name("db.dump").is_ok();
    if !has_dump {
        return Err(AppError::bad("备份包缺少 db.dump 数据库导出文件"));
    }
    let mut total_uncompressed = 0u64;
    for i in 0..zip.len() {
        if let Ok(entry) = zip.by_index(i) {
            total_uncompressed = total_uncompressed.saturating_add(entry.size());
            if total_uncompressed > MAX_ZIP_UNCOMPRESSED_BYTES {
                return Err(AppError::bad("备份包解压后体积超过 2 GiB 安全上限"));
            }
        }
    }
    Ok(manifest)
}

pub async fn preflight_backup_file(
    State(state): State<AppState>,
    auth: AuthUser,
    mut multipart: Multipart,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let mut bytes = None;
    while let Some(field) = multipart.next_field().await.map_err(|_| AppError::bad("读取上传失败"))? {
        if field.name() == Some("file") {
            let b = field.bytes().await.map_err(|_| AppError::bad("读取备份包内容失败"))?;
            if b.len() > MAX_BACKUP_ZIP_BYTES {
                return Err(AppError::bad("备份压缩包超过 512 MiB 上限"));
            }
            bytes = Some(b.to_vec());
            break;
        }
    }
    let raw = bytes.ok_or_else(|| AppError::bad("请上传备份 .zip 文件"))?;
    let manifest = tokio::task::spawn_blocking(move || inspect_backup_zip(&raw))
        .await
        .map_err(AppError::internal)??;
    let pg_restore_ok = find_pg_tool(&state.config.pg_bin_dir, "pg_restore").is_some();
    let is_incr = manifest.get("mode").and_then(|v| v.as_str()) == Some("incremental");
    let mut warnings = Vec::new();
    if !pg_restore_ok {
        warnings.push("未检测到 pg_restore 工具，执行恢复前请配置 LABOS_PG_BIN");
    }
    if is_incr {
        warnings.push("该文件为增量/差量备份包，不包含基线全量照片；请上传全量备份包或在历史列表中直接恢复");
    }
    Ok(ajax_ok(json!({
        "ok": true,
        "compatible": !is_incr,
        "manifest": manifest,
        "pgRestoreReady": pg_restore_ok,
        "warnings": warnings,
    })))
}

fn extract_zip_into(zip_abs: &StdPath, img_root: &StdPath, dump_out: &StdPath, extract_dump: bool) -> Result<Value, AppError> {
    let file = std::fs::File::open(zip_abs).map_err(AppError::internal)?;
    let mut zip = ZipArchive::new(file).map_err(|_| AppError::bad("备份包无法解压"))?;
    if zip.len() > MAX_ZIP_ENTRIES {
        return Err(AppError::bad("备份包内文件数量异常过多"));
    }
    let mut manifest_raw = String::new();
    zip.by_name("manifest.json")
        .map_err(|_| AppError::bad("备份包缺少清单"))?
        .take(2 * 1024 * 1024)
        .read_to_string(&mut manifest_raw)
        .map_err(AppError::internal)?;
    let manifest: Value = serde_json::from_str(&manifest_raw).map_err(|_| AppError::bad("清单格式无效"))?;
    let mut total_written = 0u64;
    if extract_dump {
        let d = zip.by_name("db.dump").map_err(|_| AppError::bad("缺少 db.dump"))?;
        let mut out = std::fs::File::create(dump_out).map_err(AppError::internal)?;
        let n = std::io::copy(&mut d.take(MAX_ZIP_UNCOMPRESSED_BYTES), &mut out).map_err(AppError::internal)?;
        total_written = total_written.saturating_add(n);
    }
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(AppError::internal)?;
        let name = entry.name().to_string();
        if let Some(rel) = name.strip_prefix("material-images/") {
            if rel.is_empty() || entry.is_dir() {
                continue;
            }
            let dest = safe_rel_join(img_root, rel)?;
            if let Some(p) = dest.parent() {
                std::fs::create_dir_all(p).map_err(AppError::internal)?;
            }
            let mut out = std::fs::File::create(&dest).map_err(AppError::internal)?;
            let n = std::io::copy(&mut entry.take(20 * 1024 * 1024), &mut out).map_err(AppError::internal)?;
            total_written = total_written.saturating_add(n);
            if total_written > MAX_ZIP_UNCOMPRESSED_BYTES {
                return Err(AppError::bad("备份包解压后体积超过安全上限"));
            }
        }
    }
    if let Some(dels) = manifest.get("deletedImages").and_then(|v| v.as_array()) {
        for d in dels {
            if let Some(rel) = d.as_str() {
                if let Ok(dest) = safe_rel_join(img_root, rel) {
                    let _ = std::fs::remove_file(dest);
                }
            }
        }
    }
    Ok(manifest)
}

fn sync_staged_images(stage_root: &StdPath, live_root: &StdPath, deleted: &[String]) -> Result<(), AppError> {
    if stage_root.exists() {
        std::fs::create_dir_all(live_root).map_err(AppError::internal)?;
        let mut stack = vec![stage_root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).map_err(AppError::internal)? {
                let entry = entry.map_err(AppError::internal)?;
                let p = entry.path();
                if entry.metadata().map_err(AppError::internal)?.is_dir() {
                    stack.push(p);
                } else {
                    let rel = p.strip_prefix(stage_root).map_err(AppError::internal)?.to_string_lossy().replace('\\', "/");
                    let dest = safe_rel_join(live_root, &rel)?;
                    if let Some(parent) = dest.parent() {
                        std::fs::create_dir_all(parent).map_err(AppError::internal)?;
                    }
                    std::fs::copy(&p, &dest).map_err(AppError::internal)?;
                }
            }
        }
    }
    for rel in deleted {
        if let Ok(dest) = safe_rel_join(live_root, rel) {
            let _ = std::fs::remove_file(dest);
        }
    }
    Ok(())
}

pub async fn restore_from_record(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let id = require_positive_id(&id_raw, "备份编号")?;
    let _guard = backup_mutex().lock().await;
    let conn = state.db.get().await?;
    let target = conn
        .query_opt_c(
            "SELECT id, backup_mode, base_backup_id, file_rel_path FROM lab_backup_record WHERE id = $1 AND status = 'ok'",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("备份记录不存在"))?;
    let mode: String = target.get(1);
    let base_id: Option<i64> = target.get(2);
    let rel: String = target.get(3);

    // Differential chain: [base_full, target] (independent of any pruned intermediate incrementals)
    let mut chain = Vec::new();
    if mode == "incremental" {
        if let Some(bid) = base_id {
            let base_row = conn
                .query_opt_c(
                    "SELECT file_rel_path FROM lab_backup_record WHERE id = $1 AND status = 'ok' AND backup_mode = 'full'",
                    &[&bid],
                )
                .await?
                .ok_or_else(|| AppError::bad("该增量备份所依赖的全量基线已不存在"))?;
            chain.push(safe_rel_join(&state.config.backup_dir, &base_row.get::<_, String>(0))?);
        }
    }
    chain.push(safe_rel_join(&state.config.backup_dir, &rel)?);
    drop(conn);

    let state_c = state.clone();
    let img_root = images_root(&state.config.upload_dir);
    let tag = uuid::Uuid::new_v4().simple().to_string();
    let stage_dir = state.config.backup_dir.join(format!(".restore-stage-{tag}"));
    let dump_tmp = state.config.backup_dir.join(format!(".restore-{tag}.dump"));
    tokio::task::spawn_blocking(move || -> Result<(), AppError> {
        let _ = std::fs::create_dir_all(&stage_dir);
        let last_idx = chain.len() - 1;
        let mut deleted_all: Vec<String> = Vec::new();
        let res = (|| -> Result<(), AppError> {
            for (idx, zp) in chain.iter().enumerate() {
                let m = extract_zip_into(zp, &stage_dir, &dump_tmp, idx == last_idx)?;
                if let Some(dels) = m.get("deletedImages").and_then(|v| v.as_array()) {
                    for d in dels {
                        if let Some(s) = d.as_str() {
                            deleted_all.push(s.to_string());
                        }
                    }
                }
            }
            // Restore DB atomically FIRST before touching live image directory!
            run_pg_restore(&state_c, &dump_tmp)?;
            sync_staged_images(&stage_dir, &img_root, &deleted_all)?;
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&stage_dir);
        let _ = std::fs::remove_file(&dump_tmp);
        res
    })
    .await
    .map_err(AppError::internal)??;

    let _ = state.db.rebuild(&state.config);
    state.cache.revoke_all_sessions();
    state.read_cache.invalidate_all_after_restore();
    Ok(ajax_ok(json!({ "ok": true, "restored": true, "mode": mode })))
}

pub async fn restore_from_uploaded_zip(
    State(state): State<AppState>,
    auth: AuthUser,
    mut multipart: Multipart,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let _guard = backup_mutex().lock().await;
    let mut bytes = None;
    while let Some(field) = multipart.next_field().await.map_err(|_| AppError::bad("读取上传失败"))? {
        if field.name() == Some("file") {
            let b = field.bytes().await.map_err(|_| AppError::bad("读取备份包失败"))?;
            if b.len() > MAX_BACKUP_ZIP_BYTES {
                return Err(AppError::bad("备份压缩包超过 512 MiB 上限"));
            }
            bytes = Some(b.to_vec());
            break;
        }
    }
    let raw = bytes.ok_or_else(|| AppError::bad("请上传备份 .zip 文件"))?;
    let backup_dir = state.config.backup_dir.clone();
    std::fs::create_dir_all(&backup_dir).map_err(AppError::internal)?;
    let tag = uuid::Uuid::new_v4().simple().to_string();
    let zip_tmp = backup_dir.join(format!(".up-restore-{tag}.zip"));
    let dump_tmp = backup_dir.join(format!(".up-restore-{tag}.dump"));
    let stage_dir = backup_dir.join(format!(".up-stage-{tag}"));
    let img_root = images_root(&state.config.upload_dir);
    let state_c = state.clone();
    tokio::task::spawn_blocking(move || -> Result<Value, AppError> {
        let manifest = inspect_backup_zip(&raw)?;
        if manifest.get("mode").and_then(|v| v.as_str()) == Some("incremental") {
            return Err(AppError::bad("禁止单独上传增量备份包恢复（缺少基线全量照片），请上传全量备份包"));
        }
        std::fs::write(&zip_tmp, &raw).map_err(AppError::internal)?;
        let _ = std::fs::create_dir_all(&stage_dir);
        let res = (|| -> Result<Value, AppError> {
            let m = extract_zip_into(&zip_tmp, &stage_dir, &dump_tmp, true)?;
            run_pg_restore(&state_c, &dump_tmp)?;
            let dels: Vec<String> = m
                .get("deletedImages")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            sync_staged_images(&stage_dir, &img_root, &dels)?;
            Ok(m)
        })();
        let _ = std::fs::remove_dir_all(&stage_dir);
        let _ = std::fs::remove_file(&zip_tmp);
        let _ = std::fs::remove_file(&dump_tmp);
        res
    })
    .await
    .map_err(AppError::internal)??;
    let _ = state.db.rebuild(&state.config);
    state.cache.revoke_all_sessions();
    state.read_cache.invalidate_all_after_restore();
    Ok(ajax_ok(json!({ "ok": true, "restored": true, "mode": "uploaded_zip" })))
}
