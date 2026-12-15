package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import com.alibaba.fastjson2.JSON;
import com.ruoyi.common.exception.ServiceException;
import java.time.LocalDate;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;
import org.springframework.transaction.annotation.Isolation;
import tools.jackson.databind.JsonNode;
import tools.jackson.databind.node.ObjectNode;

@Service
public class MaterialArrivalService {
    private final MaterialPosting p; private final JdbcTemplate db; private final MaterialRequestService requests; private final MaterialCatalogService catalog; private final MaterialLocationService locations;
    public MaterialArrivalService(MaterialPosting p,MaterialRequestService requests,MaterialCatalogService catalog,MaterialLocationService locations){this.p=p;this.db=p.db;this.requests=requests;this.catalog=catalog;this.locations=locations;}
    static final String HEAD="id,request_id AS \"requestId\",request_revision AS \"requestRevision\",document_version AS \"documentVersion\",request_version AS \"requestVersion\",status,version,operator_id AS \"operatorId\",operator_name AS \"actorName\",recipient_id AS \"recipientId\",recipient_name AS \"recipientName\",reviewer_id AS \"reviewerId\",reviewer_name AS \"reviewerName\",reason,created_at::text AS \"createdAt\"";
    private Map<String,Object> materialPerson(long id) {
        var rows=db.queryForList("SELECT u.user_id AS id,u.nick_name AS name FROM sys_user u WHERE u.user_id=? AND u.status='0' AND u.del_flag='0' FOR SHARE",id);
        if(rows.size()!=1)throw new ServiceException("账号已停用或不存在",403);
        return rows.getFirst();
    }
    public List<Map<String,Object>> recipients(){var person=materialPerson(actor());return List.of(Map.of("id",person.get("id"),"name",person.get("name"),"postName","当前办理人"));}
    private boolean mayReviewOwn() {
        return !db.queryForList("SELECT 1 FROM sys_user_role ur JOIN sys_role r ON r.role_id=ur.role_id WHERE ur.user_id=? AND r.status='0' AND r.del_flag='0' AND lower(r.role_key) IN ('material','admin') LIMIT 1",actor()).isEmpty();
    }
    public Map<String,Object> position(long catalogId,long regionId,String warehouse,String batch,String expiry,String manufacturer){
        return locations.position(catalogId,regionId,warehouse,batch,expiry);}

    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> queue(long id){requests.detail(id);var rows=db.queryForList("SELECT "+HEAD+",items FROM lab_arrival WHERE request_id=? ORDER BY id DESC",id);
        boolean ownAllowed=p.perms.hasPermi("materials:receipt:review") && mayReviewOwn(),amount=p.perms.hasPermi("materials:amount:read");
        var values=new HashMap<String,Map<String,Object>>();
        if(amount)for(var v:db.queryForList("""
            SELECT e.arrival_id,e.line_id,p.state,e.amount_cents+coalesce((SELECT sum(c.delta_cents) FROM lab_movement m JOIN lab_cost_correction c ON c.movement_id=m.id WHERE m.stock_id=e.stock_id AND m.source=concat('receipt:',e.id)),0) AS effective
            FROM lab_receipt e LEFT JOIN lab_receipt_price p ON p.receipt_id=e.id
            WHERE e.type='acceptance' AND e.arrival_id IN (SELECT id FROM lab_arrival WHERE request_id=?)
            """,id)){
            String key=v.get("arrival_id")+":"+v.get("line_id");if(values.put(key,v)!=null)throw conflict("到货验收金额来源重复，请核对流水");
        }
        for(var row:rows){row.put("canReview","pending".equals(row.get("status"))&&p.perms.hasPermi("materials:receipt:review")&&(ownAllowed || (number(row.get("operatorId"))!=actor()&&number(row.get("recipientId"))!=actor())));var saved=RecordService.JSON.readTree((String)row.remove("items"));
            for(var n:saved){var item=(ObjectNode)n;if(!amount){item.remove("amount");item.remove("amountPending");item.remove("zeroAmountReason");continue;}
                long lineId=integer(item.get("itemId"),"到货明细");var v=values.get(row.get("id")+":"+lineId);
                if(v==null&&"approved".equals(row.get("status"))&&scaled(item.get("quantity"),3,true)>0)throw conflict("已确认到货缺少验收金额流水，请先核对");
                if(v!=null){boolean pending="pending".equals(v.get("state"));item.put("amountPending",pending);
                    if(pending){item.remove("amount");item.remove("zeroAmountReason");}else item.put("amount",java.math.BigDecimal.valueOf(MaterialPosting.safeAmount(v.get("effective"),false),2).toPlainString());}}
            row.put("items",saved);}
        return Map.of("items",rows,"total",rows.size());}
    private Map<String,Object> lockOrder(long id){return p.one("SELECT id,revision,version,status FROM lab_request WHERE id=? FOR UPDATE",id);}
    private static void same(Map<String,Object> row,String key,long v){if(number(row.get(key))!=v)throw conflict("版本已变化，请重新核对");}
    private record Intake(long id,Map<String,Object> line,Long catalog,String tracking,long qty,long rejected,long cents,boolean pending,String manufacturer,LocalDate date,LocalDate expiry,String batch,String warehouse,String location,ObjectNode body){}
    private List<Intake> validate(long id,JsonNode items,boolean submitting){
        if(items==null||!items.isArray()||items.isEmpty()||items.size()>200)throw bad("请选择1至200行本次到货");
        var out=new ArrayList<Intake>();var seen=new HashSet<Long>();long unitCount=0;
        for(var n:items){if(!(n instanceof ObjectNode b))throw bad("到货明细须为对象");if(b.has("amountPending")&&!b.get("amountPending").isBoolean())throw bad("金额待补标记须为布尔值");if(b.has("unitCodes"))throw conflict("已登记的单件码不能再次验收，新单件由系统生成永久码");long item=integer(b.get("itemId"),"明细");if(!seen.add(item))throw bad("本次到货有重复明细");
            var l=p.one("SELECT *,snapshot::text AS paper FROM lab_request_line WHERE request_id=? AND id=? FOR UPDATE",id,item);same(l,"version",integer(b.get("itemVersion"),"明细版本"));
            long qty=scaled(b.get("quantity"),3,true), rejected=b.has("rejectedQuantity")?scaled(b.get("rejectedQuantity"),3,true):0;
            var amount=b.get("amount");boolean noAmount=amount==null||amount.isNull()||amount.isString()&&amount.asString("").isBlank();
            boolean pending=b.path("amountPending").asBoolean(qty>0&&noAmount);
            if(pending&&(qty==0||!noAmount||!text(b,"zeroAmountReason",1000,true).isEmpty()))throw bad("金额待补须有合格数量，且不能同时填写金额或零金额原因");
            long cents=pending||qty==0&&noAmount?0:scaled(amount,2,true);
            if(number(l.get("closed_m"))>0)throw conflict("该明细已经差缺结案");if(qty+rejected==0)throw bad("合格量与拒收量不能同时为零");if(qty+rejected>number(l.get("qty_m"))-number(l.get("received_m"))-number(l.getOrDefault("closed_m",0)))throw conflict("本次到货超过剩余申报数量");
            if(qty==0&&cents!=0)throw bad("仅拒收时实付须为零");if(qty>0&&!pending&&cents==0)text(b,"zeroAmountReason",1000,false);if(rejected>0){if(submitting)p.allow("materials:receipt:reject");text(b,"rejectedReason",1000,false);}
            String status=text(b,"manufacturerStatus",16,false), manufacturer=text(b,"manufacturer",300,true), expected=(String)l.get("manufacturer");
            if(status.equals("unknown")){text(b,"manufacturerReason",1000,false);manufacturer="";}else if(!status.equals("known"))throw bad("厂家状态无效");
            else if(qty>0){if(Set.of("未标明","未知","不详").contains(manufacturer))throw bad("请填写真实厂家或留空");if(!expected.isEmpty()&&!expected.equals(manufacturer))text(b,"differenceReason",1000,false);}
            Long master=(Long)l.get("material_id");if(b.hasNonNull("catalogId")){long supplied=integer(b.get("catalogId"),"主档");if(master!=null&&master!=supplied)throw conflict("不能更换已关联物资");master=supplied;}
            String tracking;if(b.has("newCatalog")){if(master!=null||!(b.get("newCatalog") instanceof ObjectNode create))throw bad("关联或新建只能选择一种");if(submitting){p.allow("materials:catalog");require(p.perms.hasRole("MATERIAL"));}catalog.fields(create);tracking=text(create,"trackingMode",16,false);if(!Set.of("unit","quantity").contains(tracking))throw bad("管理方式无效");}
            else {if(master==null)throw bad("请先关联物资主档");tracking=(String)p.one("SELECT tracking_mode FROM lab_material WHERE id=? AND active FOR SHARE",master).get("tracking_mode");}
            if(tracking.equals("unit")&&(qty%1000!=0||rejected%1000!=0||qty>1000000||number(l.get("qty_m"))%1000!=0))throw bad("逐件须为整数，每次最多1000件");if(tracking.equals("unit")){unitCount+=qty/1000;if(unitCount>1000)throw bad("本次到货最多生成1000个单件码，请分次办理");}
            String warehouse=b.has("warehouse")?text(b,"warehouse",50,qty==0):(String)l.get("warehouse");
            if(qty>0&&l.get("region_id")==null)throw conflict("请先核对明细归属区域");
            if((qty>0||!warehouse.isEmpty())&&!MaterialDictionaryService.warehouseCodes().contains(warehouse))throw bad("请选择实际入库仓库");
            String location=text(b,"location",200,qty==0||!b.has("warehouse"));
            text(b,"note",2000,true);
            out.add(new Intake(item,l,master,tracking,qty,rejected,cents,pending,manufacturer,MaterialPosting.date(b.get("date"),false),MaterialPosting.date(b.get("expiryDate"),true),text(b,"batch",60,true),warehouse,location,b));
        }return out;
    }
    @Transactional public Object submit(long id,ObjectNode b){p.allow("materials:receive");var op=materialPerson(actor());if(b.hasNonNull("recipientId")&&integer(b.get("recipientId"),"实领人")!=actor())throw bad("到货收领人须为当前办理人");
        return p.mutations.once(text(b,"requestIdempotencyKey",36,false),"receipt/pending/"+id,b.toString(),()->{var r=lockOrder(id);same(r,"version",integer(b.get("version"),"申报版本"));
            if(!Set.of("submitted","partial").contains(r.get("status")))throw conflict("非待验收申报");if(!db.queryForList("SELECT id FROM lab_arrival WHERE request_id=? AND status='pending'",id).isEmpty())throw conflict("已有待复核到货");
            var items=b.get("items");validate(id,items,true);
            long arrival=db.queryForObject("INSERT INTO lab_arrival(request_id,request_revision,request_version,operator_id,operator_name,operator_post,recipient_id,recipient_name,recipient_post,items) VALUES(?,?,?,?,?,?,?,?,?,?) RETURNING id",Long.class,id,r.get("revision"),r.get("version"),actor(),op.get("name"),null,actor(),op.get("name"),null,items.toString());return Map.of("arrivalId",arrival,"status","pending","version",1);});}
    /** Material administrators may confirm receipt and post inventory atomically. */
    @Transactional public Object confirm(long id,ObjectNode b){
        p.allow("materials:receive");p.allow("materials:receipt:review");require(mayReviewOwn());
        String key=text(b,"requestIdempotencyKey",36,false);
        return p.mutations.once(key,"receipt/confirm/"+id,b.toString(),()->{
            var input=b.deepCopy();input.put("requestIdempotencyKey",UUID.nameUUIDFromBytes(("receipt-confirm-submit:"+actor()+":"+id+":"+key).getBytes(java.nio.charset.StandardCharsets.UTF_8)).toString());
            @SuppressWarnings("unchecked") var pending=(Map<String,Object>)submit(id,input);
            var review=RecordService.JSON.createObjectNode();review.put("version",1);review.put("reason","");review.put("requestIdempotencyKey",UUID.nameUUIDFromBytes(("receipt-confirm-review:"+actor()+":"+id+":"+key).getBytes(java.nio.charset.StandardCharsets.UTF_8)).toString());
            return review(number(pending.get("arrivalId")),"approve",review);
        });
    }
    @Transactional public Object review(long arrival,String action,ObjectNode b){p.allow("materials:receipt:review");var reviewer=materialPerson(actor());
        return p.mutations.once(text(b,"requestIdempotencyKey",36,false),"receipt/"+arrival+"/"+action,b.toString(),()->{
            long id=number(p.one("SELECT request_id FROM lab_arrival WHERE id=?",arrival).get("request_id"));var order=lockOrder(id);var a=p.one("SELECT * FROM lab_arrival WHERE id=? FOR UPDATE",arrival);
            require(mayReviewOwn()||(number(a.get("operator_id"))!=actor()&&number(a.get("recipient_id"))!=actor()));same(a,"version",integer(b.get("version"),"复核版本"));if(!a.get("status").equals("pending"))throw conflict("此到货已复核");
            boolean approve=action.equals("approve");String reason=text(b,"reason",1000,approve);
            if(approve){if(!Set.of("submitted","partial").contains(order.get("status")))throw conflict("申报状态已变化");same(order,"version",number(a.get("request_version")));
                if(a.get("operator_post")!=null){for(String duty:List.of("operator","recipient")){var person=p.person("receipt",duty,number(a.get(duty+"_id")));if(!Objects.equals(person.get("post"),a.get(duty+"_post")))throw conflict("历史到货岗位配置已变化，请驳回重报");}}else materialPerson(number(a.get("operator_id")));
                var initialPositions=new HashMap<Long,Integer>();
                for(var row:validate(id,RecordService.JSON.readTree((String)a.get("items")),false))post(arrival,number(order.get("revision")),row,number(a.get("operator_id")),initialPositions);
                db.update("UPDATE lab_request SET version=version+1 WHERE id=?",id);}
            String status=approve?"approved":"rejected";db.update("UPDATE lab_arrival SET status=?,version=version+1,reviewer_id=?,reviewer_name=?,reviewer_post=?,reviewed_at=now(),reason=? WHERE id=?",status,actor(),reviewer.get("name"),null,reason,arrival);
            return Map.of("arrivalId",arrival,"status",status,"version",number(a.get("version"))+1);});}
    private void post(long arrival,long revision,Intake r,long operator,Map<Long,Integer> initialPositions){var l=r.line;var b=r.body;
        long master=r.catalog!=null?r.catalog:number(catalog.createRow((ObjectNode)b.get("newCatalog"),false).get("id"));
        var info=p.one("SELECT code,name,specification AS spec,unit,tracking_mode AS \"trackingMode\" FROM lab_material WHERE id=?",master);
        var requestIdentity = JSON.parseObject((String)l.get("paper"));
        String purchaseCode = requestIdentity.getString("purchaseCode");
        if (purchaseCode != null && !purchaseCode.isBlank() && l.get("material_id") == null &&
            List.of("name","spec","unit").stream().anyMatch(field -> !Objects.toString(info.get(field),"").equalsIgnoreCase(requestIdentity.getString(field))))
            throw conflict("实际入库物资与申报的公司存货编码不符，请核对名称、规格和单位");
        if (purchaseCode != null) info.put("purchaseCode",purchaseCode);
        if(l.get("material_id")==null)db.update("UPDATE lab_request_line SET material_id=?,snapshot=?::jsonb WHERE id=?",master,JSON.toJSONString(info),r.id);
        var snapshot=new LinkedHashMap<>(info);snapshot.put("catalogId",master);snapshot.put("regionId",l.get("region_id"));snapshot.put("warehouse",r.qty>0?r.warehouse:"");snapshot.put("batch",r.batch);snapshot.put("expiryDate",Objects.toString(r.expiry,""));snapshot.put("manufacturer",r.manufacturer);snapshot.put("expectedManufacturer",l.get("manufacturer"));
        for(var key:List.of("manufacturerStatus","manufacturerReason","differenceReason","zeroAmountReason","rejectedReason","note"))snapshot.put(key,text(b,key,2000,true));
        if(r.qty>0){long stock=p.stock(master,number(l.get("region_id")),r.warehouse,r.batch,r.expiry,r.manufacturer);p.validateTrackedCost(stock);
            var position=p.one("SELECT l.* FROM lab_stock_location l JOIN lab_stock s ON s.material_id=l.material_id AND s.region_id IS NOT DISTINCT FROM l.region_id AND s.warehouse=l.warehouse AND s.batch=l.batch AND s.expiry_date IS NOT DISTINCT FROM l.expiry_date WHERE s.id=?",stock);
            int version=((Number)position.get("version")).intValue();
            Integer initial=initialPositions.putIfAbsent(number(position.get("id")),version);
            if(b.has("locationVersion")){var v=b.get("locationVersion");if(!v.isIntegralNumber()||!v.canConvertToInt()||v.intValue()!=(initial==null?version:initial))throw conflict("库存位置已变化");}
            String location=(String)position.get("location");
            if(!r.location.isEmpty()&&!r.location.equals(location)){
                if(initial!=null)throw bad("同批次的实际存放位置必须一致");
                if(!stockLocationWriter(operator))throw new ServiceException("填报人没有修改库存位置权限",403);
                locations.set(position,version,r.location,"到货登记位置",operator);location=r.location;}
            snapshot.put("location",location);
            long event=event(r,arrival,revision,stock,"acceptance",snapshot,operator);long movement=p.move(stock,r.qty,r.cents,"receipt:"+event);
            if(r.pending){db.update("INSERT INTO lab_receipt_price(receipt_id,stock_id,state) VALUES(?,?,'pending')",event,stock);
                db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) SELECT 'PRICE_PENDING','material_receipt',?,user_id,coalesce(nullif(nick_name,''),user_name),'验收已入库，金额待补' FROM sys_user WHERE user_id=?",Long.toString(event),actor());}
            if(r.tracking.equals("unit"))for(long i=0;i<r.qty/1000;i++)db.update("INSERT INTO lab_stock_unit(stock_id,source_movement_id) VALUES(?,?)",stock,movement);
        }if(r.rejected>0){snapshot.remove("location");snapshot.put("warehouse","");event(r,arrival,revision,null,"rejection",snapshot,operator);}
        db.update("UPDATE lab_request_line SET received_m=received_m+?,version=version+1 WHERE id=?",r.qty,r.id);
    }
    private boolean stockLocationWriter(long id){return id==1||!db.queryForList("SELECT 1 FROM sys_user_role ur JOIN sys_role r ON r.role_id=ur.role_id JOIN sys_role_menu rm ON rm.role_id=r.role_id JOIN sys_menu m ON m.menu_id=rm.menu_id WHERE ur.user_id=? AND r.status='0' AND r.del_flag='0' AND m.status='0' AND m.perms='materials:stock:location' LIMIT 1",id).isEmpty();}
    private long event(Intake r,long arrival,long rev,Long stock,String type,Map<String,Object> snapshot,long operator){boolean ok=type.equals("acceptance");return db.queryForObject("INSERT INTO lab_receipt(line_id,arrival_id,stock_id,type,qty_m,rejected_m,amount_cents,snapshot,reason,event_date,request_revision,created_by) VALUES(?,?,?,?,?,?,?,?,?,?,?,?) RETURNING id",Long.class,r.id,arrival,stock,type,ok?r.qty:0,ok?0:r.rejected,ok?r.cents:0,JSON.toJSONString(snapshot),ok?"":text(r.body,"rejectedReason",1000,false),r.date,rev,operator);}
}
