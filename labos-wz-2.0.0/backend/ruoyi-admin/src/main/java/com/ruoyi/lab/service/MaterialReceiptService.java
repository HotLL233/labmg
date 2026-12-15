package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import com.alibaba.fastjson2.JSON;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Isolation;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.node.ObjectNode;

@Service
public class MaterialReceiptService {
    private final MaterialPosting p; private final JdbcTemplate db; private final MaterialRequestService requests;
    public MaterialReceiptService(MaterialPosting p,MaterialRequestService requests){this.p=p;this.db=p.db;this.requests=requests;}
    @Transactional public Object close(long orderId,long lineId,ObjectNode b){p.allow("materials:receipt:close");
        return p.mutations.once(text(b,"requestIdempotencyKey",36,false),"close/"+orderId+"/"+lineId,b.toString(),()->{
            var r=p.one("SELECT status,version,revision FROM lab_request WHERE id=? FOR UPDATE",orderId);var l=p.one("SELECT *,snapshot::text AS paper FROM lab_request_line WHERE id=? AND request_id=? FOR UPDATE",lineId,orderId);
            if(!Set.of("submitted","partial").contains(r.get("status"))||integer(b.get("requestVersion"),"单据版本")!=number(r.get("version"))||integer(b.get("version"),"行版本")!=number(l.get("version")))throw conflict("申报状态或版本已变化");
            if(!db.queryForList("SELECT id FROM lab_arrival WHERE request_id=? AND status='pending'",orderId).isEmpty())throw conflict("须先处理待复核到货");
            long rest=number(l.get("qty_m"))-number(l.get("received_m"))-number(l.get("closed_m"));if(rest<1||number(l.get("closed_m"))!=0)throw conflict("该行已无待结案需求");String reason=text(b,"reason",1000,false);
            long event=db.queryForObject("INSERT INTO lab_receipt(line_id,type,qty_m,amount_cents,closed_m,snapshot,reason,event_date,created_by,request_revision) VALUES(?,'close',0,0,?,?,?,CURRENT_DATE,?,?) RETURNING id",Long.class,lineId,rest,l.get("paper"),reason,actor(),r.get("revision"));
            db.update("UPDATE lab_request_line SET closed_m=?,version=version+1 WHERE id=?",rest,lineId);db.update("UPDATE lab_request SET version=version+1 WHERE id=?",orderId);return Map.of("eventId",event,"eventItemId",lineId);});}
    @Transactional public Object undo(long source,String type,ObjectNode b){p.allow(type.equals("reversal")?"materials:receipt:reverse":"materials:receipt:withdraw");
        return p.mutations.once(text(b,"requestIdempotencyKey",36,false),type+"/"+source,b.toString(),()->{
            long order=number(p.one("SELECT l.request_id FROM lab_receipt e JOIN lab_request_line l ON l.id=e.line_id WHERE e.id=?",source).get("request_id"));
            var r=p.one("SELECT revision,version FROM lab_request WHERE id=? FOR UPDATE",order);var e=p.one("SELECT * FROM lab_receipt WHERE id=? FOR UPDATE",source);
            var l=p.one("SELECT version,closed_m,snapshot::text AS paper FROM lab_request_line WHERE id=? FOR UPDATE",e.get("line_id"));
            if(integer(b.get("requestVersion"),"单据版本")!=number(r.get("version"))||integer(b.get("version"),"行版本")!=number(l.get("version")))throw conflict("单据或明细版本已变化");
            if(!e.get("type").equals("acceptance")||!db.queryForList("SELECT id FROM lab_receipt WHERE original_id=?",source).isEmpty())throw conflict("只有未冲正、未撤销的合格验收可办理");
            if(number(l.get("closed_m"))>0)throw conflict("该明细已差缺结案，不能撤销或冲正验收");
            String reason=text(b,"reason",1000,false);long stock=number(e.get("stock_id"));p.one("SELECT id FROM lab_stock WHERE id=? FOR UPDATE",stock);p.validateTrackedCost(stock);long inbound=number(p.one("SELECT id FROM lab_movement WHERE source=? AND stock_id=?","receipt:"+source,stock).get("id"));
            if(Boolean.TRUE.equals(db.queryForObject("SELECT EXISTS(SELECT 1 FROM lab_receipt_price p JOIN lab_movement src ON src.stock_id=p.stock_id AND (src.id=p.opening_movement_id OR src.source=concat('receipt:',p.receipt_id)) WHERE p.stock_id=? AND p.state='pending' AND "+MaterialPendingImpact.outstanding("p",null)+" AND EXISTS(SELECT 1 FROM lab_movement later WHERE later.stock_id=p.stock_id AND later.id>src.id AND later.qty_m<0 AND NOT ("+MaterialPendingImpact.neutralReversal("later")+")))",Boolean.class,stock)))throw conflict("该批次金额待补且已有后续出库，暂不能冲正；请先补价并核对流水。");
            if(!db.queryForList("SELECT inbound_id FROM lab_movement_use WHERE inbound_id=? LIMIT 1",inbound).isEmpty()||!db.queryForList("SELECT id FROM lab_stock_unit WHERE source_movement_id=? AND state<>'in_stock' LIMIT 1",inbound).isEmpty()||
                !db.queryForList("SELECT m.id FROM lab_movement m WHERE m.stock_id=? AND m.id>? AND m.qty_m<0 AND NOT ("+MaterialPendingImpact.neutralReversal("m")+") AND NOT EXISTS(SELECT 1 FROM lab_movement_use a WHERE a.outbound_id=m.id) LIMIT 1",stock,inbound).isEmpty())throw conflict("该验收已有领用或出库流水，不能撤销或冲正");
            long q=number(e.get("qty_m")),c=p.effectiveMovementAmount(inbound);if(c<0)throw conflict("验收有效金额无效");long event=db.queryForObject("INSERT INTO lab_receipt(line_id,stock_id,type,qty_m,amount_cents,original_id,arrival_id,snapshot,reason,event_date,created_by,request_revision) VALUES(?,?,?,?,?,?,?,?,?,CURRENT_DATE,?,?) RETURNING id",Long.class,e.get("line_id"),stock,type,-q,-c,source,e.get("arrival_id"),Objects.requireNonNullElse(e.get("snapshot"),l.get("paper")),reason,actor(),r.get("revision"));
            long move=p.move(stock,-q,-c,type+":"+event);db.update("UPDATE lab_stock_unit SET state='reversed',exit_movement_id=?,version=version+1 WHERE source_movement_id=?",move,inbound);
            db.update("UPDATE lab_request_line SET received_m=received_m-?,version=version+1 WHERE id=?",q,e.get("line_id"));db.update("UPDATE lab_request SET status='submitted',version=version+1 WHERE id=?",order);return Map.of("eventId",event,"eventItemId",e.get("line_id"),"originalReceiptId",source);});}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> events(Long order,Long item,int page,int size){
        return events(order,item,page,size,null,null,false);
    }
    List<Map<String,Object>> paperSources(long order){
        return db.queryForList("""
            SELECT concat('arrival-',a.id) AS key,concat('到货 #',a.id,' · ',coalesce(min(e.event_date),a.created_at::date)) AS label,
              a.request_revision AS revision,a.operator_name AS operator,a.reviewer_name AS reviewer,a.created_at AS filed_at
            FROM lab_arrival a JOIN lab_receipt e ON e.arrival_id=a.id WHERE a.request_id=? AND a.status='approved' GROUP BY a.id
            UNION ALL
            SELECT concat('receipt-',e.id),concat('历史验收 #',e.id,' · ',coalesce(e.event_date,e.created_at::date)),
              e.request_revision,u.nick_name,NULL,e.created_at
            FROM lab_receipt e JOIN lab_request_line l ON l.id=e.line_id JOIN sys_user u ON u.user_id=e.created_by
            WHERE l.request_id=? AND e.arrival_id IS NULL AND e.type IN ('acceptance','rejection')
            ORDER BY filed_at DESC,key DESC
            """,order,order);
    }
    @SuppressWarnings("unchecked") List<Map<String,Object>> paperEvents(long order,String source){
        boolean summary=source.equals("summary"),arrival=source.startsWith("arrival-");
        Long sourceId=summary?null:Long.valueOf(source.substring(source.indexOf('-')+1));
        var result=new ArrayList<Map<String,Object>>();
        for(int page=1;;page++){
            var data=events(order,null,page,200,arrival?sourceId:null,arrival?null:sourceId,summary);
            if(number(data.get("total"))>5000)throw bad("验收明细超过单据导出上限");
            result.addAll((List<Map<String,Object>>)data.get("items"));
            if(result.size()>=number(data.get("total")))return result;
        }
    }
    private Map<String,Object> events(Long order,Long item,int page,int size,Long arrival,Long single,boolean summary){
        if(page<1||size<1||size>200)throw bad("分页参数无效");if(order!=null)requests.detail(order);
        String from=" FROM lab_receipt e JOIN lab_request_line l ON l.id=e.line_id JOIN lab_request r ON r.id=l.request_id JOIN sys_user u ON u.user_id=e.created_by";String where="";var args=new ArrayList<Object>();
        if(order!=null){where+=" AND r.id=?";args.add(order);}else if(!p.mutations.manager()){where+=" AND r.created_by=?";args.add(actor());}
        if(item!=null){where+=" AND l.id=?";args.add(item);}
        if(arrival!=null){where+=" AND e.arrival_id=? AND e.type IN ('acceptance','rejection')";args.add(arrival);}
        if(single!=null){where+=" AND e.id=? AND e.arrival_id IS NULL AND e.type IN ('acceptance','rejection')";args.add(single);}
        if(summary)where+=" AND e.type IN ('acceptance','rejection') AND (e.arrival_id IS NULL OR EXISTS(SELECT 1 FROM lab_arrival a WHERE a.id=e.arrival_id AND a.status='approved'))";
        if(!where.isEmpty())from+=" WHERE "+where.substring(5);
        long total=db.queryForObject("SELECT count(*)"+from,Long.class,args.toArray());args.add(size);args.add((page-1L)*size);
        var rows=db.queryForList("""
            SELECT e.id,e.id AS "eventId",l.id AS "itemId",l.id AS "eventItemId",r.id AS "requestId",e.type,e.request_revision AS "requestRevision",
            e.arrival_id AS "arrivalId",e.original_id AS "originalReceiptId",coalesce(e.snapshot,l.snapshot::text) AS paper,e.reason,e.qty_m AS "qtyM",
            e.rejected_m AS "rejectedQtyM",e.closed_m AS "closedQtyM",e.amount_cents+coalesce((SELECT sum(c.delta_cents) FROM lab_movement m JOIN lab_cost_correction c ON c.movement_id=m.id WHERE m.stock_id=e.stock_id AND m.source=concat(CASE WHEN e.type='acceptance' THEN 'receipt' ELSE e.type END,':',e.id)),0) AS "amountCents",
            EXISTS(SELECT 1 FROM lab_receipt_price pending WHERE pending.state='pending' AND pending.receipt_id=CASE WHEN e.type='acceptance' THEN e.id ELSE e.original_id END) AS "amountPending",u.nick_name AS "actorName",e.created_at::text AS "createdAt",
            coalesce(e.event_date,e.created_at::date)::text AS date,EXISTS(SELECT 1 FROM lab_receipt x WHERE x.original_id=e.id) AS reversed,
            (SELECT m.location_snapshot FROM lab_movement m WHERE m.stock_id=e.stock_id AND m.source=concat('receipt:',e.id) ORDER BY m.id LIMIT 1) AS location,
            (SELECT count(*) FROM lab_stock_unit su JOIN lab_movement m ON m.id=su.source_movement_id WHERE m.source=concat('receipt:',e.id)) AS "unitCount"
            """+from+" ORDER BY e.id DESC LIMIT ? OFFSET ?",args.toArray());
        for(var row:rows){if(!p.perms.hasPermi("materials:amount:read")){row.remove("amountCents");row.remove("amountPending");}else if(Boolean.TRUE.equals(row.get("amountPending")))row.remove("amountCents");else row.put("amountCents",MaterialPosting.safeAmount(row.get("amountCents"),true));var snap=JSON.parseObject((String)row.remove("paper"));if(!p.perms.hasPermi("materials:amount:read")||Boolean.TRUE.equals(row.get("amountPending")))snap.remove("zeroAmountReason");row.put("snapshot",snap);for(var k:List.of("batch","expiryDate","manufacturer","expectedManufacturer","manufacturerStatus","manufacturerReason","zeroAmountReason","differenceReason","rejectedReason","note","location"))if(snap.containsKey(k))row.put(k,snap.get(k));}
        return Map.of("items",rows,"page",page,"pageSize",size,"total",total);
    }
}
