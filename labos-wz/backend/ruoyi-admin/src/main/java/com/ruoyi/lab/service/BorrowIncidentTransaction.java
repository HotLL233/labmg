package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.support.TransactionSynchronizationManager;
import tools.jackson.databind.node.ObjectNode;

/** Locked transaction primitive; callers must supply a transaction and retain authorization checks. */
@Service
final class BorrowIncidentTransaction {
    private final MaterialPosting p;private final JdbcTemplate db;private final BorrowIncidentBaselineStore baseline;private final BorrowIncidentJournalStore journal;private final MaterialAdjustmentService adjustments;
    BorrowIncidentTransaction(MaterialPosting p,BorrowIncidentBaselineStore baseline,BorrowIncidentJournalStore journal,MaterialAdjustmentService adjustments){this.p=p;this.db=p.db;this.baseline=baseline;this.journal=journal;this.adjustments=adjustments;}
    private void access(){MaterialIncidentAccess.check(p,true);}
    private static void transaction(){if(!TransactionSynchronizationManager.isActualTransactionActive())throw new IllegalStateException("借用异常必须在事务中办理");}
    private static List<String> codes(ObjectNode b){var v=b.get("unitCodes");if(v==null)return List.of();if(!v.isArray()||v.size()>1000)throw bad("单件码无效");var result=new TreeSet<String>();for(var n:v)if(!n.isString()||n.asString().isBlank()||n.asString().length()>128||!result.add(n.asString().strip()))throw bad("单件码无效或重复");return List.copyOf(result);}
    private void audit(long issueId,long eventId,String action){db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) SELECT ?,'borrow_incident',?,user_id,coalesce(nullif(nick_name,''),user_name),? FROM sys_user WHERE user_id=?",action,Long.toString(eventId),"借用单 #"+issueId,actor());}
    private void initTracking(long issueId){
        if(Boolean.TRUE.equals(db.queryForObject("SELECT EXISTS(SELECT 1 FROM lab_borrow_tracking WHERE issue_id=?)",Boolean.class,issueId)))return;
        var s=baseline.inspectLocked(issueId);db.update("INSERT INTO lab_borrow_tracking(issue_id,stock_id,baseline_cutoff_movement_id,baseline_return_qty_m) VALUES(?,?,?,?)",issueId,s.stockId(),s.cutoff(),s.baseline().returnedQty());
    }
    boolean tracked(long issueId){return Boolean.TRUE.equals(db.queryForObject("SELECT EXISTS(SELECT 1 FROM lab_borrow_tracking WHERE issue_id=?)",Boolean.class,issueId));}
    void checkReturn(long issueId,long qty,ObjectNode b){
        transaction();if(!tracked(issueId))return;var state=journal.inspectLocked(issueId);if(qty>state.quantities().borrowed())throw conflict("归还数量超过借用人尚持有数量；损坏或丢失请从异常记录处理");var selected=codes(b);var units=state.units();if(units==null&&!selected.isEmpty()||units!=null&&(qty%1000!=0||selected.size()!=qty/1000))throw bad("归还单件码数量与借用数量不一致");
        for(String code:selected){var unit=units.units().get(code);if(unit==null||unit.status()!=BorrowIncidentUnitReplay.Status.BORROWED)throw conflict("该单件已登记异常或不属于此借用单："+code);}
    }
    void recordReturn(long issueId,long stockId,long adjustmentId,long qty,ObjectNode b){
        transaction();if(!tracked(issueId))return;long seq=nextSequence(issueId),id=Objects.requireNonNull(db.queryForObject("INSERT INTO lab_borrow_event(issue_id,sequence,kind,qty_m,adjustment_id,reason,actor_id) VALUES(?,?,'return',?,?,'',?) RETURNING id",Long.class,issueId,seq,qty,adjustmentId,actor()));
        for(String code:codes(b)){long unit=number(p.one("SELECT id FROM lab_stock_unit WHERE stock_id=? AND code=?",stockId,code).get("id"));db.update("INSERT INTO lab_borrow_event_unit(event_id,unit_id) VALUES(?,?)",id,unit);}
        var state=journal.inspectLocked(issueId).quantities();syncGuest(issueId,state);
    }
    private void syncGuest(long issueId,BorrowIncidentReplay.State state){
        long left=state.borrowed(),financial=state.financiallyUnreturned();db.update("""
          UPDATE lab_guest_borrow SET status=CASE WHEN ?=0 THEN 'returned' ELSE 'issued' END,
          return_requested_at=CASE WHEN ?=0 THEN NULL ELSE return_requested_at END,
          return_requested_m=CASE WHEN ?=0 THEN NULL WHEN return_requested_m>? THEN ? ELSE return_requested_m END,version=version+1
          WHERE issue_id=? AND status IN ('issued','returned')
          """,financial,left,left,left,left,issueId);
    }
    private static String decimal(long value,int scale){return java.math.BigDecimal.valueOf(value,scale).stripTrailingZeros().toPlainString();}
    private long nextSequence(long issueId){long seq=Objects.requireNonNull(db.queryForObject("SELECT coalesce(max(sequence),0)+1 FROM lab_borrow_event WHERE issue_id=?",Long.class,issueId));if(seq>100000)throw conflict("借用异常事件过多，请先核对");return seq;}
    @SuppressWarnings("unchecked") Map<String,Object> report(long issueId,ObjectNode b){
        transaction();access();String key=text(b,"requestIdempotencyKey",36,false);Object saved=p.mutations.once(key,"borrow-incident/report/"+issueId,b.toString(),()->{
            db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");var issue=p.one("SELECT id,stock_id,version FROM lab_issue WHERE id=? FOR UPDATE",issueId);if(integer(b.get("version"),"借用版本")!=number(issue.get("version")))throw conflict("借用单已变化，请刷新后重新核对");
            String kind=text(b,"kind",20,false);if(!Set.of("damage","loss").contains(kind))throw bad("异常类型无效");String reason=text(b,"reason",1000,false);if(reason.codePoints().anyMatch(Character::isISOControl))throw bad("原因不能包含控制字符，请使用单行文字");long qty=scaled(b.get("quantity"),3,false);List<String> codes=codes(b);initTracking(issueId);
            var before=journal.inspectLocked(issueId);if(qty>before.quantities().borrowed())throw conflict("异常数量超过借出未还数量");
            var unitState=before.units();if(unitState==null&&!codes.isEmpty()||unitState!=null&&(qty%1000!=0||codes.size()!=qty/1000))throw bad("异常单件码数量与物资类型或数量不一致");
            var unitIds=new ArrayList<Long>();for(String code:codes){var state=unitState.units().get(code);if(state==null||state.status()!=BorrowIncidentUnitReplay.Status.BORROWED)throw conflict("该单件不在本借用单的借出未还状态："+code);unitIds.add(number(p.one("SELECT id FROM lab_stock_unit WHERE stock_id=? AND code=? FOR UPDATE",issue.get("stock_id"),code).get("id")));}
            long seq=nextSequence(issueId);
            long id=Objects.requireNonNull(db.queryForObject("INSERT INTO lab_borrow_event(issue_id,sequence,kind,qty_m,reason,actor_id) VALUES(?,?,?,?,?,?) RETURNING id",Long.class,issueId,seq,kind,qty,reason,actor()));for(long unit:unitIds)db.update("INSERT INTO lab_borrow_event_unit(event_id,unit_id) VALUES(?,?)",id,unit);
            db.update("UPDATE lab_issue SET version=version+1 WHERE id=?",issueId);audit(issueId,id,kind.equals("damage")?"DAMAGE":"LOSS");var after=journal.inspectLocked(issueId);if(after.quantities().borrowed()!=before.quantities().borrowed()-qty)throw conflict("异常数量核对失败");syncGuest(issueId,after.quantities());return Map.of("eventId",id);
        });
        long id=number(((Map<String,Object>)saved).get("eventId"));var current=journal.inspectLocked(issueId).quantities();if(!current.incidents().containsKey(id))throw conflict("此前登记的异常记录已不存在，请核对");return Map.of("eventId",id,"borrowedQtyM",current.borrowed(),"returnedQtyM",current.returned(),"damagedQtyM",current.damaged(),"lostQtyM",current.lost());
    }
    @SuppressWarnings("unchecked") Map<String,Object> resolve(long issueId,long reportId,ObjectNode b){
        transaction();access();String key=text(b,"requestIdempotencyKey",36,false);Object saved=p.mutations.once(key,"borrow-incident/resolve/"+issueId+"/"+reportId,b.toString(),()->{
            db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");var issue=p.one("SELECT i.id,i.stock_id,i.version,s.material_id,s.region_id,s.warehouse,s.batch,s.expiry_date,s.manufacturer FROM lab_issue i JOIN lab_stock s ON s.id=i.stock_id WHERE i.id=? FOR UPDATE",issueId);if(integer(b.get("version"),"借用版本")!=number(issue.get("version")))throw conflict("借用单已变化，请刷新后重新核对");
            String kind=text(b,"kind",20,false);if(!Set.of("repair","writeoff","found").contains(kind))throw bad("处理类型无效");String reason=text(b,"reason",1000,false);if(reason.codePoints().anyMatch(Character::isISOControl))throw bad("原因不能包含控制字符，请使用单行文字");long qty=scaled(b.get("quantity"),3,false);List<String> codes=codes(b);var before=journal.inspectLocked(issueId);var incident=before.quantities().incidents().get(reportId);
            boolean found=kind.equals("found");if(found){var lot=before.quantities().lossLots().get(reportId);if(lot==null||qty>lot.open())throw conflict("丢失或报废记录不存在，或未找回数量不足");}else if(incident==null||incident.kind()!=BorrowIncidentReplay.Kind.DAMAGED||qty>incident.openDamage())throw conflict("损坏记录不存在或待处理数量不足");var unitState=before.units();if(unitState==null&&!codes.isEmpty()||unitState!=null&&(qty%1000!=0||codes.size()!=qty/1000))throw bad("处理单件码数量与物资类型或数量不一致");
            var unitIds=new ArrayList<Long>();for(String code:codes){var state=unitState.units().get(code);var expected=found?BorrowIncidentUnitReplay.Status.LOST:BorrowIncidentUnitReplay.Status.DAMAGED;if(state==null||state.status()!=expected||!Objects.equals(state.incidentId(),reportId))throw conflict("单件不属于该待处理异常记录："+code);unitIds.add(number(p.one("SELECT id FROM lab_stock_unit WHERE stock_id=? AND code=? FOR UPDATE",issue.get("stock_id"),code).get("id")));}
            Long adjustment=null;if(kind.equals("repair")||found){
                long remaining=before.quantities().financiallyUnreturned();if(qty>remaining)throw conflict("回库数量超过原发放经济余额");var original=p.one("SELECT movement_id FROM lab_issue_item WHERE issue_id=? AND stock_id=?",issueId,issue.get("stock_id"));long money=-p.effectiveMovementAmount(number(original.get("movement_id")))-p.returnedAmount(issueId,number(issue.get("stock_id")));if(money<0)throw conflict("借用金额余额无效");
                long cents=qty==remaining?money:java.math.BigDecimal.valueOf(money).multiply(java.math.BigDecimal.valueOf(qty)).divide(java.math.BigDecimal.valueOf(remaining),0,java.math.RoundingMode.HALF_UP).longValueExact();
                var input=RecordService.JSON.createObjectNode();input.put("catalogId",number(issue.get("material_id")));input.put("regionId",number(issue.get("region_id")));input.put("warehouse",issue.get("warehouse").toString());input.put("batch",issue.get("batch").toString());input.put("expiryDate",Objects.toString(issue.get("expiry_date"),""));input.put("manufacturer",issue.get("manufacturer").toString());input.put("stockId",number(issue.get("stock_id")));input.put("issueId",issueId);input.put("adjustKind","return");input.put("direction","increase");input.put("quantity",decimal(qty,3));input.put("amount",decimal(cents,2));input.put("date",MaterialPosting.date(b.get("date"),false).toString());input.put("reason",found?"丢失或报废物资找回":"维修完成归还");input.put("note","借用异常 #"+reportId+(found?" 找回入库":" 维修完成"));var arr=input.putArray("unitCodes");for(String code:codes)arr.add(code);input.put("requestIdempotencyKey",UUID.nameUUIDFromBytes(("incident-repair:"+actor()+":"+issueId+":"+key).getBytes(java.nio.charset.StandardCharsets.UTF_8)).toString());adjustment=number(((Map<?,?>)adjustments.adjustRepair(input)).get("id"));
            }
            long seq=nextSequence(issueId),id=Objects.requireNonNull(db.queryForObject("INSERT INTO lab_borrow_event(issue_id,sequence,kind,qty_m,report_id,adjustment_id,reason,actor_id) VALUES(?,?,?,?,?,?,?,?) RETURNING id",Long.class,issueId,seq,kind,qty,reportId,adjustment,reason,actor()));for(long unit:unitIds)db.update("INSERT INTO lab_borrow_event_unit(event_id,unit_id) VALUES(?,?)",id,unit);
            db.update("UPDATE lab_issue SET version=version+1 WHERE id=?",issueId);audit(issueId,id,found?"FOUND":kind.equals("repair")?"REPAIR":"WRITEOFF");var after=journal.inspectLocked(issueId);if(found?(after.quantities().lost()!=before.quantities().lost()-qty||after.quantities().returned()!=before.quantities().returned()+qty):after.quantities().damaged()!=before.quantities().damaged()-qty)throw conflict("异常处理数量核对失败");syncGuest(issueId,after.quantities());return Map.of("eventId",id);
        });
        long id=number(((Map<String,Object>)saved).get("eventId"));var current=journal.inspectLocked(issueId).quantities();if(!Boolean.TRUE.equals(db.queryForObject("SELECT EXISTS(SELECT 1 FROM lab_borrow_event WHERE id=? AND issue_id=?)",Boolean.class,id,issueId)))throw conflict("此前的异常处理记录已不存在，请核对");return Map.of("eventId",id,"borrowedQtyM",current.borrowed(),"returnedQtyM",current.returned(),"damagedQtyM",current.damaged(),"lostQtyM",current.lost());
    }
}
