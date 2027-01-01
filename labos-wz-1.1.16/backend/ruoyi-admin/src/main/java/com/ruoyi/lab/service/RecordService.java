package com.ruoyi.lab.service;

import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import java.math.BigDecimal;
import java.time.LocalDate;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Isolation;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.core.JsonToken;
import tools.jackson.core.StreamReadFeature;
import tools.jackson.databind.JsonNode;
import tools.jackson.databind.json.JsonMapper;
import tools.jackson.databind.util.RawValue;

@Service
public class RecordService {
    static final JsonMapper JSON=JsonMapper.builder().enable(StreamReadFeature.STRICT_DUPLICATE_DETECTION).build();
    private static final String CALIBRATION_FIELDS = "c.outcome AS current_outcome,c.ended_at AS current_ended,c.next_due_on::text AS current_due";
    private final JdbcTemplate db;
    public RecordService(JdbcTemplate db) {this.db=db;}
    static ServiceException bad(String s){return new ServiceException(s,400);}
    static ServiceException missing(){return new ServiceException("记录不存在或已删除",404);}
    static String text(JsonNode n,String key,String fallback){if(!n.has(key))return fallback;JsonNode v=n.get(key);if(!v.isString())throw bad(key+"须为文本");return v.stringValue();}
    private static LocalDate date(String s){try{return s==null||s.isBlank()?null:LocalDate.parse(s);}catch(RuntimeException e){throw bad("日期格式应为YYYY-MM-DD");}}
    private static long scaled(JsonNode x,int places,long fallback){if(x==null)return fallback;try{if(!x.isString()&&!x.isNumber())throw new NumberFormatException();String str=x.asString();long v=new BigDecimal(str.isBlank()?"0":str).movePointRight(places).longValueExact();if(v < -9007199254740991L||v>9007199254740991L)throw new ArithmeticException();return v;}catch(RuntimeException e){throw bad("数量或金额精度/范围无效");}}
    static JsonNode object(String raw){try{var n=JSON.readTree(raw);if(n==null||!n.isObject())throw bad("需要JSON对象");return n;}catch(ServiceException e){throw e;}catch(RuntimeException e){throw bad("无效或重复的JSON字段");}}
    private static Map<String,String> values(String raw) {
        var fields=new LinkedHashMap<String,String>();try(var p=JSON.createParser(raw)) {
            if(p.nextToken()!=JsonToken.START_OBJECT)throw bad("需要JSON对象");
            while(p.nextToken()==JsonToken.PROPERTY_NAME){String k=p.currentName();p.nextToken();int start=(int)p.currentTokenLocation().getCharOffset();p.skipChildren();
                // String tokens may be consumed lazily; materialize before reading the final offset.
                if(p.currentToken()==JsonToken.VALUE_STRING)p.getString();int end=(int)p.currentLocation().getCharOffset();fields.put(k,raw.substring(start,end));}
            if(p.nextToken()!=null)throw bad("请求包含多余JSON");return fields;
        }catch(ServiceException e){throw e;}catch(RuntimeException e){throw bad("无法读取记录扩展字段");}
    }
    private static String data(String raw,String old){String v=values(raw).get("data");if(v==null)return old;var n=object(v);StringJoiner add=new StringJoiner(",");
        if(!old.equals("{}")) values(old).forEach((k,val)->{if(!n.has(k))add.add(JSON.writeValueAsString(k)+":"+val);});
        if(add.length()==0)return v;return v.substring(0,v.lastIndexOf('}'))+(n.size()>0?",":"")+add+"}";
    }
    public void event(String action,String entity,Object id,String detail){db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) VALUES(?,?,?,?,?,?)",action,entity,String.valueOf(id),SecurityUtils.getUserId(),SecurityUtils.getLoginUser().getUser().getNickName(),detail);}
    boolean storePresent(){return Boolean.TRUE.equals(db.queryForObject("SELECT to_regclass('public.lab_record') IS NOT NULL",Boolean.class));}
    Map<String,Object> row(long id,boolean deleted,boolean lock){if(deleted&&!storePresent())throw missing();var rows=db.queryForList("SELECT * FROM lab_record WHERE id=? AND deleted_at IS "+(deleted?"NOT NULL":"NULL")+(lock?" FOR UPDATE":""),id);if(rows.isEmpty())throw missing();return rows.getFirst();}
    public boolean may(Map<String,Object> r,String act){return RecordAccess.allowed((String)r.get("module"),(String)r.get("section"),object((String)r.get("data")),act);}
    public void check(Map<String,Object> row,String action){if(!may(row,action))throw RecordAccess.denied();}
    public Map<String,Object> visible(Map<String,Object> orig){var r=new LinkedHashMap<>(orig);long q=((Number)r.remove("quantity_m")).longValue(),a=((Number)r.remove("amount_cents")).longValue();r.put("quantity",BigDecimal.valueOf(q,3));
        if(!"materials".equals(r.get("module"))||RecordAccess.has("materials:amount:read")){r.put("amount",BigDecimal.valueOf(a,2));r.put("data",new RawValue((String)r.get("data")));}else r.put("data",Map.of());
        r.put("due_date",Objects.toString(r.get("due_date"),""));return r;}
    private Map<String,Object> present(Map<String,Object> row, boolean calibrationAllowed, LocalDate today) {
        var result = visible(row);
        result.remove("current_outcome"); result.remove("current_ended"); result.remove("current_due");
        if (!"assets".equals(row.get("module"))) return result;
        boolean managed = row.get("current_outcome") != null;
        if (!calibrationAllowed) {
            result.put("calibration", Map.of("status", "hidden", "date", "", "source", "none"));
            return result;
        }
        boolean attention = managed && (row.get("current_ended") != null || !"pass".equals(row.get("current_outcome")));
        String value = managed ? Objects.toString(row.get("current_due"), "") : object((String) row.get("data")).path("calibration_due").asString("");
        LocalDate due = null;
        if (!attention && value.matches("[0-9]{4}-[0-9]{2}-[0-9]{2}")) {
            try { due = LocalDate.parse(value); } catch (java.time.format.DateTimeParseException ignored) { }
        }
        String status = "retired".equals(row.get("section")) ? "retired" : attention ? "attention" : due == null ? "missing"
            : due.isBefore(today) ? "overdue" : due.isAfter(today.plusDays(30)) ? "scheduled" : "upcoming";
        result.put("calibration", Map.of("status", status, "date", due == null ? "" : due.toString(),
            "source", managed ? "history" : due == null ? "none" : "legacy"));
        return result;
    }
    public List<Map<String,Object>> list(String m,String q,String from,String to,boolean deleted){
        RecordAccess.require("records:read");Collection<String> modules;
        if(m==null||m.isEmpty())modules=RecordAccess.SECTIONS.keySet().stream().filter(k->RecordAccess.module(k,"read")).toList();
        else {if(!RecordAccess.SECTIONS.containsKey(m))throw bad("无效记录模块");if(!RecordAccess.module(m,"read"))throw RecordAccess.denied();modules=List.of(m);}
        if(modules.isEmpty())return List.of();var args=new ArrayList<Object>(modules);
        boolean calibrationAllowed = modules.contains("assets") && AssetServiceHistory.permitted("calibration", "read");
        String projection = calibrationAllowed && !deleted ? ","+CALIBRATION_FIELDS+" FROM lab_record r LEFT JOIN lab_asset_service_event c ON c.asset_id=r.id AND c.is_current" : " FROM lab_record r";
        String sql="SELECT r.*"+projection+" WHERE deleted_at IS "+(deleted?"NOT NULL":"NULL")+" AND module IN ("+String.join(",",Collections.nCopies(modules.size(),"?"))+")";
        if(q!=null&&!q.isBlank()){
            sql+=" AND (strpos(lower(title),lower(?))>0 OR strpos(lower(code),lower(?))>0 OR strpos(lower(category),lower(?))>0 OR strpos(lower(owner),lower(?))>0";
            for(int index=0;index<4;index++)args.add(q);
            if(modules.contains("assets")){sql+=" OR (module='assets' AND strpos(lower(data::json->>'asset_no'),lower(?))>0)";args.add(q);}
            sql+=")";
        }
        if(date(from)!=null){sql+=" AND r.created_at>=?::date";args.add(date(from));}if(date(to)!=null){sql+=" AND r.created_at<(?::date + 1)";args.add(date(to));}
        LocalDate today = LocalDate.now(AssetServiceHistory.LAB_ZONE);
        return db.queryForList(sql+" ORDER BY "+(deleted?"deleted_at":"updated_at")+" DESC,r.id DESC",args.toArray()).stream()
            .filter(r->may(r,"read")).map(r->deleted ? visible(r) : present(r,calibrationAllowed,today)).toList();
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> read(long id){
        var record=row(id,false,false);check(record,"read");
        return presentOne(record);
    }
    private Map<String,Object> presentOne(Map<String,Object> record){
        boolean calibrationAllowed = "assets".equals(record.get("module")) && AssetServiceHistory.permitted("calibration", "read");
        if(calibrationAllowed) {
            var current=db.queryForList("SELECT "+CALIBRATION_FIELDS+" FROM lab_asset_service_event c WHERE c.asset_id=? AND c.is_current",record.get("id"));
            if(!current.isEmpty()) record.putAll(current.getFirst());
        }
        return present(record,calibrationAllowed,LocalDate.now(AssetServiceHistory.LAB_ZONE));
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public List<Map<String,Object>> assetHistory(long id) {
        var asset = row(id, false, false);
        if (!"assets".equals(asset.get("module"))) throw missing();
        check(asset, "read");
        var data = object((String) asset.get("data"));
        return db.queryForList("""
            SELECT e.id,e.stage,e.note,coalesce(u.nick_name,'') AS actor,e.created_at::text AS created_at
            FROM lab_asset_stage_event e LEFT JOIN sys_user u ON e.actor_id=u.user_id
            WHERE e.record_id=? ORDER BY e.id
            """, id).stream().filter(event -> RecordAccess.allowed("assets", (String) event.get("stage"), data, "read")).toList();
    }
    // Take the same quality lock as the trigger before locking individual rows. Concurrent promotions must not lock opposite rows first.
    private void qualityLock(String module){if("quality".equals(module))db.queryForList("SELECT pg_advisory_xact_lock(74228,1)");}
    @Transactional public Map<String,Object> save(Long id,String raw){
        if(raw==null||raw.length()>1024*1024)throw bad("记录正文过大或为空");JsonNode b=object(raw);
        qualityLock(id==null?text(b,"module",""):(String)row(id,false,false).get("module"));Map<String,Object> old=id==null?Map.of():row(id,false,true);
        if(id!=null){check(old,"write");var v=b.get("version");if(v==null||!v.isIntegralNumber()||!v.canConvertToInt())throw bad("请提供记录版本");if(v.intValue()!=(int)old.get("version"))throw new ServiceException("记录已被其他用户修改，请刷新",409);}
        String m=text(b,"module",(String)old.get("module"));if(m==null||!RecordAccess.SECTIONS.containsKey(m))throw bad("无效模块");
        if(id!=null&&!m.equals(old.get("module")))throw bad("不能更改记录模块"); if(!RecordAccess.module(m,"write"))throw RecordAccess.denied();
        String title=text(b,"title",Objects.toString(old.get("title"),"")).strip();if(title.isEmpty()||title.length()>500)throw bad("记录名称为空或过长");
        String category=text(b,"category",Objects.toString(old.get("category"),"")),code=text(b,"code",Objects.toString(old.get("code"),"")),status=text(b,"status",Objects.toString(old.get("status"),"草稿")),owner=text(b,"owner",Objects.toString(old.get("owner"),""));
        String payload=data(raw,Objects.toString(old.get("data"),"{}"));JsonNode j=object(payload);
        if(id!=null && m.equals("assets") && !Objects.equals(j.get("calibration_due"),object((String)old.get("data")).get("calibration_due")) &&
            Boolean.TRUE.equals(db.queryForObject("SELECT EXISTS (SELECT 1 FROM lab_asset_service_event WHERE asset_id=? AND is_current)",Boolean.class,id)))
            throw bad("已登记当前校准，原台账校准日期只读");
        if(m.equals("quality")&&j.has("is_current")&&!Set.of("","是","否").contains(text(j,"is_current","")))throw bad("当前显示版本须为是或否");
        if(m.equals("contracts")&&j.has("settlement_status")&&!Set.of("","未结算","部分结算","已结算").contains(text(j,"settlement_status","")))throw bad("合同结算状态无效");
        if(m.equals("templates")&&j.has("fields")){if(!j.get("fields").isArray())throw bad("模板字段须为文本数组");for(var f:j.get("fields"))if(!f.isString())throw bad("模板字段须为文本");}
        if(m.equals("archives")&&j.has("access_roles")) {String acl=text(j,"access_roles","");for(String role:acl.split(","))if(!role.isBlank()&&!role.strip().equals("ALL")&&db.queryForList("SELECT role_id FROM sys_role WHERE lower(role_key)=lower(?) AND del_flag='0'",role.strip()).isEmpty())throw bad("档案角色范围无效");}
        String sec=RecordAccess.section(m,category,j,text(b,"section",""));if(sec.isEmpty()&&id!=null&&!b.has("section")&&!b.has("data")&&!b.has("category"))sec=(String)old.get("section");
        if ("assets".equals(m) && sec.isEmpty()) sec = "filing";
        if(!RecordAccess.allowed(m,sec,j,"write"))throw RecordAccess.denied();
        LocalDate due=date(text(b,"due_date",Objects.toString(old.get("due_date"),"")));long qty=scaled(b.get("quantity"),3,((Number)old.getOrDefault("quantity_m",0L)).longValue()),amount=scaled(b.get("amount"),2,((Number)old.getOrDefault("amount_cents",0L)).longValue());
        boolean fresh=id==null;
        if(fresh)id=db.queryForObject("INSERT INTO lab_record(module,section,title,code,category,status,owner,due_date,amount_cents,quantity_m,data,created_by) VALUES(?,?,?,?,?,?,?,?,?,?,?,?) RETURNING id",Long.class,m,sec,title,code,category,status,owner,due,amount,qty,payload,SecurityUtils.getUserId());
        else db.update("UPDATE lab_record SET section=?,title=?,code=?,category=?,status=?,owner=?,due_date=?,amount_cents=?,quantity_m=?,data=?,version=version+1,updated_at=now() WHERE id=?",sec,title,code,category,status,owner,due,amount,qty,payload,id);
        if ("assets".equals(m)) {
            String note = j.path("event_note").asString("");
            if (fresh || !sec.equals(old.get("section")) || !note.equals(object((String) old.get("data")).path("event_note").asString(""))) {
                db.update("INSERT INTO lab_asset_stage_event(record_id,stage,note,actor_id) VALUES(?,?,?,?)",
                    id,sec,note,SecurityUtils.getUserId());
            }
        }
        event(fresh?"CREATE":"UPDATE","records",id,title);return presentOne(row(id,false,false));
    }
    @Transactional public Map<String,Object> remove(long id){var r=row(id,false,true);check(r,"delete");db.update("UPDATE lab_record SET deleted_at=now(),updated_at=now(),version=version+1 WHERE id=?",id);event("TRASH","records",id,(String)r.get("title"));return Map.of("ok",true,"id",id);}
    public List<Map<String,Object>> trash(){
        RecordAccess.require("trash:read");
        if (!RecordAccess.module("assets","read") || !storePresent()) return List.of();
        var assets = list("assets",null,null,null,true);
        if (!SecurityUtils.isAdmin()) return assets;
        var rows = new ArrayList<>(assets);
        rows.addAll(list("templates",null,null,null,true));
        return rows;
    }
    @Transactional public Map<String,Object> restore(long id){RecordAccess.require("trash:write");qualityLock((String)row(id,true,false).get("module"));var r=row(id,true,true);check(r,"write");db.update("UPDATE lab_record SET deleted_at=NULL,updated_at=now(),version=version+1 WHERE id=?",id);event("RESTORE","records",id,(String)r.get("title"));return Map.of("ok",true,"id",id,"version",(int)r.get("version")+1);}
    @Transactional public Map<String,Object> purge(long id){
        RecordAccess.require("trash:delete");
        var r=row(id,true,true);check(r,"delete");
        if("assets".equals(r.get("module")) && Boolean.TRUE.equals(db.queryForObject("SELECT EXISTS (SELECT 1 FROM lab_asset_service_event WHERE asset_id=?)",Boolean.class,id)))
            throw new ServiceException("设备有履历或证书，不能彻底删除；请恢复设备后办理报废/处置",409);
        db.update("DELETE FROM lab_record WHERE id=? AND deleted_at IS NOT NULL",id);
        // lab_record_file has ON DELETE CASCADE: content, metadata and the audit event commit together.
        event("PURGE","records",id,(String)r.get("title"));
        return Map.of("ok",true,"id",id);
    }
    @Transactional public Map<String,Object> importAsset(long id){var t=row(id,false,false);if(!"templates".equals(t.get("module")))throw missing();check(t,"read");
        var b=JSON.createObjectNode();b.put("module","assets");b.put("category","设备档案");b.put("title",t.get("title").toString());b.put("status","草稿");b.put("code",Objects.toString(t.get("code"),""));b.put("owner",Objects.toString(t.get("owner"),""));b.put("due_date",Objects.toString(t.get("due_date"),""));
        var d=(tools.jackson.databind.node.ObjectNode)object((String)t.get("data"));d.put("asset_stage","建档");d.put("template_record_id",id);d.put("event_note","由电子模板记录导入资产档案");b.set("data",d);
        var result=save(null,JSON.writeValueAsString(b));event("IMPORT","records",result.get("id"),"template:"+id);return result;}
}
