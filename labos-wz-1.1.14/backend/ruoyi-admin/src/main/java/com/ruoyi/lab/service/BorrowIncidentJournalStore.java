package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import java.util.Map;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.support.TransactionSynchronizationManager;
import tools.jackson.databind.node.ObjectNode;

/** Internal, lock-protected inspection of one tracked loan. No incident operation is exposed here. */
@Service
final class BorrowIncidentJournalStore {
    private static final int ROW_LIMIT=200000;
    private final MaterialPosting p;private final JdbcTemplate db;
    BorrowIncidentJournalStore(MaterialPosting p){this.p=p;this.db=p.db;}
    private void rows(ObjectNode data,String name,String select,int[] total,Object... args){
        var values=db.queryForList("SELECT row_to_json(t)::text FROM ("+select+" LIMIT "+(ROW_LIMIT+1)+") t",String.class,args);
        if(values.size()>ROW_LIMIT||(total[0]+=values.size())>ROW_LIMIT)throw conflict("借用异常流水过长，请先核对归档");
        var out=data.putArray(name);for(String row:values)out.add(RecordService.object(row));
    }
    ObjectNode snapshotLocked(long issueId){
        if(!TransactionSynchronizationManager.isActualTransactionActive())throw new IllegalStateException("借用事件必须在事务中检查");
        db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");var issue=p.one("SELECT id,stock_id FROM lab_issue WHERE id=? FOR UPDATE",issueId);long stock=number(issue.get("stock_id"));p.one("SELECT id FROM lab_stock WHERE id=? FOR UPDATE",stock);p.one("SELECT issue_id FROM lab_borrow_tracking WHERE issue_id=? FOR UPDATE",issueId);
        try{new MaterialCostHistory(db).inspect(stock);}catch(IllegalArgumentException|IllegalStateException e){throw conflict("借用库存金额流水无法核对："+e.getMessage());}
        ObjectNode data=RecordService.JSON.createObjectNode();int[] total={0};
        rows(data,"lab_issue","SELECT * FROM lab_issue WHERE id=?",total,issueId);
        rows(data,"lab_issue_item","SELECT * FROM lab_issue_item WHERE issue_id=?",total,issueId);
        rows(data,"lab_stock","SELECT * FROM lab_stock WHERE id=?",total,stock);
        rows(data,"lab_material","SELECT m.* FROM lab_material m JOIN lab_stock s ON s.material_id=m.id WHERE s.id=?",total,stock);
        rows(data,"lab_movement","SELECT * FROM lab_movement WHERE stock_id=?",total,stock);
        rows(data,"lab_stock_adjustment","SELECT * FROM lab_stock_adjustment WHERE issue_id=? AND kind='return'",total,issueId);
        rows(data,"lab_stock_unit","SELECT * FROM lab_stock_unit WHERE stock_id=?",total,stock);
        rows(data,"lab_stock_unit_event","SELECT e.* FROM lab_stock_unit_event e JOIN lab_movement m ON m.id=e.movement_id WHERE m.stock_id=?",total,stock);
        rows(data,"lab_borrow_tracking","SELECT * FROM lab_borrow_tracking WHERE issue_id=?",total,issueId);
        rows(data,"lab_borrow_event","SELECT * FROM lab_borrow_event WHERE issue_id=?",total,issueId);
        rows(data,"lab_borrow_event_unit","SELECT u.* FROM lab_borrow_event_unit u JOIN lab_borrow_event e ON e.id=u.event_id WHERE e.issue_id=?",total,issueId);
        return data;
    }
    BorrowIncidentJournal.Result inspectLocked(long issueId){
        var data=snapshotLocked(issueId);try{Map<Long,BorrowIncidentJournal.Result> result=BorrowIncidentBackupValidator.verify(data);var value=result.get(issueId);if(value==null||result.size()!=1)throw conflict("借用异常追踪记录不完整");return value;}
        catch(com.ruoyi.common.exception.ServiceException e){throw conflict("借用异常流水无法核对："+e.getMessage());}
    }
    /** Builds a locked offline verification fixture; no public export or restore path calls this. */
    ObjectNode financialSnapshotLocked(long issueId){
        var data=snapshotLocked(issueId);long stock=number(p.one("SELECT stock_id FROM lab_issue WHERE id=?",issueId).get("stock_id"));int[] total={0};
        rows(data,"lab_issue","SELECT DISTINCT i.* FROM lab_issue i LEFT JOIN lab_issue_item x ON x.issue_id=i.id WHERE i.stock_id=? OR x.stock_id=?",total,stock,stock);
        rows(data,"lab_issue_item","SELECT * FROM lab_issue_item WHERE stock_id=?",total,stock);
        rows(data,"lab_stock_adjustment","SELECT * FROM lab_stock_adjustment WHERE stock_id=?",total,stock);
        rows(data,"lab_receipt","SELECT * FROM lab_receipt WHERE stock_id=?",total,stock);
        rows(data,"lab_receipt_price","SELECT * FROM lab_receipt_price WHERE stock_id=?",total,stock);
        rows(data,"lab_cost_repricing","SELECT * FROM lab_cost_repricing WHERE stock_id=?",total,stock);
        rows(data,"lab_cost_correction","SELECT * FROM lab_cost_correction WHERE stock_id=?",total,stock);
        rows(data,"lab_cost_return_override","SELECT * FROM lab_cost_return_override WHERE stock_id=?",total,stock);
        rows(data,"lab_opening_item","SELECT o.* FROM lab_opening_item o JOIN lab_movement m ON m.id=o.movement_id WHERE m.stock_id=?",total,stock);
        rows(data,"lab_guest_borrow","SELECT * FROM lab_guest_borrow WHERE issue_id=?",total,issueId);
        return data;
    }
}
