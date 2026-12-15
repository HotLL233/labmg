package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import java.nio.charset.StandardCharsets;
import java.time.*;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.support.TransactionSynchronizationManager;
import tools.jackson.databind.node.ObjectNode;

/** Locked stock-quarantine primitive; the internal issue is labelled as a stock incident. */
@Service
final class BorrowStockIncidentTransaction {
    private final MaterialPosting p;private final JdbcTemplate db;private final MaterialIssueService issues;private final BorrowIncidentTransaction incidents;private final BorrowIncidentJournalStore journal;
    BorrowStockIncidentTransaction(MaterialPosting p,MaterialIssueService issues,BorrowIncidentTransaction incidents,BorrowIncidentJournalStore journal){this.p=p;this.db=p.db;this.issues=issues;this.incidents=incidents;this.journal=journal;}
    private static String derived(String type,String key){return UUID.nameUUIDFromBytes((type+":"+actor()+":"+key).getBytes(StandardCharsets.UTF_8)).toString();}
    @SuppressWarnings("unchecked") Map<String,Object> report(ObjectNode b){
        if(!TransactionSynchronizationManager.isActualTransactionActive())throw new IllegalStateException("在库异常必须在事务中办理");MaterialIncidentAccess.check(p,true);
        String key=text(b,"requestIdempotencyKey",36,false);Object saved=p.mutations.once(key,"borrow-incident/from-stock",b.toString(),()->{
            long stock=integer(b.get("stockId"),"库存"),version=integer(b.get("stockVersion"),"库存版本"),qty=scaled(b.get("quantity"),3,false);String kind=text(b,"kind",20,false),reason=text(b,"reason",500,false);
            if(!Set.of("damage","loss").contains(kind)||reason.codePoints().anyMatch(Character::isISOControl))throw bad("异常类型或原因无效");db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");
            var row=p.one("SELECT s.*,m.tracking_mode,m.active FROM lab_stock s JOIN lab_material m ON m.id=s.material_id WHERE s.id=? FOR UPDATE",stock);
            if(!Boolean.TRUE.equals(row.get("active"))||row.get("region_id")==null)throw conflict("物资已停用或库存区域缺失，请先核对");if(number(row.get("version"))!=version)throw conflict("库存已变化，请刷新后重新核对");if(qty>number(row.get("qty_m")))throw conflict("异常数量超过在库数量");
            var input=RecordService.JSON.createObjectNode();input.put("catalogId",number(row.get("material_id")));input.put("regionId",number(row.get("region_id")));input.put("warehouse",row.get("warehouse").toString());input.put("batch",row.get("batch").toString());input.put("expiryDate",Objects.toString(row.get("expiry_date"),""));input.put("stockId",stock);input.put("quantity",java.math.BigDecimal.valueOf(qty,3).stripTrailingZeros().toPlainString());input.put("purpose","库内异常隔离："+reason);input.put("borrow",true);input.put("expectedReturnDate",LocalDate.now(ZoneId.of("Asia/Shanghai")).toString());input.put("requestIdempotencyKey",derived("stock-incident-create",key));
            var created=(Map<String,Object>)issues.create(input);var createdIssue=(Map<String,Object>)created.get("issue");long issueId=number(createdIssue.get("id"));var existing=p.one("SELECT snapshot FROM lab_issue WHERE id=? FOR UPDATE",issueId);var paper=com.alibaba.fastjson2.JSON.parseObject((String)existing.get("snapshot"));paper.put("incidentOrigin","stock");db.update("UPDATE lab_issue SET snapshot=? WHERE id=?",paper.toJSONString(),issueId);
            var dispatch=RecordService.JSON.createObjectNode();dispatch.put("version",number(createdIssue.get("version")));if(b.has("unitCodes"))dispatch.set("unitCodes",b.get("unitCodes"));dispatch.put("requestIdempotencyKey",derived("stock-incident-dispatch",key));var posted=(Map<String,Object>)issues.dispatch(issueId,dispatch);var issued=(Map<String,Object>)posted.get("issue");
            var event=RecordService.JSON.createObjectNode();event.put("version",number(issued.get("version")));event.put("kind",kind);event.put("quantity",java.math.BigDecimal.valueOf(qty,3).stripTrailingZeros().toPlainString());event.put("reason",reason);if(b.has("unitCodes"))event.set("unitCodes",b.get("unitCodes"));event.put("requestIdempotencyKey",derived("stock-incident-report",key));var result=incidents.report(issueId,event);return Map.of("issueId",issueId,"eventId",number(result.get("eventId")));
        });
        var result=(Map<String,Object>)saved;long issueId=number(result.get("issueId")),eventId=number(result.get("eventId"));var current=journal.inspectLocked(issueId).quantities();if(!current.incidents().containsKey(eventId))throw conflict("此前登记的库内异常已不存在，请核对");return Map.of("issueId",issueId,"eventId",eventId,"borrowedQtyM",current.borrowed(),"damagedQtyM",current.damaged(),"lostQtyM",current.lost());
    }
}
