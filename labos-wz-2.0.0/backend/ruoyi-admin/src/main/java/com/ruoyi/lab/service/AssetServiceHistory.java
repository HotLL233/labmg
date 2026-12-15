package com.ruoyi.lab.service;

import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import java.time.LocalDate;
import java.time.ZoneId;
import java.time.format.DateTimeParseException;
import java.util.List;
import java.util.Map;
import java.util.Set;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Isolation;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.JsonNode;
import tools.jackson.databind.node.ObjectNode;

@Service
public class AssetServiceHistory {
    static final ZoneId LAB_ZONE = ZoneId.of("Asia/Shanghai");
    private static final String CALIBRATION = "calibration", MAINTENANCE = "maintenance";
    private static final int PAGE_SIZE = 20;
    private final JdbcTemplate db;
    private final RecordService records;

    public AssetServiceHistory(JdbcTemplate db, RecordService records) {
        this.db = db;
        this.records = records;
    }

    static boolean permitted(String kind, String action) {
        return RecordAccess.allowed("assets", kind, null, action);
    }

    private Map<String,Object> asset(long id, String action, boolean lock) {
        var asset = records.row(id, false, lock);
        if (!"assets".equals(asset.get("module"))) throw RecordService.missing();
        records.check(asset, action);
        return asset;
    }

    private static String kind(JsonNode body) {
        String kind = RecordService.text(body, "kind", "");
        if (!CALIBRATION.equals(kind) && !MAINTENANCE.equals(kind)) throw RecordService.bad("履历类型无效");
        return kind;
    }

    private Map<String,Object> entry(long assetId, long eventId, String action) {
        var rows = db.queryForList("SELECT kind,occurred_on::text AS occurred_on,is_current,ended_at FROM lab_asset_service_event WHERE asset_id=? AND id=?", assetId, eventId);
        if (rows.isEmpty()) throw RecordService.missing();
        var event = rows.getFirst();
        if (!permitted((String) event.get("kind"), action)) throw RecordAccess.denied();
        return event;
    }

    @Transactional(readOnly=true, isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> list(long assetId, String kind, int page, Long focus) {
        asset(assetId, "read", false);
        if (!Set.of("all", CALIBRATION, MAINTENANCE).contains(kind) || page < 1 || page > 1000000)
            throw RecordService.bad("履历筛选或页码无效");
        boolean calibration = !MAINTENANCE.equals(kind) && permitted(CALIBRATION, "read");
        boolean maintenance = !CALIBRATION.equals(kind) && permitted(MAINTENANCE, "read");
        if (!calibration && !maintenance) return Map.of("items", List.of(), "total", 0, "page", page, "page_size", PAGE_SIZE);
        String where = " WHERE e.asset_id=? AND ((? AND e.kind='calibration') OR (? AND e.kind='maintenance'))";
        long total = db.queryForObject("SELECT count(*) FROM lab_asset_service_event e" + where, Long.class, assetId, calibration, maintenance);
        if (focus != null) {
            var target = db.queryForList("SELECT e.occurred_on FROM lab_asset_service_event e" + where + " AND e.id=?",
                LocalDate.class, assetId, calibration, maintenance, focus);
            if (!target.isEmpty()) {
                long preceding = db.queryForObject("SELECT count(*) FROM lab_asset_service_event e" + where +
                    " AND (e.occurred_on,e.id) > (?,?)", Long.class, assetId, calibration, maintenance, target.getFirst(), focus);
                page = (int) (preceding / PAGE_SIZE) + 1;
            }
        } else page = (int) Math.min(page, Math.max(1, (total + PAGE_SIZE - 1) / PAGE_SIZE));
        var items = db.queryForList("""
            SELECT e.id,e.kind,e.occurred_on::text AS occurred_on,e.organization,e.outcome,e.reference_no,
                   e.next_due_on::text AS next_due_on,e.fault,e.work_done,e.note,e.is_current,e.replaces_id,
                   e.created_at::text AS created_at,author.nick_name AS actor,e.ended_at::text AS ended_at,
                   editor.nick_name AS ended_actor,e.end_reason,successor.id AS replaced_by,
                   (SELECT coalesce(json_agg(json_build_object('id',f.id,'original_name',f.original_name,
                         'size',octet_length(f.content),'created_at',f.created_at::text,'replaces_id',f.replaces_id)
                         ORDER BY f.id),'[]')::text FROM lab_asset_service_file f WHERE f.event_id=e.id) AS files
            FROM lab_asset_service_event e JOIN sys_user author ON author.user_id=e.created_by
            LEFT JOIN sys_user editor ON editor.user_id=e.ended_by
            LEFT JOIN lab_asset_service_event successor ON successor.replaces_id=e.id
            """ + where + " ORDER BY e.occurred_on DESC,e.id DESC LIMIT ? OFFSET ?",
            assetId, calibration, maintenance, PAGE_SIZE, (page - 1L) * PAGE_SIZE);
        items.forEach(item -> item.put("files", RecordService.JSON.readTree((String) item.get("files"))));
        return Map.of("items", items, "total", total, "page", page, "page_size", PAGE_SIZE);
    }

    private static String field(JsonNode body, String key, int max, boolean required) {
        String value = RecordService.text(body, key, "").strip();
        if ((required && value.isEmpty()) || value.length() > max || value.indexOf('\0') >= 0)
            throw RecordService.bad("字段为空或超出长度限制：" + key);
        return value;
    }

    private static LocalDate date(JsonNode body, String key, boolean required) {
        String value = field(body, key, 10, required);
        if (value.isEmpty()) return null;
        try {
            LocalDate result = LocalDate.parse(value);
            if (result.getYear() >= 1) return result;
        } catch (DateTimeParseException ignored) { }
        throw RecordService.bad("日期应为 YYYY-MM-DD");
    }

    private static long positiveId(JsonNode node) {
        if (!node.isIntegralNumber() || !node.canConvertToLong() || node.longValue() < 1)
            throw RecordService.bad("记录编号或版本无效");
        return node.longValue();
    }

    private static ServiceException conflict(String message) { return new ServiceException(message, 409); }

    private static void checkVersion(Map<String,Object> asset, JsonNode body) {
        if (positiveId(body.path("asset_version")) != ((Number) asset.get("version")).longValue())
            throw conflict("设备或当前校准已更新，请核对最新状态后提交");
    }

    private long insert(long assetId, String kind, JsonNode body, LocalDate occurred, boolean current, Long replaces) {
        boolean calibration = CALIBRATION.equals(kind);
        String outcome = field(body, "outcome", 20, true);
        if (!(calibration ? Set.of("pass", "fail", "pending") : Set.of("repaired", "unrepaired", "recheck")).contains(outcome))
            throw RecordService.bad("请选择有效的校准结论或维修结果");
        LocalDate due = calibration ? date(body, "next_due_on", false) : null;
        if (due != null && due.isBefore(occurred)) throw RecordService.bad("下次校准日期不能早于实际校准日期");
        return db.queryForObject("""
            INSERT INTO lab_asset_service_event(asset_id,kind,occurred_on,organization,outcome,reference_no,
                next_due_on,fault,work_done,note,is_current,created_by,replaces_id)
            VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING id
            """, Long.class, assetId, kind, occurred, field(body, "organization", 200, calibration), outcome,
            field(body, "reference_no", 200, false), due, calibration ? "" : field(body, "fault", 2000, true),
            calibration ? "" : field(body, "work_done", 2000, true), field(body, "note", 2000, false),
            current, SecurityUtils.getUserId(), replaces);
    }

    private static LocalDate occurred(JsonNode body) {
        LocalDate occurred = date(body, "occurred_on", true);
        if (occurred.isAfter(LocalDate.now(LAB_ZONE))) throw RecordService.bad("实际发生日期不能晚于今天");
        return occurred;
    }

    private void touch(long assetId) {
        db.update("UPDATE lab_record SET version=version+1,updated_at=now() WHERE id=?", assetId);
    }

    @Transactional
    public Map<String,Object> add(long assetId, ObjectNode body) {
        var asset = asset(assetId, "write", true);
        String kind = kind(body);
        if (!permitted(kind, "write")) throw RecordAccess.denied();
        boolean calibration = CALIBRATION.equals(kind);
        if ((calibration || body.has("current")) && !body.path("current").isBoolean())
            throw RecordService.bad("请选择设为当前校准或仅补录历史");
        boolean current = body.path("current").asBoolean(false);
        if (current && !calibration) throw RecordService.bad("维修不能设为当前校准");
        LocalDate occurred = occurred(body);
        if (current) {
            checkVersion(asset, body);
            var dates = db.queryForList("SELECT occurred_on::text FROM lab_asset_service_event WHERE asset_id=? AND is_current", String.class, assetId);
            if (!dates.isEmpty() && occurred.isBefore(LocalDate.parse(dates.getFirst())))
                throw conflict("更早的校准只能补录历史");
            db.update("UPDATE lab_asset_service_event SET is_current=false WHERE asset_id=? AND is_current", assetId);
        }
        long id = insert(assetId, kind, body, occurred, current, null);
        if (current) touch(assetId);
        records.event("CREATE", "asset_service", id, "设备 #" + assetId);
        return Map.of("id", id);
    }

    @Transactional
    public Map<String,Object> end(long assetId, long eventId, ObjectNode body) {
        var asset = asset(assetId, "write", true);
        var event = entry(assetId, eventId, "write");
        if (event.get("ended_at") != null) throw conflict("该履历已更正或作废，请刷新");
        String reason = field(body, "reason", 500, true);
        JsonNode replacement = body.get("replacement");
        String kind = (String) event.get("kind");
        if (replacement != null && (!replacement.isObject() || !kind.equals(kind(replacement))))
            throw RecordService.bad("更正须保留履历类型");
        boolean current = Boolean.TRUE.equals(event.get("is_current"));
        if (CALIBRATION.equals(kind)) checkVersion(asset, body);
        db.update("UPDATE lab_asset_service_event SET is_current=?,ended_by=?,ended_at=now(),end_reason=? WHERE id=?",
            current && replacement == null, SecurityUtils.getUserId(), reason, eventId);
        long result = replacement == null ? eventId : insert(assetId, kind, replacement, occurred(replacement), current, eventId);
        if (current) touch(assetId);
        records.event(replacement == null ? "VOID" : "CORRECT", "asset_service", eventId,
            replacement == null ? "设备 #" + assetId : "替代履历 #" + result);
        return Map.of("id", result);
    }

    @Transactional
    public Map<String,Object> upload(long assetId, long eventId, ObjectNode body) {
        asset(assetId, "write", true);
        var event = entry(assetId, eventId, "write");
        if (event.get("ended_at") != null) throw conflict("已更正或作废的履历不能添加附件");
        Long replaces = body.has("replaces_id") ? positiveId(body.path("replaces_id")) : null;
        if (replaces != null) {
            if (db.queryForList("SELECT id FROM lab_asset_service_file WHERE event_id=? AND id=?", Long.class, eventId, replaces).isEmpty())
                throw RecordService.missing();
            if (!db.queryForList("SELECT id FROM lab_asset_service_file WHERE replaces_id=?", Long.class, replaces).isEmpty())
                throw conflict("此附件已替换，请先刷新履历");
        }
        var upload = RecordFileService.readUpload(body);
        RecordFileService.checkQuota(db.queryForMap("SELECT count(*) AS n,coalesce(sum(octet_length(content)),0) AS size FROM lab_asset_service_file WHERE event_id=?", eventId), upload);
        long id = db.queryForObject("""
            INSERT INTO lab_asset_service_file(event_id,original_name,mime_type,content,created_by,replaces_id)
            VALUES(?,?,?,?,?,?) RETURNING id
            """, Long.class, eventId, upload.name(), upload.mime(), upload.bytes(), SecurityUtils.getUserId(), replaces);
        records.event(replaces == null ? "UPLOAD" : "REPLACE", "asset_service_file", id, "履历 #" + eventId);
        return Map.of("id", id);
    }

    @Transactional(readOnly=true, isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> download(long assetId, long eventId, long fileId) {
        asset(assetId, "read", false);
        entry(assetId, eventId, "read");
        var files = db.queryForList("SELECT original_name,mime_type,content FROM lab_asset_service_file WHERE event_id=? AND id=?", eventId, fileId);
        if (files.isEmpty()) throw RecordService.missing();
        return files.getFirst();
    }
}
