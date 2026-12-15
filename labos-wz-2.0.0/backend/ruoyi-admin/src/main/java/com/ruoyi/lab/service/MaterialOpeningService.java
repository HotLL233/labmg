package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import com.ruoyi.common.exception.ServiceException;
import java.time.LocalDate;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@Service
public class MaterialOpeningService {
    private static final String DEFAULT_REGION = "默认区域";
    private final MaterialPosting p;final JdbcTemplate db;private final MaterialLocationService locations;private final MaterialCatalogService catalog;private final MaterialDictionaryService dictionaries;
    public MaterialOpeningService(MaterialPosting p,MaterialLocationService locations,MaterialCatalogService catalog,MaterialDictionaryService dictionaries){this.p=p;this.db=p.db;this.locations=locations;this.catalog=catalog;this.dictionaries=dictionaries;}
    private boolean allowed(String kind){return p.perms.hasRole("MATERIAL")&&p.perms.hasPermi("materials:amount:read")&&p.perms.hasPermi(kind.equals("opening")?"materials:stock:initialize":"materials:stock:adjust");}
    static boolean canReopen(JdbcTemplate db,boolean lock){
        long user=actor();String suffix=lock?" FOR SHARE":"";
        if(db.queryForList("SELECT user_id FROM sys_user WHERE user_id=? AND status='0' AND del_flag='0'"+suffix,user).isEmpty())return false;
        if(com.ruoyi.common.utils.SecurityUtils.isAdmin())return true;
        return !db.queryForList("SELECT r.role_id FROM sys_user_role ur JOIN sys_role r ON r.role_id=ur.role_id WHERE ur.user_id=? AND r.status='0' AND r.del_flag='0' AND r.role_key IN ('LAB_MANAGER','MATERIAL')"+(lock?" FOR SHARE":""),user).isEmpty();
    }
    private void read(){p.allow("materials:amount:read");}
    private boolean state(boolean lock){return db.queryForObject("SELECT closed FROM lab_opening_state WHERE id=1"+(lock?" FOR UPDATE":""),Boolean.class);}
    private Map<String,Object> raw(long id,boolean lock){return p.one("SELECT * FROM lab_opening WHERE id=?"+(lock?" FOR UPDATE":""),id);}
    private static void version(ObjectNode b,Map<String,Object> r,String field){if(integer(b.get(field),field)!=number(r.get("version")))throw conflict("单据或明细版本已变化");}
    private void writable(Map<String,Object> r,boolean closed,ObjectNode b){require(allowed((String)r.get("kind")));if(!r.get("status").equals("draft")||r.get("kind").equals("opening")&&closed)throw conflict("期初已关闭或单据已入库");version(b,r,"version");}
    private static final String HEAD="SELECT o.id,o.no,o.title,o.event_date::text AS date,o.description,o.kind,o.reason,o.status,o.version,o.created_by AS \"createdBy\",u.nick_name AS \"creatorName\",o.created_at::text AS \"createdAt\",o.posted_at::text AS \"postedAt\" FROM lab_opening o JOIN sys_user u ON u.user_id=o.created_by";
    private Map<String,Object> view(long id,boolean lines){var r=p.one(HEAD+" WHERE o.id=?",id);r.put("canDelete",r.get("status").equals("draft")&&allowed((String)r.get("kind")));long count=db.queryForObject("SELECT count(*) FROM lab_opening_item WHERE opening_id=?",Long.class,id);r.put("itemCount",count);
        if(lines&&r.get("status").equals("posted"))r.put("unitCount",db.queryForObject("""
          SELECT count(*) FROM lab_stock_unit u JOIN lab_opening_item i ON i.movement_id=u.source_movement_id WHERE i.opening_id=?
          """,Long.class,id));
        if(lines)r.put("items",db.queryForList("""
          SELECT i.id,i.version,i.catalog_id AS "catalogId",i.region_id AS "regionId",i.warehouse,i.batch,coalesce(i.expiry_date::text,'') AS "expiryDate",i.manufacturer,
            i.qty_m AS "qtyM",CASE WHEN i.amount_pending THEN pp.amount_cents ELSE i.amount_cents END AS "amountCents", (i.amount_pending AND pp.amount_cents IS NULL) AS "amountPending",i.zero_amount_reason AS "zeroAmountReason",i.location,i.location_version AS "locationVersion",i.note,i.movement_id AS "movementId",
            m.code,coalesce(m.name,i.draft_name) AS name,coalesce(m.specification,i.draft_spec) AS spec,coalesce(m.unit,i.draft_unit) AS unit,
            coalesce(m.tracking_mode,i.draft_tracking) AS "trackingMode",coalesce(g.name,i.draft_region) AS "regionName",
            coalesce(c.name,i.draft_category,'') AS "categoryName",
            coalesce(m.cas_number,nullif(i.draft_cas_number,''),'') AS "casNumber",
            coalesce(m.purity,nullif(i.draft_purity,''),'') AS purity,
            coalesce(m.storage_conditions,nullif(i.draft_storage_conditions,''),'') AS "storageConditions",
            coalesce(m.sds_url,nullif(i.draft_sds_url,''),'') AS "sdsUrl",
            coalesce(m.remark,nullif(i.draft_catalog_remark,''),'') AS "catalogRemark"
          FROM lab_opening_item i LEFT JOIN lab_material m ON m.id=i.catalog_id LEFT JOIN lab_material_category c ON c.id=m.category_id LEFT JOIN lab_material_region g ON g.id=i.region_id LEFT JOIN lab_receipt_price pp ON pp.receipt_id=-i.id WHERE i.opening_id=? ORDER BY i.id
          """,id));return r;}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> get(long id){read();return view(id,true);}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> list(Map<String,String> f){read();int page,size;try{page=Integer.parseInt(f.getOrDefault("page","1"));size=Integer.parseInt(f.getOrDefault("pageSize","20"));if(page<1||page>1000000||size<1||size>200)throw new NumberFormatException();}catch(NumberFormatException e){throw bad("分页无效");}
        String q=f.getOrDefault("q","").strip();if(q.length()>200)throw bad("关键词过长");String where=q.isEmpty()?"":" WHERE strpos(lower(concat_ws(' ',o.no,o.title,o.description)),lower(?))>0";Object[] a=q.isEmpty()?new Object[]{}:new Object[]{q};long total=db.queryForObject("SELECT count(*) FROM lab_opening o"+where,Long.class,a);var args=new ArrayList<Object>(Arrays.asList(a));args.add(size);args.add((page-1L)*size);var ids=db.queryForList("SELECT o.id FROM lab_opening o"+where+" ORDER BY o.id DESC LIMIT ? OFFSET ?",Long.class,args.toArray());return Map.of("items",ids.stream().map(id->view(id,false)).toList(),"total",total,"page",page,"pageSize",size);}
    @Transactional public Object create(ObjectNode b){boolean closed=state(true);String kind=closed?"supplement":"opening";require(allowed(kind));String reason=text(b,"reason",1000,!closed);long id=db.queryForObject("INSERT INTO lab_opening(title,event_date,description,kind,reason,created_by) VALUES(?,?,?,?,?,?) RETURNING id",Long.class,text(b,"title",200,false),MaterialPosting.date(b.get("date"),false),text(b,"description",5000,true),kind,reason,actor());return view(id,true);}
    @Transactional public Object header(long id,ObjectNode b,boolean delete){boolean closed=state(true);var r=raw(id,true);writable(r,closed,b);if(delete){text(b,"reason",1000,false);db.update("DELETE FROM lab_opening_import WHERE opening_id=?",id);db.update("DELETE FROM lab_opening_item WHERE opening_id=?",id);db.update("DELETE FROM lab_opening WHERE id=?",id);return Map.of("deleted",true);}
        db.update("UPDATE lab_opening SET title=?,event_date=?,description=?,reason=?,version=version+1 WHERE id=?",text(b,"title",200,false),MaterialPosting.date(b.get("date"),false),text(b,"description",5000,true),text(b,"reason",1000,r.get("kind").equals("opening")),id);return view(id,true);}
    @Transactional public Object item(long id,Long item,ObjectNode b,boolean delete){boolean closed=state(true);var r=raw(id,true);writable(r,closed,b);if(item!=null){var old=p.one("SELECT * FROM lab_opening_item WHERE id=? AND opening_id=? FOR UPDATE",item,id);if(integer(b.get("itemVersion"),"明细版本")!=number(old.get("version")))throw conflict("明细版本已变化");}
        if(delete)db.update("DELETE FROM lab_opening_item WHERE id=? AND opening_id=?",item,id);
        else {if(item==null)checkLineLimit(id,1);saveItem(id,item,b);}
        db.update("UPDATE lab_opening SET version=version+1 WHERE id=?",id);return view(id,true);}

    void checkLineLimit(long opening,int added){
        long existing=db.queryForObject("SELECT count(*) FROM lab_opening_item WHERE opening_id=?",Long.class,opening);
        if(existing+added>5000)throw bad("每张单据最多5000行，请拆分导入");
    }

    void saveItem(long opening,Long item,ObjectNode b){
        long qty=scaled(b.get("quantity"),3,false);
        if(b.has("amountPending")&&!b.get("amountPending").isBoolean())throw bad("金额待补标记须为布尔值");
        var amount=b.get("amount");
        boolean blankAmount=amount==null||amount.isNull()||amount.isString()&&amount.stringValue().isBlank();
        boolean pending=b.path("amountPending").asBoolean(blankAmount);
        if(pending&&(b.hasNonNull("amount")&&!b.get("amount").asString("?").isBlank()||!text(b,"zeroAmountReason",1000,true).isEmpty()))throw bad("金额待补时不要填写金额或零元原因");
        long cents=pending?0:scaled(b.get("amount"),2,true);
        String name="",spec="",unit="",draftTracking="",regionName="";
        String draftCategory="",draftCasNumber="",draftPurity="",draftStorageConditions="",draftSdsUrl="",draftCatalogRemark="";
        Long material;
        String tracking;
        if(b.hasNonNull("catalogId")){
            material=integer(b.get("catalogId"),"物资");
            tracking=(String)p.one("SELECT tracking_mode FROM lab_material WHERE id=? AND active FOR SHARE",material).get("tracking_mode");
        }else{
            name=text(b,"name",200,false);
            spec=text(b,"spec",200,true);
            unit=text(b,"unit",20,false);
            draftTracking=text(b,"trackingMode",8,true);
            if(!Set.of("","quantity","unit").contains(draftTracking))throw bad("管理方式无效");
            draftCategory=text(b,"categoryName",80,true);
            draftCasNumber=text(b,"casNumber",12,true);
            draftPurity=text(b,"purity",100,true);
            draftStorageConditions=text(b,"storageConditions",300,true);
            draftSdsUrl=text(b,"sdsUrl",1000,true);
            draftCatalogRemark=text(b,"catalogRemark",1000,true);
            if(!draftCasNumber.isEmpty())MaterialCatalogService.validateImportText("casNumber",RecordService.JSON.stringNode(draftCasNumber));
            if(!draftSdsUrl.isEmpty())MaterialCatalogService.validateImportText("sdsUrl",RecordService.JSON.stringNode(draftSdsUrl));
            var match=catalog.openingMatch(name,spec,unit);
            tracking=matchedTracking(match,draftTracking);
            material=(Long)match.get("id");
            if(material==null){
                p.allow("materials:catalog");
                if(!draftCategory.isEmpty()&&findDictionary(MaterialDictionaryService.Kind.categories,draftCategory)==null)p.allow("materials:categories:write");
            }else{
                name=spec=unit=draftTracking="";
                draftCategory=draftCasNumber=draftPurity=draftStorageConditions=draftSdsUrl=draftCatalogRemark="";
            }
        }
        validateUnitQuantity(tracking,qty);

        Long region;
        if(b.hasNonNull("regionId")){
            region=integer(b.get("regionId"),"区域");
            p.one("SELECT id FROM lab_material_region WHERE id=? AND active FOR SHARE",region);
        }else{
            regionName=text(b,"regionName",80,true);
            if(regionName.isEmpty())regionName=DEFAULT_REGION;
            region=findDictionary(MaterialDictionaryService.Kind.regions,regionName);
            if(region==null)p.allow("materials:regions:write");
            else regionName="";
        }
        String zero=text(b,"zeroAmountReason",1000,pending||cents!=0),warehouse=text(b,"warehouse",50,true);
        if(warehouse.isEmpty())warehouse="MAIN";
        if(!MaterialDictionaryService.warehouseCodes().contains(warehouse))throw bad("仓库无效");
        String batch=text(b,"batch",60,true),manufacturer=text(b,"manufacturer",300,true),note=text(b,"note",2000,true);
        LocalDate expiry=MaterialPosting.date(b.get("expiryDate"),true);
        String requested=b.has("location")?MaterialDictionaryService.openingPlacePath(text(b,"location",200,true)):null;
        var position=openingPosition(material,region,warehouse,batch,Objects.toString(expiry,""),requested);
        if(b.has("locationVersion")){
            var v=b.get("locationVersion");
            if(!v.isIntegralNumber()||!v.canConvertToInt()||v.intValue()!=position.version())throw conflict("位置版本已变化");
        }
        if(item==null){
            db.update("""
              INSERT INTO lab_opening_item(catalog_id,region_id,warehouse,batch,expiry_date,manufacturer,qty_m,amount_cents,zero_amount_reason,
                location,location_version,note,amount_pending,draft_name,draft_spec,draft_unit,draft_tracking,draft_region,
                draft_category,draft_cas_number,draft_purity,draft_storage_conditions,draft_sds_url,draft_catalog_remark,opening_id)
              VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
              """,material,region,warehouse,batch,expiry,manufacturer,qty,cents,zero,position.location(),position.version(),note,pending,name,spec,unit,draftTracking,regionName,
              draftCategory,draftCasNumber,draftPurity,draftStorageConditions,draftSdsUrl,draftCatalogRemark,opening);
        }else db.update("""
          UPDATE lab_opening_item SET catalog_id=?,region_id=?,warehouse=?,batch=?,expiry_date=?,manufacturer=?,qty_m=?,amount_cents=?,zero_amount_reason=?,
            location=?,location_version=?,note=?,amount_pending=?,draft_name=?,draft_spec=?,draft_unit=?,draft_tracking=?,draft_region=?,
            draft_category=?,draft_cas_number=?,draft_purity=?,draft_storage_conditions=?,draft_sds_url=?,draft_catalog_remark=?,version=version+1
          WHERE opening_id=? AND id=?
          """,material,region,warehouse,batch,expiry,manufacturer,qty,cents,zero,position.location(),position.version(),note,pending,name,spec,unit,draftTracking,regionName,
          draftCategory,draftCasNumber,draftPurity,draftStorageConditions,draftSdsUrl,draftCatalogRemark,opening,item);
    }

    private static String matchedTracking(Map<String,Object> match,String requested){
        if(match.isEmpty())return requested.isEmpty()?"quantity":requested;
        String tracking=(String)match.get("tracking_mode");
        if(!requested.isEmpty()&&!requested.equals(tracking))throw conflict("管理方式与已有物资档案不一致，请按档案填写");
        return tracking;
    }

    private static void validateUnitQuantity(String tracking,long qty){
        if("unit".equals(tracking)&&(qty%1000!=0||qty>1000000))throw bad("逐件管理的数量须为整数且每行最多1000件");
    }

    private record OpeningPosition(String location,int version) {}
    private record PostedPosition(int version,String requested,String location) {}

    private OpeningPosition openingPosition(Long material,Long region,String warehouse,String batch,String expiry,String requested){
        String currentLocation="";
        int version=0;
        if(material!=null&&region!=null){
            var current=locations.position(material,region,warehouse,batch,expiry);
            if(Boolean.TRUE.equals(current.get("locationConflict")))throw conflict("批次位置存在冲突，须先核对");
            currentLocation=(String)current.get("location");
            version=((Number)current.get("locationVersion")).intValue();
        }
        if(requested!=null&&!requested.equals(currentLocation)){
            p.allow("materials:stock:location");
            require(p.perms.hasRole("MATERIAL"));
        }
        return new OpeningPosition(requested==null?currentLocation:requested,version);
    }

    private void bindDraftLine(Map<String,Object> line){
        Long material=(Long)line.get("catalog_id"),region=(Long)line.get("region_id");
        if(material!=null&&region!=null)return;
        if(material==null){
            String name=(String)line.get("draft_name"),spec=(String)line.get("draft_spec"),unit=(String)line.get("draft_unit");
            catalog.lockIdentity(name,spec,unit);
            var match=catalog.openingMatch(name,spec,unit);
            String tracking=matchedTracking(match,(String)line.get("draft_tracking"));
            validateUnitQuantity(tracking,number(line.get("qty_m")));
            if(match.isEmpty()){
                p.allow("materials:catalog");
                String draftCategory=Objects.toString(line.get("draft_category"),"");
                Long categoryId=null;
                if(!draftCategory.isEmpty()){
                    Long existingCategory=findDictionary(MaterialDictionaryService.Kind.categories,draftCategory);
                    if(existingCategory!=null)categoryId=existingCategory;
                    else{
                        p.allow("materials:categories:write");
                        categoryId=quickDictionary(MaterialDictionaryService.Kind.categories,draftCategory);
                    }
                }
                material=catalog.insertOpeningMaterial(name,spec,unit,tracking,categoryId,
                    Objects.toString(line.get("draft_cas_number"),""),
                    Objects.toString(line.get("draft_purity"),""),
                    Objects.toString(line.get("draft_storage_conditions"),""),
                    Objects.toString(line.get("draft_sds_url"),""),
                    Objects.toString(line.get("draft_catalog_remark"),""));
            }else material=number(match.get("id"));
        }
        if(region==null)region=quickDictionary(MaterialDictionaryService.Kind.regions,(String)line.get("draft_region"));
        String location=(String)line.get("location");
        String warehouse=(String)line.get("warehouse"),batch=(String)line.get("batch"),expiry=Objects.toString(line.get("expiry_date"),"");
        var current=openingPosition(material,region,warehouse,batch,expiry,null);
        if(!location.isEmpty()&&!location.equalsIgnoreCase(current.location())&&current.version()!=0)
            throw conflict("批次已有存放位置，请编辑明细核对后再入库");
        var position=new OpeningPosition(location.isEmpty()?current.location():location,current.version());
        db.update("""
          UPDATE lab_opening_item SET catalog_id=?,region_id=?,location=?,location_version=?,
            draft_name='',draft_spec='',draft_unit='',draft_tracking='',draft_region='',
            draft_category='',draft_cas_number='',draft_purity='',draft_storage_conditions='',draft_sds_url='',draft_catalog_remark='' WHERE id=?
          """,material,region,position.location(),position.version(),line.get("id"));
        line.put("catalog_id",material);
        line.put("region_id",region);
        line.put("location",position.location());
        line.put("location_version",position.version());
    }
    @Transactional public Object post(long id,ObjectNode b){return p.mutations.once(text(b,"requestIdempotencyKey",36,false),"opening/post/"+id,b.toString(),()->postNow(id,b));}
    private Object postNow(long id,ObjectNode b){
        boolean closed=state(true);var doc=raw(id,true);writable(doc,closed,b);var lines=db.queryForList("SELECT * FROM lab_opening_item WHERE opening_id=? ORDER BY id",id);if(lines.isEmpty())throw bad("整单入库前必须有明细");
        // One lock serializes the location tree and all batch-identity changes; held until commit.
        db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");
        for(int i=0;i<lines.size();i++){
            var line=lines.get(i);
            try{bindDraftLine(line);}catch(ServiceException e){throw new ServiceException("第"+(i+1)+"条明细，"+e.getMessage(),e.getCode());}
        }
        var unitCount=db.queryForObject("SELECT coalesce(sum(i.qty_m/1000),0) FROM lab_opening_item i JOIN lab_material m ON m.id=i.catalog_id WHERE i.opening_id=? AND m.tracking_mode='unit'",java.math.BigDecimal.class,id);if(unitCount.compareTo(java.math.BigDecimal.valueOf(1000))>0)throw bad("整单最多生成1000个单件码，请拆分单据");
        var positions=new HashMap<Long,PostedPosition>();
        for(int i=0;i<lines.size();i++){
            try{postLine(id,lines.get(i),positions);}
            catch(ServiceException e){throw new ServiceException("第"+(i+1)+"条明细，"+e.getMessage(),e.getCode());}
        }
        db.update("UPDATE lab_opening SET status='posted',version=version+1,posted_by=?,posted_at=now() WHERE id=?",actor(),id);
        return Map.of("opening",view(id,true),"openingClosed",closed);
    }

    private void postLine(long id,Map<String,Object> line,Map<Long,PostedPosition> positions){
            long material=number(line.get("catalog_id")),region=number(line.get("region_id")),qty=number(line.get("qty_m")),cents=number(line.get("amount_cents"));
            var m=p.one("SELECT tracking_mode FROM lab_material WHERE id=? AND active FOR SHARE",material);p.one("SELECT id FROM lab_material_region WHERE id=? AND active FOR SHARE",region);if(m.get("tracking_mode").equals("unit")&&(qty%1000!=0||qty>1000000))throw conflict("逐件数量已失效");
            LocalDate expiry=line.get("expiry_date")==null?null:((java.sql.Date)line.get("expiry_date")).toLocalDate();long stock=p.stock(material,region,(String)line.get("warehouse"),(String)line.get("batch"),expiry,(String)line.get("manufacturer"));p.validateTrackedCost(stock);
            var pos=p.one("SELECT l.* FROM lab_stock_location l JOIN lab_stock s ON s.material_id=l.material_id AND s.region_id IS NOT DISTINCT FROM l.region_id AND s.warehouse=l.warehouse AND s.batch=l.batch AND s.expiry_date IS NOT DISTINCT FROM l.expiry_date WHERE s.id=?",stock);long pid=number(pos.get("id"));int expected=((Number)line.get("location_version")).intValue();String location=(String)line.get("location");var first=positions.get(pid);
            if(first==null){
                if(expected!=number(pos.get("version")))throw conflict("批次位置版本已变化，请编辑明细并重新读取位置");
                String canonical=location;
                if(!location.equals(pos.get("location"))){
                    p.allow("materials:stock:location");require(p.perms.hasRole("MATERIAL"));
                    canonical=locations.setOpening(pos,expected,location,actor());
                }
                first=new PostedPosition(expected,location,canonical);
                positions.put(pid,first);
            }else if(first.version()!=expected||!first.requested().equalsIgnoreCase(location)){
                throw conflict("同批次的存放位置不一致。同一区域分开存放时，请给明细填写不同批号");
            }
            long movement=p.move(stock,qty,cents,"opening:"+id+":"+line.get("id"));db.update("UPDATE lab_opening_item SET movement_id=?,location=? WHERE id=?",movement,first.location(),line.get("id"));if(Boolean.TRUE.equals(line.get("amount_pending"))){
                db.update("INSERT INTO lab_receipt_price(receipt_id,stock_id,state,opening_movement_id) VALUES(?,?,'pending',?)",-number(line.get("id")),stock,movement);
                p.validateTrackedCost(stock);
                db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) SELECT 'PRICE_PENDING','material_opening_item',?,user_id,coalesce(nullif(nick_name,''),user_name),? FROM sys_user WHERE user_id=?",line.get("id").toString(),"期初或补录金额待补；库存 #"+stock,actor());
            }if(!((String)line.get("note")).isEmpty())db.update("UPDATE lab_stock SET note=? WHERE id=?",line.get("note"),stock);
            if(m.get("tracking_mode").equals("unit"))for(long n=0;n<qty/1000;n++)db.update("INSERT INTO lab_stock_unit(stock_id,source_movement_id) VALUES(?,?)",stock,movement);
    }
    private Long findDictionary(MaterialDictionaryService.Kind kind,String name){
        var rows=db.queryForList("SELECT id,active FROM "+kind.table+" WHERE lower(name)=lower(?) ORDER BY id",name);
        if(rows.size()>1||!rows.isEmpty()&&!Boolean.TRUE.equals(rows.getFirst().get("active")))throw conflict("分类或区域已停用或存在重名，请先核对");
        return rows.isEmpty()?null:number(rows.getFirst().get("id"));
    }
    private long quickDictionary(MaterialDictionaryService.Kind kind,String name){
        db.queryForList("SELECT pg_advisory_xact_lock(hashtextextended(lower(?),0))","quick/"+kind.name()+"/"+name);
        Long existing=findDictionary(kind,name);
        if(existing!=null)return existing;
        ObjectNode body=RecordService.JSON.createObjectNode();body.put("name",name);return number(dictionaries.save(kind,null,body,false).get("id"));
    }
    @Transactional public Object quick(ObjectNode input){
        require(allowed("opening")||allowed("supplement"));boolean newCatalog=input.hasNonNull("newCatalog"),existingCatalog=input.hasNonNull("catalogId");
        if(newCatalog==existingCatalog)throw bad("请选择已有物资或填写一条新物资信息");
        boolean newCategory=input.hasNonNull("newCategoryName"),newRegion=input.hasNonNull("newRegionName");
        if(newCategory&&!newCatalog||newRegion&&input.hasNonNull("regionId"))throw bad("分类或区域选择无效");
        if(newCatalog)p.allow("materials:catalog");if(newCategory)p.allow("materials:categories:write");if(newRegion)p.allow("materials:regions:write");
        String key=text(input,"requestIdempotencyKey",36,false);
        return p.mutations.once(key,"opening/quick",input.toString(),()->{
            boolean closed=state(true);require(allowed(closed?"supplement":"opening"));
            ObjectNode item=input.deepCopy();
            if(newRegion)item.put("regionName",text(input,"newRegionName",80,false));
            if(newCatalog){var data=input.get("newCatalog");if(!(data instanceof ObjectNode raw))throw bad("请填写新物资信息");ObjectNode body=raw.deepCopy();
                if(newCategory){if(body.hasNonNull("categoryId"))throw bad("分类不能同时指定已有项和新名称");body.put("categoryId",quickDictionary(MaterialDictionaryService.Kind.categories,text(input,"newCategoryName",80,false)));}
                item.put("catalogId",number(catalog.createOpeningRow(body).get("id")));
            }
            ObjectNode header=RecordService.JSON.createObjectNode();header.put("title",closed?"快速存量补录":"期初快速建库");if(closed)header.put("reason",text(input,"reason",1000,false));header.put("date",java.time.LocalDate.now(java.time.ZoneId.of("Asia/Shanghai")).toString());
            @SuppressWarnings("unchecked") var created=(Map<String,Object>)create(header);long id=number(created.get("id"));
            item.put("version",number(created.get("version")));
            @SuppressWarnings("unchecked") var updated=(Map<String,Object>)item(id,null,item,false);
            ObjectNode commit=RecordService.JSON.createObjectNode();commit.put("version",number(updated.get("version")));postNow(id,commit);
            var rows=db.queryForList("SELECT i.id,i.movement_id,i.catalog_id,i.region_id,i.amount_pending,m.stock_id FROM lab_opening_item i JOIN lab_movement m ON m.id=i.movement_id WHERE i.opening_id=?",id);
            if(rows.size()!=1)throw conflict("期初入库结果不完整");var row=rows.getFirst();long movement=number(row.get("movement_id"));
            long catalogId=number(row.get("catalog_id")),regionId=number(row.get("region_id"));
            var units=db.queryForList("SELECT id,code FROM lab_stock_unit WHERE source_movement_id=? ORDER BY id",movement);
            db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) SELECT 'QUICK_OPENING','material_opening',?,user_id,coalesce(nullif(nick_name,''),user_name),? FROM sys_user WHERE user_id=?",Long.toString(id),(closed?"快速存量补录入库；物资 #":"快速期初入库；物资 #")+catalogId+"；库存 #"+number(row.get("stock_id")),actor());
            var result=new LinkedHashMap<String,Object>();result.put("amountPending",row.get("amount_pending"));result.put("kind",closed?"supplement":"opening");result.put("openingId",id);result.put("itemId",number(row.get("id")));result.put("stockId",number(row.get("stock_id")));result.put("movementId",movement);result.put("catalogId",catalogId);result.put("regionId",regionId);result.put("categoryId",catalog.master(catalogId).get("categoryId"));result.put("units",units);return result;
        });
    }
    private void auditState(String action,String reason){db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) SELECT ?,'material_opening_state','1',user_id,coalesce(nullif(nick_name,''),user_name),? FROM sys_user WHERE user_id=?",action,reason,actor());}
    @Transactional public Object close(ObjectNode b){require(allowed("opening"));boolean closed=state(true);if(closed)throw conflict("期初已关闭");String reason=text(b,"reason",1000,false);db.update("UPDATE lab_opening_state SET closed=true,closed_by=?,closed_at=now(),reason=? WHERE id=1",actor(),reason);auditState("OPENING_CLOSE",reason);return Map.of("openingClosed",true);}
    @Transactional public Object reopen(ObjectNode b){require(canReopen(db,true));String reason=text(b,"reason",1000,false);if(!state(true))throw conflict("期初已经开启，请刷新页面");db.queryForList("SELECT set_config('labos.opening_reopen','on',true)");db.update("UPDATE lab_opening_state SET closed=false WHERE id=1");db.queryForList("SELECT set_config('labos.opening_reopen','off',true)");auditState("OPENING_REOPEN",reason);return Map.of("openingClosed",false);}

    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public byte[] workbook(Long id){p.allow("materials:export");if(id==null)return MaterialOpeningWorkbook.workbook(null);read();return MaterialOpeningWorkbook.workbook(view(id,true));}
    @Transactional public Map<String,Object> importRows(long id,ObjectNode b){boolean closed=state(true);var doc=raw(id,true);writable(doc,closed,b);return MaterialOpeningWorkbook.importRows(this,id,b);}
}

