use crate::auth::AuthUser;
use crate::db::PgCached;
use crate::error::{ajax_ok, AppError};
use crate::handlers::materials::{extract_if_none_match, require_positive_id};
use crate::state::AppState;
use axum::{
    extract::{Multipart, Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use image::{codecs::jpeg::JpegEncoder, DynamicImage, GenericImageView, ImageFormat, Rgb, RgbImage};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path as StdPath, PathBuf};

pub const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
const PREVIEW_MAX_EDGE: u32 = 1280;
const THUMB_MAX_EDGE: u32 = 320;
const MAX_IMAGES_PER_SCOPE: i64 = 30;

pub fn images_root(upload_dir: &StdPath) -> PathBuf {
    upload_dir.join("material-images")
}

pub fn norm_key(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_lowercase()
}

pub fn safe_rel_join(root: &StdPath, rel: &str) -> Result<PathBuf, AppError> {
    let trimmed = rel.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(AppError::bad("文件路径无效"));
    }
    let rel_path = StdPath::new(trimmed);
    if rel_path.is_absolute() {
        return Err(AppError::bad("不允许使用绝对路径"));
    }
    let mut out = root.to_path_buf();
    for comp in rel_path.components() {
        match comp {
            Component::Normal(s) => out.push(s),
            _ => return Err(AppError::bad("文件路径包含非法片段")),
        }
    }
    Ok(out)
}

fn match_label(level: &str) -> &'static str {
    match level {
        "exact" => "本款实拍",
        "spec" => "同规格通用",
        "family" => "同类参考图",
        _ => "通用照片",
    }
}

fn flatten_to_rgb(img: &DynamicImage) -> RgbImage {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut rgb = RgbImage::new(w, h);
    for (x, y, px) in rgba.enumerate_pixels() {
        let a = px[3] as f32 / 255.0;
        let inv = 1.0 - a;
        let r = (px[0] as f32 * a + 255.0 * inv).round().clamp(0.0, 255.0) as u8;
        let g = (px[1] as f32 * a + 255.0 * inv).round().clamp(0.0, 255.0) as u8;
        let b = (px[2] as f32 * a + 255.0 * inv).round().clamp(0.0, 255.0) as u8;
        rgb.put_pixel(x, y, Rgb([r, g, b]));
    }
    rgb
}

fn encode_jpeg_resized(img: &DynamicImage, max_edge: u32, quality: u8) -> Result<(Vec<u8>, u32, u32), AppError> {
    let (w, h) = img.dimensions();
    let resized = if w.max(h) > max_edge {
        img.thumbnail(max_edge, max_edge)
    } else {
        img.clone()
    };
    let (rw, rh) = resized.dimensions();
    let rgb = flatten_to_rgb(&resized);
    let mut buf = Vec::new();
    let mut enc = JpegEncoder::new_with_quality(&mut buf, quality);
    enc.encode(rgb.as_raw(), rw, rh, image::ExtendedColorType::Rgb8)
        .map_err(AppError::internal)?;
    Ok((buf, rw, rh))
}

fn read_jpeg_exif_orientation(raw: &[u8]) -> u16 {
    if raw.len() < 4 || raw[0] != 0xFF || raw[1] != 0xD8 {
        return 1;
    }
    let mut pos = 2usize;
    while pos + 4 <= raw.len() {
        if raw[pos] != 0xFF {
            break;
        }
        let marker = raw[pos + 1];
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        let seg_len = u16::from_be_bytes([raw[pos + 2], raw[pos + 3]]) as usize;
        if seg_len < 2 || pos + 2 + seg_len > raw.len() {
            break;
        }
        if marker == 0xE1 && seg_len >= 16 && &raw[pos + 4..pos + 10] == b"Exif\0\0" {
            let tiff = &raw[pos + 10..pos + 2 + seg_len];
            if tiff.len() < 8 {
                return 1;
            }
            let le = match &tiff[0..2] {
                b"II" => true,
                b"MM" => false,
                _ => return 1,
            };
            let rd16 = |off: usize| -> Option<u16> {
                let s = tiff.get(off..off + 2)?;
                Some(if le {
                    u16::from_le_bytes([s[0], s[1]])
                } else {
                    u16::from_be_bytes([s[0], s[1]])
                })
            };
            let rd32 = |off: usize| -> Option<u32> {
                let s = tiff.get(off..off + 4)?;
                Some(if le {
                    u32::from_le_bytes([s[0], s[1], s[2], s[3]])
                } else {
                    u32::from_be_bytes([s[0], s[1], s[2], s[3]])
                })
            };
            if rd16(2) != Some(0x002A) {
                return 1;
            }
            let Some(ifd0) = rd32(4).map(|v| v as usize) else {
                return 1;
            };
            let Some(count) = rd16(ifd0) else {
                return 1;
            };
            for i in 0..count as usize {
                let entry = ifd0 + 2 + i * 12;
                if rd16(entry) == Some(0x0112) && rd16(entry + 2) == Some(3) {
                    if let Some(val) = rd16(entry + 8) {
                        if (1..=8).contains(&val) {
                            return val;
                        }
                    }
                    return 1;
                }
            }
            return 1;
        }
        pos += 2 + seg_len;
    }
    1
}

fn apply_exif_orientation(img: DynamicImage, orientation: u16) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

pub fn process_uploaded_image(raw: &[u8]) -> Result<(Vec<u8>, Vec<u8>, u32, u32, String), AppError> {
    if raw.is_empty() || raw.len() > MAX_IMAGE_BYTES {
        return Err(AppError::bad("照片大小须在 1 字节至 20 MB 之间"));
    }
    let fmt = image::guess_format(raw).map_err(|_| AppError::bad("仅支持 JPEG、PNG 或 WebP 格式照片"))?;
    if !matches!(fmt, ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP) {
        return Err(AppError::bad("仅支持 JPEG、PNG 或 WebP 格式照片"));
    }
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(raw), fmt);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut decoded = reader
        .decode()
        .map_err(|_| AppError::bad("图片文件已损坏、尺寸超限或无法解析"))?;
    if fmt == ImageFormat::Jpeg {
        let orient = read_jpeg_exif_orientation(raw);
        if orient != 1 {
            decoded = apply_exif_orientation(decoded, orient);
        }
    }
    let (preview_bytes, pw, ph) = encode_jpeg_resized(&decoded, PREVIEW_MAX_EDGE, 84)?;
    let (thumb_bytes, _, _) = encode_jpeg_resized(&decoded, THUMB_MAX_EDGE, 78)?;
    let sha = format!("{:x}", Sha256::digest(&preview_bytes));
    Ok((preview_bytes, thumb_bytes, pw, ph, sha))
}

fn write_image_files(upload_dir: &StdPath, sha: &str, preview: &[u8], thumb: &[u8]) -> Result<(String, String), AppError> {
    let prefix = &sha[..2.min(sha.len())];
    let file_rel = format!("full/{prefix}/{sha}.jpg");
    let thumb_rel = format!("thumb/{prefix}/{sha}.jpg");
    let root = images_root(upload_dir);
    let full_abs = safe_rel_join(&root, &file_rel)?;
    let thumb_abs = safe_rel_join(&root, &thumb_rel)?;
    if let Some(p) = full_abs.parent() {
        std::fs::create_dir_all(p).map_err(AppError::internal)?;
    }
    if let Some(p) = thumb_abs.parent() {
        std::fs::create_dir_all(p).map_err(AppError::internal)?;
    }
    let tag = uuid::Uuid::new_v4().simple().to_string();
    if !full_abs.exists() {
        let tmp = full_abs.with_extension(format!("jpg.tmp.{tag}"));
        std::fs::write(&tmp, preview).map_err(AppError::internal)?;
        std::fs::rename(&tmp, &full_abs).map_err(AppError::internal)?;
    }
    if !thumb_abs.exists() {
        let tmp = thumb_abs.with_extension(format!("jpg.tmp.{tag}"));
        std::fs::write(&tmp, thumb).map_err(AppError::internal)?;
        std::fs::rename(&tmp, &thumb_abs).map_err(AppError::internal)?;
    }
    Ok((file_rel, thumb_rel))
}

async fn resolve_material_context<C: PgCached + Sync>(
    conn: &C,
    catalog_id: Option<i64>,
    name_in: &str,
    spec_in: &str,
    type_in: &str,
) -> Result<(String, String, String, Option<i64>), AppError> {
    let mut name = name_in.trim().to_string();
    let mut spec = spec_in.trim().to_string();
    let mut mtype = type_in.trim().to_string();
    let mut family_id = None;
    if let Some(cid) = catalog_id.filter(|v| *v > 0) {
        if let Some(row) = conn
            .query_opt_c(
                "SELECT m.name, m.specification, COALESCE(m.material_type, ''), \
                 (SELECT fm.family_id FROM lab_material_family_member fm WHERE fm.material_id = m.id LIMIT 1) \
                 FROM lab_material m WHERE m.id = $1",
                &[&cid],
            )
            .await?
        {
            if name.is_empty() {
                name = row.get(0);
            }
            if spec.is_empty() {
                spec = row.get(1);
            }
            if mtype.is_empty() {
                mtype = row.get(2);
            }
            family_id = row.get(3);
        }
    }
    Ok((name, spec, mtype, family_id))
}

#[derive(Clone)]
struct ImgRow {
    id: i64,
    material_id: Option<i64>,
    name_norm: String,
    spec_norm: String,
    material_type: String,
    manufacturer_norm: String,
    display_name: String,
    display_spec: String,
    display_manufacturer: String,
    original_name: String,
    mime_type: String,
    sha256: String,
    size_bytes: i64,
    width: i32,
    height: i32,
    caption: String,
    is_primary: bool,
    source: String,
    created_at: String,
    match_level: &'static str,
}

fn img_row_to_json(r: &ImgRow) -> Value {
    let source_label = match r.source.as_str() {
        "camera" => "现场拍照",
        "import" => "Excel导入",
        _ => "本地上传",
    };
    json!({
        "id": r.id,
        "materialId": r.material_id,
        "name": r.display_name,
        "spec": r.display_spec,
        "materialType": r.material_type,
        "manufacturer": r.display_manufacturer,
        "originalName": r.original_name,
        "mimeType": r.mime_type,
        "sha256": r.sha256.trim(),
        "sizeBytes": r.size_bytes,
        "width": r.width,
        "height": r.height,
        "caption": r.caption,
        "isPrimary": r.is_primary,
        "source": r.source,
        "sourceLabel": source_label,
        "matchLevel": r.match_level,
        "matchLabel": match_label(r.match_level),
        "thumbUrl": format!("/api/lab/materials/images/{}/thumb", r.id),
        "previewUrl": format!("/api/lab/materials/images/{}/raw", r.id),
        "createdAt": r.created_at,
    })
}

async fn query_matched_images<C: PgCached + Sync>(
    conn: &C,
    name: &str,
    spec: &str,
    mtype: &str,
    manufacturer: &str,
    family_id: Option<i64>,
    exact_only: bool,
) -> Result<Vec<ImgRow>, AppError> {
    let nn = norm_key(name);
    let sn = norm_key(spec);
    let mn = norm_key(manufacturer);
    if nn.is_empty() && family_id.is_none() {
        return Ok(Vec::new());
    }
    let mt = mtype.trim().to_string();

    let rows = if let Some(fid) = family_id {
        conn.query_c(
            "SELECT * FROM ( \
                 SELECT DISTINCT ON (i.id) i.id, i.material_id, i.name_norm, i.spec_norm, i.material_type, i.manufacturer_norm, \
                 i.display_name, i.display_spec, i.display_manufacturer, i.original_name, i.mime_type, btrim(i.sha256), \
                 i.size_bytes, i.width, i.height, i.caption, i.is_primary, i.source, \
                 to_char(i.created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI') \
                 FROM lab_material_image i \
                 LEFT JOIN lab_material_family_member fm ON fm.material_id = i.material_id \
                 WHERE i.active = true AND (i.name_norm = $1 OR fm.family_id = $2) \
                 ORDER BY i.id DESC \
             ) t \
             ORDER BY \
                 (t.name_norm = $1 AND t.spec_norm = $3) DESC, \
                 ($4 <> '' AND t.manufacturer_norm = $4) DESC, \
                 ($4 = '' AND t.manufacturer_norm = '') DESC, \
                 t.is_primary DESC, \
                 t.id DESC \
             LIMIT 200",
            &[&nn, &fid, &sn, &mn],
        )
        .await?
    } else {
        conn.query_c(
            "SELECT i.id, i.material_id, i.name_norm, i.spec_norm, i.material_type, i.manufacturer_norm, \
             i.display_name, i.display_spec, i.display_manufacturer, i.original_name, i.mime_type, btrim(i.sha256), \
             i.size_bytes, i.width, i.height, i.caption, i.is_primary, i.source, \
             to_char(i.created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI') \
             FROM lab_material_image i \
             WHERE i.active = true AND i.name_norm = $1 \
             ORDER BY \
                 (i.spec_norm = $2) DESC, \
                 ($3 <> '' AND i.manufacturer_norm = $3) DESC, \
                 ($3 = '' AND i.manufacturer_norm = '') DESC, \
                 i.is_primary DESC, \
                 i.id DESC \
             LIMIT 200",
            &[&nn, &sn, &mn],
        )
        .await?
    };

    let mut exact = Vec::new();
    let mut spec_match = Vec::new();
    let mut family_match = Vec::new();
    let mut seen_sha = HashSet::new();

    for r in rows {
        let r_name: String = r.get(2);
        let r_spec: String = r.get(3);
        let r_type: String = r.get(4);
        let r_mfr: String = r.get(5);
        let sha: String = r.get(11);
        let type_ok = mt.is_empty() || r_type.is_empty() || r_type == mt;
        let same_name = !nn.is_empty() && r_name == nn;
        let same_spec = same_name && (r_spec == sn);

        let level = if same_spec && type_ok {
            if !mn.is_empty() && r_mfr == mn {
                Some("exact")
            } else if r_mfr.is_empty() || mn.is_empty() {
                if exact_only && !mn.is_empty() { None } else { Some("spec") }
            } else {
                // Different manufacturer of same spec — still useful fallback if exact_only is false
                if exact_only { None } else { Some("family") }
            }
        } else if !exact_only && (same_name || family_id.is_some()) && type_ok {
            Some("family")
        } else {
            None
        };

        let Some(lv) = level else { continue };
        let item = ImgRow {
            id: r.get(0),
            material_id: r.get(1),
            name_norm: r_name,
            spec_norm: r_spec,
            material_type: r_type,
            manufacturer_norm: r_mfr,
            display_name: r.get(6),
            display_spec: r.get(7),
            display_manufacturer: r.get(8),
            original_name: r.get(9),
            mime_type: r.get(10),
            sha256: sha,
            size_bytes: r.get(12),
            width: r.get(13),
            height: r.get(14),
            caption: r.get(15),
            is_primary: r.get(16),
            source: r.get(17),
            created_at: r.get(18),
            match_level: lv,
        };
        match lv {
            "exact" => exact.push(item),
            "spec" => spec_match.push(item),
            _ => family_match.push(item),
        }
    }

    let sort_fn = |a: &ImgRow, b: &ImgRow| b.is_primary.cmp(&a.is_primary).then_with(|| b.id.cmp(&a.id));
    exact.sort_by(sort_fn);
    spec_match.sort_by(|a, b| {
        if mn.is_empty() {
            b.manufacturer_norm
                .is_empty()
                .cmp(&a.manufacturer_norm.is_empty())
                .then_with(|| sort_fn(a, b))
        } else {
            sort_fn(a, b)
        }
    });
    family_match.sort_by(sort_fn);

    let mut out = Vec::new();
    for item in exact.into_iter().chain(spec_match).chain(family_match) {
        // Avoid showing duplicate identical image pixels across fallback levels
        if seen_sha.insert(item.sha256.clone()) {
            out.push(item);
        }
    }
    Ok(out)
}

pub async fn list_images(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read", "materials:stock:view"])?;
    let catalog_id = q.get("catalogId").and_then(|s| s.trim().parse::<i64>().ok()).filter(|v| *v > 0);
    let name_in = q.get("name").map(String::as_str).unwrap_or("");
    let spec_in = q.get("spec").map(String::as_str).unwrap_or("");
    let type_in = q.get("materialType").map(String::as_str).unwrap_or("");
    let mfr_in = q.get("manufacturer").map(String::as_str).unwrap_or("");
    let exact_only = q.get("exactOnly").map(|s| s == "true" || s == "1").unwrap_or(false);

    let conn = state.db.get().await?;
    let (name, spec, mtype, fam_id) = resolve_material_context(&conn, catalog_id, name_in, spec_in, type_in).await?;
    let matched = query_matched_images(&conn, &name, &spec, &mtype, mfr_in, fam_id, exact_only).await?;
    let items: Vec<Value> = matched.iter().map(img_row_to_json).collect();
    Ok(ajax_ok(json!({
        "items": items,
        "total": items.len(),
        "scope": {
            "name": name,
            "spec": spec,
            "materialType": mtype,
            "manufacturer": mfr_in.trim(),
        }
    })))
}

pub async fn batch_image_summary(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read", "materials:stock:view"])?;
    let entries = body
        .get("items")
        .and_then(|v| v.as_array())
        .ok_or_else(|| AppError::bad("缺少 items 数组"))?;
    if entries.len() > 200 {
        return Err(AppError::bad("单次最多查询 200 条明细图片"));
    }
    let conn = state.db.get().await?;
    let mut map = serde_json::Map::new();
    for entry in entries {
        let key = entry.get("key").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        if key.is_empty() {
            continue;
        }
        let cid = entry.get("catalogId").and_then(|v| v.as_i64()).filter(|v| *v > 0);
        let name_in = entry.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let spec_in = entry.get("spec").and_then(|v| v.as_str()).unwrap_or("");
        let type_in = entry.get("materialType").and_then(|v| v.as_str()).unwrap_or("");
        let mfr_in = entry.get("manufacturer").and_then(|v| v.as_str()).unwrap_or("");
        let (name, spec, mtype, fam_id) = resolve_material_context(&conn, cid, name_in, spec_in, type_in).await?;
        let matched = query_matched_images(&conn, &name, &spec, &mtype, mfr_in, fam_id, false).await?;
        if let Some(first) = matched.first() {
            map.insert(
                key,
                json!({
                    "id": first.id,
                    "count": matched.len(),
                    "matchLevel": first.match_level,
                    "matchLabel": match_label(first.match_level),
                    "thumbUrl": format!("/api/lab/materials/images/{}/thumb", first.id),
                    "previewUrl": format!("/api/lab/materials/images/{}/raw", first.id),
                    "caption": first.caption,
                    "manufacturer": first.display_manufacturer,
                }),
            );
        }
    }
    Ok(ajax_ok(json!({ "summaries": map })))
}

pub async fn upload_image(
    State(state): State<AppState>,
    auth: AuthUser,
    mut multipart: Multipart,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog"])?;
    let mut file_bytes: Option<Vec<u8>> = None;
    let mut orig_name = String::new();
    let mut catalog_id: Option<i64> = None;
    let mut name_in = String::new();
    let mut spec_in = String::new();
    let mut type_in = String::new();
    let mut mfr_in = String::new();
    let mut caption = String::new();
    let mut is_primary = false;
    let mut source = "upload".to_string();

    while let Some(field) = multipart.next_field().await.map_err(|_| AppError::bad("读取上传内容失败"))? {
        let field_name = field.name().unwrap_or("").to_string();
        if field_name == "file" {
            orig_name = field.file_name().unwrap_or("photo.jpg").chars().take(180).collect();
            let bytes = field.bytes().await.map_err(|_| AppError::bad("读取照片数据失败"))?;
            if bytes.len() > MAX_IMAGE_BYTES {
                return Err(AppError::bad("单张照片不能超过 20 MB"));
            }
            file_bytes = Some(bytes.to_vec());
        } else {
            let txt = field.text().await.unwrap_or_default();
            match field_name.as_str() {
                "catalogId" => catalog_id = txt.trim().parse::<i64>().ok().filter(|v| *v > 0),
                "name" => name_in = txt,
                "spec" => spec_in = txt,
                "materialType" => type_in = txt,
                "manufacturer" => mfr_in = txt,
                "caption" => caption = txt.trim().chars().take(200).collect(),
                "isPrimary" => is_primary = matches!(txt.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"),
                "source" => {
                    if matches!(txt.trim(), "upload" | "camera" | "import") {
                        source = txt.trim().to_string();
                    }
                }
                _ => {}
            }
        }
    }
    let raw = file_bytes.ok_or_else(|| AppError::bad("请选择要上传的照片（字段名 file）"))?;
    let upload_dir = state.config.upload_dir.clone();
    let (preview, thumb, w, h, sha) = tokio::task::spawn_blocking(move || process_uploaded_image(&raw))
        .await
        .map_err(AppError::internal)??;

    let mut conn = state.db.get().await?;
    let (name, spec, mtype, _fam_id) = resolve_material_context(&conn, catalog_id, &name_in, &spec_in, &type_in).await?;
    let nn = norm_key(&name);
    if nn.is_empty() {
        return Err(AppError::bad("请提供物资品名或有效物资编号"));
    }
    let sn = norm_key(&spec);
    let mn = norm_key(&mfr_in);
    let cnt: i64 = conn
        .query_one_c(
            "SELECT count(*) FROM lab_material_image \
             WHERE active = true AND name_norm = $1 AND spec_norm = $2 AND material_type = $3 AND manufacturer_norm = $4",
            &[&nn, &sn, &mtype, &mn],
        )
        .await?
        .get(0);
    if cnt >= MAX_IMAGES_PER_SCOPE {
        return Err(AppError::bad("同一规格厂家最多保存 30 张照片，请先删除旧图"));
    }

    let auto_primary = is_primary || cnt == 0;
    let tx = conn.transaction().await?;
    tx.execute_c(
        "SELECT pg_advisory_xact_lock(hashtext('mat_img:' || $1))",
        &[&sha],
    )
    .await?;
    let (file_rel, thumb_rel) = {
        let sha_c = sha.clone();
        let preview_c = preview.clone();
        let thumb_c = thumb.clone();
        tokio::task::spawn_blocking(move || write_image_files(&upload_dir, &sha_c, &preview_c, &thumb_c))
            .await
            .map_err(AppError::internal)??
    };
    if auto_primary {
        tx.execute_c(
            "UPDATE lab_material_image SET is_primary = false, updated_at = now() \
             WHERE active = true AND name_norm = $1 AND spec_norm = $2 AND material_type = $3 AND manufacturer_norm = $4",
            &[&nn, &sn, &mtype, &mn],
        )
        .await?;
    }
    let size_bytes = preview.len() as i64;
    let thumb_size = thumb.len() as i64;
    let display_name: String = name.trim().chars().take(200).collect();
    let display_spec: String = spec.trim().chars().take(200).collect();
    let display_mfr: String = mfr_in.trim().chars().take(300).collect();
    let wi = w as i32;
    let hi = h as i32;
    let actor = auth.user_id();
    let row = tx
        .query_one_c(
            "INSERT INTO lab_material_image(material_id, name_norm, spec_norm, material_type, manufacturer_norm, \
             display_name, display_spec, display_manufacturer, original_name, mime_type, \
             file_rel_path, thumb_rel_path, sha256, size_bytes, thumb_size_bytes, width, height, \
             caption, is_primary, source, active, created_by) \
             VALUES($1, $2, $3, $4, $5, $6, $7, $8, $9, 'image/jpeg', $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, true, $20) \
             RETURNING id, to_char(created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI')",
            &[
                &catalog_id, &nn, &sn, &mtype, &mn,
                &display_name, &display_spec, &display_mfr, &orig_name,
                &file_rel, &thumb_rel, &sha, &size_bytes, &thumb_size, &wi, &hi,
                &caption, &auto_primary, &source, &actor,
            ],
        )
        .await?;
    let id: i64 = row.get(0);
    let created_at: String = row.get(1);
    tx.commit().await?;

    let item = ImgRow {
        id,
        material_id: catalog_id,
        name_norm: nn,
        spec_norm: sn,
        material_type: mtype,
        manufacturer_norm: mn,
        display_name,
        display_spec,
        display_manufacturer: display_mfr,
        original_name: orig_name,
        mime_type: "image/jpeg".into(),
        sha256: sha,
        size_bytes,
        width: wi,
        height: hi,
        caption,
        is_primary: auto_primary,
        source,
        created_at,
        match_level: "exact",
    };
    Ok(ajax_ok(img_row_to_json(&item)))
}

pub async fn patch_image(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog"])?;
    let id = require_positive_id(&id_raw, "照片编号")?;
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let existing = tx
        .query_opt_c(
            "SELECT name_norm, spec_norm, material_type, manufacturer_norm, display_manufacturer, caption, is_primary \
             FROM lab_material_image WHERE id = $1 AND active = true",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("照片不存在"))?;
    let nn: String = existing.get(0);
    let sn: String = existing.get(1);
    let mt: String = existing.get(2);
    let cur_mn: String = existing.get(3);
    let cur_dm: String = existing.get(4);
    let cur_cap: String = existing.get(5);
    let cur_pri: bool = existing.get(6);

    let new_dm = body
        .get("manufacturer")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().chars().take(300).collect::<String>())
        .unwrap_or(cur_dm);
    let new_mn = norm_key(&new_dm);
    let new_cap = body
        .get("caption")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().chars().take(200).collect::<String>())
        .unwrap_or(cur_cap);
    let new_pri = body.get("isPrimary").and_then(|v| v.as_bool()).unwrap_or(cur_pri);

    if new_pri {
        tx.execute_c(
            "UPDATE lab_material_image SET is_primary = false, updated_at = now() \
             WHERE active = true AND name_norm = $1 AND spec_norm = $2 AND material_type = $3 AND manufacturer_norm = $4 AND id <> $5",
            &[&nn, &sn, &mt, &new_mn, &id],
        )
        .await?;
    }
    tx.execute_c(
        "UPDATE lab_material_image SET manufacturer_norm = $1, display_manufacturer = $2, caption = $3, is_primary = $4, updated_at = now() \
         WHERE id = $5",
        &[&new_mn, &new_dm, &new_cap, &new_pri, &id],
    )
    .await?;
    tx.commit().await?;
    let _ = cur_mn;
    Ok(ajax_ok(json!({ "ok": true, "id": id, "manufacturer": new_dm, "caption": new_cap, "isPrimary": new_pri })))
}

pub async fn delete_image(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog"])?;
    let id = require_positive_id(&id_raw, "照片编号")?;
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let meta = tx
        .query_opt_c(
            "SELECT btrim(sha256), file_rel_path, thumb_rel_path \
             FROM lab_material_image WHERE id = $1 AND active = true",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("照片不存在"))?;
    let sha: String = meta.get(0);
    let file_rel: String = meta.get(1);
    let thumb_rel: String = meta.get(2);
    tx.execute_c(
        "SELECT pg_advisory_xact_lock(hashtext('mat_img:' || $1))",
        &[&sha],
    )
    .await?;
    let updated = tx
        .execute_c(
            "UPDATE lab_material_image SET active = false, is_primary = false, updated_at = now() \
             WHERE id = $1 AND active = true",
            &[&id],
        )
        .await?;
    if updated == 0 {
        return Err(AppError::not_found("照片不存在"));
    }
    let refs: i64 = tx
        .query_one_c("SELECT count(*) FROM lab_material_image WHERE active = true AND btrim(sha256) = $1", &[&sha])
        .await?
        .get(0);
    if refs == 0 {
        let root = images_root(&state.config.upload_dir);
        if let Ok(p) = safe_rel_join(&root, &file_rel) {
            let _ = std::fs::remove_file(p);
        }
        if let Ok(p) = safe_rel_join(&root, &thumb_rel) {
            let _ = std::fs::remove_file(p);
        }
    }
    tx.commit().await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

async fn serve_image_bytes(
    state: AppState,
    auth: AuthUser,
    id_raw: String,
    req_headers: HeaderMap,
    thumb: bool,
) -> Result<Response, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read", "materials:stock:view"])?;
    let id = require_positive_id(&id_raw, "照片编号")?;
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT file_rel_path, thumb_rel_path, mime_type, btrim(sha256) FROM lab_material_image WHERE id = $1 AND active = true",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("照片不存在"))?;
    let file_rel: String = row.get(0);
    let thumb_rel: String = row.get(1);
    let mime: String = row.get(2);
    let sha: String = row.get(3);
    drop(conn);

    let etag = if thumb { format!("{sha}-t") } else { sha.clone() };
    let mut headers = HeaderMap::new();
    headers.insert(header::ETAG, HeaderValue::from_str(&format!("\"{etag}\"")).unwrap());
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=86400"));
    if extract_if_none_match(&req_headers) == etag {
        return Ok((StatusCode::NOT_MODIFIED, headers).into_response());
    }
    let rel = if thumb { thumb_rel } else { file_rel };
    let abs = safe_rel_join(&images_root(&state.config.upload_dir), &rel)?;
    let bytes = tokio::fs::read(&abs)
        .await
        .map_err(|_| AppError::not_found("主机磁盘上的照片文件不存在"))?;
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_str(&mime).unwrap_or(HeaderValue::from_static("image/jpeg")));
    headers.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    Ok((StatusCode::OK, headers, bytes).into_response())
}

pub async fn get_image_thumb(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    req_headers: HeaderMap,
) -> Result<Response, AppError> {
    serve_image_bytes(state, auth, id_raw, req_headers, true).await
}

pub async fn get_image_raw(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    req_headers: HeaderMap,
) -> Result<Response, AppError> {
    serve_image_bytes(state, auth, id_raw, req_headers, false).await
}

pub fn dir_stats(root: &StdPath) -> (u64, u64) {
    if !root.exists() {
        return (0, 0);
    }
    let mut total_bytes = 0u64;
    let mut file_count = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_dir() {
                        stack.push(entry.path());
                    } else if meta.is_file() {
                        total_bytes = total_bytes.saturating_add(meta.len());
                        file_count = file_count.saturating_add(1);
                    }
                }
            }
        }
    }
    (file_count, total_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn normalizes_and_guards_paths() {
        assert_eq!(norm_key("  无水  乙醇\t"), "无水 乙醇");
        assert!(safe_rel_join(StdPath::new("/tmp/x"), "../escape.jpg").is_err());
        assert!(safe_rel_join(StdPath::new("/tmp/x"), "/abs/a.jpg").is_err());
        assert!(safe_rel_join(StdPath::new("/tmp/x"), "full/ab/abc.jpg").is_ok());
    }

    #[test]
    fn processes_and_resizes_image() {
        let img = RgbImage::from_pixel(1600, 900, Rgb([40, 120, 200]));
        let mut png = Vec::new();
        DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        let (preview, thumb, w, h, sha) = process_uploaded_image(&png).unwrap();
        assert_eq!(w, 1280);
        assert_eq!(h, 720);
        assert!(!preview.is_empty() && !thumb.is_empty());
        assert_eq!(sha.len(), 64);
        assert!(process_uploaded_image(b"not an image").is_err());
    }

    #[test]
    fn parses_exif_orientation_and_rotates_jpeg() {
        let img = RgbImage::from_pixel(400, 200, Rgb([10, 180, 90]));
        let mut jpeg = Vec::new();
        DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut jpeg), ImageFormat::Jpeg)
            .unwrap();
        // Build minimal APP1 Exif payload with Orientation = 6 (90° CW)
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II");
        tiff.extend_from_slice(&42u16.to_le_bytes());
        tiff.extend_from_slice(&8u32.to_le_bytes());
        tiff.extend_from_slice(&1u16.to_le_bytes());
        tiff.extend_from_slice(&0x0112u16.to_le_bytes());
        tiff.extend_from_slice(&3u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&6u16.to_le_bytes());
        tiff.extend_from_slice(&0u16.to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());
        let mut app1 = Vec::new();
        app1.extend_from_slice(&[0xFF, 0xE1]);
        let seg_len = (2 + 6 + tiff.len()) as u16;
        app1.extend_from_slice(&seg_len.to_be_bytes());
        app1.extend_from_slice(b"Exif\0\0");
        app1.extend_from_slice(&tiff);
        let mut with_exif = Vec::new();
        with_exif.extend_from_slice(&jpeg[..2]);
        with_exif.extend_from_slice(&app1);
        with_exif.extend_from_slice(&jpeg[2..]);
        assert_eq!(read_jpeg_exif_orientation(&with_exif), 6);
        let (_preview, _thumb, w, h, _sha) = process_uploaded_image(&with_exif).unwrap();
        assert_eq!((w, h), (200, 400));
    }
}
