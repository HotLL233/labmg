package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import java.math.BigDecimal;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.time.LocalDate;
import java.time.ZoneId;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.security.core.Authentication;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Isolation;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.node.ObjectNode;

/** Public labels identify stock only; guest claims never authorise inventory changes. */
@Service
public class MaterialGuestBorrowService {
    private static final ZoneId LOCAL=ZoneId.of("Asia/Shanghai");
    private final MaterialPosting p; private final JdbcTemplate db; private final MaterialIssueService issues;
    public MaterialGuestBorrowService(MaterialPosting p,MaterialIssueService issues){this.p=p;this.db=p.db;this.issues=issues;}
    private void manager(){p.allow("materials:read");p.allow("materials:issue");require(p.perms.hasRole("MATERIAL"));}
    private static String clean(ObjectNode b,String key,int limit){String s=text(b,key,limit,false);if(s.codePoints().anyMatch(Character::isISOControl))throw bad("字段包含不支持的控制字符");return s;}
    private static String code(String value){try{if(value==null||!value.matches("(?i)^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"))throw new IllegalArgumentException();return UUID.fromString(value).toString();}catch(IllegalArgumentException e){throw new ServiceException("扫码标识无效",404);}}
    private static String claim(ObjectNode b){String v=clean(b,"claim",36).toLowerCase(Locale.ROOT);if(!v.matches("^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$"))throw bad("借用凭证无效，请重新扫码");return v;}
    private static String sha(String value){try{return HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(value.getBytes(StandardCharsets.UTF_8)));}catch(java.security.NoSuchAlgorithmException e){throw new IllegalStateException(e);}}
    private static boolean loggedIn(){Authentication auth=SecurityUtils.getAuthentication();return auth!=null&&auth.getPrincipal() instanceof com.ruoyi.common.core.domain.model.LoginUser;}

    private void labelAudit(String kind,long id,String action){db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) VALUES(?,?,?,?,?,?)",action,"guest_borrow_label",kind+":"+id,actor(),SecurityUtils.getLoginUser().getUser().getNickName(),action.equals("ENABLE")?"启用手机扫码标签":"停用并轮换手机扫码标签");}
    @Transactional public Map<String,Object> prepareLabel(ObjectNode b){
        manager();String kind=text(b,"kind",10,false);long id=integer(b.get("id"),"物品");
        if(b.has("allowGuest")&&!b.get("allowGuest").isBoolean())throw bad("无账号借用设置无效");boolean allowGuest=b.path("allowGuest").asBoolean(false);
        if(kind.equals("stock")){
            var rows=db.queryForList("SELECT s.id FROM lab_stock s JOIN lab_material m ON m.id=s.material_id WHERE s.id=? AND m.active AND m.tracking_mode='quantity' FOR UPDATE",id);
            if(rows.size()!=1)throw bad("数量型库存不存在或已停用，请为逐件工具选择单件标签");
            String publicId=db.queryForObject("UPDATE lab_stock SET public_scan_enabled=true,public_borrow_enabled=(public_borrow_enabled OR ?) WHERE id=? RETURNING public_borrow_id::text",String.class,allowGuest,id);
            labelAudit(kind,id,"ENABLE");return Map.of("kind",kind,"code",publicId);
        }
        if(kind.equals("unit")){
            var rows=db.queryForList("SELECT u.id FROM lab_stock_unit u JOIN lab_stock s ON s.id=u.stock_id JOIN lab_material m ON m.id=s.material_id WHERE u.id=? AND u.state IN ('in_stock','issued') AND m.active AND m.tracking_mode='unit' FOR UPDATE",id);
            if(rows.size()!=1)throw bad("工具单件不存在、已作废或物资已停用");
            String publicId=db.queryForObject("UPDATE lab_stock_unit SET public_scan_enabled=true,public_borrow_enabled=(public_borrow_enabled OR ?) WHERE id=? RETURNING public_borrow_id::text",String.class,allowGuest,id);
            labelAudit(kind,id,"ENABLE");return Map.of("kind",kind,"code",publicId);
        }
        throw bad("扫码标签类型无效");
    }
    @Transactional public Map<String,Object> revokeLabel(ObjectNode b){
        manager();String kind=text(b,"kind",10,false);long id=integer(b.get("id"),"物品");String table=kind.equals("stock")?"lab_stock":kind.equals("unit")?"lab_stock_unit":null;if(table==null)throw bad("扫码标签类型无效");
        if(db.update("UPDATE "+table+" SET public_borrow_enabled=false,public_scan_enabled=false,public_borrow_id=gen_random_uuid() WHERE id=?",id)!=1)throw new ServiceException("物品不存在",404);
        labelAudit(kind,id,"REVOKE");return Map.of("revoked",true);
    }
    private Map<String,Object> target(String kind,String raw,boolean lock){
        String publicId=code(raw);String sql;
        if(kind.equals("stock"))sql="SELECT s.id AS \"stockId\",NULL::bigint AS \"unitId\",''::text AS \"unitCode\",s.qty_m AS \"qtyM\",s.region_id AS \"regionId\",s.material_id AS \"catalogId\",s.warehouse,s.batch,coalesce(s.expiry_date::text,'') AS \"expiryDate\",s.manufacturer,s.public_borrow_enabled AS \"guestBorrowEnabled\",m.code AS \"catalogCode\",m.name,m.specification AS spec,m.unit,m.tracking_mode AS \"trackingMode\" FROM lab_stock s JOIN lab_material m ON m.id=s.material_id WHERE s.public_borrow_id=?::uuid AND s.public_scan_enabled AND s.region_id IS NOT NULL AND m.active AND m.tracking_mode='quantity'"+(lock?" FOR SHARE":"");
        else if(kind.equals("unit"))sql="SELECT s.id AS \"stockId\",u.id AS \"unitId\",u.code AS \"unitCode\",CASE WHEN u.state='in_stock' THEN 1000 ELSE 0 END AS \"qtyM\",s.region_id AS \"regionId\",s.material_id AS \"catalogId\",s.warehouse,s.batch,coalesce(s.expiry_date::text,'') AS \"expiryDate\",s.manufacturer,u.public_borrow_enabled AS \"guestBorrowEnabled\",m.name,m.specification AS spec,m.unit,m.tracking_mode AS \"trackingMode\" FROM lab_stock_unit u JOIN lab_stock s ON s.id=u.stock_id JOIN lab_material m ON m.id=s.material_id WHERE u.public_borrow_id=?::uuid AND u.public_scan_enabled AND s.region_id IS NOT NULL AND u.state<>'reversed' AND m.active AND m.tracking_mode='unit'"+(lock?" FOR SHARE":"");
        else throw new ServiceException("扫码标识无效",404);
        var rows=db.queryForList(sql,publicId);if(rows.size()!=1)throw new ServiceException("标签不存在或已停用，请联系物资负责人",404);var result=rows.getFirst();result.put("kind",kind);return result;
    }
    String scanCode(String kind,String code){
        var item=target(kind,code,false);
        if (kind.equals("unit")) return (String)item.get("unitCode");
        var identity=RecordService.JSON.createObjectNode();
        identity.put("stockId",number(item.get("stockId")));
        identity.put("catalogId",number(item.get("catalogId")));
        identity.put("catalogCode",(String)item.get("catalogCode"));
        return "LABOS-STOCK:2:"+identity;
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> publicItem(String kind,String code){
        var r=target(kind,code,false);var out=new LinkedHashMap<String,Object>();for(String key:List.of("kind","stockId","catalogId","regionId","warehouse","batch","expiryDate","manufacturer","name","spec","unit","trackingMode","unitCode","qtyM","guestBorrowEnabled"))out.put(key,r.get(key));
        out.put("available",number(r.get("qtyM"))>0);return out;
    }
    @Transactional public Map<String,Object> apply(String kind,String code,ObjectNode b){
        if(loggedIn())throw conflict("当前已登录，请使用账号领用入口");
        String secret=claim(b),name=clean(b,"borrowerName",30),contact=clean(b,"contact",100),purpose=clean(b,"purpose",300);long qty=scaled(b.get("quantity"),3,false);LocalDate end=MaterialPosting.date(b.get("expectedReturnDate"),true);
        String digest=sha(com.alibaba.fastjson2.JSON.toJSONString(List.of(kind,code(code),name,contact,purpose,Long.toString(qty),Objects.toString(end,""))));String claimHash=sha(secret);
        db.queryForList("SELECT pg_advisory_xact_lock(hashtextextended(?,17))",claimHash);
        var found=db.queryForList("SELECT payload_hash,status FROM lab_guest_borrow WHERE claim_hash=?",claimHash);
        if(!found.isEmpty()){if(!digest.equals(found.getFirst().get("payload_hash")))throw conflict("同一借用凭证不能用于不同内容");return Map.of("accepted",true,"status",found.getFirst().get("status"));}
        if(end!=null&&end.isBefore(LocalDate.now(LOCAL)))throw bad("预计归还日期不能早于今天");
        var item=target(kind,code,true);if(!Boolean.TRUE.equals(item.get("guestBorrowEnabled")))throw new ServiceException("该标签未开放无账号领用，请登录后申请",403);if(qty>number(item.get("qtyM")))throw conflict("当前可领用数量不足，申请未提交");if(kind.equals("unit")&&qty!=1000)throw bad("单件工具每次只能申请一件");
        db.update("INSERT INTO lab_guest_borrow(claim_hash,payload_hash,stock_id,unit_id,borrower_name,contact,purpose,quantity_m,expected_return_date) VALUES(?,?,?,?,?,?,?,?,?)",claimHash,digest,item.get("stockId"),item.get("unitId"),name,contact,purpose,qty,end);
        return Map.of("accepted",true,"status","pending");
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> claimStatus(ObjectNode b){
        var rows=db.queryForList("SELECT g.status,g.return_requested_m AS \"returnRequestedM\",g.expected_return_date::text AS \"expectedReturnDate\",g.rejection_reason AS reason,m.name,m.specification AS spec,m.unit,g.issue_id AS \"issueId\",i.qty_m AS \"issuedQtyM\" FROM lab_guest_borrow g JOIN lab_stock s ON s.id=g.stock_id JOIN lab_material m ON m.id=s.material_id LEFT JOIN lab_issue i ON i.id=g.issue_id WHERE g.claim_hash=?",sha(claim(b)));
        if(rows.size()!=1)throw new ServiceException("凭证无效或记录不存在",404);var result=rows.getFirst();Object issue=result.remove("issueId"),issued=result.remove("issuedQtyM");if(issue==null){result.put("borrowedQtyM",0L);result.put("damagedQtyM",0L);result.put("lostQtyM",0L);}else{var state=BorrowIncidentMetrics.read(db,number(issue),number(issued));result.put("borrowedQtyM",state.borrowed());result.put("damagedQtyM",state.damaged());result.put("lostQtyM",state.lost());}return result;
    }
    @Transactional public Map<String,Object> requestReturn(ObjectNode b){
        String hash=sha(claim(b));var rows=db.queryForList("SELECT id,status,issue_id,unit_id,return_requested_m FROM lab_guest_borrow WHERE claim_hash=? FOR UPDATE",hash);if(rows.size()!=1)throw new ServiceException("凭证无效或记录不存在",404);var row=rows.getFirst();
        if(!"issued".equals(row.get("status")))throw conflict("该借用当前不能申请归还");long qty=scaled(b.get("quantity"),3,false);if(row.get("unit_id")!=null&&qty!=1000)throw bad("单件工具归还数量必须为一件");long issue=number(row.get("issue_id"));
        long issued=number(p.one("SELECT qty_m FROM lab_issue WHERE id=?",issue).get("qty_m"));long remaining=BorrowIncidentMetrics.read(db,issue,issued).borrowed();
        if(qty>remaining)throw conflict("申请归还数量超过尚未归还数量");if(!Objects.equals(row.get("return_requested_m"),qty))db.update("UPDATE lab_guest_borrow SET return_requested_m=?,return_requested_at=now(),version=version+1 WHERE id=?",qty,row.get("id"));
        return Map.of("requested",true,"quantityM",qty);
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> list(int page,int size){
        manager();if(page<1||page>1000000||size<1||size>100)throw bad("页码无效");long total=db.queryForObject("SELECT count(*) FROM lab_guest_borrow",Long.class);
        var items=db.queryForList("SELECT g.id,g.borrower_name AS \"borrowerName\",g.contact,g.purpose,g.quantity_m AS \"quantityM\",g.expected_return_date::text AS \"expectedReturnDate\",g.status,g.version,g.issue_id AS \"issueId\",g.rejection_reason AS reason,g.return_requested_m AS \"returnRequestedM\",g.created_at::text AS \"createdAt\",m.name,m.specification AS spec,m.unit,s.manufacturer FROM lab_guest_borrow g JOIN lab_stock s ON s.id=g.stock_id JOIN lab_material m ON m.id=s.material_id ORDER BY CASE WHEN g.status='pending' OR g.return_requested_at IS NOT NULL THEN 0 ELSE 1 END,g.id DESC LIMIT ? OFFSET ?",size,(page-1L)*size);
        for(var item:items)if(item.get("issueId")!=null){var state=BorrowIncidentMetrics.read(db,number(item.get("issueId")),number(item.get("quantityM")));item.put("borrowedQtyM",state.borrowed());item.put("damagedQtyM",state.damaged());item.put("lostQtyM",state.lost());}
        return Map.of("items",items,"total",total,"page",page,"pageSize",size);
    }
    @Transactional public Object reject(long id,ObjectNode b){
        manager();String key=text(b,"requestIdempotencyKey",36,false);return p.mutations.once(key,"guest/reject/"+id,b.toString(),()->{
            var row=p.one("SELECT status,version FROM lab_guest_borrow WHERE id=? FOR UPDATE",id);if(number(row.get("version"))!=integer(b.get("version"),"申请版本"))throw conflict("申请状态已变化");if(!"pending".equals(row.get("status")))throw conflict("该申请已处理");
            String reason=clean(b,"reason",300);db.update("UPDATE lab_guest_borrow SET status='rejected',version=version+1,processed_by=?,processed_at=now(),rejection_reason=? WHERE id=?",actor(),reason,id);return Map.of("id",id,"status","rejected");
        });
    }
    @Transactional public Object approve(long id,ObjectNode b){
        manager();String key=text(b,"requestIdempotencyKey",36,false);return p.mutations.once(key,"guest/approve/"+id,b.toString(),()->{
            db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");var g=p.one("SELECT * FROM lab_guest_borrow WHERE id=? FOR UPDATE",id);if(number(g.get("version"))!=integer(b.get("version"),"申请版本"))throw conflict("申请状态已变化");if(!"pending".equals(g.get("status")))throw conflict("该申请已处理");
            var stock=p.one("SELECT s.id,s.material_id,s.region_id,s.warehouse,s.batch,coalesce(s.expiry_date::text,'') AS expiry,s.qty_m,m.tracking_mode FROM lab_stock s JOIN lab_material m ON m.id=s.material_id WHERE s.id=? AND m.active FOR UPDATE",g.get("stock_id"));
            long qty=number(g.get("quantity_m"));if(qty>number(stock.get("qty_m")))throw conflict("工具库存不足，申请尚未发放");
            var input=RecordService.JSON.createObjectNode();input.put("catalogId",number(stock.get("material_id")));input.put("regionId",number(stock.get("region_id")));input.put("stockId",number(stock.get("id")));input.put("warehouse",(String)stock.get("warehouse"));input.put("batch",(String)stock.get("batch"));input.put("expiryDate",(String)stock.get("expiry"));input.put("quantity",BigDecimal.valueOf(qty,3).toPlainString());input.put("purpose",(String)g.get("purpose"));input.put("borrow",true);input.put("requestIdempotencyKey",UUID.nameUUIDFromBytes(("guest-create:"+actor()+":"+id+":"+key).getBytes(StandardCharsets.UTF_8)).toString());
            if(g.get("expected_return_date")!=null)input.put("expectedReturnDate",g.get("expected_return_date").toString());
            @SuppressWarnings("unchecked") var created=(Map<String,Object>)issues.create(input);@SuppressWarnings("unchecked") var issue=(Map<String,Object>)created.get("issue");long issueId=number(issue.get("id"));
            @SuppressWarnings("unchecked") var snapshot=new LinkedHashMap<String,Object>((Map<String,Object>)issue.get("snapshot"));snapshot.put("guestBorrow",true);
            db.update("UPDATE lab_issue SET snapshot=? WHERE id=?",com.alibaba.fastjson2.JSON.toJSONString(snapshot),issueId);
            db.update("UPDATE lab_guest_borrow SET status='issued',issue_id=?,processed_by=?,processed_at=now(),version=version+1 WHERE id=?",issueId,actor(),id);
            var dispatch=RecordService.JSON.createObjectNode();dispatch.put("version",number(issue.get("version")));dispatch.put("requestIdempotencyKey",UUID.nameUUIDFromBytes(("guest-dispatch:"+actor()+":"+id+":"+key).getBytes(StandardCharsets.UTF_8)).toString());
            if(g.get("unit_id")!=null){var unit=p.one("SELECT code,state,stock_id FROM lab_stock_unit WHERE id=? FOR UPDATE",g.get("unit_id"));if(!"in_stock".equals(unit.get("state"))||number(unit.get("stock_id"))!=number(stock.get("id")))throw conflict("该工具单件已不可借");dispatch.putArray("unitCodes").add((String)unit.get("code"));}
            else if("unit".equals(stock.get("tracking_mode")))throw conflict("逐件工具必须扫描单件标签");
            issues.dispatch(issueId,dispatch);db.update("UPDATE lab_issue SET recipient_id=NULL,recipient_name=? WHERE id=?",g.get("borrower_name"),issueId);
            return Map.of("id",id,"status","issued","issueId",issueId);
        });
    }
}

