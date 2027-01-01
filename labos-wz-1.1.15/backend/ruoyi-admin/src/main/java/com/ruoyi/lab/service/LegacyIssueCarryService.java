package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import static com.ruoyi.lab.service.LegacyMaterialArchiveService.*;
import com.ruoyi.common.exception.ServiceException;
import java.math.BigDecimal;
import java.nio.charset.StandardCharsets;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.JsonNode;
import tools.jackson.databind.node.ObjectNode;

/** Recreates a pending legacy issue only after its owner chooses equivalent real stock. */
@Service
public class LegacyIssueCarryService {
    private final MaterialPosting p;private final JdbcTemplate db;private final LegacyMaterialArchiveService archive;private final MaterialIssueService issues;
    public LegacyIssueCarryService(MaterialPosting p,LegacyMaterialArchiveService archive,MaterialIssueService issues){this.p=p;this.db=p.db;this.archive=archive;this.issues=issues;}
    @Transactional public Map<String,Object> carry(long archiveId,long issueId,ObjectNode input){
        p.allow("materials:apply");var root=archive.authorizedIssue(archiveId,issueId);var data=root.get("data");JsonNode issue=null;
        for(var r:data.get("material_issues"))if(belongs(r,"id",issueId)){issue=r;break;}
        var owners=db.queryForList("SELECT target_user_id FROM lab_legacy_material_user WHERE archive_id=? AND source_id=?",Long.class,archiveId,positive(issue.get("created_by"),"申请人"));if(owners.size()!=1||owners.getFirst()!=actor())throw new ServiceException("须由旧领用申请人的映射账号承接",403);
        if(!"pending".equals(str(issue,"status",20,false)))throw conflict("只有旧待发放领用可承接");
        if((input.size()!=5&&input.size()!=6)||!input.has("catalogId")||!input.has("regionId")||!input.has("warehouse")||!input.has("batch")||!input.has("expiryDate")||(input.size()==6&&!input.hasNonNull("stockId")))throw bad("须明确选择当前库存批次");
        String digest=sha(RecordService.JSON.writeValueAsString(input).getBytes(StandardCharsets.UTF_8));db.queryForList("SELECT pg_advisory_xact_lock(hashtextextended(?,0))","legacy-issue-carry:"+archiveId+":"+issueId);
        var prior=db.queryForList("SELECT target_issue_id,mapping_sha256 FROM lab_legacy_issue_carry WHERE archive_id=? AND source_issue_id=?",archiveId,issueId);if(!prior.isEmpty()){if(!digest.equals(prior.getFirst().get("mapping_sha256")))throw conflict("该旧领用已按不同映射承接");Object id=prior.getFirst().get("target_issue_id");if(id==null)throw conflict("该旧领用已承接但新领用已删除");return Map.of("id",id,"alreadyCarried",true);}
        String batch=text(input,"batch",60,true),expiry=text(input,"expiryDate",10,true);if(!batch.equals(str(issue,"batch",60,true))||!expiry.equals(str(issue,"expiry_date",10,true)))throw conflict("当前批次或有效期与旧领用不一致，请先核对并建立对应库存");
        var snapshot=RecordService.object(str(issue,"snapshot",10000000,false));String tracking="";for(var old:data.get("material_catalog"))if(belongs(old,"id",positive(issue.get("catalog_id"),"旧物资"))){tracking=str(old,"tracking_mode",20,false);break;}
        long catalog=integer(input.get("catalogId"),"物资");var materials=db.queryForList("SELECT name,specification,unit,tracking_mode FROM lab_material WHERE id=? AND active FOR SHARE",catalog);if(materials.size()!=1)throw bad("当前物资不存在或已停用");var m=materials.getFirst();
        if(!Objects.equals(m.get("name"),str(snapshot,"name",200,false))||!Objects.equals(m.get("specification"),str(snapshot,"spec",200,false))||!Objects.equals(m.get("unit"),str(snapshot,"unit",30,false))||!Objects.equals(m.get("tracking_mode"),tracking))throw conflict("当前物资名称、规格、单位或管理方式与旧领用不一致");
        var body=RecordService.JSON.createObjectNode();body.put("catalogId",catalog);if(input.hasNonNull("stockId"))body.put("stockId",integer(input.get("stockId"),"库存明细"));body.put("regionId",integer(input.get("regionId"),"区域"));body.put("warehouse",text(input,"warehouse",50,false));body.put("batch",batch);body.put("expiryDate",expiry);body.put("quantity",BigDecimal.valueOf(positive(issue.get("qty_m"),"旧领用数量"),3).toPlainString());body.put("purpose",str(issue,"purpose",1000,false));body.put("requestIdempotencyKey",UUID.nameUUIDFromBytes(("legacy-issue:"+archiveId+":"+issueId+":"+digest).getBytes(StandardCharsets.UTF_8)).toString());
        @SuppressWarnings("unchecked") var result=(Map<String,Object>)issues.create(body);@SuppressWarnings("unchecked") var created=(Map<String,Object>)result.get("issue");long target=number(created.get("id"));
        db.update("INSERT INTO lab_legacy_issue_carry(archive_id,source_issue_id,target_issue_id,created_by,mapping_sha256) VALUES(?,?,?,?,?)",archiveId,issueId,target,actor(),digest);
        db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) VALUES('IMPORT','legacy_issue_carry',?,?,?,?)",target,actor(),com.ruoyi.common.utils.SecurityUtils.getLoginUser().getUser().getNickName(),"显式承接旧领用 "+issueId+"，创建新待办且不扣库存");return Map.of("id",target,"alreadyCarried",false);
    }
}
