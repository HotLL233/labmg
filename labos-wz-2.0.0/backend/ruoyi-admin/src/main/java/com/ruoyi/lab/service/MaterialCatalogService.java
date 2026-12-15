package com.ruoyi.lab.service;

import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import java.net.URI;
import java.time.LocalDate;
import java.time.format.DateTimeParseException;
import java.util.*;
import tools.jackson.databind.JsonNode;
import tools.jackson.databind.node.ObjectNode;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Isolation;
import org.springframework.transaction.annotation.Transactional;

@Service
public class MaterialCatalogService {
    static final String FROM = " FROM lab_material m LEFT JOIN lab_material_category c ON c.id=m.category_id";
    private static final String IDENTITY = "lower(name)=lower(?) AND lower(specification)=lower(?) AND lower(unit)=lower(?)";
    private static final String REFERENCED = "(EXISTS(SELECT 1 FROM lab_material_barcode bc WHERE bc.material_id=m.id) OR EXISTS(SELECT 1 FROM lab_request_line l WHERE l.material_id=m.id) OR EXISTS(SELECT 1 FROM lab_opening_item i WHERE i.catalog_id=m.id) OR EXISTS(SELECT 1 FROM lab_stock s WHERE s.material_id=m.id) OR EXISTS(SELECT 1 FROM lab_material_threshold t WHERE t.material_id=m.id))";
    private static final String INVENTORY = ",coalesce((SELECT sum(s.qty_m) FROM lab_stock s WHERE s.material_id=m.id),0)::bigint AS \"stockQtyM\",(SELECT fm.family_id FROM lab_material_family_member fm WHERE fm.material_id=m.id) AS \"familyId\",coalesce((SELECT f.name FROM lab_material_family_member fm JOIN lab_material_family f ON f.id=fm.family_id WHERE fm.material_id=m.id),'') AS \"familyName\"," + REFERENCED + " AS referenced";
    static final String FIELDS = "m.id,m.code,m.name,m.specification AS spec,m.unit,m.category_id AS \"categoryId\",coalesce(c.name,'') AS \"categoryName\",m.active,m.tracking_mode AS \"trackingMode\",m.version,m.remark,m.material_type AS \"materialType\",m.supplier_id AS \"supplierId\",m.cas_number AS \"casNumber\",m.purity,m.storage_conditions AS \"storageConditions\",m.sds_url AS \"sdsUrl\",m.certificate_no AS \"certificateNo\",m.standard_value AS \"standardValue\",m.standard_value_unit AS \"standardValueUnit\",m.uncertainty,m.traceability";
    private final JdbcTemplate db;
    private final MaterialService mutations;
    public MaterialCatalogService(JdbcTemplate db, MaterialService mutations) { this.db = db; this.mutations=mutations; }

    @Transactional(readOnly=true, isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> list(int page, int size, String search, Long categoryId, String active, String tracking) {
        if (page < 1 || size < 1 || size > 200 || categoryId != null && categoryId < 1 ||
                !Set.of("true", "false", "all").contains(active) || !Set.of("", "quantity", "unit").contains(tracking))
            throw new ServiceException("物资目录分页或筛选参数无效", 400);
        String from = FROM;
        var filters = new ArrayList<String>();
        var args = new ArrayList<Object>();
        if (categoryId != null) { filters.add("m.category_id=?"); args.add(categoryId); }
        if (!search.isBlank()) {
            filters.add("(strpos(lower(m.code),lower(?))>0 OR strpos(lower(m.name),lower(?))>0 OR strpos(lower(m.specification),lower(?))>0 OR strpos(lower(c.name),lower(?))>0)");
            for (int i = 0; i < 4; i++) args.add(search.strip());
        }
        if (!active.equals("all")) { filters.add("m.active=?"); args.add(Boolean.valueOf(active)); }
        if (!tracking.isEmpty()) { filters.add("m.tracking_mode=?"); args.add(tracking); }
        if (!filters.isEmpty()) from += " WHERE " + String.join(" AND ",filters);
        long total = db.queryForObject("SELECT count(*)" + from, Long.class, args.toArray());
        args.add(size); args.add((page - 1L) * size);
        var items = db.queryForList("SELECT " + FIELDS + INVENTORY + from + " ORDER BY m.id DESC LIMIT ? OFFSET ?", args.toArray());
        items.forEach(MaterialCatalogService::withDeleteFlag);
        return Map.of("items",items,"page",page,"pageSize",size,"total",total);
    }

    Map<String,Object> one(String sql, Object... args) {
        var rows = db.queryForList(sql,args);
        if (rows.isEmpty()) throw new ServiceException("记录不存在",404);
        return rows.getFirst();
    }
    private static Map<String,Object> withDeleteFlag(Map<String,Object> row) { row.put("canDelete",!Boolean.TRUE.equals(row.get("referenced")));return row; }
    public Map<String,Object> master(long id) { return withDeleteFlag(one("SELECT "+FIELDS+INVENTORY+FROM+" WHERE m.id=?",id)); }
    private static ServiceException bad(String message) { return new ServiceException(message,400); }
    static void version(ObjectNode b, Map<String,Object> old) {
        var v=b.get("version");
        if(v==null || !v.isIntegralNumber() || !v.canConvertToInt()) throw bad("须提供读取时的整数版本");
        if(v.intValue()!=((Number)old.get("version")).intValue()) throw new ServiceException("版本已变化，请重新读取",409);
    }
    static String text(JsonNode v, int max, boolean optional) {
        if(v==null || v.isNull()) { if(optional) return null; throw bad("必填字段不能为空"); }
        if(!v.isString()) throw bad("字段须为文本");
        String s=v.stringValue().strip();
        if(s.isEmpty() && optional) return null;
        if(s.isEmpty() || s.length()>max) throw bad("文本为空或长度超限");
        return s;
    }
    private record Field(String json,String sql,int max,boolean optional) {}
    private static final List<Field> TEXT_FIELDS=List.of(new Field("name","name",200,false),new Field("spec","specification",200,false),
        new Field("unit","unit",20,false),new Field("materialType","material_type",12,true),new Field("remark","remark",1000,true),
        new Field("casNumber","cas_number",12,true),new Field("purity","purity",100,true),new Field("storageConditions","storage_conditions",300,true),new Field("sdsUrl","sds_url",1000,true),
        new Field("certificateNo","certificate_no",1000,true), new Field("standardValue","standard_value",1000,true),new Field("standardValueUnit","standard_value_unit",100,true),
        new Field("uncertainty","uncertainty",1000,true),new Field("traceability","traceability",4000,true));

    private static void validateText(String key,String s) {
        if (s==null) return;
        if(key.equals("materialType") && !Set.of("试剂","耗材","标准品").contains(s)) throw bad("物资类型无效");
        if(key.equals("casNumber")) {
            if(!s.matches("[1-9]\\d{1,6}-\\d{2}-\\d")) throw bad("CAS号格式无效");
            String digits=s.replace("-",""); int sum=0;
            for(int i=digits.length()-2, w=1;i>=0;i--,w++) sum+=(digits.charAt(i)-'0')*w;
            if(sum%10!=digits.charAt(digits.length()-1)-'0') throw bad("CAS号校验位不正确");
        }
        if(key.equals("sdsUrl")) {
            try { var u=URI.create(s); if(u.getHost()==null||u.getUserInfo()!=null||!Set.of("http","https").contains(u.getScheme().toLowerCase(Locale.ROOT))) throw new IllegalArgumentException(); }
            catch(IllegalArgumentException ex) { throw bad("SDS须为不含账号密码的HTTP(S)地址"); }
        }
    }
    static void validateImportText(String key,JsonNode n) {
        for(var f:TEXT_FIELDS) if(f.json.equals(key)) { validateText(key,text(n,f.max,f.optional));return; }
    }
    LinkedHashMap<String,Object> fields(ObjectNode b) {
        var result=new LinkedHashMap<String,Object>();
        for(var f:TEXT_FIELDS) if(b.has(f.json)) { String s=text(b.get(f.json),f.max,f.optional);validateText(f.json,s);result.put(f.sql,s); }
        for(String key:List.of("categoryId","supplierId")) if(b.has(key)) {
            var v=b.get(key); Long value=null;
            if(!v.isNull()) {
                if(!v.isIntegralNumber() || !v.canConvertToLong() || v.longValue()<1) throw bad(key+"无效");
                value=v.longValue(); String t=key.equals("categoryId")?"lab_material_category":"lab_material_supplier";
                if(db.queryForList("SELECT id FROM "+t+" WHERE id=? AND active FOR SHARE",value).isEmpty()) throw bad("字典项不存在或已停用："+key);
            }
            result.put(key.equals("categoryId")?"category_id":"supplier_id",value);
        }
        return result;
    }
    @Transactional public Object create(String key,ObjectNode b) {
        if(b.hasNonNull("requestIdempotencyKey")) {
            String bodyKey=text(b.get("requestIdempotencyKey"),36,false);
            if(key!=null && !key.equals(bodyKey)) throw bad("幂等请求号不一致"); key=bodyKey;
        }
        return key==null?createRow(b,false):mutations.once(key,"catalog",b.toString(),()->createRow(b,false));
    }
    static final class ImportConflict extends RuntimeException {
        final String key;
        ImportConflict(String key,String message){super(message);this.key=key;}
    }
    Map<String,Object> createRow(ObjectNode b,boolean importing) {
        return createRow(b,importing,false);
    }

    Map<String,Object> createOpeningRow(ObjectNode b) {
        return createRow(b,false,true);
    }

    private Map<String,Object> createRow(ObjectNode b, boolean importing, boolean opening) {
        // Use the same lock order as opening stock when a transaction creates both catalog and stock rows.
        db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");
        boolean blankSpec=(opening && !b.hasNonNull("spec")) ||
                ((importing || opening) && b.path("spec").isString() && b.path("spec").stringValue().isBlank());
        var input=b;
        if(blankSpec) {input=b.deepCopy();input.remove("spec");}
        var values=fields(input);if(blankSpec)values.put("specification","");
        for(String key:List.of("name","specification","unit")) if(values.get(key)==null) throw bad("缺少主档字段："+key);
        if(!importing && !opening && values.get("category_id")==null) throw bad("缺少物资分类");
        String tracking=b.path("trackingMode").asString("quantity"); if(!Set.of("quantity","unit").contains(tracking)) throw bad("管理方式无效");
        if(!opening || b.hasNonNull("trackingMode"))values.put("tracking_mode",tracking);
        String code=text(b.get("code"),64,true);
        if(code!=null && !code.matches("[A-Za-z0-9][A-Za-z0-9._/-]{0,63}")) throw bad("物资编码无效");
        var name=values.get("name");var spec=values.get("specification");var unit=values.get("unit");
        lockIdentity(name,spec,unit);
        var matches=db.queryForList("SELECT * FROM lab_material WHERE "+IDENTITY+" ORDER BY id",name,spec,unit);
        if(!matches.isEmpty()) {
            var old=matches.getFirst();
            String mismatch=null;
            if(matches.size()>1||(!importing&&!(boolean)old.get("active")))mismatch="name";
            else if(code!=null&&!code.equalsIgnoreCase((String)old.get("code")))mismatch="code";
            else for(var f:values.entrySet()) if(!(opening && Set.of("name","specification","unit").contains(f.getKey())) && !Objects.equals(old.get(f.getKey()),f.getValue())) {
                mismatch=switch(f.getKey()) {case "category_id"->"categoryName";case "tracking_mode"->"trackingMode";default->TEXT_FIELDS.stream().filter(t->t.sql.equals(f.getKey())).map(Field::json).findFirst().orElse("name");};break;
            }
            if(mismatch!=null) {String msg="同名同规格同单位物资已有不同登记（"+mismatch+"），不会覆盖原记录";if(importing)throw new ImportConflict(mismatch,msg);throw new ServiceException(msg,409);}
            long id=((Number)old.get("id")).longValue();return Map.of("id",id,"catalog",master(id),"created",false);
        }
        if(!opening && blankSpec) throw bad("新物资规格不能为空");
        if(!opening && values.get("category_id")==null) throw bad("新物资必须选择已登记分类");
        if(opening)values.putIfAbsent("tracking_mode",tracking);
        if(code!=null) values.put("code",code);
        long id=insert(values);
        return Map.of("id",id,"catalog",master(id),"created",true);
    }

    private long insert(Map<String,Object> values) {
        var columns = new LinkedHashMap<>(values);
        columns.put("created_by", SecurityUtils.getUserId());
        return db.queryForObject("INSERT INTO lab_material(" + String.join(",",columns.keySet()) + ") VALUES(" +
                String.join(",",Collections.nCopies(columns.size(),"?")) + ") RETURNING id", Long.class, columns.values().toArray());
    }

    void lockIdentity(Object name, Object spec, Object unit) {
        db.queryForList("SELECT pg_advisory_xact_lock(hashtextextended(lower(?),0))", name + "\n" + spec + "\n" + unit);
    }

    Map<String,Object> openingMatch(String name, String spec, String unit) {
        var matches = db.queryForList("SELECT id,active,tracking_mode FROM lab_material WHERE " + IDENTITY + " ORDER BY id", name, spec, unit);
        if (matches.isEmpty()) return Map.of();
        if (matches.size() > 1 || !Boolean.TRUE.equals(matches.getFirst().get("active")))
            throw new ServiceException("同名、同规格、同单位的物资档案已停用或不唯一，请核对物资档案",409);
        return matches.getFirst();
    }

    long insertOpeningMaterial(String name, String spec, String unit, String tracking) {
        return insertOpeningMaterial(name, spec, unit, tracking, null, "", "", "", "", "");
    }

    long insertOpeningMaterial(String name, String spec, String unit, String tracking, Long categoryId,
            String casNumber, String purity, String storageConditions, String sdsUrl, String remark) {
        var values = new LinkedHashMap<String, Object>();
        values.put("name", name);
        values.put("specification", spec);
        values.put("unit", unit);
        values.put("tracking_mode", tracking);
        if (categoryId != null) values.put("category_id", categoryId);
        if (casNumber != null && !casNumber.isEmpty()) values.put("cas_number", casNumber);
        if (purity != null && !purity.isEmpty()) values.put("purity", purity);
        if (storageConditions != null && !storageConditions.isEmpty()) values.put("storage_conditions", storageConditions);
        if (sdsUrl != null && !sdsUrl.isEmpty()) values.put("sds_url", sdsUrl);
        if (remark != null && !remark.isEmpty()) values.put("remark", remark);
        return insert(values);
    }
    @Transactional public Map<String,Object> edit(long id,ObjectNode b) {
        db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");
        var row=one("SELECT * FROM lab_material WHERE id=? FOR UPDATE",id); version(b,row); text(b.get("reason"),1000,false);
        if(b.has("code")&&!Objects.equals(b.path("code").asString(""),row.get("code"))) throw bad("物资编码为稳定身份，不能修改");
        if(b.has("trackingMode")&&!Objects.equals(b.get("trackingMode").asString(),row.get("tracking_mode"))) throw bad("请使用专用管理方式变更入口");
        var fields=fields(b);
        if(b.has("active")) { if(!b.get("active").isBoolean()) throw bad("启用状态无效"); fields.put("active",b.get("active").booleanValue()); }
        if(fields.isEmpty()) throw bad("没有可更新字段");
        if(fields.containsKey("unit")&&!Objects.equals(fields.get("unit"),row.get("unit"))&&Boolean.TRUE.equals(master(id).get("referenced"))) throw new ServiceException("已有业务记录引用，不得更改单位",409);
        var name=fields.getOrDefault("name",row.get("name"));var spec=fields.getOrDefault("specification",row.get("specification"));var unit=fields.getOrDefault("unit",row.get("unit"));
        if(!Objects.equals(name,row.get("name"))||!Objects.equals(spec,row.get("specification"))||!Objects.equals(unit,row.get("unit"))) {
            lockIdentity(name,spec,unit);
            if(!db.queryForList("SELECT id FROM lab_material WHERE id<>? AND "+IDENTITY,id,name,spec,unit).isEmpty()) throw new ServiceException("修改后的名称、规格和单位与其他物资重复",409);
        }
        var assignments=fields.keySet().stream().map(s->s+"=?").toList(); var args=new ArrayList<>(fields.values()); args.add(id);
        db.update("UPDATE lab_material SET "+String.join(",",assignments)+",version=version+1 WHERE id=?",args.toArray());
        return Map.of("catalog",master(id));
    }
    @Transactional public Map<String,Object> delete(long id,ObjectNode b) {
        version(b,one("SELECT version FROM lab_material WHERE id=? FOR UPDATE",id));text(b.get("reason"),1000,false);
        if(Boolean.TRUE.equals(master(id).get("referenced"))) throw new ServiceException("物资已有申报、库存或阈值登记引用，不能删除，请停用",409);
        db.update("DELETE FROM lab_material WHERE id=?",id);return Map.of("id",id,"deleted",true);
    }
    @Transactional public Map<String,Object> tracking(long id,ObjectNode b) {
        var current=one("SELECT version,tracking_mode FROM lab_material WHERE id=? FOR UPDATE",id);version(b,current);text(b.get("reason"),1000,false);
        String mode=text(b.get("trackingMode"),8,false); if(!Set.of("quantity","unit").contains(mode)) throw bad("管理方式无效");
        if(!mode.equals(current.get("tracking_mode"))) {
            if(Boolean.TRUE.equals(master(id).get("referenced"))) throw new ServiceException("已有申报或库存引用，不得切换管理方式",409);
            db.update("UPDATE lab_material SET tracking_mode=?,version=version+1 WHERE id=?",mode,id);
        }
        return master(id);
    }
    @Transactional(readOnly=true, isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> openingItems(long catalogId) {
        if (catalogId < 1) throw bad("物资编号无效");
        one("SELECT id FROM lab_material WHERE id=?", catalogId);
        var batches = db.queryForList("""
            SELECT id, version, batch AS identifier, material_id AS "catalogId",
                   opened_date::text AS "openedDate", opened_expiry AS "openedExpiry"
              FROM lab_stock WHERE material_id=? ORDER BY batch,id
            """, catalogId);
        var units = db.queryForList("""
            SELECT u.id, u.version, u.code AS identifier, s.material_id AS "catalogId",
                   u.opened_date::text AS "openedDate", u.opened_expiry AS "openedExpiry"
              FROM lab_stock_unit u JOIN lab_stock s ON s.id=u.stock_id
             WHERE s.material_id=? ORDER BY u.code,u.id
            """, catalogId);
        return Map.of("batches", batches, "units", units);
    }

    public Map<String,Object> opening(boolean unit,long id) {
        return one("SELECT id,version,opened_date::text AS \"openedDate\",opened_expiry AS \"openedExpiry\" FROM "+(unit?"lab_stock_unit":"lab_stock")+" WHERE id=?",id);
    }
    @Transactional public Map<String,Object> opening(boolean unit,long id,ObjectNode b) {
        String table=unit?"lab_stock_unit":"lab_stock";
        version(b,one("SELECT version FROM "+table+" WHERE id=? FOR UPDATE",id));
        if(!b.has("openedDate")||!b.has("openedExpiry")) throw bad("须同时提交开封日期及效期；未登记请传null");
        String date=text(b.get("openedDate"),10,true), expiry=text(b.get("openedExpiry"),300,true);
        LocalDate opened=null;
        try { if(date!=null) opened=LocalDate.parse(date); } catch(DateTimeParseException e) { throw bad("开封日期格式无效"); }
        if(opened==null && expiry!=null) throw bad("登记开封后效期须先登记开封日期");
        db.update("UPDATE "+table+" SET opened_date=?,opened_expiry=?,version=version+1 WHERE id=?",opened,expiry,id);
        return opening(unit,id);
    }
}
