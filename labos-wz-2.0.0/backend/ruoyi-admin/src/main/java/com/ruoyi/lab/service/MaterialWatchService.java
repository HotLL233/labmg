package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;

import java.time.LocalDate;
import java.time.ZoneId;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.node.ObjectNode;

@Service
public class MaterialWatchService {
    static final ZoneId ZONE=ZoneId.of("Asia/Shanghai");
    private static final String VIEW="""
        SELECT w.warning_key AS id,w.kind,w.stock_id AS "stockId",w.material_id AS "catalogId",m.name,m.specification AS spec,m.unit,
               m.category_id AS "categoryId",s.region_id AS "regionId",s.batch,s.warehouse,s.location,s.expiry_date::text AS "expiryDate",
               coalesce(s.expiry_date<=?,false) AS expired,w.qty_m AS "qtyM",w.inbound_on::text AS "inboundOn",
               w.due_on::text AS "dueOn",action.action,action.note,action.reminder_on::text AS "reminderOn",
               coalesce(action.reminder_on,w.due_on) AS next_due,linked.id AS "requestId",linked.status AS "requestStatus"
        FROM lab_material_watch_candidates w JOIN lab_stock s ON s.id=w.stock_id JOIN lab_material m ON m.id=w.material_id
        LEFT JOIN LATERAL (SELECT a.action,a.note,a.reminder_on,a.original_due FROM lab_material_watch_action a WHERE a.warning_key=w.warning_key ORDER BY a.id DESC LIMIT 1) action
          ON action.original_due IS NOT DISTINCT FROM w.due_on
        LEFT JOIN LATERAL (SELECT r.id,r.status FROM lab_request_line l JOIN lab_request r ON r.id=l.request_id
          WHERE l.watch_key=w.warning_key AND r.status<>'cancelled' AND l.qty_m>l.received_m+l.closed_m ORDER BY r.id DESC LIMIT 1) linked ON true
        """;
    private static final String VISIBLE="""
        (expired OR action IS NULL OR action IN ('review','hold') OR (action='defer' AND next_due<=?))
        AND (expired OR next_due IS NULL OR next_due<=?)
        """;
    private static final String HELD="""
        EXISTS (SELECT 1 FROM (SELECT DISTINCT ON (a.warning_key) a.action FROM lab_material_watch_action a
          WHERE a.stock_id=$STOCK AND a.action IN ('usable','hold') AND a.warning_key NOT LIKE 'low-%'
          ORDER BY a.warning_key,a.id DESC) latest WHERE latest.action='hold')
        """;
    private final JdbcTemplate db;
    public MaterialWatchService(JdbcTemplate db){this.db=db;}

    public Map<String,Object> settings(){
        var values=db.queryForMap("""
            SELECT idle_days AS "idleDays",near_days AS "nearDays",push_enabled AS "pushEnabled",push_day AS "pushDay",
                   to_char(push_time,'HH24:MI') AS "pushTime",version,robot_enabled AS "robotEnabled",robot_token IS NOT NULL AS "robotConfigured"
            FROM lab_material_watch_settings WHERE id=1
            """);
        values.put("rules",db.queryForList("""
            SELECT rule.kind,rule.target_id AS "targetId",rule.idle_days AS "idleDays",coalesce(m.name,c.name) AS name
            FROM lab_material_watch_rule rule LEFT JOIN lab_material m ON rule.kind='catalog' AND rule.target_id=m.id
            LEFT JOIN lab_material_category c ON rule.kind='category' AND rule.target_id=c.id ORDER BY rule.kind,name,rule.target_id
            """));
        return values;
    }

    @Transactional public Map<String,Object> saveSettings(ObjectNode body){
        Integer idle=body.hasNonNull("idleDays")?bounded(body,"idleDays",1,3650):null;
        int near=bounded(body,"nearDays",0,90),day=bounded(body,"pushDay",1,31);
        String time=text(body,"pushTime",5,false);
        if(!time.matches("(?:[01][0-9]|2[0-3]):[0-5][0-9]")||!body.path("pushEnabled").isBoolean())throw bad("推送时间或开关无效");
        if(db.update("UPDATE lab_material_watch_settings SET idle_days=?,near_days=?,push_enabled=?,push_day=?,push_time=?::time,version=version+1 WHERE id=1 AND version=?",
            idle,near,body.get("pushEnabled").booleanValue(),day,time,integer(body.get("version"),"配置版本"))!=1)throw conflict("配置已修改，请刷新");
        return settings();
    }

    @Transactional public Map<String,Object> rule(String kind,long target,ObjectNode body){
        String table=switch(kind){case "catalog"->"lab_material";case "category"->"lab_material_category";default->throw bad("规则范围无效");};
        if(db.queryForObject("SELECT count(*) FROM "+table+" WHERE id=?",Long.class,target)!=1)throw bad("规则目标不存在");
        if(body.hasNonNull("idleDays"))db.update("""
            INSERT INTO lab_material_watch_rule(kind,target_id,idle_days) VALUES(?,?,?)
            ON CONFLICT(kind,target_id) DO UPDATE SET idle_days=excluded.idle_days
            """,kind,target,bounded(body,"idleDays",1,3650));
        else db.update("DELETE FROM lab_material_watch_rule WHERE kind=? AND target_id=?",kind,target);
        return settings();
    }

    public Map<String,Object> warnings(LocalDate today,LocalDate through,int page,int size,boolean privateDetails,boolean includeUpcomingDeferrals){
        if(page<1||page>1000000||size<1||size>200)throw bad("分页范围无效");
        String from=" FROM ("+VIEW+") candidates WHERE "+VISIBLE;
        LocalDate deferredThrough=includeUpcomingDeferrals?through:today;
        long total=db.queryForObject("SELECT count(*)"+from,Long.class,today,deferredThrough,through);
        var items=db.queryForList("SELECT *"+from+" ORDER BY expired DESC,next_due NULLS FIRST,id LIMIT ? OFFSET ?",today,deferredThrough,through,size,(page-1L)*size);
        for(var row:items){row.put("requested",row.get("requestId")!=null);if(!privateDetails){row.remove("requestId");row.remove("requestStatus");row.remove("note");}}
        return Map.of("items",items,"total",total);
    }

    public Map<String,Object> warnings(int page,int size,boolean privateDetails){
        LocalDate today=LocalDate.now(ZONE);
        int near=db.queryForObject("SELECT near_days FROM lab_material_watch_settings WHERE id=1",Integer.class);
        return warnings(today,today.plusDays(near),page,size,privateDetails,false);
    }

    static void verifyKey(String key){if(key==null||!key.matches("(?:idle|unknown|unknown-stock|expiry|low)-[1-9][0-9]{0,18}"))throw bad("预警编号无效");}

    public Map<String,Object> candidate(String key){
        verifyKey(key);
        var rows=db.queryForList("SELECT * FROM ("+VIEW+") candidates WHERE id=?",LocalDate.now(ZONE),key);
        if(rows.size()!=1)throw conflict("该预警已变化，请刷新清单");
        return rows.getFirst();
    }

    public void bind(String key,Long catalog){
        verifyKey(key);
        db.queryForList("SELECT pg_advisory_xact_lock(hashtextextended(?,63021))",key);
        var row=candidate(key);
        if(!Objects.equals(row.get("catalogId"),catalog))throw bad("预警与所选物资不匹配");
        if(row.get("requestId")!=null)throw conflict("该预警已关联申报，请刷新清单");
        int near=db.queryForObject("SELECT near_days FROM lab_material_watch_settings WHERE id=1",Integer.class);
        var today=LocalDate.now(ZONE);
        if(db.queryForObject("SELECT count(*) FROM ("+VIEW+") candidates WHERE id=? AND "+VISIBLE,Long.class,today,key,today,today.plusDays(near))!=1)throw conflict("该预警当前不可申报，请刷新清单");
    }

    public Map<String,Object> referencePrice(Long catalog){
        if(catalog==null)return Map.of("state","unavailable","qtyM",0);
        var values=db.queryForMap("""
            SELECT coalesce(sum(s.qty_m),0) AS "qtyM",coalesce(bool_or($PENDING),false) AS pending,
                   round(sum(s.amount_cents)*10.0/nullif(sum(s.qty_m),0),4) AS price
            FROM lab_material ref JOIN lab_material m ON m.active AND lower(btrim(m.name))=lower(btrim(ref.name))
              AND lower(btrim(m.specification))=lower(btrim(ref.specification)) AND lower(btrim(m.unit))=lower(btrim(ref.unit))
              AND m.tracking_mode=ref.tracking_mode
            JOIN lab_stock s ON s.material_id=m.id AND s.qty_m>0
            WHERE ref.id=? AND ref.active AND (s.expiry_date IS NULL OR s.expiry_date>?)
              AND NOT $HELD
            """.replace("$PENDING",MaterialPendingImpact.stock("s.id")).replace("$HELD",HELD.replace("$STOCK","s.id")),catalog,LocalDate.now(ZONE));
        var result=new LinkedHashMap<String,Object>();
        result.put("qtyM",values.get("qtyM"));
        String state=values.get("price")==null?"unavailable":Boolean.TRUE.equals(values.get("pending"))?"pending":"priced";
        result.put("state",state);
        if(state.equals("priced"))result.put("price",values.get("price").toString());
        return result;
    }

    static boolean held(JdbcTemplate db,long stock){
        return Boolean.TRUE.equals(db.queryForObject("SELECT "+HELD.replace("$STOCK","?"),Boolean.class,stock));
    }

    @Transactional public void handle(String key,ObjectNode body){
        verifyKey(key);
        db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");
        db.queryForList("SELECT pg_advisory_xact_lock(hashtextextended(?,63021))",key);
        var row=candidate(key);
        String action=text(body,"action",10,false),note=text(body,"note",500,false);
        if(!Set.of("defer","usable","review","hold").contains(action))throw bad("处理结果无效");
        if("hold".equals(action)&&"low".equals(row.get("kind")))throw bad("低库存是物资级预警，不能标记单一批次待处置");
        if("usable".equals(action)&&Boolean.TRUE.equals(row.get("expired")))throw bad("已到期物资不能直接确认为可用");
        LocalDate reminder="defer".equals(action)?MaterialPosting.date(body.get("reminderOn"),false):null;
        if(reminder!=null&&!reminder.isAfter(LocalDate.now(ZONE)))throw bad("新提醒日期必须晚于今天");
        LocalDate original=row.get("dueOn")==null?null:LocalDate.parse(row.get("dueOn").toString());
        db.update("INSERT INTO lab_material_watch_action(warning_key,stock_id,action,original_due,reminder_on,note,actor_id) VALUES(?,?,?,?,?,?,?)",
            key,row.get("stockId"),action,original,reminder,note,actor());
    }

    public List<Map<String,Object>> actions(Long stock,boolean deferred){
        return db.queryForList("""
            SELECT a.id,a.warning_key AS "warningId",m.name,m.specification AS spec,s.batch,a.action,a.note,
                   a.original_due::text AS "dueOn",a.reminder_on::text AS "reminderOn",
                   u.nick_name AS actor,a.created_at::text AS "createdAt"
            FROM lab_material_watch_action a JOIN lab_stock s ON s.id=a.stock_id JOIN lab_material m ON m.id=s.material_id
            JOIN sys_user u ON u.user_id=a.actor_id
            """+(deferred?" WHERE a.action='defer'":" WHERE a.stock_id=?")+" ORDER BY a.id DESC LIMIT 200",deferred?new Object[0]:new Object[]{stock});
    }

    public Map<String,Object> history(long stock,int page){
        if(stock<1||page<1||page>1000000)throw bad("库存或页码无效");
        var items=db.queryForList("""
            SELECT event,date::text,qty_m AS "qtyM",opened::text,location,note,issue_id AS "issueId",request_id AS "requestId"
            FROM (
                SELECT m.id,0 AS priority,coalesce(a.kind,split_part(m.source,':',1)) AS event,m.created_at AS recorded,
                       coalesce(a.event_date,r.event_date,op.event_date,cast(timezone('Asia/Shanghai',m.created_at) AS date)) AS date,
                       m.qty_m,coalesce(a.return_opened_on,a.bottle_opened_on) AS opened,m.location_snapshot AS location,
                       coalesce(a.reason,'') AS note,coalesce(a.issue_id,i.issue_id) AS issue_id,l.request_id
                FROM lab_movement m LEFT JOIN lab_stock_adjustment a ON a.movement_id=m.id
                LEFT JOIN lab_issue_item i ON i.movement_id=m.id LEFT JOIN lab_receipt r ON m.source=concat('receipt:',r.id)
                LEFT JOIN lab_request_line l ON l.id=r.line_id LEFT JOIN lab_opening_item oi ON oi.movement_id=m.id
                LEFT JOIN lab_opening op ON op.id=oi.opening_id WHERE m.stock_id=?
                UNION ALL
                SELECT a.id,1,a.action,a.created_at,cast(timezone('Asia/Shanghai',a.created_at) AS date),
                       NULL,NULL,'',concat(a.note,CASE WHEN a.reminder_on IS NOT NULL THEN concat(' · 延至 ',a.reminder_on) ELSE '' END),NULL,NULL
                FROM lab_material_watch_action a WHERE a.stock_id=?
            ) events ORDER BY recorded DESC,priority DESC,id DESC LIMIT 20 OFFSET ?
            """,stock,stock,(page-1L)*20);
        long total=db.queryForObject("SELECT (SELECT count(*) FROM lab_movement WHERE stock_id=?)+(SELECT count(*) FROM lab_material_watch_action WHERE stock_id=?)",Long.class,stock,stock);
        return Map.of("items",items,"total",total);
    }

    static int bounded(ObjectNode body,String field,int min,int max){
        var value=body.path(field);if(!value.isIntegralNumber()||!value.canConvertToInt()||value.intValue()<min||value.intValue()>max)throw bad("数值必须在 "+min+" 至 "+max+" 之间");
        return value.intValue();
    }
}
