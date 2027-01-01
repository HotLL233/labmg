package com.ruoyi.lab.service;

import com.ruoyi.common.exception.ServiceException;
import java.math.BigDecimal;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.security.SecureRandom;
import java.time.Instant;
import java.time.YearMonth;
import java.time.ZoneId;
import java.util.Collections;
import java.util.Base64;
import java.util.Comparator;
import java.util.HexFormat;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.dao.DuplicateKeyException;
import org.springframework.transaction.annotation.Transactional;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;

@Service
public class MaterialExpenseFeed {
    private static final int MAX_ROWS = 100_000;
    private static final long MAX_CENTS = 9_007_199_254_740_991L;
    private static final String MONTH = "[1-9][0-9]{3}-(0[1-9]|1[0-2])";
    private static final Comparator<Expense> BY_ID = Comparator.comparingLong(Expense::id);
    private static final SecureRandom RANDOM = new SecureRandom();
    private static final String COLUMNS = "id, name, enabled, version, business_data";
    private final JdbcTemplate db;
    private final String deploymentDigest;
    private final String firstMonth;
    private final Map<SnapshotKey, Snapshot> snapshots = new LinkedHashMap<>();
    private final Map<SnapshotKey, OutboundSnapshot> outboundSnapshots = new LinkedHashMap<>();

    public MaterialExpenseFeed(JdbcTemplate db, @Value("${LABOS_MATERIAL_EXPENSES_TOKEN_SHA256:}") String digest,
                               @Value("${LABOS_MATERIAL_EXPENSES_FIRST_MONTH:}") String firstMonth) {
        this.db = db;
        this.deploymentDigest = digest.matches("[0-9a-fA-F]{64}") ? digest.toLowerCase(java.util.Locale.ROOT) : null;
        this.firstMonth = firstMonth;
    }

    private static byte[] digest(String token) {
        try {
            return MessageDigest.getInstance("SHA-256").digest(token.getBytes(StandardCharsets.UTF_8));
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException(e);
        }
    }

    public List<Map<String, Object>> connections() {
        return db.queryForList("SELECT " + COLUMNS + " FROM lab_material_integration WHERE sha256 IS NOT NULL OR ? ORDER BY id",
            deploymentDigest != null).stream().map(MaterialExpenseFeed::connection).toList();
    }

    public Map<String, Object> createConnection(String name, Boolean enabled, Boolean businessData) {
        if (enabled == null) throw new ServiceException("请选择接入状态", 400);
        String label = connectionName(name);
        String token = newToken();
        try {
            var row = db.queryForMap("INSERT INTO lab_material_integration (name, enabled, sha256, business_data) VALUES (?, ?, ?, ?) RETURNING " + COLUMNS,
                label, enabled, HexFormat.of().formatHex(digest(token)), Boolean.TRUE.equals(businessData));
            return Map.of("connection", connection(row), "token", token);
        } catch (DuplicateKeyException e) {
            throw new ServiceException("接入名称已存在", 409);
        }
    }

    @Transactional
    public Map<String, Object> updateConnection(long id, long version, String name, Boolean enabled, Boolean businessData) {
        if (name == null && enabled == null && businessData == null) throw new ServiceException("请填写需要修改的配置", 400);
        try {
            int updated = db.update("""
                UPDATE lab_material_integration SET name=coalesce(?, name), enabled=coalesce(?, enabled), business_data=coalesce(?, business_data), version=version+1
                WHERE id=? AND version=?
                """, name == null ? null : connectionName(name), enabled, businessData, id, version);
            return changed(id, updated);
        } catch (DuplicateKeyException e) {
            throw new ServiceException("接入名称已存在", 409);
        }
    }

    @Transactional
    public Map<String, Object> rotateConnection(long id, long version) {
        String token = newToken();
        int updated = db.update("UPDATE lab_material_integration SET sha256=?, version=version+1 WHERE id=? AND version=?",
            HexFormat.of().formatHex(digest(token)), id, version);
        return Map.of("connection", changed(id, updated), "token", token);
    }

    public void deleteConnection(long id, long version) {
        if (db.update("DELETE FROM lab_material_integration WHERE id=? AND version=?", id, version) != 1) throw staleConnection();
    }

    private Map<String, Object> changed(long id, int updated) {
        if (updated != 1) throw staleConnection();
        return connection(db.queryForMap("SELECT " + COLUMNS + " FROM lab_material_integration WHERE id=?", id));
    }

    private static Map<String, Object> connection(Map<String, Object> row) {
        return Map.of("id", row.get("id").toString(), "name", row.get("name"), "enabled", row.get("enabled"), "version", row.get("version"), "businessData", row.get("business_data"));
    }

    private static ServiceException staleConnection() {
        return new ServiceException("接入配置已变更，请刷新列表后重试", 409);
    }

    private static String connectionName(String value) {
        String name = value == null ? "" : value.strip();
        if (name.isEmpty() || name.codePointCount(0, name.length()) > 80 || name.codePoints().anyMatch(Character::isISOControl)) {
            throw new ServiceException("接入名称须为 1 至 80 个字符，且不能包含控制字符", 400);
        }
        return name;
    }

    private static String newToken() {
        byte[] bytes = new byte[32];
        RANDOM.nextBytes(bytes);
        return Base64.getUrlEncoder().withoutPadding().encodeToString(bytes);
    }

    public synchronized Map<String, Object> authorizedPage(String token, String month, String snapshot, long afterId, int limit) {
        return page(authorize(token), month, snapshot, afterId, limit);
    }

    public synchronized Map<String, Object> authorizedOutboundPage(String token, String snapshot, long afterId, int limit) {
        String credential = authorize(token);
        if (limit < 1 || limit > 200 || afterId < 0 || (snapshot.isEmpty() && afterId != 0))
            throw new ServiceException("分页参数无效", 400);
        Instant now = Instant.now();
        outboundSnapshots.values().removeIf(saved -> !saved.expires().isAfter(now));
        OutboundSnapshot saved;
        int start = 0;
        YearMonth through = YearMonth.now(ZoneId.of("Asia/Shanghai"));
        if (snapshot.isEmpty()) {
            List<Outbound> rows = db.query("""
                SELECT x.id,x.qty_m,i.processed_at::date::text AS business_date,i.purpose,c.name AS item_name,
                       coalesce(u.user_name,'') AS employee_code,coalesce(i.recipient_name,u.nick_name,'') AS employee_name
                FROM lab_issue_item x JOIN lab_issue i ON i.id=x.issue_id
                JOIN lab_stock s ON s.id=x.stock_id JOIN lab_material c ON c.id=s.material_id
                LEFT JOIN sys_user u ON u.user_id=i.recipient_id
                WHERE i.status='issued' AND i.processed_at IS NOT NULL
                ORDER BY x.id LIMIT ?
                """, (row, index) -> new Outbound(row.getLong("id"), row.getLong("qty_m"), row.getString("business_date"),
                    row.getString("purpose"), row.getString("item_name"), row.getString("employee_code"), row.getString("employee_name")), MAX_ROWS + 1);
            if (rows.size() > MAX_ROWS) throw new ServiceException("出库记录超出快照上限", 422);
            snapshot = UUID.randomUUID().toString().replace("-", "");
            saved = new OutboundSnapshot(through.toString(), List.copyOf(rows), Instant.now().plusSeconds(600));
            if (rows.size() > limit) {
                if (outboundSnapshots.size() >= 8) outboundSnapshots.remove(outboundSnapshots.keySet().iterator().next());
                outboundSnapshots.put(new SnapshotKey(credential, snapshot), saved);
            }
        } else {
            saved = outboundSnapshots.get(new SnapshotKey(credential, snapshot));
            if (saved == null) throw new ServiceException("出库快照已失效，请重新读取", 409);
            int index = Collections.binarySearch(saved.rows(), new Outbound(afterId, 0, "", "", "", "", ""), Outbound.BY_ID);
            if (index < 0 || index + 1 == saved.rows().size()) throw new ServiceException("出库快照分页游标无效", 400);
            start = index + 1;
        }
        int end = Math.min(start + limit, saved.rows().size());
        boolean more = end < saved.rows().size();
        return new LinkedHashMap<>(Map.of("snapshot", snapshot, "firstMonth", saved.firstMonth(),
            "throughMonth", saved.through(), "totalCount", saved.rows().size(), "totalAmountCents", "0",
            "hasMore", more, "nextAfterId", Long.toString(end > start ? saved.rows().get(end - 1).id() : afterId),
            "items", saved.rows().subList(start, end).stream().map(Outbound::json).toList()));
    }

    private String authorize(String token) { return authorize(token, false); }

    String authorizeBusinessData(String token) { return authorize(token, true); }

    private String authorize(String token, boolean businessData) {
        if (token == null || !token.matches("[A-Za-z0-9_-]{43,128}")) throw invalidCredential();
        byte[] candidate = digest(token);
        String hash = HexFormat.of().formatHex(candidate);
        boolean matchesDeployment = deploymentDigest != null && MessageDigest.isEqual(HexFormat.of().parseHex(deploymentDigest), candidate);
        List<Boolean> matches = db.queryForList("""
            SELECT business_data FROM lab_material_integration WHERE enabled AND (sha256=? OR (id=0 AND sha256 IS NULL AND ?))
            """, Boolean.class, hash, matchesDeployment);
        if (matches.isEmpty()) throw invalidCredential();
        if (businessData && !matches.getFirst()) throw new ServiceException("该接入未开通业务数据读取", 403);
        return hash;
    }

    private static ServiceException invalidCredential() {
        return new ServiceException("专用接入凭证无效", 401);
    }

    private Map<String, Object> page(String credential, String month, String snapshot, long afterId, int limit) {
        boolean full = month.isEmpty();
        if ((!full && !month.matches(MONTH)) || limit < 1 || limit > 200 || afterId < 0
                || (snapshot.isEmpty() && afterId != 0)) throw new ServiceException("月份或分页参数无效", 400);
        Instant now = Instant.now();
        snapshots.values().removeIf(saved -> !saved.expires().isAfter(now));
        Snapshot saved;
        int start = 0;
        if (snapshot.isEmpty()) {
            YearMonth through = full ? YearMonth.now(ZoneId.of("Asia/Shanghai")) : YearMonth.parse(month);
            if (full && !firstMonth.isEmpty() && (!firstMonth.matches(MONTH) || firstMonth.compareTo(through.toString()) > 0)) {
                throw new ServiceException("完整快照的历史起始月份配置无效", 422);
            }
            YearMonth first = !full ? through : firstMonth.isEmpty() ? YearMonth.of(1000, 1) : YearMonth.parse(firstMonth);
            List<Expense> rows = db.query("""
                SELECT e.id,e.event_date::text AS business_date,a.request_id::text AS document_no,
                       e.amount_cents+coalesce((SELECT sum(c.delta_cents) FROM lab_movement m
                         JOIN lab_cost_correction c ON c.movement_id=m.id
                         WHERE m.stock_id=e.stock_id AND m.source=concat('receipt:',e.id)),0) AS amount
                FROM lab_receipt e JOIN lab_arrival a ON a.id=e.arrival_id AND a.status='approved'
                WHERE e.type='acceptance' AND e.qty_m>0 AND e.event_date>=? AND e.event_date<?
                  AND NOT EXISTS(SELECT 1 FROM lab_receipt undo WHERE undo.original_id=e.id)
                  AND NOT EXISTS(SELECT 1 FROM lab_receipt_price p WHERE p.receipt_id=e.id AND p.state='pending')
                ORDER BY e.id LIMIT ?
                """, (row, index) -> new Expense(row.getLong("id"), row.getString("business_date"),
                    MaterialPosting.safeAmount(row.getBigDecimal("amount"), false), row.getString("document_no")),
                first.atDay(1), through.plusMonths(1).atDay(1), MAX_ROWS + 1);
            if (rows.size() > MAX_ROWS) throw new ServiceException("费用记录超出快照上限", 422);
            long total = 0;
            for (Expense row : rows) {
                total += row.cents();
                if (total > MAX_CENTS) throw new ServiceException("费用金额超出快照上限", 422);
            }
            snapshot = UUID.randomUUID().toString();
            saved = new Snapshot(month, through.toString(), List.copyOf(rows), total, Instant.now().plusSeconds(600));
            if (rows.size() > limit) {
                if (snapshots.size() >= 8) snapshots.remove(snapshots.keySet().iterator().next());
                snapshots.put(new SnapshotKey(credential, snapshot), saved);
            }
        } else {
            saved = snapshots.get(new SnapshotKey(credential, snapshot));
            if (saved == null || !saved.month().equals(month)) throw new ServiceException("费用快照已失效，请重新读取该月", 409);
            int index = Collections.binarySearch(saved.rows(), new Expense(afterId, "", 0, ""), BY_ID);
            if (index < 0 || index + 1 == saved.rows().size()) throw new ServiceException("费用快照分页游标无效", 400);
            start = index + 1;
        }
        int end = Math.min(start + limit, saved.rows().size());
        boolean more = end < saved.rows().size();
        var data = new LinkedHashMap<String, Object>(Map.of("snapshot", snapshot, "totalCount", saved.rows().size(),
            "totalAmountCents", Long.toString(saved.total()), "hasMore", more,
            "nextAfterId", Long.toString(end > start ? saved.rows().get(end - 1).id() : afterId),
            "items", saved.rows().subList(start, end).stream().map(Expense::json).toList()));
        if (full) {
            data.put("throughMonth", saved.through());
            if (!firstMonth.isEmpty()) data.put("firstMonth", firstMonth);
        } else {
            data.put("month", month);
        }
        return data;
    }

    private record SnapshotKey(String digest, String id) {}
    private record Snapshot(String month, String through, List<Expense> rows, long total, Instant expires) {}

    private record Expense(long id, String date, long cents, String documentNo) {
        Map<String, String> json() {
            return Map.of("id", Long.toString(id), "businessDate", date, "state", "accrued",
                "amountCents", Long.toString(cents), "documentNo", documentNo == null ? "" : documentNo);
        }
    }

    private record Outbound(long id, long quantity, String date, String purpose, String itemName, String employeeCode, String employeeName) {
        private static final Comparator<Outbound> BY_ID = Comparator.comparingLong(Outbound::id);
        Map<String, String> json() {
            var result = new LinkedHashMap<String, String>();
            result.put("id", Long.toString(id)); result.put("businessDate", date); result.put("state", "accrued");
            result.put("amountCents", "0"); result.put("quantity", BigDecimal.valueOf(quantity, 3).stripTrailingZeros().toPlainString());
            result.put("itemName", itemName); result.put("category", ""); result.put("employeeCode", employeeCode);
            result.put("employeeName", employeeName); result.put("project", purpose); result.put("documentNo", "LY-" + id);
            return result;
        }
    }

    private record OutboundSnapshot(String through, List<Outbound> rows, Instant expires) {
        String firstMonth() { return rows.stream().map(Outbound::date).min(String::compareTo).map(value -> value.substring(0, 7)).orElse(through); }
    }
}
