package com.ruoyi.lab.service;

import com.alibaba.fastjson2.JSON;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import com.ruoyi.framework.web.service.PermissionService;
import java.math.BigDecimal;
import java.time.LocalDate;
import java.time.Instant;
import java.util.*;
import java.util.function.Supplier;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Isolation;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.JsonNode;
import tools.jackson.databind.node.ObjectNode;

@Service
public class MaterialRequestService {
    private static final String HEADER="""
        SELECT r.id,r.no,r.title,r.purpose AS description,
          CASE WHEN r.status IN ('partial','completed') THEN 'submitted' ELSE r.status END AS status,
          r.version,r.revision,r.created_by AS "createdBy",u.nick_name AS "creatorName",r.collaborative_department_id AS "collaborativeDepartmentId",coalesce(cd.dept_name,'') AS "collaborativeDepartmentName",r.created_at::text AS "createdAt",
          to_char(r.collaborative_deadline,'YYYY-MM-DD"T"HH24:MI:SS.USTZH:TZM') AS "collaborativeDeadline",
          coalesce(r.collaborative_deadline>clock_timestamp(),r.collaborative_department_id IS NOT NULL) AS "collaborativeOpen",
          r.submitted_by AS "submittedBy",su.nick_name AS "submittedName",r.submitted_at::text AS "submittedAt",
          r.cancelled_by AS "cancelledBy",r.cancelled_at::text AS "cancelledAt",r.cancel_reason AS "cancelReason",
          r.review_required AS "reviewRequired",
          r.review_requested_by AS "reviewRequestedBy",r.review_requested_at::text AS "reviewRequestedAt",coalesce(ru.nick_name,'') AS "reviewRequestedName",
          r.review_returned_by AS "reviewReturnedBy",r.review_returned_at::text AS "reviewReturnedAt",coalesce(vu.nick_name,'') AS "reviewReturnedName",r.review_return_reason AS "reviewReturnReason",
          r.review_approved_by AS "reviewApprovedBy",r.review_approved_at::text AS "reviewApprovedAt",coalesce(au.nick_name,'') AS "reviewApprovedName"
        FROM lab_request r JOIN sys_user u ON u.user_id=r.created_by
        LEFT JOIN sys_user su ON su.user_id=r.submitted_by
        LEFT JOIN sys_dept cd ON cd.dept_id=r.collaborative_department_id
        LEFT JOIN sys_user ru ON ru.user_id=r.review_requested_by LEFT JOIN sys_user vu ON vu.user_id=r.review_returned_by
        LEFT JOIN sys_user au ON au.user_id=r.review_approved_by
        """;
    private final JdbcTemplate db;
    private final PermissionService perm;
    private final MaterialService mutations;private final LegacyMaterialArchiveService legacy;
    private final MaterialCatalogService catalogService;
    private final MaterialWatchService watch;
    public MaterialRequestService(JdbcTemplate db, PermissionService perm, MaterialService mutations,LegacyMaterialArchiveService legacy, MaterialCatalogService catalogService,MaterialWatchService watch) { this.db=db; this.perm=perm; this.mutations=mutations;this.legacy=legacy;this.catalogService=catalogService;this.watch=watch; }
    static ServiceException bad(String msg) { return new ServiceException(msg,400); }
    static ServiceException conflict(String msg) { return new ServiceException(msg,409); }
    static void require(boolean ok) { if (!ok) throw new ServiceException("没有该单据或操作的权限",403); }
    static long actor() { return SecurityUtils.getUserId(); }
    private boolean material() { return perm.hasRole("MATERIAL"); }
    private boolean apply() { return perm.hasPermi("materials:basic"); }
    private boolean reviewer() { return !SecurityUtils.isAdmin() && perm.hasRole("LAB_MANAGER") && perm.hasPermi("materials:request:review"); }
    private boolean submitter() { return !SecurityUtils.isAdmin() && material() && perm.hasPermi("materials:request:submit"); }
    private boolean editor() { return material() && perm.hasPermi("materials:request:edit_submitted"); }
    private boolean across() { return mutations.manager() || reviewer() || submitter() || editor(); }
    private Long currentDept() { var rows=db.queryForList("SELECT dept_id FROM sys_user WHERE user_id=? AND status='0' AND del_flag='0'",Long.class,actor());return rows.isEmpty()?null:rows.getFirst(); }
    private boolean shared(Map<String,Object> r) { return r.get("collaborativeDepartmentId")!=null || r.get("collaborativeDeadline")!=null; }
    private boolean sharedAccess(Map<String,Object> r) { return apply() && r.get("collaborativeDepartmentId")!=null && Objects.equals(number(r.get("collaborativeDepartmentId")),currentDept()); }
    private boolean canAddLine(Map<String,Object> r) {
        return apply() && (material() || sharedAccess(r) || !shared(r) && number(r.get("createdBy"))==actor());
    }
    private boolean deadlineAllows(Map<String,Object> r) { return r.get("collaborativeDeadline")==null || Boolean.TRUE.equals(r.get("collaborativeOpen")) || submitter(); }
    private boolean canSendReview(Map<String,Object> r) {
        return submitter() || !shared(r) && apply() && number(r.get("createdBy"))==actor();
    }
    private boolean canSubmitReviewState(Map<String,Object> r) {
        return !Boolean.TRUE.equals(r.get("reviewRequired")) || r.get("reviewApprovedAt")!=null;
    }
    private String deadline(ObjectNode b) {
        if(!b.hasNonNull("collaborativeDeadline"))return null;
        var n=b.get("collaborativeDeadline");if(!n.isString())throw bad("共同申报截止时间无效");
        try {String value=Instant.parse(n.stringValue()).toString();
            if(!Boolean.TRUE.equals(db.queryForObject("SELECT ?::timestamptz>clock_timestamp()",Boolean.class,value)))throw bad("截止时间须晚于当前时间");return value;
        } catch(java.time.format.DateTimeParseException e){throw bad("截止时间须包含有效时区");}
    }
    private long createDraft(ObjectNode b) {
        if(b.hasNonNull("collaborativeDeadline"))require(submitter());
        String end=deadline(b);
        var departments=db.queryForList("SELECT u.dept_id FROM sys_user u JOIN sys_dept d ON d.dept_id=u.dept_id WHERE u.user_id=? AND u.status='0' AND u.del_flag='0' AND d.status='0' AND d.del_flag='0' FOR SHARE",Long.class,actor());
        if(departments.isEmpty())throw bad("当前账号没有有效所属部门，不能建立部门协作申报");
        long department=departments.getFirst();
        return db.queryForObject("INSERT INTO lab_request(title,purpose,created_by,status,revision,collaborative_deadline,collaborative_department_id) VALUES(?,?,?,'draft',0,?::timestamptz,?) RETURNING id",Long.class,text(b,"title",200,false),text(b,"description",5000,true),actor(),end,department);
    }
    static long number(Object v) { return ((Number)v).longValue(); }
    private Map<String,Object> one(String sql,Object... args) {
        var rows=db.queryForList(sql,args); if(rows.isEmpty()) throw new ServiceException("记录不存在",404); return rows.getFirst();
    }
    static long integer(JsonNode n,String label) {
        if(n==null||!n.isIntegralNumber()||!n.canConvertToLong()||n.longValue()<1) throw bad(label+"须为正整数"); return n.longValue();
    }
    static String text(ObjectNode b,String key,int max,boolean optional) {
        return Objects.requireNonNullElse(MaterialCatalogService.text(b.get(key),max,optional),"");
    }
    static long scaled(JsonNode n,int digits,boolean zero) {
        String s=n==null?"":n.asString("");
        if(s.length()>25 || !s.matches("[0-9]+(?:\\.[0-9]{1,"+digits+"})?")) throw bad("数量或金额格式无效，最多"+digits+"位小数");
        try {long v=new BigDecimal(s).movePointRight(digits).longValueExact(); if(v<(zero?0:1)||v>9007199254740991L) throw bad("数量或金额超范围"); return v;}
        catch(ArithmeticException e){ throw bad("数量或金额超范围"); }
    }
    private Map<String,Object> order(long id,boolean lock) {
        if(lock) one("SELECT id FROM lab_request WHERE id=? FOR UPDATE",id);
        var r=one(HEADER+" WHERE r.id=?",id);
        require(across()||(!shared(r)&&number(r.get("createdBy"))==actor())||sharedAccess(r)); return r;
    }
    private static void version(Map<String,Object> row,ObjectNode b,String key) {
        if(integer(b.get(key),key)!=number(row.get("version"))) throw conflict("单据或明细版本已变化，请重新读取");
    }
    private static boolean sameField(Map<String,Object> master,ObjectNode body,String key) {
        return Objects.toString(master.get(key),"").equalsIgnoreCase(body.path(key).asString("").strip());
    }
    private boolean editable(Map<String,Object> r,Object owner) { return "submitted".equals(r.get("status")) ? editor() : "draft".equals(r.get("status")) && r.get("reviewRequestedAt")==null && apply() && deadlineAllows(r) && (material() || number(owner)==actor()); }
    @Transactional public Object changeExisting(long id,String key,String route,ObjectNode b,Supplier<Object> work) {
        require(apply() || editor());
        if((key!=null || b.has("requestIdempotencyKey")) && (!route.startsWith("delete/") || !db.queryForList("SELECT id FROM lab_request WHERE id=?",id).isEmpty()))order(id,false);
        return change(key,route,b,work);
    }
    private Object change(String key,String route,ObjectNode b,Supplier<Object> work) {
        if(b.has("requestIdempotencyKey")) {String bodyKey=text(b,"requestIdempotencyKey",36,false); if(key!=null&&!key.equals(bodyKey)) throw bad("幂等请求号不一致"); key=bodyKey;}
        return key==null?work.get():mutations.once(key,route,b.toString(),work);
    }
    private Map<String,Object> response(Map<String,Object> r) {
        var lines=db.queryForList("""
            SELECT p.*,l.version,l.watch_key AS "warningId",l.reference_unit_price::text AS "referencePrice",l.reference_price_state AS "referencePriceState",
              l.received_m AS "acceptedQtyM",l.closed_m AS "closedQtyM",l.qty_m-l.received_m-l.closed_m AS "remainingQtyM",
              EXISTS(SELECT 1 FROM lab_receipt e WHERE e.line_id=l.id) AS "identityLocked"
            FROM lab_request_paper_line p JOIN lab_request_line l USING(id) WHERE p."requestId"=? ORDER BY p.id
            """,r.get("id"));
        boolean draft="draft".equals(r.get("status")); int pending=0,accepted=0,closed=0; long remaining=0,received=0,closedQty=0;
        for(var l:lines) {
            long rest=number(l.get("remainingQtyM")),taken=number(l.get("acceptedQtyM")); long ended=number(l.get("closedQtyM"));if(ended>0){closed++;closedQty+=ended;}if(rest>0)pending++; if(taken>0)accepted++;
            remaining=Math.addExact(remaining,rest); received=Math.addExact(received,taken);
            l.put("receiptStatus",ended>0?"closed":rest==0?"done":taken>0?"partial":"pending"); l.put("canEdit",editable(r,l.get("authorId"))); l.put("canDelete",draft&&editable(r,l.get("authorId")));
        }
        var source=db.queryForList("SELECT archive_id AS \"archiveId\",source_request_id AS \"requestId\" FROM lab_legacy_request_carry WHERE target_request_id=?",r.get("id"));if(!source.isEmpty())r.put("legacySource",source.getFirst());
        r.put("items",lines); r.put("itemCount",lines.size()); r.put("attachments",MaterialAttachmentService.requestFiles(db,number(r.get("id"))));
        r.put("progress",Map.of("pendingItems",pending,"acceptedItems",accepted,"closedItems",closed,"doneItems",lines.size()-pending-closed,"remainingQtyM",remaining,"acceptedQtyM",received,"closedQtyM",closedQty,"status",pending==0?(closed>0?"closed":"done"):accepted+closed>0?"partial":"pending"));
        r.put("canCancel",!draft&&"submitted".equals(r.get("status"))&&editor()&&lines.stream().noneMatch(l -> Boolean.TRUE.equals(l.get("identityLocked"))));
        boolean waiting=draft&&r.get("reviewRequestedAt")!=null;
        boolean approved=r.get("reviewApprovedAt")!=null;
        r.put("reviewState",!draft?r.get("status"):approved?"review_approved":waiting?"pending_review":r.get("reviewReturnedAt")!=null?"returned":"draft");
        r.put("canRequestReview",draft&&!waiting&&!lines.isEmpty()&&canSendReview(r));
        r.put("canWithdrawReview",waiting&&!approved&&apply()&&number(r.get("reviewRequestedBy"))==actor());
        r.put("canApproveReview",waiting&&!approved&&reviewer());
        r.put("canReturnReview",waiting&&reviewer());
        r.put("canDelete",draft&&!waiting&&deadlineAllows(r)&&mayDelete(r));
        r.put("canEditHeader",editable(r,r.get("createdBy")));
        r.put("canAddItem",draft&&!waiting&&canAddLine(r)&&deadlineAllows(r));
        r.put("canSubmit",draft&&!lines.isEmpty()&&submitter()&&canSubmitReviewState(r));
        r.put("canReopenShared",draft&&!waiting&&r.get("collaborativeDepartmentId")!=null&&submitter());
        return r;
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> detail(long id) {
        var result=response(order(id,false));
        if("draft".equals(result.get("status"))){
            var prices=new HashMap<Long,Map<String,Object>>();
            for(var line:castLines(result.get("items"))){
                Long catalog=line.get("catalogId")==null?null:number(line.get("catalogId"));
                var price=prices.computeIfAbsent(catalog,watch::referencePrice);
                line.put("referencePrice",price.get("price"));line.put("referencePriceState",price.get("state"));line.put("referenceStockQtyM",price.get("qtyM"));
            }
        }
        return result;
    }

    @SuppressWarnings("unchecked")
    private static List<Map<String,Object>> castLines(Object lines){return (List<Map<String,Object>>)lines;}
    private static final Set<String> SNAPSHOT_USER_KEYS=Set.of("createdBy","submittedBy","cancelledBy","authorId","actorId","operatorId","recipientId","reviewerId","created_by","submitted_by","cancelled_by","reviewRequestedBy","reviewReturnedBy","reviewApprovedBy","review_requested_by","review_returned_by","author_id","actor_id","operator_id","recipient_id","reviewer_id");
    private static void snapshotIds(Object value,Set<Long> ids){
        if(value instanceof Map<?,?> map){for(var entry:map.entrySet()){if(SNAPSHOT_USER_KEYS.contains(String.valueOf(entry.getKey()))&&entry.getValue() instanceof Number n&&n.longValue()>0)ids.add(n.longValue());snapshotIds(entry.getValue(),ids);}}
        else if(value instanceof tools.jackson.databind.JsonNode node){if(node.isObject())for(String key:SNAPSHOT_USER_KEYS){var n=node.get(key);if(n!=null&&n.isIntegralNumber()&&n.canConvertToLong()&&n.longValue()>0)ids.add(n.longValue());}for(var child:node)snapshotIds(child,ids);}
        else if(value instanceof Iterable<?> list)for(var item:list)snapshotIds(item,ids);
    }
    static List<Map<String,Object>> visibleSnapshotUsers(Object snapshot,List<Map<String,Object>> users){var ids=new HashSet<Long>();snapshotIds(snapshot,ids);return users.stream().filter(u->ids.contains(number(u.get("sourceId")))).toList();}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> snapshot(long id,Integer requested) {
        if(db.queryForList("SELECT id FROM lab_request WHERE id=?",id).isEmpty())return legacy.autoSnapshot(id,requested);
        var r=order(id,false); int current=((Number)r.get("revision")).intValue(); if(current==0)throw conflict("草稿没有固定提交版本");
        int rev=requested==null?current:requested; if(rev<1)throw bad("修订版须为正整数");
        var s=one("SELECT snapshot FROM lab_request_revision WHERE request_id=? AND revision=?",id,rev);
        var paper=readPaper((String)s.get("snapshot"));var users=db.queryForList("SELECT u.source_user_id AS \"sourceId\",u.target_user_id AS \"targetId\",u.username FROM lab_material_snapshot_origin o JOIN lab_material_restore_user u ON u.run_id=o.run_id WHERE o.request_id=? AND o.revision=? ORDER BY u.source_user_id",id,rev);
        var result=new LinkedHashMap<String,Object>();result.put("revision",rev);result.put("currentRevision",current);result.put("snapshot",paper);var mapping=visibleSnapshotUsers(paper,users);if(!mapping.isEmpty())result.put("sourceUserMapping",mapping);return result;
    }
    private static com.alibaba.fastjson2.JSONObject readPaper(String value) {
        var paper=JSON.parseObject(value);
        for(Object line:paper.getJSONArray("items")){var item=(com.alibaba.fastjson2.JSONObject)line;item.putIfAbsent("warehouseName",MaterialDictionaryService.warehouseName(item.getString("warehouse")));}
        return paper;
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public com.alibaba.fastjson2.JSONObject fixedPaper(long id,int revision) {var paper=snapshot(id,revision).get("snapshot");return paper instanceof com.alibaba.fastjson2.JSONObject json?json:com.alibaba.fastjson2.JSON.parseObject(RecordService.JSON.writeValueAsString(paper));}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> list(Map<String,String> f) {
        int page,size; try {page=Integer.parseInt(f.getOrDefault("page","1")); size=Integer.parseInt(f.getOrDefault("pageSize","20"));}catch(NumberFormatException e){throw bad("分页无效");}
        if(page<1||size<1||size>200)throw bad("分页无效");
        String where=""; List<Object> args=new ArrayList<>();
        if(!across()){
            Long department=apply()?currentDept():null;
            String own="(r.collaborative_department_id IS NULL AND r.collaborative_deadline IS NULL AND r.created_by=?)";
            where+=" AND ("+own+(department==null?"":" OR r.collaborative_department_id=?")+")";
            args.add(actor());if(department!=null)args.add(department);
        }
        if(f.containsKey("requestId")&&!f.get("requestId").isEmpty()){try{long id=Long.parseLong(f.get("requestId"));if(id<1||id>9007199254740991L)throw new NumberFormatException();where+=" AND r.id=?";args.add(id);}catch(NumberFormatException e){throw bad("申报单编号无效");}}
        String status=f.getOrDefault("status",""); if(!status.isEmpty()){
            if(!Set.of("draft","submitted","cancelled","pending_review","review_approved","returned").contains(status))throw bad("状态无效");
            if(status.equals("submitted"))where+=" AND r.status IN ('submitted','partial','completed')";
            else if(status.equals("pending_review"))where+=" AND r.status='draft' AND r.review_requested_at IS NOT NULL AND r.review_approved_at IS NULL";
            else if(status.equals("review_approved"))where+=" AND r.status='draft' AND r.review_approved_at IS NOT NULL";
            else if(status.equals("returned"))where+=" AND r.status='draft' AND r.review_requested_at IS NULL AND r.review_returned_at IS NOT NULL";
            else{where+=" AND r.status=?";args.add(status);}
        }
        String q=f.getOrDefault("q","").trim(); if(!q.isEmpty()) {where+=" AND strpos(lower(concat_ws(' ',r.no,r.title,r.purpose)),lower(?))>0";args.add(q);}
        for(String key:List.of("from","to")) if(!f.getOrDefault(key,"").isEmpty()){
            try {args.add(LocalDate.parse(f.get(key)));} catch(java.time.DateTimeException e){throw bad("日期无效");}
            where+=key.equals("from")?" AND r.created_at>=?::date":" AND r.created_at<(?::date+1)";
        }
        String rest="EXISTS (SELECT 1 FROM lab_request_line l WHERE l.request_id=r.id AND l.qty_m>l.received_m+l.closed_m)",any="EXISTS (SELECT 1 FROM lab_request_line l WHERE l.request_id=r.id AND (l.received_m>0 OR l.closed_m>0))",ended="EXISTS(SELECT 1 FROM lab_request_line l WHERE l.request_id=r.id AND l.closed_m>0)";
        where+=switch(f.getOrDefault("acceptanceStatus","all")){case "all","" -> "";case "open"->" AND "+rest;case "pending"->" AND "+rest+" AND NOT "+any;case "partial"->" AND "+rest+" AND "+any;case "done"->" AND NOT "+rest+" AND NOT "+ended;case "closed"->" AND NOT "+rest+" AND "+ended;default->throw bad("验收状态无效");};
        if(!where.isEmpty())where=" WHERE "+where.substring(5);
        long total=db.queryForObject("SELECT count(*) FROM lab_request r"+where,Long.class,args.toArray()); args.add(size); args.add((page-1L)*size);
        var rows=db.queryForList(HEADER+where+" ORDER BY r.id DESC LIMIT ? OFFSET ?",args.toArray());
        for(var r:rows){response(r);r.remove("items");r.remove("attachments");} return Map.of("items",rows,"total",total,"page",page,"pageSize",size);
    }
    @Transactional public Object create(String key,ObjectNode b) {
        return change(key,"draft",b,()->detail(createDraft(b)));
    }
    /** Creates a draft and all its lines in one transaction; never submits or changes stock. */
    @Transactional public Object batchDraft(String key,ObjectNode b) {
        require(apply());
        var lines=b.get("items");
        if(b.has("requestReview")&&!b.get("requestReview").isBoolean())throw bad("申请复核标记须为布尔值");
        boolean sendReview=b.path("requestReview").asBoolean(false);
        if(sendReview)require(submitter());
        if(lines==null||!lines.isArray()||lines.size()<1||lines.size()>50)throw bad("申报明细须为1至50行");
        if(key==null&&!b.has("requestIdempotencyKey"))throw bad("批量保存须提供幂等请求号");
        return change(key,"draft/batch",b,()->{
            long id=createDraft(b);
            for(int index=0;index<lines.size();index++){
                if(!(lines.get(index) instanceof ObjectNode line))throw bad("第"+(index+1)+"行申报明细无效");
                ObjectNode input=line.deepCopy();
                long current=db.queryForObject("SELECT version FROM lab_request WHERE id=?",Long.class,id);
                input.put("requestVersion",current);
                try { item(id,null,input,false); }
                catch(ServiceException e){throw new ServiceException("第"+(index+1)+"行："+e.getMessage(),e.getCode());}
            }
            if(sendReview)markReviewRequested(id);
            return detail(id);
        });
    }
    private void requestEvent(long id,String action,String detail){
        db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) VALUES(?,?,?,?,?,?)",action,"material_request",Long.toString(id),actor(),SecurityUtils.getLoginUser().getUser().getNickName(),detail);
    }
    private void markReviewRequested(long id){
        db.update("UPDATE lab_request SET review_required=true,review_requested_by=?,review_requested_at=now(),review_returned_by=NULL,review_returned_at=NULL,review_return_reason='',version=version+1 WHERE id=?",actor(),id);
        requestEvent(id,"REQUEST_REVIEW","申报单送实验室主任审核");
    }
    @Transactional public Object reviewAction(long id,String key,String action,ObjectNode b){
        if(!Set.of("request","withdraw","approve","return").contains(action))throw bad("审核操作无效");
        require(Set.of("approve","return").contains(action) ? reviewer() : apply());
        order(id,false); // Re-check access even when an idempotent response is replayed.
        if(key==null&&!b.has("requestIdempotencyKey"))throw bad("复核操作须提供幂等请求号");
        return change(key,"request/review/"+action+"/"+id,b,()->{
            var r=order(id,true);version(r,b,"requestVersion");
            if(!"draft".equals(r.get("status")))throw conflict("只有草稿可以办理申请复核");
            boolean waiting=r.get("reviewRequestedAt")!=null;
            if(action.equals("request")){
                require(canSendReview(r));
                if(waiting)throw conflict("该草稿已申请复核");
                if(db.queryForList("SELECT 1 FROM lab_request_line WHERE request_id=? LIMIT 1",id).isEmpty())throw bad("申请复核前须至少有一行物资");
                markReviewRequested(id);
            }else if(action.equals("withdraw")){
                if(!waiting||r.get("reviewApprovedAt")!=null)throw conflict("该草稿不在待审核状态");
                require(number(r.get("reviewRequestedBy"))==actor());
                db.update("UPDATE lab_request SET review_requested_by=NULL,review_requested_at=NULL,review_returned_by=NULL,review_returned_at=NULL,review_return_reason='',version=version+1 WHERE id=?",id);
                requestEvent(id,"WITHDRAW_REVIEW","申请人撤回审核申请");
            }else if(action.equals("approve")){
                if(!waiting||r.get("reviewApprovedAt")!=null)throw conflict("该草稿不在待审核状态");
                db.update("UPDATE lab_request SET review_approved_by=?,review_approved_at=now(),version=version+1 WHERE id=?",actor(),id);
                requestEvent(id,"APPROVE_REVIEW","审核通过，等待物资管理员提交");
            }else{
                if(!waiting)throw conflict("该草稿没有待办理的审核");
                String reason=text(b,"reason",1000,false);
                db.update("UPDATE lab_request SET review_requested_by=NULL,review_requested_at=NULL,review_returned_by=?,review_returned_at=now(),review_return_reason=?,review_approved_by=NULL,review_approved_at=NULL,version=version+1 WHERE id=?",actor(),reason,id);
                requestEvent(id,"RETURN_REVIEW",reason);
            }
            return detail(id);
        });
    }
    private boolean mayDelete(Map<String,Object> r) {
        return editor() || (apply() && number(r.get("createdBy"))==actor() && db.queryForList("SELECT id FROM lab_request_line WHERE request_id=? AND author_id<>? LIMIT 1",r.get("id"),actor()).isEmpty() && db.queryForList("SELECT id FROM lab_material_attachment WHERE request_id=? AND actor_id<>? LIMIT 1",r.get("id"),actor()).isEmpty());
    }
    private String editReason(Map<String,Object> r,ObjectNode b,Object owner) {
        if("cancelled".equals(r.get("status")))throw conflict("已作废申报不可修改");
        boolean submitted="submitted".equals(r.get("status"));
        if(submitted && (!b.hasNonNull("reason")||b.path("reason").asString("").isBlank()))throw conflict("提交后不可直接覆盖，请办理有原因的受控修订");
        require(editable(r,owner));return submitted?text(b,"reason",1000,false):null;
    }
    String attachmentEdit(long id,ObjectNode b){var r=order(id,true);version(r,b,"requestVersion");return editReason(r,b,r.get("createdBy"));}
    void changed(long id,String reason) {
        db.update("UPDATE lab_request SET version=version+1,revision=revision+? WHERE id=?",reason==null?0:1,id);
        if(reason!=null)freeze(id,reason);
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> history(long id) {
        order(id,false);
        var rows=db.queryForList("SELECT h.revision AS id,h.revision,h.reason,h.actor_id AS \"actorId\",u.nick_name AS \"actorName\",h.created_at::text AS \"createdAt\",h.snapshot FROM lab_request_revision h JOIN sys_user u ON h.actor_id=u.user_id WHERE h.request_id=? ORDER BY h.revision",id);
        var result=new LinkedHashMap<String,Object>();var revisions=new ArrayList<Map<String,Object>>();Object previous=null;
        for(var h:rows){var paper=readPaper((String)h.remove("snapshot"));if(previous==null)result.put("originalSnapshot",paper);else{h.put("before",previous);h.put("after",paper);revisions.add(h);}previous=paper;}
        result.putIfAbsent("originalSnapshot",null);result.put("revisions",revisions);return result;
    }
    @Transactional public Object cancel(long id,ObjectNode b) {
        var r=order(id,true);require(editor());version(r,b,"requestVersion");
        if(!"submitted".equals(r.get("status"))||!db.queryForList("SELECT e.id FROM lab_receipt e JOIN lab_request_line l ON e.line_id=l.id WHERE l.request_id=? LIMIT 1",id).isEmpty())throw conflict("只能作废已提交且没有验收事件的单据");
        db.update("UPDATE lab_request SET status='cancelled',cancelled_by=?,cancelled_at=now(),cancel_reason=?,version=version+1 WHERE id=?",actor(),text(b,"reason",1000,false),id);return detail(id);
    }
    @Transactional public Object deleteDraft(long id,ObjectNode b) {
        var r=order(id,true);if(!"draft".equals(r.get("status")))throw conflict("只能删除草稿，不得删除已提交或作废单据");if(!deadlineAllows(r))throw conflict("填报已截止，请联系物资管理员");if(r.get("reviewRequestedAt")!=null)throw conflict("请先撤回送审再删除草稿");version(r,b,"requestVersion");require(mayDelete(r));
        requestEvent(id,"DELETE_DRAFT",r.get("no")+"；"+text(b,"reason",1000,false));
        db.update("DELETE FROM lab_request_line WHERE request_id=?",id);db.update("DELETE FROM lab_request WHERE id=? AND status='draft'",id);return Map.of("deleted",true);
    }
    @Transactional public Object header(long id,ObjectNode b) {
        var r=order(id,true);version(r,b,"requestVersion");String reason=editReason(r,b,r.get("createdBy"));
        String title=b.has("title")?text(b,"title",200,false):(String)r.get("title"), desc=b.has("description")?text(b,"description",5000,true):(String)r.get("description");
        if(!title.equals(r.get("title"))||!desc.equals(r.get("description"))) {db.update("UPDATE lab_request SET title=?,purpose=? WHERE id=?",title,desc,id);changed(id,reason);}
        return detail(id);
    }
    @Transactional public Object item(long id,Long lineId,ObjectNode b,boolean delete) {
        var r=order(id,true);version(r,b,"requestVersion");if(r.get("reviewRequestedAt")!=null)throw conflict("待复核草稿不可修改，请先撤回或退回");if(!r.get("status").equals("draft")&&(lineId==null||delete))throw conflict("提交后不能增删明细");
        if("draft".equals(r.get("status"))&&!deadlineAllows(r))throw conflict("填报已截止，请联系物资管理员");
        if(lineId==null)require(canAddLine(r)); String reason=null;
        Map<String,Object> old=null; if(lineId!=null){old=one("SELECT l.*,coalesce(l.author_id,r.created_by) AS author,snapshot::text AS paper FROM lab_request_line l JOIN lab_request r ON l.request_id=r.id WHERE l.id=? AND r.id=?",lineId,id);version(old,b,"version");reason=editReason(r,b,old.get("author"));}
        if(b.has("authorId")||b.has("author_id"))throw bad("填报人来自当前账号");
        if(delete)db.update("DELETE FROM lab_request_line WHERE request_id=? AND id=?",id,lineId);
        else {
            if(old!=null){ // PATCH accepts changed fields only, never substitute today's display identity for the saved one.
                ObjectNode input=b.deepCopy();var prior=JSON.parseObject((String)old.get("paper"));
                if(!input.has("catalogId") && old.get("material_id")!=null)input.put("catalogId",number(old.get("material_id")));
                for(var f:Map.of("categoryId","category_id","regionId","region_id").entrySet())if(!input.has(f.getKey())&&old.get(f.getValue())!=null)input.put(f.getKey(),number(old.get(f.getValue())));
                for(var f:List.of("warehouse","purpose","manufacturer"))if(!input.has(f))input.put(f,(String)old.get(f));
                for(var f:List.of("code","name","spec","unit"))if(!input.has(f))input.put(f,prior.getString(f));
                if(!input.has("purchaseCode"))input.put("purchaseCode",prior.getString("purchaseCode"));
                if(!input.has("quantity"))input.put("quantity",BigDecimal.valueOf(number(old.get("qty_m")),3).toPlainString()); b=input;
            }
            Long catalog=b.hasNonNull("catalogId")?integer(b.get("catalogId"),"物资"):null;
            long category=integer(b.get("categoryId"),"分类"),region=integer(b.get("regionId"),"区域");
            for(var field:Map.of("lab_material_category",category,"lab_material_region",region).entrySet())
                if(db.queryForList("SELECT id FROM "+field.getKey()+" WHERE id=? AND active FOR SHARE",field.getValue()).isEmpty())throw bad("分类或区域不存在或已停用");
            var identity=new LinkedHashMap<String,Object>();
            var prior = old == null ? null : JSON.parseObject((String)old.get("paper"));
            String purchaseCode = text(b,"purchaseCode",64,true);
            boolean sameReference = prior != null && purchaseCode.equals(prior.getString("purchaseCode"));
            if(!purchaseCode.isEmpty()) {
                if(!sameReference) {
                    var reference = db.queryForList("SELECT name,specification,unit FROM lab_purchase_catalog WHERE code=? AND purchasable",purchaseCode);
                    if(reference.isEmpty())throw bad("公司存货编码不存在或不可采购，请重新选择档案");
                    var source = reference.getFirst();
                    String spec = (String)source.get("specification");
                    b = b.deepCopy();
                    b.put("name",(String)source.get("name")).put("unit",(String)source.get("unit"));
                    if(!spec.isEmpty())b.put("spec",spec);
                }
                if (sameReference && catalog == null && (!sameField(prior,b,"name") || !sameField(prior,b,"spec") || !sameField(prior,b,"unit"))) {
                    throw bad("变更物资名称、规格或单位前，请清除原存货编码并重新选择");
                }
                identity.put("purchaseCode",purchaseCode);
            }
            if(catalog==null && (old==null || old.get("material_id")==null)) {
                var matches = db.queryForList("SELECT id,active FROM lab_material WHERE lower(name)=lower(?) AND lower(specification)=lower(?) AND lower(unit)=lower(?) ORDER BY id FOR SHARE",
                    text(b,"name",200,false),text(b,"spec",200,false),text(b,"unit",30,false));
                if(matches.size()>1)throw conflict("物资信息库中有多条同名同规格同单位记录，请明确选择现有物资");
                if(!matches.isEmpty()) {
                    if(!Boolean.TRUE.equals(matches.getFirst().get("active")))throw conflict("匹配的物资已停用，请联系物资负责人");
                    catalog = number(matches.getFirst().get("id"));
                }
            }
            if(catalog!=null){var master=one("SELECT code,name,specification AS spec,unit,tracking_mode AS \"trackingMode\" FROM lab_material WHERE id=? AND active FOR SHARE",catalog);
                if(!purchaseCode.isEmpty() && (!sameReference || old.get("material_id")==null) && (!sameField(master,b,"name") || !sameField(master,b,"spec") || !sameField(master,b,"unit")))
                    throw bad("所选公司编码与已有物资的名称、规格、单位不一致");
                if(sameReference && old.get("material_id")!=null && !catalog.equals(old.get("material_id")))
                    throw bad("更换关联物资前，请清除原存货编码并重新选择");
                identity.putAll(master); if(old!=null&&catalog.equals(old.get("material_id"))) {var previous=JSON.parseObject((String)old.get("paper"));for(var key:List.of("name","spec","unit")) identity.put(key,previous.getOrDefault(key,previous.get("specification")));}}
            else {identity.put("code",text(b,"code",64,true));identity.put("name",text(b,"name",200,false));identity.put("spec",text(b,"spec",200,false));identity.put("unit",text(b,"unit",30,false));identity.put("trackingMode","quantity");}
            long qty=scaled(b.get("quantity"),3,false);if(identity.get("trackingMode").equals("unit")&&qty%1000!=0)throw bad("逐件物资必须是整件");
            if(old!=null && number(old.get("closed_m"))>0 && qty!=number(old.get("qty_m")))throw conflict("结案后不得通过修订重开需求");
            if(old!=null && qty<number(old.get("received_m")))throw conflict("申报数量不能小于已验收数量");
            String wh=b.has("warehouse")?text(b,"warehouse",50,true):old==null?"":(String)old.get("warehouse");
            if(!wh.isEmpty()&&!MaterialDictionaryService.warehouseCodes().contains(wh))throw bad("仓库无效");
            if(old!=null && !db.queryForList("SELECT id FROM lab_receipt WHERE line_id=? LIMIT 1",lineId).isEmpty()) {
                if(!Objects.equals(old.get("material_id"),catalog)||!Objects.equals(old.get("region_id"),region)||!wh.equals(old.get("warehouse"))||List.of("code","name","spec","unit","purchaseCode").stream().anyMatch(k->!Objects.equals(prior.get(k),identity.get(k))))throw conflict("已有验收事件，不得变更物资身份或归属");
            }
            String purpose=text(b,"purpose",1000,true), manufacturer=text(b,"manufacturer",300,true);
            if(old!=null && Objects.equals(catalog,old.get("material_id")) && JSON.parseObject((String)old.get("paper")).equals(identity)
                && Objects.equals(old.get("category_id"),category) && Objects.equals(old.get("region_id"),region) && wh.equals(old.get("warehouse"))
                && qty==number(old.get("qty_m")) && purpose.equals(old.get("purpose")) && manufacturer.equals(old.get("manufacturer")))return detail(id);
            var values=new ArrayList<Object>(Arrays.asList(catalog,JSON.toJSONString(identity),category,region,wh,qty,purpose,manufacturer));
            if(lineId==null){
                String warning=text(b,"warningId",40,true);
                if(!warning.isEmpty())watch.bind(warning,catalog);
                values.add(actor());values.add(id);values.add(warning.isEmpty()?null:warning);
                db.update("INSERT INTO lab_request_line(material_id,snapshot,category_id,region_id,warehouse,qty_m,purpose,manufacturer,author_id,request_id,watch_key) VALUES(?,?::jsonb,?,?,?,?,?,?,?,?,?)",values.toArray());
            }
            else {values.add(lineId);db.update("UPDATE lab_request_line SET material_id=?,snapshot=?::jsonb,category_id=?,region_id=?,warehouse=?,qty_m=?,purpose=?,manufacturer=?,version=version+1 WHERE id=?",values.toArray());}
        }
        changed(id,reason);return detail(id);
    }
    @Transactional public Object createAndLink(long requestId, long itemId, ObjectNode body) {
        var request = order(requestId,true);
        version(request,body,"requestVersion");
        var line = one("SELECT * FROM lab_request_line WHERE id=? AND request_id=? FOR UPDATE",itemId,requestId);
        version(line,body,"version");
        String reason = text(body,"reason",1000,false);
        if (!editable(request,line.get("author_id") == null ? request.get("createdBy") : line.get("author_id")))
            throw new ServiceException("当前明细不能建档",403);
        if (line.get("material_id") != null || db.queryForObject("SELECT EXISTS(SELECT 1 FROM lab_receipt WHERE line_id=?)",Boolean.class,itemId))
            throw conflict("该明细已关联物资或已有验收，请重新读取");
        var master = body.deepCopy();
        master.remove("code");
        long catalogId = number(catalogService.createRow(master,false).get("id"));
        var link = RecordService.JSON.createObjectNode().put("catalogId",catalogId).put("reason",reason)
            .put("requestVersion",number(request.get("version"))).put("version",number(line.get("version")));
        return item(requestId,itemId,link,false);
    }
    @Transactional public Object reopenShared(long id,ObjectNode b) {
        require(submitter());var r=order(id,true);version(r,b,"requestVersion");
        if(!"draft".equals(r.get("status"))||r.get("collaborativeDepartmentId")==null||r.get("reviewRequestedAt")!=null)throw conflict("只有未锁定的部门协作草稿可以调整填报截止时间");
        if(!b.has("collaborativeDeadline"))throw bad("请指定截止时间，或明确传空值以取消截止");
        String end=deadline(b);
        db.update("UPDATE lab_request SET collaborative_deadline=?::timestamptz,version=version+1 WHERE id=?",end,id);
        requestEvent(id,"REOPEN_SHARED",end==null?"取消填报截止时间":"设置填报截止时间至 "+end);return detail(id);
    }
    @Transactional public Object submit(long id,String key,ObjectNode b) {
        require(submitter());
        return change(key,"submit/"+id,b,()->{var r=order(id,true);version(r,b,"requestVersion");if(!r.get("status").equals("draft"))throw conflict("该单据已提交");
            if(!canSubmitReviewState(r))throw conflict("此申报需实验室主任审核通过后才能正式提交");
            var lines=db.queryForList("SELECT id,material_id FROM lab_request_line WHERE request_id=?",id);if(lines.isEmpty())throw bad("提交前须至少有一行物资");
            if(db.queryForList("SELECT m.active FROM lab_material m WHERE m.id IN (SELECT material_id FROM lab_request_line WHERE request_id=?) ORDER BY m.id FOR SHARE",Boolean.class,id).contains(false))throw conflict("存在已停用物资");
            var reference=new HashMap<Long,Map<String,Object>>();
            for(var line:lines){
                Long catalog=line.get("material_id")==null?null:number(line.get("material_id"));
                var price=reference.computeIfAbsent(catalog,watch::referencePrice);
                db.update("UPDATE lab_request_line SET reference_unit_price=?::numeric,reference_price_state=? WHERE id=?",price.get("price"),price.get("state"),line.get("id"));
            }
            db.update("UPDATE lab_request SET revision=1,submitted_by=?,submitted_at=now(),status='submitted',review_requested_by=NULL,review_requested_at=NULL,review_returned_by=NULL,review_returned_at=NULL,review_return_reason='',version=version+1 WHERE id=?",actor(),id);
            freeze(id,"初次提交");return detail(id);
        });
    }
    private void freeze(long id,String reason) {
        var paper=readPaper(db.queryForObject("SELECT lab_request_paper(?)::text",String.class,id));
        var review=one(HEADER+" WHERE r.id=?",id);
        for(String key:List.of("reviewApprovedBy","reviewApprovedName","reviewApprovedAt"))paper.put(key,review.get(key));
        var references=db.queryForList("SELECT id,watch_key,reference_unit_price::text,reference_price_state FROM lab_request_line WHERE request_id=?",id);
        var byId=new HashMap<Long,Map<String,Object>>();for(var line:references)byId.put(number(line.get("id")),line);
        for(var value:paper.getJSONArray("items")){
            var line=(com.alibaba.fastjson2.JSONObject)value;var fields=byId.get(line.getLongValue("id"));
            if(fields!=null){line.put("warningId",fields.get("watch_key"));line.put("referencePrice",fields.get("reference_unit_price"));line.put("referencePriceState",fields.get("reference_price_state"));}
        }
        paper.put("attachments",MaterialAttachmentService.requestFiles(db,id));
        db.update("INSERT INTO lab_request_revision(request_id,revision,snapshot,reason,actor_id) VALUES(?,?,?,?,?)",id,paper.getIntValue("revision"),JSON.toJSONString(paper,com.alibaba.fastjson2.JSONWriter.Feature.WriteNulls),reason,actor());
    }
}
