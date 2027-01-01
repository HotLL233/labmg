package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import java.math.BigDecimal;
import java.nio.charset.StandardCharsets;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.*;
import tools.jackson.databind.node.ObjectNode;

/** A count is a physical observation; only confirming a complete, unchanged sheet posts differences. */
@Service
public class MaterialInventoryCountService {
    private final MaterialPosting p; private final JdbcTemplate db; private final MaterialAdjustmentService adjustments;
    public MaterialInventoryCountService(MaterialPosting p,MaterialAdjustmentService adjustments){this.p=p;this.db=p.db;this.adjustments=adjustments;}
    private void access(){p.allow("materials:stock:adjust");p.allow("materials:amount:read");require(p.perms.hasRole("MATERIAL"));}
    private Map<String,Object> sheet(long id,boolean lock){return p.one("SELECT id,title,status,version,created_by AS \"createdBy\",created_at::text AS \"createdAt\",closed_by AS \"closedBy\",closed_at::text AS \"closedAt\" FROM lab_inventory_count WHERE id=?"+(lock?" FOR UPDATE":""),id);}
    private Map<String,Object> editable(long id,ObjectNode b){var s=sheet(id,true);if(!"draft".equals(s.get("status")))throw conflict("盘点单已结束，不能修改");if(integer(b.get("version"),"盘点版本")!=number(s.get("version")))throw conflict("盘点单已变化，请刷新后重新核对");return s;}
    private void audit(String action,long id,String detail){db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) SELECT ?,'inventory_count',?,user_id,coalesce(nullif(nick_name,''),user_name),? FROM sys_user WHERE user_id=?",action,Long.toString(id),detail,actor());}
    private static String decimal(long n,int scale){return BigDecimal.valueOf(n,scale).stripTrailingZeros().toPlainString();}
    /** The stock row is locked: a count snapshot must have a reproducible movement boundary. */
    private Object snapshotMovement(long stock,long quantity){var r=p.one("SELECT coalesce(sum(qty_m),0) AS total,max(id) AS boundary FROM lab_movement WHERE stock_id=?",stock);if(MaterialPosting.safeAmount(r.get("total"),true)!=quantity)throw conflict("库存 #"+stock+" 数量与流水不一致，请先核对");return r.get("boundary");}
    private SortedSet<Long> stockIds(ObjectNode b){var input=b.get("stockIds");if(input==null||!input.isArray()||input.isEmpty()||input.size()>200)throw bad("请选择1至200个库存批次");var ids=new TreeSet<Long>();for(var n:input)if(!ids.add(integer(n,"库存")))throw bad("库存批次重复");return ids;}
    private void insertLines(long id,SortedSet<Long> ids){
        for(long stock:ids){var row=p.one("SELECT s.id,s.version,s.qty_m,s.region_id,m.active FROM lab_stock s JOIN lab_material m ON m.id=s.material_id WHERE s.id=? FOR UPDATE",stock);if(!Boolean.TRUE.equals(row.get("active"))||row.get("region_id")==null)throw conflict("库存 #"+stock+" 的物资已停用或未设置区域，请先核对");db.update("INSERT INTO lab_inventory_count_line(count_id,stock_id,stock_version,book_qty_m,snapshot_movement_id) VALUES(?,?,?,?,?)",id,stock,row.get("version"),row.get("qty_m"),snapshotMovement(stock,number(row.get("qty_m"))));}
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> list(int page,int size){access();if(page<1||page>1000000||size<1||size>100)throw bad("分页无效");long total=db.queryForObject("SELECT count(*) FROM lab_inventory_count",Long.class);var rows=db.queryForList("SELECT c.id,c.title,c.status,c.version,c.created_at::text AS \"createdAt\",u.nick_name AS \"creatorName\",count(l.id) AS \"lineCount\",count(l.counted_qty_m) AS \"countedCount\" FROM lab_inventory_count c JOIN sys_user u ON u.user_id=c.created_by LEFT JOIN lab_inventory_count_line l ON l.count_id=c.id GROUP BY c.id,u.nick_name ORDER BY c.id DESC LIMIT ? OFFSET ?",size,(page-1L)*size);return Map.of("items",rows,"total",total,"page",page,"pageSize",size);}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> detail(long id){access();var header=sheet(id,false);var lines=db.queryForList("""
        SELECT l.id,l.stock_id AS "stockId",l.stock_version AS "stockVersion",l.book_qty_m AS "bookQtyM",l.counted_qty_m AS "countedQtyM",l.amount_cents AS "amountCents",l.reason,l.unit_codes::text AS "unitCodes",l.adjustment_id AS "adjustmentId",
        s.version AS "currentStockVersion",s.qty_m AS "currentQtyM",m.id AS "catalogId",m.name,m.specification AS spec,m.unit,m.tracking_mode AS "trackingMode",s.manufacturer,s.batch,s.warehouse,coalesce(s.expiry_date::text,'') AS "expiryDate",coalesce(r.name,'') AS "regionName"
        FROM lab_inventory_count_line l JOIN lab_stock s ON s.id=l.stock_id JOIN lab_material m ON m.id=s.material_id LEFT JOIN lab_material_region r ON r.id=s.region_id WHERE l.count_id=? ORDER BY l.id
        """,id);for(var line:lines)line.put("unitCodes",RecordService.JSON.readTree((String)line.get("unitCodes")));var result=new LinkedHashMap<String,Object>(header);result.put("lines",lines);return result;}
    @SuppressWarnings("unchecked") private Map<String,Object> detailWithLine(long id,long lineId){var result=detail(id);var lines=(List<Map<String,Object>>)result.get("lines");if(lines.stream().noneMatch(line->number(line.get("id"))==lineId))throw conflict("该盘点明细已被移除，请刷新单据");return result;}
    @Transactional public Object create(ObjectNode b){access();String key=text(b,"requestIdempotencyKey",36,false);Object saved=p.mutations.once(key,"inventory-count/create",b.toString(),()->{
        String title=text(b,"title",200,false);var ids=stockIds(b);
        db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");long id=db.queryForObject("INSERT INTO lab_inventory_count(title,created_by) VALUES(?,?) RETURNING id",Long.class,title,actor());
        insertLines(id,ids);
        audit("CREATE",id,"创建盘点单，批次数="+ids.size());return Map.of("id",id);
    });return detail(number(((Map<?,?>)saved).get("id")));}
    @Transactional public Object addLines(long id,ObjectNode b){access();String key=text(b,"requestIdempotencyKey",36,false);p.mutations.once(key,"inventory-count/add/"+id,b.toString(),()->{
        var ids=stockIds(b);db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");editable(id,b);
        var existing=db.queryForList("SELECT stock_id FROM lab_inventory_count_line WHERE count_id=?",Long.class,id);if(existing.size()+ids.size()>200)throw bad("盘点单最多包含200个批次");if(ids.stream().anyMatch(existing::contains))throw conflict("部分批次已在盘点单中，请勿重复添加");
        insertLines(id,ids);db.update("UPDATE lab_inventory_count SET version=version+1 WHERE id=?",id);audit("ADD",id,"追加批次="+ids.size());return Map.of("id",id);
    });var result=detail(id);@SuppressWarnings("unchecked") var lines=(List<Map<String,Object>>)result.get("lines");var present=new HashSet<Long>();for(var line:lines)present.add(number(line.get("stockId")));if(!present.containsAll(stockIds(b)))throw conflict("此前追加的部分批次已被移除，请刷新单据");return result;}
    @Transactional public Object removeLine(long id,long lineId,ObjectNode b){access();String key=text(b,"requestIdempotencyKey",36,false);p.mutations.once(key,"inventory-count/remove/"+id+"/"+lineId,b.toString(),()->{
        editable(id,b);p.one("SELECT id FROM lab_inventory_count_line WHERE id=? AND count_id=? FOR UPDATE",lineId,id);
        if(db.queryForObject("SELECT count(*) FROM lab_inventory_count_line WHERE count_id=?",Long.class,id)<=1)throw conflict("盘点单至少保留一个批次；不再盘点请作废整单");
        db.update("DELETE FROM lab_inventory_count_line WHERE id=? AND count_id=?",lineId,id);db.update("UPDATE lab_inventory_count SET version=version+1 WHERE id=?",id);audit("REMOVE",id,"移除盘点明细 #"+lineId);return Map.of("id",id);
    });return detail(id);}
    @Transactional public Object saveLine(long id,long lineId,ObjectNode b){access();String key=text(b,"requestIdempotencyKey",36,false);p.mutations.once(key,"inventory-count/line/"+id+"/"+lineId,b.toString(),()->{
        editable(id,b);var row=p.one("SELECT l.*,m.tracking_mode FROM lab_inventory_count_line l JOIN lab_stock s ON s.id=l.stock_id JOIN lab_material m ON m.id=s.material_id WHERE l.id=? AND l.count_id=? FOR UPDATE",lineId,id);
        long counted=scaled(b.get("countedQuantity"),3,true),book=number(row.get("book_qty_m")),diff=counted-book;boolean unit="unit".equals(row.get("tracking_mode"));
        if(unit&&(counted%1000!=0||book%1000!=0))throw bad("逐件实盘数量必须为整数");if(unit&&diff>0)throw conflict("逐件盘盈请先核对借出、归还及单件码，不能直接新增单件");
        String reason=text(b,"reason",1000,diff==0);Long amount=diff==0?null:scaled(b.get("amount"),2,true);var values=b.get("unitCodes");var codes=new TreeSet<String>();if(values!=null){if(!values.isArray()||values.size()>1000)throw bad("单件码无效");for(var n:values)if(!n.isString()||n.asString().isBlank()||n.asString().length()>128||!codes.add(n.asString().strip()))throw bad("单件码无效或重复");}
        if(unit&&diff<0&&codes.size()!=-diff/1000||(!unit||diff==0)&&!codes.isEmpty())throw bad("盘亏单件码数量与差异不一致");
        for(String code:codes){var matches=db.queryForList("SELECT id FROM lab_stock_unit WHERE code=? AND stock_id=? AND state='in_stock'",code,row.get("stock_id"));if(matches.size()!=1)throw conflict("单件码不属于该批次当前在库物品："+code);}
        db.update("UPDATE lab_inventory_count_line SET counted_qty_m=?,amount_cents=?,reason=?,unit_codes=?::jsonb WHERE id=?",counted,amount,reason,com.alibaba.fastjson2.JSON.toJSONString(codes),lineId);db.update("UPDATE lab_inventory_count SET version=version+1 WHERE id=?",id);audit("EDIT",id,"登记盘点明细 #"+lineId);return Map.of("id",id);
    });return detailWithLine(id,lineId);}
    @Transactional public Object refreshLine(long id,long lineId,ObjectNode b){access();String key=text(b,"requestIdempotencyKey",36,false);p.mutations.once(key,"inventory-count/refresh/"+id+"/"+lineId,b.toString(),()->{
        db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");editable(id,b);var row=p.one("SELECT l.stock_id,s.version,s.qty_m FROM lab_inventory_count_line l JOIN lab_stock s ON s.id=l.stock_id WHERE l.id=? AND l.count_id=? FOR UPDATE",lineId,id);
        db.update("UPDATE lab_inventory_count_line SET stock_version=?,book_qty_m=?,snapshot_movement_id=?,counted_qty_m=NULL,amount_cents=NULL,reason='',unit_codes='[]'::jsonb WHERE id=?",row.get("version"),row.get("qty_m"),snapshotMovement(number(row.get("stock_id")),number(row.get("qty_m"))),lineId);db.update("UPDATE lab_inventory_count SET version=version+1 WHERE id=?",id);audit("REFRESH",id,"更新明细 #"+lineId+" 账面快照并清除原实盘");return Map.of("id",id);
    });return detailWithLine(id,lineId);}
    @Transactional public Object cancel(long id,ObjectNode b){access();String key=text(b,"requestIdempotencyKey",36,false);p.mutations.once(key,"inventory-count/cancel/"+id,b.toString(),()->{editable(id,b);db.update("UPDATE lab_inventory_count SET status='cancelled',version=version+1,closed_by=?,closed_at=now() WHERE id=?",actor(),id);audit("CANCEL",id,"作废未入账盘点单");return Map.of("id",id);});return detail(id);}
    @Transactional public Object submit(long id,ObjectNode b){access();String key=text(b,"requestIdempotencyKey",36,false);p.mutations.once(key,"inventory-count/submit/"+id,b.toString(),()->{
        db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");editable(id,b);var date=MaterialPosting.date(b.get("date"),false);
        var rows=db.queryForList("SELECT l.*,s.version AS current_version,s.qty_m AS current_qty,s.material_id,s.region_id,s.warehouse,s.batch,s.expiry_date,s.manufacturer FROM lab_inventory_count_line l JOIN lab_stock s ON s.id=l.stock_id WHERE l.count_id=? ORDER BY l.stock_id FOR UPDATE",id);
        if(rows.isEmpty()||rows.size()>200)throw conflict("盘点单无有效明细");
        for(var row:rows){if(row.get("counted_qty_m")==null)throw conflict("存在未填写实盘数量的明细");if(number(row.get("stock_version"))!=number(row.get("current_version"))||number(row.get("book_qty_m"))!=number(row.get("current_qty")))throw conflict("库存 #"+row.get("stock_id")+" 已变化，请刷新该明细并重新盘点");}
        for(var row:rows){long book=number(row.get("book_qty_m")),counted=number(row.get("counted_qty_m")),diff=counted-book;if(diff==0)continue;
            var input=RecordService.JSON.createObjectNode();input.put("catalogId",number(row.get("material_id")));input.put("regionId",number(row.get("region_id")));input.put("warehouse",row.get("warehouse").toString());input.put("batch",row.get("batch").toString());input.put("expiryDate",Objects.toString(row.get("expiry_date"),""));input.put("manufacturer",row.get("manufacturer").toString());
            input.put("stockId",number(row.get("stock_id")));input.put("stockVersion",number(row.get("stock_version")));input.put("physicalCount",true);input.put("countedQuantity",decimal(counted,3));input.put("adjustKind","inventory");input.put("direction",diff<0?"decrease":"increase");input.put("quantity",decimal(Math.abs(diff),3));input.put("amount",decimal(number(row.get("amount_cents")),2));input.put("reason",row.get("reason").toString());input.put("date",date.toString());input.put("note","盘点单 #"+id+"，明细 #"+row.get("id"));input.set("unitCodes",RecordService.JSON.readTree(row.get("unit_codes").toString()));input.put("requestIdempotencyKey",UUID.nameUUIDFromBytes((key+":"+row.get("id")).getBytes(StandardCharsets.UTF_8)).toString());
            var posted=(Map<?,?>)adjustments.adjust(input);db.update("UPDATE lab_inventory_count_line SET adjustment_id=? WHERE id=?",number(posted.get("id")),row.get("id"));
        }
        db.update("UPDATE lab_inventory_count SET status='completed',version=version+1,closed_by=?,closed_at=now() WHERE id=?",actor(),id);audit("COMPLETE",id,"确认盘点并按差异入账，批次数="+rows.size());return Map.of("id",id);
    });return detail(id);}
}
