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

/** Explicitly copies only outstanding historical demand into a new draft, never into stock. */
@Service
public class LegacyRequestCarryService {
    private final MaterialPosting p; private final JdbcTemplate db; private final LegacyMaterialArchiveService archive; private final MaterialRequestService requests;
    public LegacyRequestCarryService(MaterialPosting p,LegacyMaterialArchiveService archive,MaterialRequestService requests){this.p=p;this.db=p.db;this.archive=archive;this.requests=requests;}
    @Transactional public Map<String,Object> carry(long requestId,Long requestedArchive,ObjectNode input){
        p.allow("materials:apply");long archiveId=requestedArchive==null?archive.archiveFor(requestId):requestedArchive;if(archiveId<1)throw bad("归档编号无效");var root=archive.authorizedOrder(archiveId,requestId);var data=root.get("data");JsonNode order=null;
        for(var r:data.get("material_requests"))if(belongs(r,"id",requestId)){order=r;break;}
        var owners=db.queryForList("SELECT target_user_id FROM lab_legacy_material_user WHERE archive_id=? AND source_id=?",Long.class,archiveId,positive(order.get("created_by"),"申报人"));if(owners.size()!=1||owners.getFirst()!=actor())throw new ServiceException("须由旧申报人的映射账号承接",403);
        if(!Set.of("draft","submitted").contains(str(order,"status",20,false)))throw conflict("只有旧草稿或已提交申报可承接");
        if(input.size()!=1||!input.path("lines").isArray())throw bad("须提供逐项确认的分类、区域和仓库");String digest=sha(RecordService.JSON.writeValueAsString(input).getBytes(StandardCharsets.UTF_8));
        db.queryForList("SELECT pg_advisory_xact_lock(hashtextextended(?,0))","legacy-carry:"+archiveId+":"+requestId);
        var prior=db.queryForList("SELECT target_request_id,mapping_sha256 FROM lab_legacy_request_carry WHERE archive_id=? AND source_request_id=?",archiveId,requestId);
        if(!prior.isEmpty()){if(!digest.equals(prior.getFirst().get("mapping_sha256")))throw conflict("该旧单已按不同映射承接，不可重复承接");Object id=prior.getFirst().get("target_request_id");if(id==null)throw conflict("该旧单已承接但新草稿已删除，不能重复承接");return Map.of("id",id,"alreadyCarried",true);}
        var lines=archive.carryLines(data,requestId);if(lines.isEmpty())throw conflict("旧单没有待承接的剩余需求");
        if(input.path("lines").size()!=lines.size())throw bad("必须逐项映射所有剩余需求");
        var mapping=new HashMap<Long,JsonNode>();for(var row:input.path("lines")){if(!row.isObject()||row.size()<4||row.size()>5||!row.has("sourceItemId")||!row.has("categoryId")||!row.has("regionId")||!row.has("warehouse")||row.properties().stream().anyMatch(e->!Set.of("sourceItemId","categoryId","regionId","warehouse","catalogId").contains(e.getKey())))throw bad("承接映射字段无效");long id=integer(row.get("sourceItemId"),"旧明细");if(mapping.put(id,row)!=null)throw bad("旧明细重复映射");}
        var create=RecordService.JSON.createObjectNode();create.put("title",str(order,"title",200,false));create.put("description",str(order,"description",5000,true));
        @SuppressWarnings("unchecked") var current=(Map<String,Object>)requests.create(null,create);long target=number(current.get("id"));
        for(var line:lines){long source=((JsonNode)line.get("id")).longValue();var choice=mapping.remove(source);if(choice==null)throw bad("旧明细映射不完整");
            var item=RecordService.JSON.createObjectNode();item.put("requestVersion",number(current.get("version")));item.put("categoryId",integer(choice.get("categoryId"),"分类"));item.put("regionId",integer(choice.get("regionId"),"区域"));item.put("warehouse",text((ObjectNode)choice,"warehouse",50,false));
            String tracking=(String)line.get("tracking_mode");if(choice.hasNonNull("catalogId")){long catalog=integer(choice.get("catalogId"),"物资");var matches=db.queryForList("SELECT name,specification,unit,tracking_mode FROM lab_material WHERE id=? AND active FOR SHARE",catalog);if(matches.size()!=1)throw bad("映射物资不存在或已停用");var m=matches.getFirst();
                if(!Objects.equals(m.get("name"),((JsonNode)line.get("name")).asString())||!Objects.equals(m.get("specification"),((JsonNode)line.get("spec")).asString())||!Objects.equals(m.get("unit"),((JsonNode)line.get("unit")).asString())||!Objects.equals(m.get("tracking_mode"),tracking))throw conflict("映射物资的名称、规格、单位或管理方式与旧明细不一致");item.put("catalogId",catalog);
            }else if(tracking.equals("unit"))throw bad("逐件管理的旧明细必须映射到一致的在用物资");
            for(String key:List.of("code","name","spec","unit","purpose","manufacturer")){Object v=line.get(key);item.put(key,v instanceof JsonNode n&&!n.isNull()?n.asString():"");}
            item.put("quantity",BigDecimal.valueOf((long)line.get("remaining_m"),3).toPlainString());
            @SuppressWarnings("unchecked") var updated=(Map<String,Object>)requests.item(target,null,item,false);current=updated;
        }
        if(!mapping.isEmpty())throw bad("映射包含不属于旧单的明细");
        db.update("INSERT INTO lab_legacy_request_carry(archive_id,source_request_id,target_request_id,created_by,mapping_sha256) VALUES(?,?,?,?,?)",archiveId,requestId,target,actor(),digest);
        db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) VALUES('IMPORT','legacy_request_carry',?,?,?,?)",target,actor(),com.ruoyi.common.utils.SecurityUtils.getLoginUser().getUser().getNickName(),"显式承接旧申报 "+requestId+" 的剩余需求为新草稿；未导入库存");
        return Map.of("id",target,"alreadyCarried",false);
    }
}
