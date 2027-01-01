package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import java.time.LocalDate;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.node.ObjectNode;

@Service
public class MaterialLocationService {
    private final MaterialPosting p;private final JdbcTemplate db;private final MaterialDictionaryService dictionary;
    public MaterialLocationService(MaterialPosting p,MaterialDictionaryService dictionary){this.p=p;this.db=p.db;this.dictionary=dictionary;}
    private static final String MATCH="material_id=? AND region_id IS NOT DISTINCT FROM ? AND warehouse=? AND batch=? AND expiry_date IS NOT DISTINCT FROM ?::date";
    public Map<String,Object> position(long material,long region,String warehouse,String batch,String expiry){
        var result=db.queryForList("SELECT location,version AS \"locationVersion\",conflicted AS \"locationConflict\" FROM lab_stock_location WHERE material_id=? AND region_id=? AND warehouse=? AND batch=? AND coalesce(expiry_date::text,'')=?",material,region,warehouse,batch,expiry);
        return result.isEmpty()?Map.of("location","","locationVersion",0,"locationConflict",false):result.getFirst();
    }
    public Map<String,Object> history(long material,long region,String warehouse,String batch,String expiry){
        var rows=db.queryForList("SELECT e.id,e.version,e.old_location AS \"oldLocation\",e.new_location AS \"newLocation\",e.reason,e.created_at::text AS \"createdAt\",u.nick_name AS \"actorName\" FROM lab_stock_location_event e JOIN lab_stock_location l ON l.id=e.location_id JOIN sys_user u ON u.user_id=e.actor_id WHERE l.material_id=? AND l.region_id=? AND l.warehouse=? AND l.batch=? AND coalesce(l.expiry_date::text,'')=? ORDER BY e.id DESC",material,region,warehouse,batch,expiry);
        return Map.of("items",rows,"total",rows.size());
    }
    @Transactional public Object put(ObjectNode b){p.allow("materials:stock:location");require(p.perms.hasRole("MATERIAL"));
        long material=integer(b.get("catalogId"),"物资"),region=integer(b.get("regionId"),"区域");String warehouse=text(b,"warehouse",50,false),batch=text(b,"batch",60,true),location=text(b,"location",200,true),reason=text(b,"reason",1000,false);
        LocalDate expiry=MaterialPosting.date(b.get("expiryDate"),true);var v=b.get("version");if(v==null||!v.isIntegralNumber()||!v.canConvertToInt()||v.intValue()<0)throw bad("位置版本无效");
        db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");var rows=db.queryForList("SELECT * FROM lab_stock_location WHERE "+MATCH+" FOR UPDATE",material,region,warehouse,batch,expiry);
        if(rows.isEmpty())throw conflict("该库存批次不存在");set(rows.getFirst(),v.intValue(),location,reason,actor());return position(material,region,warehouse,batch,Objects.toString(expiry,""));
    }
    void set(Map<String,Object> pos,int version,String location,String reason,long actor){
        if(version!=number(pos.get("version")))throw conflict("位置已变化，请重新读取");Long place=null;
        if(!location.isEmpty()){var matches=dictionary.places().stream().filter(x->location.equals(x.get("path"))&&Boolean.TRUE.equals(x.get("effectiveActive"))).toList();if(matches.size()!=1)throw bad("请选择已启用的分级库位");place=number(matches.getFirst().get("id"));}
        apply(pos,version,location,place,reason,actor);
    }
    String setOpening(Map<String,Object> pos,int version,String location,long actor){
        if(version!=number(pos.get("version")))throw conflict("位置已变化，请重新读取");
        var place=location.isEmpty()?null:dictionary.ensureOpeningPlace(location);
        String canonical=place==null?"":place.path();
        apply(pos,version,canonical,place==null?null:place.id(),"期初或补录位置",actor);
        return canonical;
    }
    private void apply(Map<String,Object> pos,int version,String location,Long place,String reason,long actor){
        if(!Boolean.TRUE.equals(pos.get("conflicted"))&&location.equals(pos.get("location"))&&Objects.equals(place,pos.get("place_id")))return;
        int next=version+1;long id=number(pos.get("id"));db.update("UPDATE lab_stock_location SET location=?,place_id=?,version=?,conflicted=false WHERE id=?",location,place,next,id);
        db.update("UPDATE lab_stock SET location=?,storage_place_id=?,location_version=? WHERE "+MATCH,location,place,next,pos.get("material_id"),pos.get("region_id"),pos.get("warehouse"),pos.get("batch"),pos.get("expiry_date"));
        db.update("INSERT INTO lab_stock_location_event(location_id,version,old_location,new_location,place_id,reason,actor_id) VALUES(?,?,?,?,?,?,?)",id,next,pos.get("location"),location,place,reason,actor);
    }
    /** Called by the location dictionary while holding its transaction-scoped advisory lock. */
    static void renamed(JdbcTemplate db,long place,String oldPath,String newPath,String reason,long actor){
        var groups=db.queryForList("SELECT DISTINCT l.* FROM lab_stock_location l JOIN lab_stock s ON s.material_id=l.material_id AND s.region_id IS NOT DISTINCT FROM l.region_id AND s.warehouse=l.warehouse AND s.batch=l.batch AND s.expiry_date IS NOT DISTINCT FROM l.expiry_date WHERE s.storage_place_id=?",place);
        for(var g:groups){long id=number(g.get("id"));int next=((Number)g.get("version")).intValue()+1;boolean conflict=Boolean.TRUE.equals(g.get("conflicted"));
            db.update("UPDATE lab_stock_location SET location=?,version=? WHERE id=?",conflict?g.get("location"):newPath,next,id);
            db.update("UPDATE lab_stock SET location=CASE WHEN storage_place_id=? THEN ? ELSE location END,location_version=? WHERE "+MATCH,place,newPath,next,g.get("material_id"),g.get("region_id"),g.get("warehouse"),g.get("batch"),g.get("expiry_date"));
            db.update("INSERT INTO lab_stock_location_event(location_id,version,old_location,new_location,place_id,reason,actor_id) VALUES(?,?,?,?,?,?,?)",id,next,oldPath,newPath,place,reason,actor);
        }
    }
}
