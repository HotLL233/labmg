package com.ruoyi.lab.service;

import tools.jackson.databind.JsonNode;
import tools.jackson.databind.node.ObjectNode;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import com.ruoyi.framework.web.service.PermissionService;
import java.math.BigDecimal;
import java.text.Normalizer;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

@Service
public class MaterialDictionaryService {
    public enum Kind {
        categories("lab_material_category", "materials:categories:write"),
        regions("lab_material_region", "materials:regions:write"),
        suppliers("lab_material_supplier", "materials:suppliers:write");
        final String table, write;
        Kind(String table,String write) { this.table=table; this.write=write; }
        String columns() { return "id,name,active,version,created_by AS \"createdBy\",created_at AS \"createdAt\""+(this==categories?",profile":""); }
    }
    private static final String PLACE_WRITE="materials:stock:location", ENV_WRITE="materials:environment:write", LIMIT_WRITE="materials:thresholds:write";
    private static final List<Map<String,String>> WAREHOUSES=List.of(option("MAIN","默认仓库"),option("REAGENT","试剂库"),option("CONSUMABLE","耗材库"),option("SPARE","备用库"));
    static String warehouseName(String code) { return WAREHOUSES.stream().filter(row->row.get("code").equals(code)).map(row->row.get("name")).findFirst().orElse(code); }
    static List<String> warehouseCodes() { return WAREHOUSES.stream().map(row -> row.get("code")).toList(); }
    private static final List<Map<String,String>> MODES=List.of(option("quantity","数量"),option("unit","逐件"));
    private final JdbcTemplate db;
    private final PermissionService perms;
    public MaterialDictionaryService(JdbcTemplate db, PermissionService perms) { this.db=db; this.perms=perms; }
    private static Map<String,String> option(String code,String name) { return Map.of("code",code,"name",name); }
    private static ServiceException bad(String s) { return new ServiceException(s,400); }
    private static ServiceException conflict(String s) { return new ServiceException(s,409); }
    private static long actor() { return SecurityUtils.getUserId(); }
    private boolean allowed(String key) {
        if (!perms.hasPermi(key)) return false;
        return !(key.equals(Kind.categories.write)||key.equals(Kind.regions.write)||key.equals(PLACE_WRITE)) || perms.hasRole("admin") || perms.hasRole("MATERIAL");
    }
    private void require(String key) { if (!allowed(key)) throw new ServiceException("没有该维护权限",403); }
    private Map<String,Object> one(String sql,Object... args) {
        var rows=db.queryForList(sql,args);
        if (rows.isEmpty()) throw new ServiceException("记录不存在",404);
        return rows.getFirst();
    }
    private boolean exists(String sql,Object... args) { return !db.queryForList(sql,args).isEmpty(); }
    private static String text(JsonNode n,String name,int max) {
        if (n==null||!n.isString()||n.stringValue().isBlank()||n.stringValue().strip().length()>max) throw bad(name+"无效");
        return n.stringValue().strip();
    }
    private static boolean active(ObjectNode b,boolean fallback) {
        if (!b.has("active")) return fallback;
        if (!b.get("active").isBoolean()) throw bad("active须为布尔值");
        return b.get("active").booleanValue();
    }
    private static long integer(JsonNode n,String field,long min,long max) {
        if (n==null||!n.isIntegralNumber()||!n.canConvertToLong()||n.longValue()<min||n.longValue()>max) throw bad(field+"不是有效整数");
        return n.longValue();
    }
    private static void version(ObjectNode b,Map<String,Object> row) {
        if (b==null||integer(b.get("version"),"version",0,Integer.MAX_VALUE)!=((Number)row.get("version")).longValue()) throw conflict("版本已变化，请重新读取");
    }
    private static String profile(JsonNode n) {
        String p=text(n,"分类资料类型",12);
        if (!Set.of("general","chemical").contains(p)) throw bad("分类资料类型无效"); return p;
    }
    /** Only advertise a configured secure origin, never a request-supplied Host header. */
    static String mobileBaseUrl(String value) {
        if(value==null||value.isBlank()||value.length()>300)return "";
        try {var u=java.net.URI.create(value);String host=u.getHost();int port=u.getPort();
            if(!"https".equalsIgnoreCase(u.getScheme())||host==null||host.equalsIgnoreCase("localhost")||host.equals("0.0.0.0")||host.startsWith("127.")||host.contains(":")||(port!=-1&&port<1)||port>65535||u.getRawUserInfo()!=null||u.getRawQuery()!=null||u.getRawFragment()!=null||!(Objects.toString(u.getRawPath(),"").isEmpty()||"/".equals(u.getRawPath())))return "";
            return "https://"+host.toLowerCase(java.util.Locale.ROOT)+(port==-1||port==443?"":":"+port);
        }catch(IllegalArgumentException e){return "";}
    }
    public Map<String,Object> meta() {
        if(!perms.hasPermi("materials:basic")){
            var configured=db.queryForList("SELECT wz_inventory_scope::text FROM sys_role WHERE role_key='INVENTORY_VIEWER' AND status='0' AND del_flag='0'",String.class);
            var scope=RecordService.object(configured.isEmpty()?"{}":configured.getFirst());
            String mode=scope.path("mode").asString("none");
            var regionIds=new HashSet<Long>();
            var warehouseIds=new HashSet<String>();
            scope.path("regionIds").forEach(region->regionIds.add(region.longValue()));
            scope.path("warehouses").forEach(warehouse->warehouseIds.add(warehouse.asString("")));
            boolean visible=!mode.equals("none");
            return Map.of("categories",List.of(),"regions",visible?db.queryForList("SELECT id,name FROM lab_material_region WHERE active ORDER BY name,id")
                    .stream().filter(row->regionIds.isEmpty()||regionIds.contains(row.get("id"))).toList():List.of(),
                "warehouses",visible?WAREHOUSES.stream().filter(row->warehouseIds.isEmpty()||warehouseIds.contains(row.get("code"))).toList():List.of(),
                "quantityScale",1000,"amountScale",100,"capabilities",Map.of("stockViewer",true),"openingClosed",true);
        }
        var caps=new HashMap<>(Map.of("manageCategories",allowed(Kind.categories.write),"manageRegions",allowed(Kind.regions.write),
            "manageLocation",allowed(PLACE_WRITE),"manageSuppliers",allowed(Kind.suppliers.write),"manageEnvironment",allowed(ENV_WRITE),
            "manageThresholds",allowed(LIMIT_WRITE),"manageCatalog",perms.hasRole("MATERIAL")&&perms.hasPermi("materials:catalog"),"export",perms.hasPermi("materials:export")));
        caps.put("reopenOpening",MaterialOpeningService.canReopen(db,false));
        caps.put("initialize",perms.hasRole("MATERIAL") && perms.hasPermi("materials:stock:initialize") && perms.hasPermi("materials:amount:read"));
        caps.put("adjustStock",perms.hasRole("MATERIAL") && perms.hasPermi("materials:stock:adjust") && perms.hasPermi("materials:amount:read"));
        caps.put("receive",perms.hasPermi("materials:receive"));
        caps.put("closeReceipt",perms.hasPermi("materials:receipt:close"));caps.put("withdrawReceipt",perms.hasPermi("materials:receipt:withdraw"));caps.put("reverseReceipt",perms.hasPermi("materials:receipt:reverse"));
        caps.put("reviewReceipt",perms.hasPermi("materials:receipt:review"));
        caps.put("confirmReceipt",perms.hasRole("MATERIAL") && perms.hasPermi("materials:receive") && perms.hasPermi("materials:receipt:review"));
        boolean priceRole=com.ruoyi.common.utils.SecurityUtils.isAdmin()||!db.queryForList("SELECT 1 FROM sys_user_role ur JOIN sys_role r ON r.role_id=ur.role_id WHERE ur.user_id=? AND r.status='0' AND r.del_flag='0' AND lower(r.role_key) IN ('material','admin') LIMIT 1",com.ruoyi.common.utils.SecurityUtils.getUserId()).isEmpty();
        caps.put("priceReceipt",priceRole&&perms.hasPermi("materials:receive")&&perms.hasPermi("materials:amount:read"));
        caps.put("viewAmount",perms.hasPermi("materials:amount:read"));
        caps.put("advancedRead",perms.hasPermi("materials:read"));
        caps.put("createIssue",perms.hasPermi("materials:basic"));
        caps.put("issueStock",perms.hasRole("MATERIAL") && perms.hasPermi("materials:issue"));
        caps.put("reviewIssue",perms.hasRole("MATERIAL") && perms.hasPermi("materials:issue:review"));
        caps.put("backup",perms.hasPermi("backup:read") && perms.hasPermi("materials:amount:read"));
        caps.put("restore",perms.hasPermi("backup:restore") && perms.hasPermi("materials:amount:read"));
        caps.put("createRequest",perms.hasPermi("materials:basic"));
        caps.put("submitRequest",!com.ruoyi.common.utils.SecurityUtils.isAdmin() && perms.hasRole("MATERIAL") && perms.hasPermi("materials:request:submit"));
        caps.put("editSubmitted",perms.hasRole("MATERIAL") && perms.hasPermi("materials:request:edit_submitted"));
        return Map.of("categories",db.queryForList("SELECT id,name,profile,version FROM lab_material_category WHERE active ORDER BY id"),
            "regions",db.queryForList("SELECT id,name,version FROM lab_material_region WHERE active ORDER BY id"),
            "trackingModes",MODES,"units",db.queryForList("SELECT DISTINCT unit FROM lab_material WHERE unit<>'' ORDER BY unit",String.class),
            "warehouses",WAREHOUSES,"quantityScale",1000,"amountScale",100,"capabilities",caps,"openingClosed",db.queryForObject("SELECT closed FROM lab_opening_state WHERE id=1",Boolean.class),"mobileBaseUrl",mobileBaseUrl(System.getenv("LABOS_PUBLIC_BASE_URL")));
    }
    public Map<String,Object> list(Kind k,int page,int size,String q,String filter) {
        if (page<1||size<1||size>200||!Set.of("true","false","all").contains(filter)) throw bad("分页或启用筛选无效");
        String from=" FROM "+k.table+" WHERE strpos(lower(name),lower(?))>0"+(filter.equals("all")?"":filter.equals("true")?" AND active":" AND NOT active");
        return Map.of("items",db.queryForList("SELECT "+k.columns()+from+" ORDER BY id LIMIT ? OFFSET ?",q,size,(page-1L)*size),
            "total",db.queryForObject("SELECT count(*)"+from,Long.class,q),"page",page,"pageSize",size);
    }
    public Map<String,Object> get(Kind k,long id) { return one("SELECT "+k.columns()+" FROM "+k.table+" WHERE id=?",id); }
    @Transactional public Map<String,Object> save(Kind k,Long id,ObjectNode b,boolean profileOnly) {
        require(k.write);
        if (id==null) {
            String name=text(b.get("name"),"名称",80);
            id=k==Kind.categories?db.queryForObject("INSERT INTO lab_material_category(name,profile,active,created_by) VALUES(?,?,?,?) RETURNING id",Long.class,name,b.has("profile")?profile(b.get("profile")):"general",active(b,true),actor()):
                db.queryForObject("INSERT INTO "+k.table+"(name,active,created_by) VALUES(?,?,?) RETURNING id",Long.class,name,active(b,true),actor());
        } else {
            var row=one("SELECT * FROM "+k.table+" WHERE id=? FOR UPDATE",id);
            version(b,row);
            if (profileOnly) {
                text(b.get("reason"),"修改原因",1000);
                db.update("UPDATE lab_material_category SET profile=?,version=version+1 WHERE id=?",profile(b.get("profile")),id);
            } else {
                String name=b.has("name")?text(b.get("name"),"名称",80):(String)row.get("name"); boolean enable=active(b,(boolean)row.get("active"));
                if(!enable) unused(k,id);
                db.update("UPDATE "+k.table+" SET name=?,active=?,version=version+1 WHERE id=?",name,enable,id);
            }
        }
        return get(k,id);
    }
    private void unused(Kind k,long id) {
        if (k==Kind.categories && exists("SELECT 1 FROM lab_material WHERE category_id=? LIMIT 1",id)) throw conflict("分类已被物资主档引用，不能删除或停用");
        if (k==Kind.regions && exists("SELECT 1 FROM lab_stock WHERE region_id=? LIMIT 1",id)) throw conflict("区域已被库存引用，不能删除或停用");
    }
    @Transactional public Map<String,Object> retire(Kind k,long id,ObjectNode b) {
        require(k.write); var row=one("SELECT version FROM "+k.table+" WHERE id=? FOR UPDATE",id); unused(k,id); version(b,row);
        db.update("UPDATE "+k.table+" SET active=false,version=version+1 WHERE id=?",id); return get(k,id);
    }
    public List<Map<String,Object>> places() {
        var rows=db.queryForList("SELECT id,name,parent_id AS \"parentId\",active,version FROM lab_storage_place ORDER BY id");
        var index=new HashMap<Object,Map<String,Object>>(); for (var r:rows) index.put(r.get("id"),r);
        for (var r:rows) {
            var parts=new ArrayDeque<String>(); boolean enabled=true;
            for (var p=r;p!=null;p=index.get(p.get("parentId"))) {
                parts.addFirst((String)p.get("name")); enabled&=(boolean)p.get("active");
                if(parts.size()>8) throw bad("库位最多8层，不得形成循环");
            }
            String path=String.join(" / ",parts); if(path.length()>200) throw bad("库位路径超过200字");
            r.put("path",path); r.put("depth",parts.size()-1); r.put("effectiveActive",enabled);
        }
        rows.sort(Comparator.comparing(r->(String)r.get("path"))); return rows;
    }
    private Map<String,Object> place(long id,List<Map<String,Object>> rows) {
        return rows.stream().filter(r->Objects.equals(r.get("id"),id)).findFirst().orElseThrow(()->new ServiceException("库位不存在",404));
    }

    static String openingPlacePath(String location) {
        if(location.isEmpty())return "";
        var segments=Arrays.stream(Normalizer.normalize(location,Normalizer.Form.NFKC).split("/",-1))
            .map(String::strip).toList();
        String path=String.join(" / ",segments);
        if(segments.size()>8||path.length()>200||segments.stream().anyMatch(name->name.isEmpty()||name.length()>60||name.contains("\\")||name.codePoints().anyMatch(Character::isISOControl)))
            throw bad("存放位置无效，每级最多60字，层级之间用 / 分隔");
        return path;
    }

    record OpeningPlace(long id,String path) {}

    /** The posting transaction holds the location-tree lock. Reuse enabled segments and create only missing ones. */
    OpeningPlace ensureOpeningPlace(String path) {
        require(PLACE_WRITE);
        Long parent=null;
        var canonical=new StringJoiner(" / ");
        for(String name:openingPlacePath(path).split(" / ")){
            var matches=db.queryForList("SELECT id,name,active FROM lab_storage_place WHERE coalesce(parent_id,0)=? AND lower(name)=lower(?)",parent==null?0L:parent,name);
            if(matches.isEmpty()){
                if(db.queryForObject("SELECT count(*) FROM lab_storage_place",Long.class)>=1000)throw bad("库位最多1000项");
                parent=addPlace(name,parent,true);
                canonical.add(name);
            }else{
                var existing=matches.getFirst();
                if(!Boolean.TRUE.equals(existing.get("active")))throw conflict("存放位置已停用，请核对库位："+path);
                parent=numberId(existing.get("id"));
                canonical.add((String)existing.get("name"));
            }
        }
        return new OpeningPlace(parent,canonical.toString());
    }

    private long addPlace(String name,Long parent,boolean active){
        return db.queryForObject("INSERT INTO lab_storage_place(name,parent_id,active,created_by) VALUES(?,?,?,?) RETURNING id",Long.class,name,parent,active,actor());
    }

    @Transactional public Map<String,Object> savePlace(Long id,ObjectNode b,boolean delete) {
        require(PLACE_WRITE); db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");
        var rows=places(); var before=id==null?null:place(id,rows);
        if(before!=null) { version(b,before); text(b.get("reason"),"修改原因",1000); }
        else if(rows.size()>=1000) throw bad("库位最多1000项");
        String name=b.has("name")||before==null?Normalizer.normalize(text(b.get("name"),"库位名称",60),Normalizer.Form.NFKC):(String)before.get("name");
        if(name.contains("/")||name.contains("\\")||name.length()>60) throw bad("库位名称无效");
        Long parent=before==null?null:(Long)before.get("parentId");
        if(b.has("parentId")) parent=b.get("parentId").isNull()?null:integer(b.get("parentId"),"parentId",1,Long.MAX_VALUE);
        boolean enabled=active(b,before==null||(boolean)before.get("active"));
        if(before!=null && delete) {
            if(exists("SELECT 1 FROM lab_storage_place WHERE parent_id=? LIMIT 1",id)) throw conflict("库位仍有子库位");
            if(exists("SELECT 1 FROM lab_stock WHERE storage_place_id=? LIMIT 1",id)) throw conflict("库位已被库存引用");
        }
        if (delete) {
            if(exists("SELECT 1 FROM lab_storage_environment WHERE place_id=?",id)||exists("SELECT 1 FROM lab_stock_location_event WHERE place_id=?",id)) throw conflict("库位已被环境或历史位置记录引用，可停用");
            db.update("DELETE FROM lab_storage_place WHERE id=?",id); return Map.of("id",id,"deleted",true);
        }
        if(parent!=null) {
            if(parent.equals(id)) throw bad("库位不能以自身为上级");
            var p=place(parent,rows);
            if(!(boolean)p.get("effectiveActive")&&(before==null||enabled||!Objects.equals(parent,before.get("parentId")))) throw conflict("上级库位已停用");
            if((int)p.get("depth")>=7||p.get("path").toString().length()+3+name.length()>200) throw bad("库位层级或路径过长");
        }
        if(id==null) id=addPlace(name,parent,enabled);
        else db.update("UPDATE lab_storage_place SET name=?,parent_id=?,active=?,version=version+1 WHERE id=?",name,parent,enabled,id);
        var after=places(); // also validates the complete subtree and rejects cycles/overlong descendants
        if(before!=null){String reason=text(b.get("reason"),"修改原因",1000);
            for(var next:after){var prior=place(numberId(next.get("id")),rows);if(!Objects.equals(prior.get("path"),next.get("path")))
                MaterialLocationService.renamed(db,numberId(next.get("id")),(String)prior.get("path"),(String)next.get("path"),reason,actor());}
        }
        return place(id,after);
    }
    private static long numberId(Object id){return ((Number)id).longValue();}
    private static BigDecimal bound(ObjectNode b,String field,boolean humidity) {
        if(!b.has(field)) throw bad(field+"缺失；清空请传null");
        JsonNode n=b.get(field); if(n.isNull()) return null; if(!n.isNumber()) throw bad(field+"须为数值");
        BigDecimal v=n.decimalValue(); if(humidity&&(v.signum()<0||v.compareTo(BigDecimal.valueOf(100))>0)) throw bad("湿度须为0至100%");
        return v;
    }
    private static void checkRange(BigDecimal lo,BigDecimal hi) { if(lo!=null&&hi!=null&&lo.compareTo(hi)>0) throw bad("下限不能大于上限"); }
    public Map<String,Object> environment(boolean region,long id) {
        String table=region?"lab_material_region":"lab_storage_place", fk=region?"region_id":"place_id";
        return one("SELECT p.id,COALESCE(e.version,0) AS version,e.temperature_min AS \"temperatureMin\",e.temperature_max AS \"temperatureMax\",e.humidity_min AS \"humidityMin\",e.humidity_max AS \"humidityMax\" FROM "+table+" p LEFT JOIN lab_storage_environment e ON e."+fk+"=p.id WHERE p.id=?",id);
    }
    @Transactional public Map<String,Object> setEnvironment(boolean region,long id,ObjectNode b) {
        require(ENV_WRITE); String table=region?"lab_material_region":"lab_storage_place", fk=region?"region_id":"place_id";
        if(!(boolean)one("SELECT active FROM "+table+" WHERE id=? FOR UPDATE",id).get("active")) throw conflict("登记对象已停用");
        version(b,environment(region,id)); var t1=bound(b,"temperatureMin",false); var t2=bound(b,"temperatureMax",false);
        var h1=bound(b,"humidityMin",true); var h2=bound(b,"humidityMax",true); checkRange(t1,t2); checkRange(h1,h2);
        db.update("INSERT INTO lab_storage_environment("+fk+",temperature_min,temperature_max,humidity_min,humidity_max,updated_by) VALUES(?,?,?,?,?,?) ON CONFLICT ("+fk+") DO UPDATE SET temperature_min=EXCLUDED.temperature_min,temperature_max=EXCLUDED.temperature_max,humidity_min=EXCLUDED.humidity_min,humidity_max=EXCLUDED.humidity_max,updated_by=EXCLUDED.updated_by,updated_at=now(),version=lab_storage_environment.version+1",id,t1,t2,h1,h2,actor());
        return environment(region,id);
    }
    public Map<String,Object> thresholds(long id) {
        return one("SELECT m.id,COALESCE(t.version,0) AS version,t.min_stock_m AS \"minStockM\",t.expiry_warning_days AS \"expiryWarningDays\" FROM lab_material m LEFT JOIN lab_material_threshold t ON t.material_id=m.id WHERE m.id=?",id);
    }
    @Transactional public Map<String,Object> setThresholds(long id,ObjectNode b) {
        require(LIMIT_WRITE); one("SELECT id FROM lab_material WHERE id=? FOR UPDATE",id); version(b,thresholds(id));
        if(!b.has("minStockM")||!b.has("expiryWarningDays")) throw bad("请同时指定两个阈值，清空请传null");
        Long qty=b.get("minStockM").isNull()?null:integer(b.get("minStockM"),"最低库存千分量",0,9007199254740991L);
        Long days=b.get("expiryWarningDays").isNull()?null:integer(b.get("expiryWarningDays"),"临期天数",0,Integer.MAX_VALUE);
        db.update("INSERT INTO lab_material_threshold(material_id,min_stock_m,expiry_warning_days,updated_by) VALUES(?,?,?,?) ON CONFLICT(material_id) DO UPDATE SET min_stock_m=EXCLUDED.min_stock_m,expiry_warning_days=EXCLUDED.expiry_warning_days,version=lab_material_threshold.version+1,updated_by=EXCLUDED.updated_by,updated_at=now()",id,qty,days,actor());
        return thresholds(id);
    }
}
