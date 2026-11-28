package com.ruoyi.lab.service;

import com.ruoyi.common.exception.ServiceException;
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
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;

@Service
public class MaterialExpenseFeed {
    private static final int MAX_ROWS = 100_000;
    private static final long MAX_CENTS = 9_007_199_254_740_991L;
    private static final String MONTH = "[1-9][0-9]{3}-(0[1-9]|1[0-2])";
    private static final Comparator<Expense> BY_ID = Comparator.comparingLong(Expense::id);
    private static final SecureRandom RANDOM = new SecureRandom();
    private final JdbcTemplate db;
    private final String deploymentDigest;
    private final String firstMonth;
    private final Map<SnapshotKey, Snapshot> snapshots = new LinkedHashMap<>();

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

    private String managedDigest(String defaultValue) {
        List<String> rows = db.query("SELECT sha256 FROM lab_material_expense_credential WHERE singleton",
            (row, index) -> row.getString(1));
        return rows.isEmpty() ? defaultValue : rows.getFirst();
    }

    public String credentialStatus() {
        String value = managedDigest("");
        if (value == null) return "disabled";
        if (!value.isEmpty()) return "managed";
        return deploymentDigest == null ? "disabled" : "deployment";
    }

    public synchronized String issueCredential() {
        byte[] bytes = new byte[32];
        RANDOM.nextBytes(bytes);
        String token = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes);
        saveCredential(HexFormat.of().formatHex(digest(token)));
        return token;
    }

    public synchronized void revokeCredential() {
        saveCredential(null);
    }

    private void saveCredential(String value) {
        db.update("""
            INSERT INTO lab_material_expense_credential(singleton, sha256) VALUES (true, ?)
            ON CONFLICT (singleton) DO UPDATE SET sha256=EXCLUDED.sha256
            """, value);
        snapshots.clear();
    }

    public synchronized Map<String, Object> authorizedPage(String token, String month, String snapshot, long afterId, int limit) {
        if (token == null || !token.matches("[A-Za-z0-9_-]{43,128}")) throw invalidCredential();
        String credential = managedDigest(deploymentDigest);
        if (credential == null || !MessageDigest.isEqual(HexFormat.of().parseHex(credential), digest(token))) throw invalidCredential();
        return page(credential, month, snapshot, afterId, limit);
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
                "amountCents", Long.toString(cents), "documentNo", documentNo);
        }
    }
}
