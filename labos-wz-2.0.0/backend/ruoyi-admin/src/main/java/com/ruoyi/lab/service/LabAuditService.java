package com.ruoyi.lab.service;

import com.ruoyi.common.exception.ServiceException;
import java.sql.Timestamp;
import java.time.LocalDate;
import java.time.ZoneOffset;
import java.time.format.DateTimeFormatter;
import java.time.format.DateTimeParseException;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Isolation;
import org.springframework.transaction.annotation.Transactional;
import org.springframework.util.MultiValueMap;

@Service
public class LabAuditService {
    private static final int MAX = 500;
    private static final DateTimeFormatter UTC = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm:ss").withZone(ZoneOffset.UTC);
    private final JdbcTemplate db;
    public LabAuditService(JdbcTemplate db) { this.db = db; }

    private static void entityFilter(String entity,List<String> terms,List<Object> args) {
        if (entity != null && !entity.isEmpty()) {
            if (entity.isBlank() || entity.length()>100) throw RecordService.bad("审计对象无效");
            terms.add("entity=?"); args.add(entity);
        }
    }
    private static String where(List<String> terms) { return terms.isEmpty()?"":" WHERE " + String.join(" AND ",terms); }

    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Object list(String entity,String entityId,Integer page,Integer pageSize) {
        boolean paged = page != null || pageSize != null;
        int number = page == null ? 1 : page, size = pageSize == null ? (paged ? 20 : MAX) : pageSize;
        if (number<1 || size<1 || size>MAX) throw RecordService.bad("页码须为正数，每页1至500条");
        var terms = new ArrayList<String>(); var args = new ArrayList<Object>();
        entityFilter(entity,terms,args);
        if (entityId != null && !entityId.isEmpty()) { terms.add("entity_id=?"); args.add(entityId); }
        String from = " FROM lab_audit_event" + where(terms);
        long total = paged ? db.queryForObject("SELECT count(*)"+from,Long.class,args.toArray()) : 0;
        args.add(size); args.add((number-1L)*size);
        var items = db.query("SELECT id,created_at,user_id,display_name,action,entity,entity_id,detail"+from+" ORDER BY created_at DESC,id DESC LIMIT ? OFFSET ?", (rs,n) -> {
            String key=rs.getString("entity_id"); Object id=key;
            try { id=Long.valueOf(key); } catch (NumberFormatException ignored) { /* Preserve historical natural keys. */ }
            return Map.of("id",rs.getLong("id"),"created_at",UTC.format(rs.getTimestamp("created_at").toInstant()),
                "user_id",rs.getLong("user_id"),"display_name",rs.getString("display_name"),"action",rs.getString("action"),
                "entity",rs.getString("entity"),"entity_id",id,"detail",rs.getString("detail"));
        },args.toArray());
        return paged ? Map.of("items",items,"total",total,"page",number,"pageSize",size) : items;
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> operations(int page,int size) {
        if(page<1||size<1||size>100)throw RecordService.bad("页码须为正数，每页1至100条");
        long total=db.queryForObject("SELECT count(*) FROM sys_oper_log WHERE oper_url LIKE '/api/lab/%'",Long.class);
        var items=db.queryForList("SELECT oper_id AS id,coalesce(to_char(oper_time,'YYYY-MM-DD HH24:MI:SS'),'') AS created_at,coalesce(oper_name,'') AS username,coalesce(title,'') AS title,coalesce(request_method,'') AS method,coalesce(oper_url,'') AS path,status FROM sys_oper_log WHERE oper_url LIKE '/api/lab/%' ORDER BY oper_time DESC,oper_id DESC LIMIT ? OFFSET ?",size,(page-1L)*size);
        return Map.of("items",items,"total",total,"page",page,"pageSize",size);
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> logins(int page,int size) {
        if(page<1||size<1||size>100)throw RecordService.bad("页码须为正数，每页1至100条");
        long total=db.queryForObject("SELECT count(*) FROM sys_logininfor",Long.class);
        var items=db.queryForList("SELECT info_id AS id,coalesce(to_char(login_time,'YYYY-MM-DD HH24:MI:SS'),'') AS created_at,coalesce(user_name,'') AS username,coalesce(ipaddr,'') AS ip,status FROM sys_logininfor ORDER BY login_time DESC,info_id DESC LIMIT ? OFFSET ?",size,(page-1L)*size);
        return Map.of("items",items,"total",total,"page",page,"pageSize",size);
    }
    public void remove(long id) {
        if (db.update("DELETE FROM lab_audit_event WHERE id=?",id)==0) throw new ServiceException("审计日志不存在",404);
    }
    public int clear(MultiValueMap<String,String> filters) {
        // No parameters means an explicit clear-all in the Art dialog. Never widen a malformed/unknown filter to all.
        for (var f : filters.entrySet()) if (!Set.of("entity","before").contains(f.getKey()) || f.getValue().size()!=1 || f.getValue().getFirst().isBlank())
            throw RecordService.bad("日志清理筛选无效");
        var terms=new ArrayList<String>(); var args=new ArrayList<Object>();
        entityFilter(filters.getFirst("entity"),terms,args);
        if (filters.containsKey("before")) {
            String before=filters.getFirst("before");
            if (!before.matches("[0-9]{4}-[0-9]{2}-[0-9]{2}")) throw RecordService.bad("截止日期须为YYYY-MM-DD");
            try { args.add(Timestamp.from(LocalDate.parse(before).plusDays(1).atStartOfDay(ZoneOffset.UTC).toInstant())); }
            catch (DateTimeParseException e) { throw RecordService.bad("截止日期无效"); }
            terms.add("created_at<?");
        }
        return db.update("DELETE FROM lab_audit_event"+where(terms),args.toArray());
    }
}
