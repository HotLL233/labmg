package com.ruoyi.lab.service;

import com.ruoyi.common.exception.ServiceException;
import java.math.BigDecimal;
import java.time.LocalDate;
import java.time.ZoneOffset;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.node.ObjectNode;

@Service
public class LabUiConfigService {
    public enum Panel {
        nav("lab_ui_nav"), dashboard("lab_dashboard");
        final String table;
        Panel(String table) { this.table = table; }
    }
    private static final Set<String> RESERVED = Set.of("permissions", "people", "trash", "datahub");
    private final JdbcTemplate db;
    private final RecordService records;
    public LabUiConfigService(JdbcTemplate db, RecordService records) { this.db = db; this.records = records; }

    public List<Map<String,Object>> list(Panel panel) {
        return db.queryForList("SELECT * FROM " + panel.table + " ORDER BY sort_order,key");
    }
    public Map<String,Object> row(Panel panel, String key, boolean lock) {
        var rows = db.queryForList("SELECT * FROM " + panel.table + " WHERE key=?" + (lock ? " FOR UPDATE" : ""), key);
        if (rows.isEmpty()) throw new ServiceException("配置项不存在",404);
        return rows.getFirst();
    }
    private static String field(ObjectNode body, String key, Map<String,Object> old, String fallback, int max) {
        String value = RecordService.text(body,key,(String)old.getOrDefault(key,fallback));
        if (value.codePointCount(0,value.length()) > max) throw RecordService.bad(key + "过长");
        return value;
    }
    private static int visible(ObjectNode body, int fallback) {
        var n = body.get("visible");
        if (n == null) return fallback;
        if (n.isBoolean()) return n.booleanValue() ? 1 : 0;
        if (n.isIntegralNumber() && n.canConvertToInt() && (n.intValue()==0 || n.intValue()==1)) return n.intValue();
        throw RecordService.bad("显示标记无效");
    }
    @Transactional
    public Map<String,Object> save(Panel panel, String key, ObjectNode body) {
        lockPanel(panel);
        boolean create = key == null;
        var old = create ? Map.<String,Object>of() : row(panel,key,true);
        if (create) {
            key = RecordService.text(body,"key","").strip().toLowerCase(Locale.ROOT);
            if (panel != Panel.nav || !key.matches("[a-z0-9_-]{1,100}")) throw RecordService.bad("菜单标识无效");
        }
        String label = field(body,"label",old,"",200).strip(), desc = field(body,"description",old,"",1000);
        if (label.isEmpty()) throw RecordService.bad("名称不能为空");
        var order = body.get("sort_order");
        if (order!=null && (!order.isIntegralNumber() || !order.canConvertToInt())) throw RecordService.bad("排序须为整数");
        int sort = order==null ? (int)old.getOrDefault("sort_order",999) : order.intValue();
        int show = visible(body,(int)old.getOrDefault("visible",1));
        if (panel == Panel.nav) {
            String icon = field(body,"icon",old,"□",4), target = field(body,"target",old,"dashboard",32);
            if (!RecordAccess.SECTIONS.containsKey(target) && !Set.of("dashboard","datahub","management","permissions","trash","audit").contains(target))
                throw RecordService.bad("菜单目标无效");
            if (RESERVED.contains(key)) show = 0;
            if (create) db.update("INSERT INTO lab_ui_nav(key,label,icon,description,target,sort_order,visible) VALUES(?,?,?,?,?,?,?)",key,label,icon,desc,target,sort,show);
            else db.update("UPDATE lab_ui_nav SET label=?,icon=?,description=?,target=?,sort_order=?,visible=? WHERE key=?",label,icon,desc,target,sort,show,key);
        } else {
            db.update("UPDATE lab_dashboard SET label=?,description=?,sort_order=?,visible=? WHERE key=?",label,desc,sort,show,key);
        }
        records.event(create?"CREATE":"UPDATE",entity(panel),0,key);
        return row(panel,key,false);
    }
    private static String entity(Panel panel) { return panel == Panel.nav ? "nav_items" : "dashboard_items"; }
    // Serialize config writers with factory reset, including concurrently inserted custom rows.
    private void lockPanel(Panel panel) {
        db.queryForList("SELECT pg_advisory_xact_lock(74231,?)",panel == Panel.nav ? 1 : 2);
    }

    @Transactional
    public void removeNav(String key) {
        lockPanel(Panel.nav);
        if (Set.of("dashboard","permissions").contains(key)) throw RecordService.bad("工作台和权限管理菜单不可删除");
        if (db.update("DELETE FROM lab_ui_nav WHERE key=?",key)==0) throw new ServiceException("菜单不存在",404);
        records.event("DELETE",entity(Panel.nav),0,key);
    }
    @Transactional
    public List<Map<String,Object>> reset(Panel panel) {
        lockPanel(panel);
        db.update("DELETE FROM " + panel.table);
        db.update("INSERT INTO " + panel.table + " SELECT * FROM " + panel.table + "_defaults");
        records.event("RESET",entity(panel),0,"恢复默认");
        return list(panel);
    }

    public Map<String,Object> dashboard() {
        var totals = new TreeMap<String,Long>();
        RecordAccess.SECTIONS.keySet().forEach(m -> totals.put(m,0L));
        // W6 can be installed before W5. An absent record store is empty, not an excuse to ignore record ACLs.
        if (!RecordAccess.has("records:read") || !records.storePresent())
            return Map.of("totals",totals,"finance",Map.of("income",0,"expense",0),"warnings",0);
        LocalDate until = LocalDate.now(ZoneOffset.UTC).plusDays(30);
        return db.query("SELECT module,section,data,amount_cents,due_date FROM lab_record WHERE deleted_at IS NULL", rs -> {
            long warnings = 0;
            BigDecimal income = BigDecimal.ZERO, expense = BigDecimal.ZERO;
            while (rs.next()) {
                String module = rs.getString("module");
                var data = RecordService.object(rs.getString("data"));
                if (!RecordAccess.allowed(module,rs.getString("section"),data,"read")) continue;
                totals.merge(module,1L,Long::sum);
                if (module.equals("finance")) {
                    var amount = BigDecimal.valueOf(rs.getLong("amount_cents"),2);
                    switch (data.path("direction").asString("")) {
                        case "收入" -> income = income.add(amount);
                        case "支出" -> expense = expense.add(amount);
                    }
                }
                var due = rs.getObject("due_date",LocalDate.class);
                if (due != null && due.isBefore(until)) warnings++;
            }
            return Map.of("totals",totals,"finance",Map.of("income",income,"expense",expense),"warnings",warnings);
        });
    }
}
