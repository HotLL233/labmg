package com.ruoyi.lab.service;

import com.alibaba.fastjson2.JSON;
import com.ruoyi.common.exception.ServiceException;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.math.BigDecimal;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.time.Instant;
import java.time.LocalDate;
import java.time.YearMonth;
import java.time.ZoneId;
import java.util.ArrayList;
import java.util.Base64;
import java.util.Collections;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.zip.GZIPInputStream;
import java.util.zip.GZIPOutputStream;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.data.redis.core.StringRedisTemplate;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Isolation;
import org.springframework.transaction.annotation.Transactional;

@Service
public class MaterialLedgerFeed {
    private static final int MAX_ROWS = 100_000;
    private static final long MAX_CENTS = 9_007_199_254_740_991L;
    private static final Comparator<Row> BY_ID = Comparator.comparingLong(Row::id);
    private static final Duration SNAPSHOT_TTL = Duration.ofSeconds(600);
    private static final int MAX_REDIS_PAYLOAD_BYTES = 8 * 1024 * 1024;
    private final JdbcTemplate db;
    private final MaterialExpenseFeed access;
    private final StringRedisTemplate redis;
    private final Map<Key, Snapshot> snapshots = new LinkedHashMap<>();

    public MaterialLedgerFeed(JdbcTemplate db, MaterialExpenseFeed access) {
        this(db, access, null);
    }

    @Autowired
    public MaterialLedgerFeed(JdbcTemplate db, MaterialExpenseFeed access, @Autowired(required = false) StringRedisTemplate redis) {
        this.db = db;
        this.access = access;
        this.redis = redis;
    }

    @Transactional(readOnly = true, isolation = Isolation.REPEATABLE_READ)
    public synchronized Map<String, Object> page(String token, String snapshot, String stream, long afterId, int limit) {
        String credential = access.authorizeBusinessData(token);
        if (!List.of("movements", "balances").contains(stream) || limit < 1 || limit > 200 || afterId < 0
                || (snapshot.isEmpty() && afterId != 0)) throw new ServiceException("分页参数无效", 400);
        Instant now = Instant.now();
        snapshots.values().removeIf(saved -> !saved.expires().isAfter(now));
        Snapshot saved;
        if (snapshot.isEmpty()) {
            saved = capture();
            snapshot = UUID.randomUUID().toString().replace("-", "");
            Key key = new Key(credential, snapshot);
            if (snapshots.size() >= 4) snapshots.remove(snapshots.keySet().iterator().next());
            snapshots.put(key, saved);
            saveShared(key, saved);
        } else {
            Key key = new Key(credential, snapshot);
            saved = snapshots.get(key);
            if (saved == null) {
                saved = loadShared(key);
                if (saved != null && saved.expires().isAfter(now)) {
                    if (snapshots.size() >= 4) snapshots.remove(snapshots.keySet().iterator().next());
                    snapshots.put(key, saved);
                } else {
                    saved = null;
                }
            }
            if (saved == null) throw new ServiceException("物资台账快照已失效，请重新读取", 409);
        }
        List<Row> rows = "movements".equals(stream) ? saved.movements() : saved.balances();
        int start = 0;
        if (afterId > 0) {
            int index = Collections.binarySearch(rows, new Row(afterId, null), BY_ID);
            if (index < 0 || index + 1 == rows.size()) throw new ServiceException("物资台账分页游标无效", 400);
            start = index + 1;
        }
        int end = Math.min(start + limit, rows.size());
        var result = new LinkedHashMap<String, Object>();
        result.put("snapshot", snapshot);
        result.put("stream", stream);
        result.put("firstMonth", saved.firstMonth());
        result.put("throughMonth", saved.throughMonth());
        result.put("asOfDate", saved.asOfDate());
        result.put("totalCount", rows.size());
        result.put("hasMore", end < rows.size());
        result.put("nextAfterId", Long.toString(end > start ? rows.get(end - 1).id() : afterId));
        result.put("items", rows.subList(start, end).stream().map(Row::data).toList());
        if ("movements".equals(stream)) {
            result.put("purchaseCount", saved.purchaseCount());
            result.put("purchaseTotalCents", Long.toString(saved.purchaseTotalCents()));
            result.put("pendingPurchaseCount", saved.pendingPurchaseCount());
        } else {
            result.put("knownAmountCents", Long.toString(saved.knownAmountCents()));
            result.put("pendingQuantity", saved.pendingQuantity());
            result.put("pendingBatchCount", saved.pendingBatchCount());
        }
        return result;
    }

    private Snapshot capture() {
        LocalDate asOf = LocalDate.now(ZoneId.of("Asia/Shanghai"));
        String through = YearMonth.from(asOf).toString();
        String pendingStock = MaterialPendingImpact.stock("s.id");
        String pendingIssue = "EXISTS(SELECT 1 FROM (" + MaterialPosting.RETURN_SOURCES + ") x WHERE x.movement_id=m.id AND "
            + MaterialPendingImpact.issue() + ")";
        List<Map<String, Object>> events = db.queryForList("""
            SELECT m.id,m.stock_id,s.material_id,mat.name AS item_name,mat.specification,mat.unit,coalesce(cat.name,'') AS category,
                   m.qty_m,coalesce(m.amount_cents,0)+coalesce((SELECT sum(c.delta_cents) FROM lab_cost_correction c WHERE c.movement_id=m.id),0) AS effective_cents,
                   coalesce(r.event_date,o.event_date,i.processed_at::date,a.event_date,(m.created_at AT TIME ZONE 'Asia/Shanghai')::date)::text AS business_date,
                   CASE WHEN r.id IS NOT NULL THEN r.type WHEN oi.id IS NOT NULL THEN 'opening'
                        WHEN i.id IS NOT NULL THEN 'issue' WHEN a.id IS NOT NULL THEN a.kind
                        ELSE split_part(m.source,':',1) END AS event_type,
                   CASE WHEN r.type='acceptance' AND r.qty_m>0 AND ar.status='approved' AND r.event_date IS NOT NULL
                             AND coalesce(rp.state,'')<>'pending'
                             AND NOT EXISTS(SELECT 1 FROM lab_receipt undo WHERE undo.original_id=r.id)
                        THEN true ELSE false END AS expense_eligible,
                   (r.type='acceptance' AND r.qty_m>0 AND ar.status='approved' AND r.event_date IS NOT NULL
                        AND rp.state='pending' AND NOT EXISTS(SELECT 1 FROM lab_receipt undo WHERE undo.original_id=r.id)) AS expense_pending,
                   ($PENDING_STOCK OR $PENDING_ISSUE) AS amount_pending,
                   coalesce(a.id,r.id,oi.opening_id,i.id,m.id)::text AS document_no,
                   coalesce(i.purpose,'') AS project,coalesce(i.recipient_name,'') AS employee_name,
                    coalesce(u.user_name,'') AS employee_code,coalesce(m.location_snapshot,'') AS location
            FROM lab_movement m JOIN lab_stock s ON s.id=m.stock_id JOIN lab_material mat ON mat.id=s.material_id
            LEFT JOIN lab_material_category cat ON cat.id=mat.category_id
             LEFT JOIN lab_receipt r ON r.stock_id=m.stock_id AND m.source=concat(
                 CASE WHEN r.type='acceptance' THEN 'receipt' ELSE r.type END,':',r.id)
            LEFT JOIN lab_arrival ar ON ar.id=r.arrival_id
            LEFT JOIN lab_receipt_price rp ON rp.receipt_id=r.id AND rp.stock_id=r.stock_id
            LEFT JOIN lab_opening_item oi ON oi.movement_id=m.id LEFT JOIN lab_opening o ON o.id=oi.opening_id AND o.status='posted'
            LEFT JOIN lab_issue_item ii ON ii.movement_id=m.id LEFT JOIN lab_issue i ON i.id=ii.issue_id OR m.source=concat('issue:',i.id)
            LEFT JOIN sys_user u ON u.user_id=i.recipient_id
            LEFT JOIN lab_stock_adjustment a ON a.movement_id=m.id
            WHERE m.id>0 ORDER BY m.id LIMIT ?
            """.replace("$PENDING_STOCK", pendingStock).replace("$PENDING_ISSUE", pendingIssue), MAX_ROWS + 1);
        if (events.size() > MAX_ROWS) throw new ServiceException("物资流水超出快照上限", 422);
        List<Map<String, Object>> stocks = db.queryForList("""
            SELECT s.id,s.material_id,mat.name AS item_name,mat.specification,mat.unit,coalesce(cat.name,'') AS category,
                   s.qty_m,CASE WHEN $PENDING THEN NULL ELSE s.amount_cents END AS amount_cents,$PENDING AS amount_pending,
                   s.warehouse,s.batch,coalesce(s.location,'') AS location,coalesce(s.expiry_date::text,'') AS expiry_date,
                   coalesce(r.name,'') AS region
            FROM lab_stock s JOIN lab_material mat ON mat.id=s.material_id
            LEFT JOIN lab_material_category cat ON cat.id=mat.category_id LEFT JOIN lab_material_region r ON r.id=s.region_id
            WHERE s.qty_m>0 ORDER BY s.id LIMIT ?
            """.replace("$PENDING", pendingStock), MAX_ROWS + 1);
        if (events.size() + stocks.size() > MAX_ROWS) throw new ServiceException("物资台账超出快照上限", 422);
        List<Row> movements = new ArrayList<>(events.size());
        List<Row> balances = new ArrayList<>(stocks.size());
        long purchaseTotal = 0, knownAmount = 0, pendingQty = 0;
        int purchaseCount = 0, pendingPurchases = 0, pendingBatches = 0;
        LocalDate first = asOf;
        for (var row : events) {
            long id = number(row.get("id"));
            long cents = MaterialPosting.safeAmount(row.get("effective_cents"), true);
            boolean amountPending = Boolean.TRUE.equals(row.get("amount_pending"));
            boolean expenseEligible = Boolean.TRUE.equals(row.get("expense_eligible"));
            boolean expensePending = Boolean.TRUE.equals(row.get("expense_pending"));
            Long purchaseCents = expenseEligible ? cents : null;
            if (expenseEligible) {
                if (cents < 0) throw new ServiceException("采购金额不能为负数，无法生成台账", 422);
                purchaseTotal = boundedAdd(purchaseTotal, cents);
                purchaseCount++;
            } else if (expensePending) {
                pendingPurchases++;
            }
            LocalDate businessDate = LocalDate.parse(row.get("business_date").toString());
            if (businessDate.isBefore(first)) first = businessDate;
            movements.add(new Row(id, movement(row, amountPending ? null : cents, purchaseCents, amountPending, expenseEligible, expensePending)));
        }
        for (var row : stocks) {
            long id = number(row.get("id"));
            boolean pending = Boolean.TRUE.equals(row.get("amount_pending"));
            long quantity = number(row.get("qty_m"));
            Long cents = row.get("amount_cents") == null ? null : MaterialPosting.safeAmount(row.get("amount_cents"), false);
            if (pending) {
                pendingQty = boundedAdd(pendingQty, quantity);
                pendingBatches++;
            } else if (cents != null) {
                knownAmount = boundedAdd(knownAmount, cents);
            }
            balances.add(new Row(id, balance(row, cents, pending)));
        }
        Comparator<Row> order = Comparator.comparingLong(Row::id);
        movements.sort(order);
        balances.sort(order);
        String firstMonth = YearMonth.from(first).toString();
        return new Snapshot(List.copyOf(movements), List.copyOf(balances), firstMonth, through, asOf.toString(),
            purchaseCount, purchaseTotal, pendingPurchases, knownAmount, quantity(pendingQty), pendingBatches,
            Instant.now().plusSeconds(600));
    }

    private static Map<String, Object> movement(Map<String, Object> row, Long cents, Long purchaseCents,
            boolean pending, boolean expenseEligible, boolean expensePending) {
        var data = new LinkedHashMap<String, Object>();
        data.put("id", row.get("id").toString());
        data.put("businessDate", row.get("business_date"));
        data.put("materialId", row.get("material_id").toString());
        data.put("stockId", row.get("stock_id").toString());
        data.put("itemName", row.get("item_name"));
        data.put("specification", row.get("specification"));
        data.put("unit", row.get("unit"));
        data.put("category", row.get("category"));
        data.put("quantity", quantity(number(row.get("qty_m"))));
        data.put("amountCents", cents == null ? null : Long.toString(cents));
        data.put("amountPending", pending);
        data.put("eventType", row.get("event_type"));
        data.put("expenseEligible", expenseEligible);
        data.put("expensePending", expensePending);
        data.put("purchaseAmountCents", purchaseCents == null ? null : Long.toString(purchaseCents));
        data.put("state", "accrued");
        data.put("documentNo", "物资流水#" + row.get("document_no"));
        data.put("project", row.get("project"));
        data.put("employeeCode", row.get("employee_code"));
        data.put("employeeName", row.get("employee_name"));
        data.put("location", row.get("location"));
        return data;
    }

    private static Map<String, Object> balance(Map<String, Object> row, Long cents, boolean pending) {
        var data = new LinkedHashMap<String, Object>();
        data.put("id", row.get("id").toString());
        data.put("materialId", row.get("material_id").toString());
        data.put("stockId", row.get("id").toString());
        data.put("itemName", row.get("item_name"));
        data.put("specification", row.get("specification"));
        data.put("unit", row.get("unit"));
        data.put("category", row.get("category"));
        data.put("quantity", quantity(number(row.get("qty_m"))));
        data.put("amountCents", cents == null ? null : Long.toString(cents));
        data.put("amountPending", pending);
        data.put("warehouse", row.get("warehouse"));
        data.put("batch", row.get("batch"));
        data.put("location", row.get("location"));
        data.put("expiryDate", row.get("expiry_date"));
        data.put("region", row.get("region"));
        return data;
    }

    private static String quantity(long milliunits) {
        return BigDecimal.valueOf(milliunits, 3).stripTrailingZeros().toPlainString();
    }

    private static long number(Object value) {
        try { return new BigDecimal(value.toString()).longValueExact(); }
        catch (RuntimeException e) { throw new ServiceException("物资台账编号或数量无效", 422); }
    }

    private static long boundedAdd(long total, long value) {
        try {
            long result = Math.addExact(total, value);
            if (result < 0 || result > MAX_CENTS) throw new ArithmeticException();
            return result;
        } catch (ArithmeticException e) { throw new ServiceException("物资台账金额或数量超出上限", 422); }
    }

    private void saveShared(Key key, Snapshot snapshot) {
        if (redis == null) return;
        try {
            byte[] json = JSON.toJSONString(snapshot).getBytes(StandardCharsets.UTF_8);
            var out = new ByteArrayOutputStream();
            try (var gz = new GZIPOutputStream(out)) { gz.write(json); }
            if (out.size() > MAX_REDIS_PAYLOAD_BYTES) return;
            redis.opsForValue().set(redisKey(key), Base64.getEncoder().encodeToString(out.toByteArray()), SNAPSHOT_TTL);
        } catch (RuntimeException | IOException ignored) {
            // Fall back to process-local snapshot cache if Redis is unavailable.
        }
    }

    private Snapshot loadShared(Key key) {
        if (redis == null) return null;
        try {
            String encoded = redis.opsForValue().get(redisKey(key));
            if (encoded == null || encoded.isEmpty()) return null;
            byte[] compressed = Base64.getDecoder().decode(encoded);
            var out = new ByteArrayOutputStream();
            try (var gz = new GZIPInputStream(new ByteArrayInputStream(compressed))) { gz.transferTo(out); }
            return JSON.parseObject(out.toString(StandardCharsets.UTF_8), Snapshot.class);
        } catch (RuntimeException | IOException ignored) {
            return null;
        }
    }

    private static String redisKey(Key key) {
        return "labos:ledger:snapshot:" + key.credential() + ":" + key.snapshot();
    }

    private record Key(String credential, String snapshot) {}
    private record Row(long id, Map<String, Object> data) {}
    private record Snapshot(List<Row> movements, List<Row> balances, String firstMonth, String throughMonth,
            String asOfDate, int purchaseCount, long purchaseTotalCents, int pendingPurchaseCount,
            long knownAmountCents, String pendingQuantity, int pendingBatchCount, Instant expires) {}
}
