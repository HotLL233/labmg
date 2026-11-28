package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import com.ruoyi.common.exception.ServiceException;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.*;
import tools.jackson.databind.JsonNode;
import tools.jackson.databind.node.ObjectNode;

@Service
public class MaterialScanService {
    private final JdbcTemplate db;private final MaterialPosting p;private final MaterialCatalogService catalog;private final MaterialStockService stock;private final MaterialGuestBorrowService guests;
    public MaterialScanService(MaterialPosting p,MaterialCatalogService catalog,MaterialStockService stock,MaterialGuestBorrowService guests){this.p=p;this.db=p.db;this.catalog=catalog;this.stock=stock;this.guests=guests;}
    private static String code(JsonNode v){if(v==null||!v.isString())throw bad("条码须为文本");String s=v.stringValue().strip();if(s.isEmpty()||s.length()>512||s.codePoints().anyMatch(Character::isISOControl)||!java.nio.charset.StandardCharsets.UTF_8.newEncoder().canEncode(s))throw bad("条码为空、过长或含无效字符");return s;}
    private static int page(String value,int fallback,int max){try{int v=value==null?fallback:Integer.parseInt(value);if(v<1||v>max)throw new NumberFormatException();return v;}catch(NumberFormatException e){throw bad("分页无效");}}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> barcodes(long id,int page,int size){if(page<1||page>1000000||size<1||size>200)throw bad("分页无效");catalog.master(id);long total=db.queryForObject("SELECT count(*) FROM lab_material_barcode WHERE material_id=?",Long.class,id);return Map.of("items",db.queryForList("SELECT b.id,b.code,b.material_id AS \"catalogId\",b.created_by AS \"createdBy\",u.nick_name AS \"creatorName\",b.created_at::text AS \"createdAt\" FROM lab_material_barcode b JOIN sys_user u ON u.user_id=b.created_by WHERE b.material_id=? ORDER BY b.id LIMIT ? OFFSET ?",id,size,(page-1L)*size),"total",total,"page",page,"pageSize",size);}
    private void write(){p.allow("materials:catalog");require(p.perms.hasRole("MATERIAL"));}
    @Transactional public Object bind(long id,ObjectNode b){write();String c=code(b.get("code"));text(b,"reason",1000,false);if(c.startsWith("LABOS-STOCK:")||c.startsWith("LABOS-PG-STOCK:"))throw bad("系统库存二维码不能绑定为包装码");
        db.queryForList("SELECT pg_advisory_xact_lock(74209,hashtext('unit'))");p.one("SELECT id FROM lab_material WHERE id=? AND active FOR SHARE",id);
        if(!db.queryForList("SELECT id FROM lab_stock_unit WHERE lower(code)=lower(?)",c).isEmpty()||!db.queryForList("SELECT code FROM lab_number_allocation WHERE namespace='unit' AND lower(code)=lower(?)",c).isEmpty())throw conflict("该码已用于单件");
        var existing=db.queryForList("SELECT id,material_id FROM lab_material_barcode WHERE code=?",c);if(!existing.isEmpty()){if(number(existing.getFirst().get("material_id"))!=id)throw conflict("条码已绑定其他物资");return Map.of("barcode",existing.getFirst(),"created",false);}
        long barcode=db.queryForObject("INSERT INTO lab_material_barcode(code,material_id,created_by) VALUES(?,?,?) RETURNING id",Long.class,c,id,actor());return Map.of("barcode",Map.of("id",barcode,"code",c,"catalogId",id),"created",true);}
    @Transactional public Object unbind(long id,ObjectNode b){write();text(b,"reason",1000,false);if(db.update("DELETE FROM lab_material_barcode WHERE id=?",id)!=1)throw new ServiceException("条码不存在",404);return Map.of("deleted",true);}
    private List<Map<String,Object>> returnOptions(long stockId, Object exitMovement, boolean unit) {
        if ((unit && exitMovement == null) || !p.perms.hasRole("MATERIAL") || !p.perms.hasPermi("materials:stock:adjust") || !p.perms.hasPermi("materials:amount:read")) return List.of();
        boolean canBorrow = p.perms.hasPermi("materials:issue");
        var rows = db.queryForList("""
            WITH candidates AS (
                SELECT issue_id,qty_m,movement_id,true AS exact_line FROM lab_issue_item WHERE stock_id=?
                UNION ALL
                SELECT i.id,i.qty_m,m.id,false FROM lab_issue i JOIN lab_movement m ON m.stock_id=i.stock_id AND m.source='issue:'||i.id
                WHERE i.stock_id=? AND i.status='issued' AND NOT EXISTS (SELECT 1 FROM lab_issue_item x WHERE x.issue_id=i.id AND x.stock_id=i.stock_id)
            ), balances AS (
                SELECT i.id AS "issueId", coalesce(i.snapshot::jsonb->>'usage','')='borrow' AS borrow,
                       coalesce(g.borrower_name,nullif(i.recipient_name,''),u.nick_name) AS "recipient",
                       i.processed_at::text AS "processedAt", i.qty_m AS "issuedQtyM", line.exact_line AND i.stock_id=? AND coalesce(i.snapshot::jsonb->>'stockSelection','')='exact-v1' AS "exactBorrow",
                       line.qty_m-coalesce((SELECT sum(a.qty_m) FROM lab_stock_adjustment a WHERE a.issue_id=i.id AND a.stock_id=? AND a.kind='return'),0) AS "remainingQtyM"
                FROM candidates line JOIN lab_issue i ON i.id=line.issue_id JOIN sys_user u ON u.user_id=coalesce(i.recipient_id,i.created_by)
                LEFT JOIN lab_guest_borrow g ON g.issue_id=i.id
                WHERE i.status='issued' AND (NOT ? OR line.movement_id=CAST(? AS bigint))
            )
            SELECT * FROM balances WHERE "remainingQtyM">0 AND (NOT borrow OR (? AND "exactBorrow")) ORDER BY "issueId" DESC LIMIT 200
            """,stockId,stockId,stockId,stockId,unit,exitMovement,canBorrow);
        return rows.stream().filter(row -> {
            long issued=number(row.remove("issuedQtyM"));
            row.remove("exactBorrow");
            if (!Boolean.TRUE.equals(row.get("borrow"))) return true;
            long borrowed=BorrowIncidentMetrics.read(db,number(row.get("issueId")),issued).borrowed();
            row.put("remainingQtyM",Math.min(number(row.get("remainingQtyM")),borrowed));
            return borrowed>0;
        }).toList();
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> resolveLabel(String kind,String code){
        return resolveCode(guests.scanCode(kind,code));
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> resolve(ObjectNode b){return resolveCode(code(b.get("code")));}
    private Map<String,Object> resolveCode(String value){var found=db.queryForList("SELECT id FROM lab_stock_unit WHERE code=?",Long.class,value);
        if(!found.isEmpty()){var result=stock.units(Map.of("unitId",found.getFirst().toString()));var rows=(List<?>)result.get("items");var unit=(Map<String,Object>)rows.getFirst();if(unit.get("regionId")==null)throw conflict("该单件尚未配置区域");long c=number(unit.get("catalogId"));var exact=stock.batches(Map.of("stockId",unit.get("stockId").toString(),"detail","1"));var physical=((List<?>)exact.get("items")).getFirst();return Map.of("kind","unit","catalog",catalog.master(c),"unit",unit,"batch",physical,"returnOptions","issued".equals(unit.get("status"))?returnOptions(number(unit.get("stockId")),unit.get("exitMovementId"),true):List.of());}
        if(value.startsWith("LABOS-STOCK:2:")){
            JsonNode n=RecordService.object(value.substring("LABOS-STOCK:2:".length()));if(!(n instanceof ObjectNode obj)||n.size()!=3||!n.has("stockId")||!n.has("catalogId")||!n.has("catalogCode"))throw bad("库存二维码身份字段无效");
            long stockId=integer(n.get("stockId"),"库存"),catalogId=integer(n.get("catalogId"),"物资");if(stockId>9007199254740991L||catalogId>9007199254740991L)throw bad("库存二维码编号无效");
            String expected=text(obj,"catalogCode",64,false);
            var matches=(List<?>)stock.batches(Map.of("stockId",Long.toString(stockId),"catalogId",Long.toString(catalogId),"detail","1")).get("items");
            if(matches.size()!=1)throw new ServiceException("二维码与库存身份不一致",404);
            var exact=(Map<?,?>)matches.getFirst();if(exact.get("regionId")==null)throw conflict("该库存尚未配置区域");
            var master=catalog.master(catalogId);if(!expected.equals(master.get("code")))throw new ServiceException("二维码与物资身份不一致",404);
            return Map.of("kind","stock","catalog",master,"batch",exact,"exactStock",true,"returnOptions","quantity".equals(master.get("trackingMode"))?returnOptions(stockId,null,false):List.of());
        }
        if(value.startsWith("LABOS-STOCK:")||value.startsWith("LABOS-PG-STOCK:")){if(!value.startsWith("LABOS-STOCK:1:"))throw bad("不支持的库存二维码版本");JsonNode n=RecordService.object(value.substring("LABOS-STOCK:1:".length()));if(n.size()!=6||!n.has("catalogId")||!n.has("catalogCode")||!n.has("regionId")||!n.has("warehouse")||!n.has("batch")||!n.has("expiryDate"))throw bad("库存二维码身份字段无效");
            long c=integer(n.get("catalogId"),"物资"),r=integer(n.get("regionId"),"区域");if(!(n instanceof ObjectNode obj))throw bad("库存二维码格式无效");String wh=text(obj,"warehouse",50,false),batch=text(obj,"batch",60,true),expiry=text(obj,"expiryDate",10,true),expected=text(obj,"catalogCode",64,false);if(!MaterialDictionaryService.warehouseCodes().contains(wh))throw bad("仓库无效");var master=catalog.master(c);if(!expected.equals(master.get("code")))throw new ServiceException("二维码与物资身份不一致",404);
            var filters=Map.of("catalogId",Long.toString(c),"regionId",Long.toString(r),"warehouse",wh,"batch",batch,"expiryDate",expiry);
            var physicalFilters=new LinkedHashMap<>(filters);physicalFilters.put("detail","1");physicalFilters.put("pageSize","2");
            var matches=(List<?>)stock.batches(physicalFilters).get("items");
            if(matches.isEmpty())throw new ServiceException("对应库存批次不存在",404);
            if(matches.size()==1){var exact=(Map<?,?>)matches.getFirst();return Map.of("kind","stock","catalog",master,"batch",exact,"exactStock",true,"returnOptions","quantity".equals(master.get("trackingMode"))?returnOptions(number(exact.get("id")),null,false):List.of());}
            var grouped=(List<?>)stock.batches(filters).get("items");
            return Map.of("kind","stock","catalog",master,"batch",grouped.getFirst(),"ambiguousStock",true);
        }
        var barcodes=db.queryForList("SELECT id,material_id,code FROM lab_material_barcode WHERE code=?",value);if(barcodes.isEmpty())throw new ServiceException("该条码尚未绑定物资信息",404);var barcode=barcodes.getFirst();return Map.of("kind","catalog","catalog",catalog.master(number(barcode.get("material_id"))),"barcode",barcode);
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> acceptance(Map<String,String> f){p.allow("materials:receive");int page=page(f.get("page"),1,1000000),size=page(f.get("pageSize"),20,200);String c=f.get("catalogId");long id;try{id=Long.parseLong(c);if(id<1)throw new NumberFormatException();}catch(RuntimeException e){throw bad("物资编号无效");}
        var where=new ArrayList<String>(List.of("l.material_id=?","r.status IN ('submitted','partial')","l.qty_m>l.received_m+l.closed_m"));var args=new ArrayList<Object>(List.of(id));
        if(f.containsKey("regionId")){try{long region=Long.parseLong(f.get("regionId"));if(region<1)throw new NumberFormatException();args.add(region);}catch(RuntimeException e){throw bad("区域编号无效");}where.add("l.region_id=?");}
        if(f.containsKey("warehouse")){where.add("l.warehouse=?");args.add(f.get("warehouse"));}String from=" FROM lab_request_line l JOIN lab_request r ON r.id=l.request_id LEFT JOIN lab_material_region g ON g.id=l.region_id WHERE "+String.join(" AND ",where);long total=db.queryForObject("SELECT count(*)"+from,Long.class,args.toArray());args.add(size);args.add((page-1L)*size);
        return Map.of("items",db.queryForList("SELECT l.id,r.id AS \"requestId\",r.no AS \"requestNo\",l.snapshot->>'name' AS name,coalesce(g.name,'') AS \"regionName\",l.qty_m-l.received_m-l.closed_m AS \"remainingQtyM\""+from+" ORDER BY l.id DESC LIMIT ? OFFSET ?",args.toArray()),"page",page,"pageSize",size,"total",total);}
}
