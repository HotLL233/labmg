package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import java.math.BigDecimal;
import java.util.*;
import org.springframework.dao.DataIntegrityViolationException;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Isolation;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.node.ObjectNode;

/** Explicit display grouping only: catalog IDs and stock ledgers never change. */
@Service
public class MaterialFamilyService {
    private static final long SAFE=9007199254740991L;
    private final MaterialPosting p;private final JdbcTemplate db;
    public MaterialFamilyService(MaterialPosting p){this.p=p;this.db=p.db;}
    private void manager(){p.allow("materials:read");p.allow("materials:catalog");require(p.perms.hasRole("MATERIAL"));}
    private void audit(String action,String entity,String id,String detail){db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) VALUES(?,?,?,?,?,?)",action,entity,id,actor(),SecurityUtils.getLoginUser().getUser().getNickName(),detail);}
    private static String name(ObjectNode b){String value=text(b,"name",100,false);if(value.codePoints().anyMatch(Character::isISOControl))throw bad("品种名称包含不支持的控制字符");return value;}
    private static long safeId(long value){if(value<1||value>SAFE)throw bad("物资或品种编号无效");return value;}
    private static Long optionalId(ObjectNode b,String key){if(!b.has(key))throw bad("缺少原品种信息，请重新读取");return b.hasNonNull(key)?safeId(integer(b.get(key),key)):null;}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> list(int page,int size,String search){
        p.allow("materials:basic");if(page<1||page>1000000||size<1||size>200||search.length()>100)throw bad("品种筛选或分页无效");
        String q=search.strip();long total=db.queryForObject("SELECT count(*) FROM lab_material_family WHERE strpos(lower(name),lower(?))>0",Long.class,q);
        var rows=db.queryForList("SELECT f.id,f.name,f.version,f.created_at::text AS \"createdAt\",(SELECT count(*) FROM lab_material_family_member fm WHERE fm.family_id=f.id) AS \"memberCount\" FROM lab_material_family f WHERE strpos(lower(f.name),lower(?))>0 ORDER BY f.name,f.id LIMIT ? OFFSET ?",q,size,(page-1L)*size);
        return Map.of("items",rows,"total",total,"page",page,"pageSize",size);
    }
    @Transactional public Object create(ObjectNode b){
        manager();String key=text(b,"requestIdempotencyKey",36,false),value=name(b);
        return p.mutations.once(key,"family/create",b.toString(),()->{try{long id=safeId(db.queryForObject("INSERT INTO lab_material_family(name,created_by) VALUES(?,?) RETURNING id",Long.class,value,actor()));audit("CREATE","material_family",Long.toString(id),"新增品种："+value);return Map.of("id",id,"name",value,"version",1);}catch(DataIntegrityViolationException e){throw conflict("该品种名称已存在");}});
    }
    @Transactional public Object rename(long id,ObjectNode b){
        manager();safeId(id);String key=text(b,"requestIdempotencyKey",36,false),value=name(b);
        return p.mutations.once(key,"family/rename/"+id,b.toString(),()->{var old=p.one("SELECT id,name,version FROM lab_material_family WHERE id=? FOR UPDATE",id);if(number(old.get("version"))!=integer(b.get("version"),"品种版本"))throw conflict("品种已被修改，请重新读取");
            try{db.update("UPDATE lab_material_family SET name=?,version=version+1 WHERE id=?",value,id);}catch(DataIntegrityViolationException e){throw conflict("该品种名称已存在");}
            audit("UPDATE","material_family",Long.toString(id),"品种改名："+old.get("name")+" → "+value);return Map.of("id",id,"name",value,"version",number(old.get("version"))+1);});
    }
    @Transactional public Object membership(ObjectNode b){
        manager();long material=safeId(integer(b.get("catalogId"),"物资"));Long expected=optionalId(b,"expectedFamilyId"),target=optionalId(b,"familyId");String reason=text(b,"reason",300,false),key=text(b,"requestIdempotencyKey",36,false);
        if(reason.codePoints().anyMatch(Character::isISOControl))throw bad("说明包含不支持的控制字符");
        return p.mutations.once(key,"family/member/"+material,b.toString(),()->{
            var catalog=p.one("SELECT id,name,specification,unit FROM lab_material WHERE id=? FOR UPDATE",material);
            var existing=db.queryForList("SELECT fm.family_id,f.name FROM lab_material_family_member fm JOIN lab_material_family f ON f.id=fm.family_id WHERE fm.material_id=? FOR UPDATE",material);
            Long current=existing.isEmpty()?null:number(existing.getFirst().get("family_id"));if(!Objects.equals(current,expected))throw conflict("物资品种关联已变化，请重新读取");
            String before=existing.isEmpty()?"未关联":Objects.toString(existing.getFirst().get("name"));String after="未关联";
            if(target!=null){var family=p.one("SELECT id,name FROM lab_material_family WHERE id=? FOR SHARE",target);after=Objects.toString(family.get("name"));}
            if(!Objects.equals(current,target)){
                if(target==null)db.update("DELETE FROM lab_material_family_member WHERE material_id=?",material);
                else db.update("INSERT INTO lab_material_family_member(material_id,family_id,created_by) VALUES(?,?,?) ON CONFLICT(material_id) DO UPDATE SET family_id=EXCLUDED.family_id,created_by=EXCLUDED.created_by,created_at=now()",material,target,actor());
                audit("UPDATE","material_family_member",Long.toString(material),Objects.toString(catalog.get("name"))+" · "+Objects.toString(catalog.get("specification"))+"："+before+" → "+after+"；"+reason);
            }
            var result=new LinkedHashMap<String,Object>();result.put("catalogId",material);result.put("familyId",target);result.put("familyName",after);return result;
        });
    }
    private record Filters(String where,List<Object> args,String having,List<Object> groupArgs){}
    private Filters filters(Map<String,String> f){
        var where=new ArrayList<String>();var args=new ArrayList<Object>();where.add("s.id IS NOT NULL");String region=f.getOrDefault("regionId","");if(!region.isBlank()){long id;try{id=Long.parseLong(region);if(id<1||id>SAFE)throw new NumberFormatException();}catch(NumberFormatException e){throw bad("区域无效");}where.add("s.region_id=?");args.add(id);}
        String wh=f.getOrDefault("warehouse","");if(!wh.isBlank()){if(!MaterialDictionaryService.warehouseCodes().contains(wh))throw bad("仓库无效");where.add("s.warehouse=?");args.add(wh);}
        String q=f.getOrDefault("q","").strip();if(q.length()>200)throw bad("关键词过长");String having=q.isEmpty()?"":" HAVING bool_or(strpos(lower(concat_ws(' ',coalesce(f.name,''),m.name,m.specification,m.code,s.manufacturer)),lower(?))>0)";
        var groupArgs=new ArrayList<Object>(args);if(!q.isEmpty())groupArgs.add(q);return new Filters(" WHERE "+String.join(" AND ",where),args,having,groupArgs);
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> inventory(Map<String,String> input){
        p.allow("materials:basic");int page,size;try{page=Integer.parseInt(input.getOrDefault("page","1"));size=Integer.parseInt(input.getOrDefault("pageSize","20"));if(page<1||page>1000000||size<1||size>100)throw new NumberFormatException();}catch(NumberFormatException e){throw bad("分页无效");}
        var x=filters(input);String expr="CASE WHEN fm.family_id IS NULL THEN -m.id ELSE fm.family_id END";
        String from=" FROM lab_stock s JOIN lab_material m ON m.id=s.material_id LEFT JOIN lab_material_family_member fm ON fm.material_id=m.id LEFT JOIN lab_material_family f ON f.id=fm.family_id"+x.where();
        String grouped=" GROUP BY "+expr+x.having();long total=db.queryForObject("SELECT count(*) FROM (SELECT "+expr+from+grouped+") grouped",Long.class,x.groupArgs().toArray());
        var pageArgs=new ArrayList<Object>(x.groupArgs());pageArgs.add(size);pageArgs.add((page-1L)*size);
        var rows=db.queryForList("SELECT "+expr+" AS id,max(coalesce(f.name,m.name)) AS name,count(DISTINCT m.id) AS \"variantCount\",count(DISTINCT s.id) AS \"batchCount\""+from+grouped+" ORDER BY name,id LIMIT ? OFFSET ?",pageArgs.toArray());
        if(!rows.isEmpty()){
            var ids=rows.stream().map(r->number(r.get("id"))).toList();String placeholders=String.join(",",Collections.nCopies(ids.size(),"?"));var args=new ArrayList<Object>(x.args());args.addAll(ids);
            var sums=db.queryForList("SELECT "+expr+" AS id,m.unit,sum(s.qty_m) AS qty"+from+" AND "+expr+" IN ("+placeholders+") GROUP BY "+expr+",m.unit ORDER BY m.unit",args.toArray());
            var byId=new HashMap<Long,List<Map<String,Object>>>();for(var sum:sums){long id=number(sum.get("id"));long qty;try{qty=((BigDecimal)sum.get("qty")).longValueExact();if(qty>SAFE||qty<0)throw new ArithmeticException();}catch(ArithmeticException e){throw bad("汇总数量超出安全范围，请缩小筛选范围");}byId.computeIfAbsent(id,k->new ArrayList<>()).add(Map.of("unit",Objects.toString(sum.get("unit"),""),"qtyM",qty));}
            for(var row:rows){long id=number(row.get("id"));if(id==0||id>SAFE||id< -SAFE)throw bad("品种编号超出安全范围");row.put("familyId",id>0?id:null);row.put("catalogId",id<0?-id:null);row.put("quantities",byId.getOrDefault(id,List.of()));}
        }
        return Map.of("items",rows,"total",total,"page",page,"pageSize",size);
    }
}

