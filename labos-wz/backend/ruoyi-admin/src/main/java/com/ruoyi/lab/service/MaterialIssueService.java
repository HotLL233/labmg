package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import com.alibaba.fastjson2.JSON;
import com.ruoyi.common.exception.ServiceException;
import java.math.*;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@Service
public class MaterialIssueService {
    private final MaterialPosting p;private final JdbcTemplate db;private final MaterialAdjustmentService adjustments;private final BorrowIncidentTransaction incidents;
    @org.springframework.beans.factory.annotation.Autowired public MaterialIssueService(MaterialPosting p,MaterialAdjustmentService adjustments,BorrowIncidentTransaction incidents){this.p=p;this.db=p.db;this.adjustments=adjustments;this.incidents=incidents;}
    public MaterialIssueService(MaterialPosting p,MaterialAdjustmentService adjustments){this(p,adjustments,new BorrowIncidentTransaction(p,new BorrowIncidentBaselineStore(p),new BorrowIncidentJournalStore(p),adjustments));}
    private boolean handler(){return p.perms.hasRole("MATERIAL")&&p.perms.hasPermi("materials:issue");}
    private boolean reviewer(){return p.perms.hasRole("MATERIAL")&&p.perms.hasPermi("materials:issue:review");}
    public List<Map<String,Object>> recipients(){p.allow("materials:issue");require(p.perms.hasRole("MATERIAL"));return p.recipients("issue");}
    private static final String SELECT="""
      SELECT i.*,s.material_id,s.region_id,s.warehouse,s.batch,s.expiry_date,s.location,s.manufacturer,c.code,c.name,c.specification,c.unit,c.tracking_mode,
      coalesce(g.name,'') AS region_name,u.nick_name AS creator_name,
      EXISTS(SELECT 1 FROM lab_guest_borrow guest WHERE guest.issue_id=i.id) AS is_guest_borrow
      FROM lab_issue i JOIN lab_stock s ON s.id=i.stock_id JOIN lab_material c ON c.id=s.material_id LEFT JOIN lab_material_region g ON g.id=s.region_id JOIN sys_user u ON u.user_id=i.created_by
      """;
    private Map<String,Object> record(long id){var r=p.one(SELECT+" WHERE i.id=?",id);require((!Boolean.TRUE.equals(r.get("is_guest_borrow"))&&number(r.get("created_by"))==actor())||handler()||reviewer());return r;}
    private Map<String,Object> view(Map<String,Object> r){long id=number(r.get("id"));String status=(String)r.get("status");var result=new LinkedHashMap<String,Object>();
        for(var pair:Map.ofEntries(Map.entry("id","id"),Map.entry("status","status"),Map.entry("version","version"),Map.entry("qty_m","qtyM"),Map.entry("purpose","purpose"),Map.entry("created_by","createdBy"),Map.entry("creator_name","creatorName"),Map.entry("created_at","createdAt"),Map.entry("processed_at","processedAt"),Map.entry("reason","reason"),Map.entry("tracking_mode","trackingMode"),Map.entry("material_id","catalogId"),Map.entry("region_id","regionId"),Map.entry("warehouse","warehouse"),Map.entry("batch","batch"),Map.entry("location","location"),Map.entry("operator_name","operatorName"),Map.entry("recipient_name","recipientName"),Map.entry("reviewer_name","reviewerName")).entrySet())result.put(pair.getValue(),r.get(pair.getKey()));
        var source=db.queryForList("SELECT archive_id AS \"archiveId\",source_issue_id AS \"issueId\" FROM lab_legacy_issue_carry WHERE target_issue_id=?",id);if(!source.isEmpty())result.put("legacySource",source.getFirst());
        result.put("stockId",r.get("stock_id"));result.put("manufacturer",r.get("manufacturer"));result.put("no","LY-"+id);result.put("expiryDate",Objects.toString(r.get("expiry_date"),""));result.put("processorName",Objects.toString(r.get("reviewer_name"),""));
        Object snapshot=r.get("snapshot");var paper=snapshot==null?Map.of("code",r.get("code"),"name",r.get("name"),"spec",r.get("specification"),"unit",r.get("unit"),"regionName",r.get("region_name")):JSON.parseObject((String)snapshot);result.put("snapshot",paper);
        boolean borrow="borrow".equals(paper.get("usage"));result.put("borrow",borrow);result.put("stockIncident",borrow&&"stock".equals(paper.get("incidentOrigin")));
        if(Boolean.TRUE.equals(r.get("is_guest_borrow"))){var guest=db.queryForList("SELECT g.borrower_name,g.return_requested_m,u.code AS unit_code FROM lab_guest_borrow g LEFT JOIN lab_stock_unit u ON u.id=g.unit_id WHERE g.issue_id=?",id);if(guest.size()!=1)throw conflict("游客借用记录缺失，请联系管理员核对");result.put("guestBorrow",true);result.put("creatorName",guest.getFirst().get("borrower_name"));result.put("guestReturnRequestedQtyM",guest.getFirst().get("return_requested_m"));result.put("guestUnitCode",guest.getFirst().get("unit_code"));}
        if(borrow){result.put("no","JY-"+id);var counts="issued".equals(status)?BorrowIncidentMetrics.read(db,id,number(r.get("qty_m"))):null;
            long left=counts==null?0:counts.borrowed();result.put("returnedQtyM",counts==null?0:counts.returned());result.put("borrowedQtyM",left);result.put("damagedQtyM",counts==null?0:counts.damaged());result.put("lostQtyM",counts==null?0:counts.lost());result.put("expectedReturnDate",paper.get("expectedReturnDate"));
            result.put("overdue",left>0&&java.time.LocalDate.parse(paper.get("expectedReturnDate").toString()).isBefore(java.time.LocalDate.now(java.time.ZoneId.of("Asia/Shanghai"))));
            result.put("canReturnBorrow","issued".equals(status)&&left>0&&handler()&&p.perms.hasPermi("materials:stock:adjust")&&p.perms.hasPermi("materials:amount:read"));
        }
        if(handler()&&"quantity".equals(r.get("tracking_mode"))&&MaterialRemainder.PACKAGE_UNITS.contains(r.get("unit"))&&"pending".equals(status))
            result.put("openedBottles",db.queryForList(MaterialPosting.OPEN_BOTTLES+" AND stock_id=? AND bottle_balance_m=? ORDER BY id LIMIT 200",r.get("stock_id"),r.get("qty_m")));
        result.put("canIssue",status.equals("pending")&&handler());result.put("canReject",status.equals("pending")&&handler());result.put("canCancel",Set.of("pending","pending_review").contains(status)&&number(r.get("created_by"))==actor());
        result.put("canReview",status.equals("pending_review")&&reviewer()&&!Objects.equals(r.get("operator_id"),actor())&&!Objects.equals(r.get("recipient_id"),actor()));
        if(p.perms.hasPermi("materials:amount:read")){
            // A later pending receipt cannot change an earlier issue's cost. Missing legacy
            // movement links remain unknown instead of assuming an ordering.
            boolean pending="issued".equals(status)&&Boolean.TRUE.equals(db.queryForObject("""
                SELECT EXISTS(SELECT 1 FROM lab_receipt_price p WHERE p.state='pending' AND (
                  EXISTS(SELECT 1 FROM lab_issue_item x WHERE x.issue_id=? AND x.stock_id=p.stock_id
                    AND (x.movement_id IS NULL OR CASE WHEN p.receipt_id<0 THEN p.opening_movement_id<=x.movement_id ELSE NOT EXISTS(SELECT 1 FROM lab_movement m WHERE m.stock_id=p.stock_id AND m.source=concat('receipt:',p.receipt_id) AND m.id>x.movement_id) END)
                    AND (x.movement_id IS NULL OR $PENDING_BEFORE))
                  OR (p.stock_id=? AND NOT EXISTS(SELECT 1 FROM lab_issue_item x WHERE x.issue_id=? AND x.stock_id=p.stock_id))))
                """.replace("$PENDING_BEFORE",MaterialPendingImpact.outstanding("p","x.movement_id")),Boolean.class,id,r.get("stock_id"),id));
            result.put("amountPending",pending);
            if(!pending){var amount=db.queryForObject("SELECT coalesce(sum(x.amount_cents-coalesce((SELECT sum(c.delta_cents) FROM lab_cost_correction c WHERE c.movement_id=x.movement_id),0)),0) FROM lab_issue_item x WHERE x.issue_id=?",BigDecimal.class,id);result.put("amountCents",MaterialPosting.safeAmount(amount,false));}
        }
        return result;
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> detail(long id){return Map.of("issue",view(record(id)));}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> list(Map<String,String> f){
        int page,size;try{page=Integer.parseInt(f.getOrDefault("page","1"));size=Integer.parseInt(f.getOrDefault("pageSize","20"));if(page<1||page>1000000||size<1||size>200)throw new NumberFormatException();}catch(NumberFormatException e){throw bad("分页无效");}
        var filters=new ArrayList<String>();var args=new ArrayList<Object>();if(!handler()&&!reviewer()){filters.add("i.created_by=?");filters.add("NOT EXISTS(SELECT 1 FROM lab_guest_borrow guest WHERE guest.issue_id=i.id)");args.add(actor());}
        String status=f.getOrDefault("status","");if(status.equals("overdue")){filters.add("i.status='issued' AND coalesce(i.snapshot::jsonb->>'usage','')='borrow' AND i.snapshot::jsonb->>'expectedReturnDate' < ? AND i.qty_m>coalesce((SELECT sum(a.qty_m) FROM lab_stock_adjustment a WHERE a.issue_id=i.id AND a.kind='return'),0)+coalesce((SELECT sum(CASE WHEN e.kind IN ('damage','loss') THEN e.qty_m WHEN e.kind IN ('repair','found') THEN -e.qty_m ELSE 0 END) FROM lab_borrow_event e WHERE e.issue_id=i.id),0)");args.add(java.time.LocalDate.now(java.time.ZoneId.of("Asia/Shanghai")).toString());}
        else if(!status.isEmpty()){if(!Set.of("pending","pending_review","issued","rejected","cancelled").contains(status))throw bad("状态无效");filters.add("i.status=?");args.add(status);}
        String q=f.getOrDefault("q","").strip();if(q.length()>200)throw bad("关键词过长");if(!q.isEmpty()){filters.add("strpos(lower(concat_ws(' ',c.code,c.name,c.specification,i.purpose,s.batch,u.nick_name,(SELECT guest.borrower_name FROM lab_guest_borrow guest WHERE guest.issue_id=i.id))),lower(?))>0");args.add(q);}
        String where=filters.isEmpty()?"":" WHERE "+String.join(" AND ",filters);long total=db.queryForObject("SELECT count(*) FROM ("+SELECT+where+") x",Long.class,args.toArray());args.add(size);args.add((page-1L)*size);var items=db.queryForList(SELECT+where+" ORDER BY i.id DESC LIMIT ? OFFSET ?",args.toArray());return Map.of("items",items.stream().map(this::view).toList(),"total",total,"page",page,"pageSize",size);
    }
    @Transactional public Object create(ObjectNode b){p.allow("materials:basic");Object saved=p.mutations.once(text(b,"requestIdempotencyKey",36,false),"issue/create",b.toString(),()->{
        long material=integer(b.get("catalogId"),"物资"),region=integer(b.get("regionId"),"区域"),qty=scaled(b.get("quantity"),3,false);String warehouse=text(b,"warehouse",50,false),batch=text(b,"batch",60,true),purpose=text(b,"purpose",1000,false);var expiry=MaterialPosting.date(b.get("expiryDate"),true);
        var rows=db.queryForList("SELECT s.id,s.qty_m,c.name,c.code,c.specification,c.unit,c.tracking_mode,g.name AS region_name,s.location FROM lab_stock s JOIN lab_material c ON c.id=s.material_id JOIN lab_material_region g ON g.id=s.region_id WHERE s.material_id=? AND s.region_id=? AND s.warehouse=? AND s.batch=? AND s.expiry_date IS NOT DISTINCT FROM ?::date ORDER BY s.id",material,region,warehouse,batch,expiry);
        if(rows.isEmpty())throw conflict("库存批次不存在");
        Map<String,Object> r;
        if(b.hasNonNull("stockId")){long stock=integer(b.get("stockId"),"库存明细");r=rows.stream().filter(x->number(x.get("id"))==stock).findFirst().orElseThrow(()->conflict("所选库存明细与物资、仓库或批次不一致"));}
        else {if(rows.size()!=1)throw conflict("该批次涉及多个厂家，请重新选择具体库存明细");r=rows.getFirst();}
        if(qty>number(r.get("qty_m")))throw conflict("当前厂家库存不足；申请不预占库存");if(r.get("tracking_mode").equals("unit")&&(qty%1000!=0||qty>1000000))throw bad("逐件数量须为整数且不超过1000件");
        if(b.has("borrow")&&!b.get("borrow").isBoolean())throw bad("借用标记无效");boolean borrow=b.path("borrow").asBoolean(false);
        var paper=new LinkedHashMap<String,Object>(Map.of("code",r.get("code"),"name",r.get("name"),"spec",r.get("specification"),"unit",r.get("unit"),"regionName",r.get("region_name"),"location",r.get("location"),"stockSelection","exact-v1"));
        if(borrow){var due=MaterialPosting.date(b.get("expectedReturnDate"),false);var today=java.time.LocalDate.now(java.time.ZoneId.of("Asia/Shanghai"));if(due.isBefore(today))throw bad("预计归还日期不能早于今天");paper.put("usage","borrow");paper.put("expectedReturnDate",due.toString());}
        String snapshot=JSON.toJSONString(paper);
        long id=db.queryForObject("INSERT INTO lab_issue(stock_id,qty_m,purpose,created_by,snapshot) VALUES(?,?,?,?,?) RETURNING id",Long.class,r.get("id"),qty,purpose,actor(),snapshot);return detail(id);});
        if(!(saved instanceof Map<?,?> result)||!(result.get("issue") instanceof Map<?,?> issue)||!(issue.get("id") instanceof Number))throw conflict("已保存的领用结果无效，请查询记录");
        return detail(number(issue.get("id")));}
    private static List<String> codes(ObjectNode b,long qty,boolean unit){var n=b.get("unitCodes");if(!unit){if(n!=null&&(!n.isArray()||!n.isEmpty()))throw bad("数量型物资不能指定单件码");return List.of();}
        if(n==null||!n.isArray()||n.size()!=qty/1000||n.size()<1||n.size()>1000)throw bad("单件码数量须等于申请量");var codes=new TreeSet<String>();for(var x:n)if(!x.isString()||x.stringValue().isBlank()||!codes.add(x.stringValue().strip()))throw bad("单件码无效或重复");return new ArrayList<>(codes);}
    private boolean exactStock(Map<String,Object> issue){Object raw=issue.get("snapshot");return raw!=null&&"exact-v1".equals(JSON.parseObject((String)raw).getString("stockSelection"));}
    private List<Map<String,Object>> units(Map<String,Object> issue,List<String> codes,boolean lock){var units=new ArrayList<Map<String,Object>>();for(String code:codes){var unit=p.one("SELECT u.id,u.stock_id,u.state FROM lab_stock_unit u JOIN lab_stock s ON s.id=u.stock_id WHERE u.code=? AND s.material_id=? AND s.region_id=? AND s.warehouse=? AND s.batch=? AND s.expiry_date IS NOT DISTINCT FROM ?::date" ,code,issue.get("material_id"),issue.get("region_id"),issue.get("warehouse"),issue.get("batch"),issue.get("expiry_date"));if(lock)unit=p.one("SELECT id,stock_id,state FROM lab_stock_unit WHERE id=? FOR UPDATE",unit.get("id"));if(exactStock(issue)&&number(unit.get("stock_id"))!=number(issue.get("stock_id")))throw conflict("所选单件不属于指定厂家库存明细");if(!"in_stock".equals(unit.get("state")))throw conflict("单件不在库");units.add(unit);}return units;}
    /** A responsible material manager approves and physically dispatches a pending request in one transaction. */
    @Transactional public Object dispatch(long id,ObjectNode b){
        p.allow("materials:issue");require(p.perms.hasRole("MATERIAL"));
        p.mutations.once(text(b,"requestIdempotencyKey",36,false),"issue/dispatch/"+id,b.toString(),()->{
            db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");p.one("SELECT id FROM lab_issue WHERE id=? FOR UPDATE",id);var i=record(id);
            if(integer(b.get("version"),"申请版本")!=number(i.get("version")))throw conflict("领用版本已变化");
            if(!"pending".equals(i.get("status")))throw conflict("该申请不在待发放状态");
            var recipient=db.queryForList("SELECT user_id,nick_name FROM sys_user WHERE user_id=? AND status='0' AND del_flag='0' FOR SHARE",number(i.get("created_by")));
            if(recipient.size()!=1)throw conflict("申请人账号已停用或不存在，请核实后处理");
            var values=codes(b,number(i.get("qty_m")),i.get("tracking_mode").equals("unit"));units(i,values,false);i.put("unit_codes",JSON.toJSONString(values));post(id,i,b.hasNonNull("openedBottleId")?integer(b.get("openedBottleId"),"开封瓶号"):null);
            String name=com.ruoyi.common.utils.SecurityUtils.getLoginUser().getUser().getNickName();
            db.update("UPDATE lab_issue SET status='issued',version=version+1,operator_id=?,operator_name=?,recipient_id=?,recipient_name=?,unit_codes=?,reviewer_id=?,reviewer_name=?,reviewed_at=now(),processed_by=?,processed_at=now(),reason='' WHERE id=?",actor(),name,recipient.getFirst().get("user_id"),recipient.getFirst().get("nick_name"),JSON.toJSONString(values),actor(),name,actor(),id);
            return detail(id);
        });
        return detail(id);
    }
    /** Return a specifically tracked loan via the same immutable stock-adjustment ledger as ordinary returns. */
    @Transactional public Object returnBorrow(long id,ObjectNode b){
        p.allow("materials:issue");p.allow("materials:stock:adjust");p.allow("materials:amount:read");require(p.perms.hasRole("MATERIAL"));
        String key=text(b,"requestIdempotencyKey",36,false);
        p.mutations.once(key,"issue/return-borrow/"+id,b.toString(),()->{
            db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");p.one("SELECT id FROM lab_issue WHERE id=? FOR UPDATE",id);var i=record(id);
            if(integer(b.get("version"),"借用版本")!=number(i.get("version")))throw conflict("借用版本已变化");
            if(!"issued".equals(i.get("status"))||!exactStock(i)||!"borrow".equals(JSON.parseObject((String)i.get("snapshot")).getString("usage")))throw conflict("该记录不是可归还的借用单");
            long returnStock=number(i.get("stock_id"));p.one("SELECT id FROM lab_stock WHERE id=? FOR UPDATE",returnStock);p.validateTrackedCost(returnStock);
            var movements=db.queryForList("SELECT qty_m,movement_id FROM lab_issue_item WHERE issue_id=? AND stock_id=?",id,i.get("stock_id"));if(movements.size()!=1)throw conflict("借用流水不完整，请先核对");
            var prior=p.one("SELECT coalesce(sum(qty_m),0) AS q FROM lab_stock_adjustment WHERE issue_id=? AND stock_id=? AND kind='return'",id,i.get("stock_id"));
            long issuedMoney=-p.effectiveMovementAmount(number(movements.getFirst().get("movement_id")));
            long remaining=number(movements.getFirst().get("qty_m"))-number(prior.get("q")), money=issuedMoney-p.returnedAmount(id,number(i.get("stock_id")));
            var measure=MaterialRemainder.read(b);long qty=MaterialRemainder.quantity(b,measure);if(qty>remaining||money<0)throw conflict("归还数量超过尚未归还数量");incidents.checkReturn(id,qty,b);
            long cents=qty==remaining?money:BigDecimal.valueOf(money).multiply(BigDecimal.valueOf(qty)).divide(BigDecimal.valueOf(remaining),0,RoundingMode.HALF_UP).longValueExact();
            var input=RecordService.JSON.createObjectNode();input.put("adjustKind","return");input.put("direction","increase");input.put("reason","借用归还");input.put("date",db.queryForObject("SELECT CURRENT_DATE::text",String.class));
            input.put("catalogId",number(i.get("material_id")));input.put("regionId",number(i.get("region_id")));input.put("warehouse",(String)i.get("warehouse"));input.put("batch",(String)i.get("batch"));input.put("expiryDate",Objects.toString(i.get("expiry_date"),""));input.put("manufacturer",(String)i.get("manufacturer"));
            input.put("stockId",number(i.get("stock_id")));input.put("issueId",id);input.put("quantity",BigDecimal.valueOf(qty,3).toPlainString());input.put("amount",BigDecimal.valueOf(cents,2).toPlainString());if(cents==0)input.put("zeroAmountReason","归还时已知金额为零或待补");input.put("note",text(b,"note",2000,true));for(String field:List.of("bottleOpenedOn","measureUnit","packageCapacity","measuredRemainder"))if(b.has(field))input.set(field,b.get(field));
            if(b.has("unitCodes"))input.set("unitCodes",b.get("unitCodes"));input.put("requestIdempotencyKey",UUID.nameUUIDFromBytes(("borrow-return:"+actor()+":"+id+":"+key).getBytes(java.nio.charset.StandardCharsets.UTF_8)).toString());
            var posted=(Map<?,?>)adjustments.adjustBorrow(input);db.update("UPDATE lab_issue SET version=version+1 WHERE id=?",id);incidents.recordReturn(id,returnStock,number(posted.get("id")),qty,b);return detail(id);
        });
        return detail(id);
    }
    @Transactional public Object action(long id,String action,ObjectNode b){
        if(action.equals("issue")||action.equals("reject")){p.allow("materials:issue");require(p.perms.hasRole("MATERIAL"));}else if(action.equals("approve")||action.equals("review-reject")){p.allow("materials:issue:review");require(p.perms.hasRole("MATERIAL"));}else if(!action.equals("cancel"))throw bad("无效操作");
        p.mutations.once(text(b,"requestIdempotencyKey",36,false),"issue/"+id+"/"+action,b.toString(),()->{
            db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");p.one("SELECT id FROM lab_issue WHERE id=? FOR UPDATE",id);var i=record(id);if(integer(b.get("version"),"申请版本")!=number(i.get("version")))throw conflict("领用版本已变化");String status=(String)i.get("status");
            if(action.equals("cancel")){require(number(i.get("created_by"))==actor());if(!Set.of("pending","pending_review").contains(status))throw conflict("该领用不可取消");db.update("UPDATE lab_issue SET status='cancelled',version=version+1,reason=?,processed_by=?,processed_at=now() WHERE id=?",text(b,"reason",1000,false),actor(),id);}
            else if(action.equals("reject")){if(!status.equals("pending"))throw conflict("申请状态已变化");db.update("UPDATE lab_issue SET status='rejected',version=version+1,reason=?,processed_by=?,processed_at=now() WHERE id=?",text(b,"reason",1000,false),actor(),id);}
            else if(action.equals("issue")){if(!status.equals("pending"))throw conflict("申请状态已变化");var operator=p.person("issue","operator",actor());var recipient=p.person("issue","recipient",integer(b.get("recipientId"),"实领人"));var values=codes(b,number(i.get("qty_m")),i.get("tracking_mode").equals("unit"));units(i,values,false);
                db.update("UPDATE lab_issue SET status='pending_review',version=version+1,operator_id=?,operator_name=?,operator_post=?,recipient_id=?,recipient_name=?,recipient_post=?,unit_codes=? WHERE id=?",actor(),operator.get("name"),operator.get("post"),recipient.get("id"),recipient.get("name"),recipient.get("post"),JSON.toJSONString(values),id);}
            else {if(!status.equals("pending_review"))throw conflict("该发放不在待复核状态");var reviewer=p.person("issue","reviewer",actor());require(!Objects.equals(i.get("operator_id"),actor())&&!Objects.equals(i.get("recipient_id"),actor()));boolean approved=action.equals("approve");String reason=text(b,"reason",1000,approved);
                if(approved){for(String duty:List.of("operator","recipient")){var person=p.person("issue",duty,number(i.get(duty+"_id")));if(!Objects.equals(person.get("post"),i.get(duty+"_post")))throw conflict("岗位已变化，请驳回重报");}post(id,i,null);}
                db.update("UPDATE lab_issue SET status=?,version=version+1,reviewer_id=?,reviewer_name=?,reviewer_post=?,reviewed_at=now(),processed_by=?,processed_at=now(),reason=? WHERE id=?",approved?"issued":"rejected",actor(),reviewer.get("name"),reviewer.get("post"),actor(),reason,id);}
            return detail(id);
        });
        return detail(id);
    }
    private void post(long id,Map<String,Object> issue,Long openedBottle){
        if(openedBottle!=null&&(!exactStock(issue)||!"quantity".equals(issue.get("tracking_mode"))||!MaterialRemainder.PACKAGE_UNITS.contains(issue.get("unit"))))throw bad("该领用单不能选择开封瓶");
        var stocks=db.queryForList("SELECT * FROM lab_stock WHERE material_id=? AND region_id=? AND warehouse=? AND batch=? AND expiry_date IS NOT DISTINCT FROM ?::date ORDER BY id FOR UPDATE",issue.get("material_id"),issue.get("region_id"),issue.get("warehouse"),issue.get("batch"),issue.get("expiry_date"));
        if(exactStock(issue))stocks.removeIf(stock->number(stock.get("id"))!=number(issue.get("stock_id")));
        else if(!issue.get("tracking_mode").equals("unit")&&stocks.size()>1)throw conflict("旧领用单涉及多个厂家，无法确认实际批次，请取消后重新申请");
        var byStock=new LinkedHashMap<Long,List<Map<String,Object>>>();if(issue.get("tracking_mode").equals("unit")){var list=JSON.parseArray((String)issue.get("unit_codes"),String.class);for(var u:units(issue,list,true))byStock.computeIfAbsent(number(u.get("stock_id")),x->new ArrayList<>()).add(u);}
        long remaining=number(issue.get("qty_m"));for(var stock:stocks){long stockId=number(stock.get("id")),balance=number(stock.get("qty_m")),amount=number(stock.get("amount_cents"));long qty=byStock.isEmpty()?Math.min(remaining,balance):byStock.getOrDefault(stockId,List.of()).size()*1000L;if(qty==0)continue;if(qty>balance)throw conflict("库存不足，不能部分发放");p.validateTrackedCost(stockId);
            if(openedBottle!=null&&qty!=number(issue.get("qty_m")))throw conflict("开封瓶不得部分发放");
            long cents=qty==balance?amount:BigDecimal.valueOf(amount).multiply(BigDecimal.valueOf(qty)).divide(BigDecimal.valueOf(balance),0,RoundingMode.HALF_UP).longValueExact();long movement=p.move(stockId,-qty,-cents,"issue:"+id+":"+stockId,openedBottle);p.allocate(stockId,movement,qty);
            db.update("INSERT INTO lab_issue_item(issue_id,stock_id,qty_m,amount_cents,movement_id) VALUES(?,?,?,?,?)",id,stockId,qty,cents,movement);
            for(var u:byStock.getOrDefault(stockId,List.of())){db.update("UPDATE lab_stock_unit SET state='issued',exit_movement_id=?,version=version+1 WHERE id=?",movement,u.get("id"));db.update("INSERT INTO lab_stock_unit_event(unit_id,movement_id,state) VALUES(?,?,'issued') ON CONFLICT DO NOTHING",u.get("id"),movement);}remaining-=qty;if(remaining==0)break;}
        if(remaining!=0)throw conflict("库存不足，不能部分发放");
    }
}
