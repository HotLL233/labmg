package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.support.TransactionSynchronizationManager;

/** Locks and verifies the pre-journal baseline; never writes a tracking or stock row. */
@Service
final class BorrowIncidentBaselineStore {
    record Snapshot(long issueId,long stockId,long issueMovement,long cutoff,long issuedQty,boolean unit,List<String> issuedUnits,BorrowIncidentBaseline.Baseline baseline) {}
    private final MaterialPosting p;private final JdbcTemplate db;
    BorrowIncidentBaselineStore(MaterialPosting p){this.p=p;this.db=p.db;}
    Snapshot inspectLocked(long issueId){
        if(!TransactionSynchronizationManager.isActualTransactionActive())throw new IllegalStateException("借用基线必须在事务中检查");
        db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");
        var issue=p.one("SELECT id,stock_id,qty_m,status,snapshot FROM lab_issue WHERE id=? FOR UPDATE",issueId);
        if(!"issued".equals(issue.get("status"))||issue.get("snapshot")==null)throw conflict("借用单状态或来源不完整");
        var paper=com.alibaba.fastjson2.JSON.parseObject((String)issue.get("snapshot"));
        if(paper==null||!"borrow".equals(paper.getString("usage"))||!"exact-v1".equals(paper.getString("stockSelection")))throw conflict("历史借用未明确绑定库存，请先核对");
        long stock=number(issue.get("stock_id")),qty=number(issue.get("qty_m"));var material=p.one("SELECT s.id,m.tracking_mode FROM lab_stock s JOIN lab_material m ON m.id=s.material_id WHERE s.id=? FOR UPDATE",stock);boolean unit="unit".equals(material.get("tracking_mode"));p.validateTrackedCost(stock);
        if(Boolean.TRUE.equals(db.queryForObject("SELECT EXISTS(SELECT 1 FROM lab_borrow_tracking WHERE issue_id=?)",Boolean.class,issueId)))throw conflict("借用单已建立异常追踪基线");
        var issued=db.queryForList("SELECT x.qty_m,x.movement_id,m.stock_id,m.qty_m AS movement_qty,m.source FROM lab_issue_item x JOIN lab_movement m ON m.id=x.movement_id WHERE x.issue_id=?",issueId);
        if(issued.size()!=1)throw conflict("借用发放流水不完整，请先核对");var original=issued.getFirst();long movement=number(original.get("movement_id"));String source=Objects.toString(original.get("source"),"");
        if(number(original.get("stock_id"))!=stock||number(original.get("qty_m"))!=qty||number(original.get("movement_qty"))!=-qty||!source.equals("issue:"+issueId+":"+stock))throw conflict("借用发放与库存流水不一致");
        long cutoff=number(p.one("SELECT max(id) AS id FROM lab_movement WHERE stock_id=?",stock).get("id"));
        List<String> issuedUnits=unit?db.queryForList("SELECT u.code FROM lab_stock_unit_event e JOIN lab_stock_unit u ON u.id=e.unit_id WHERE e.movement_id=? AND e.state='issued' AND u.stock_id=? ORDER BY u.code",String.class,movement,stock):null;
        var returns=new ArrayList<BorrowIncidentBaseline.HistoricalReturn>();
        for(var row:db.queryForList("SELECT a.id,a.stock_id,a.qty_m,a.movement_id,m.qty_m AS movement_qty,m.stock_id AS movement_stock,m.source FROM lab_stock_adjustment a LEFT JOIN lab_movement m ON m.id=a.movement_id WHERE a.issue_id=? AND a.kind='return' ORDER BY a.movement_id,a.id",issueId)){
            if(row.get("movement_id")==null||row.get("movement_qty")==null||row.get("movement_stock")==null)throw conflict("历史归还缺少流水，请先核对");
            long mid=number(row.get("movement_id")),returned=number(row.get("qty_m"));if(number(row.get("stock_id"))!=stock||number(row.get("movement_stock"))!=stock||number(row.get("movement_qty"))!=returned||!Objects.toString(row.get("source"),"").equals("adjustment:"+row.get("id")))throw conflict("历史归还与库存流水不一致");
            List<String> codes=unit?db.queryForList("SELECT u.code FROM lab_stock_unit_event e JOIN lab_stock_unit u ON u.id=e.unit_id WHERE e.movement_id=? AND e.state='in_stock' AND u.stock_id=? ORDER BY u.code",String.class,mid,stock):List.of();returns.add(new BorrowIncidentBaseline.HistoricalReturn(mid,returned,codes));
        }
        try{return new Snapshot(issueId,stock,movement,cutoff,qty,unit,unit?List.copyOf(issuedUnits):List.of(),BorrowIncidentBaseline.build(qty,movement,cutoff,issuedUnits,returns));}
        catch(IllegalArgumentException e){throw conflict("历史借用基线无法确认："+e.getMessage());}
    }
}
