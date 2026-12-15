package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import java.math.BigDecimal;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;

/** Read-side physical quantities; value remains on the original issue until actual return. */
final class BorrowIncidentMetrics {
    private static final long SAFE=9007199254740991L;
    record State(long issued,long returned,long borrowed,long damaged,long lost) {long financiallyUnreturned(){return issued-returned;}}
    private static long value(Object n){try{long v=new BigDecimal(Objects.toString(n)).longValueExact();if(v<0||v>SAFE)throw new ArithmeticException();return v;}catch(RuntimeException e){throw conflict("借用数量超限或流水无效");}}
    static State calculate(long issued,long returned,long damage,long loss,long repair,long writeoff){return calculate(issued,returned,damage,loss,repair,writeoff,0);}
    static State calculate(long issued,long returned,long damage,long loss,long repair,long writeoff,long found){
        if(issued<1||issued>SAFE||returned<0||returned>issued||damage<0||damage>issued||loss<0||loss>issued||repair<0||repair>issued||writeoff<0||writeoff>issued||found<0||found>issued)throw conflict("借用数量不一致，请核对流水");
        try{long damaged=Math.subtractExact(Math.subtractExact(damage,repair),writeoff),lost=Math.subtractExact(Math.addExact(loss,writeoff),found),borrowed=Math.addExact(Math.addExact(Math.subtractExact(Math.subtractExact(Math.subtractExact(issued,returned),damage),loss),repair),found);
            if(damaged<0||lost<0||borrowed<0||Math.addExact(Math.addExact(returned,borrowed),Math.addExact(damaged,lost))!=issued)throw new ArithmeticException();return new State(issued,returned,borrowed,damaged,lost);
        }catch(ArithmeticException e){throw conflict("借用异常数量不守恒，请核对流水");}
    }
    static State read(JdbcTemplate db,long issue,long issued){
        var row=db.queryForMap("""
          SELECT coalesce((SELECT sum(qty_m) FROM lab_stock_adjustment WHERE issue_id=? AND kind='return'),0) AS returned,
            coalesce(sum(CASE WHEN kind='damage' THEN qty_m ELSE 0 END),0) AS damage,
            coalesce(sum(CASE WHEN kind='loss' THEN qty_m ELSE 0 END),0) AS loss,
            coalesce(sum(CASE WHEN kind='repair' THEN qty_m ELSE 0 END),0) AS repair,
            coalesce(sum(CASE WHEN kind='writeoff' THEN qty_m ELSE 0 END),0) AS writeoff,
            coalesce(sum(CASE WHEN kind='found' THEN qty_m ELSE 0 END),0) AS found
          FROM lab_borrow_event WHERE issue_id=?
          """,issue,issue);
        return calculate(issued,value(row.get("returned")),value(row.get("damage")),value(row.get("loss")),value(row.get("repair")),value(row.get("writeoff")),value(row.get("found")));
    }
}
