package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import com.ruoyi.framework.web.service.PermissionService;
import java.util.List;
import java.util.Map;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Isolation;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.node.ObjectNode;

/** Material administrators confirm or correct the actual receipt amount. */
@Service
public class MaterialPriceService {
    private final JdbcTemplate db;private final PermissionService perms;
    public MaterialPriceService(JdbcTemplate db,PermissionService perms){this.db=db;this.perms=perms;}
    private void allow(boolean lock){
        require(perms.hasPermi("materials:receive")&&perms.hasPermi("materials:amount:read"));
        long actor=actor();var active=db.queryForList("SELECT user_id FROM sys_user WHERE user_id=? AND status='0' AND del_flag='0'"+(lock?" FOR SHARE":""),Long.class,actor);require(active.size()==1);
        if(SecurityUtils.isAdmin())return;
        var roles=db.queryForList("SELECT r.role_id,r.role_key FROM sys_user_role ur JOIN sys_role r ON r.role_id=ur.role_id WHERE ur.user_id=? AND r.status='0' AND r.del_flag='0'"+(lock?" FOR SHARE":""),actor);
        require(roles.stream().anyMatch(r->java.util.Set.of("material","admin").contains(String.valueOf(r.get("role_key")).toLowerCase(java.util.Locale.ROOT))));
        var actual=new java.util.HashSet<String>();for(String value:db.queryForList("SELECT DISTINCT m.perms FROM sys_user_role ur JOIN sys_role r ON r.role_id=ur.role_id JOIN sys_role_menu rm ON rm.role_id=r.role_id JOIN sys_menu m ON m.menu_id=rm.menu_id WHERE ur.user_id=? AND r.status='0' AND r.del_flag='0' AND m.status='0' AND m.perms IS NOT NULL",String.class,actor))for(String item:value.split(","))actual.add(item.trim());
        require(actual.contains("*:*:*")||(actual.contains("materials:receive")&&actual.contains("materials:amount:read")));
    }
    private static final String FROM="""
        FROM lab_receipt_price p LEFT JOIN lab_receipt e ON e.id=p.receipt_id AND e.stock_id=p.stock_id
        LEFT JOIN lab_request_line l ON l.id=e.line_id LEFT JOIN lab_request r ON r.id=l.request_id
        LEFT JOIN lab_opening_item oi ON oi.id=p.opening_ref LEFT JOIN lab_opening o ON o.id=oi.opening_id
        JOIN lab_stock s ON s.id=p.stock_id JOIN lab_material m ON m.id=s.material_id
        LEFT JOIN lab_material_region g ON g.id=s.region_id
        """;
    private static final String SELECT="""
        SELECT e.id AS "receiptId",oi.id AS "openingItemId",o.id AS "openingId",coalesce(o.kind,'receipt') AS "sourceKind",p.stock_id AS "stockId",p.state,p.amount_cents AS "amountCents",p.version AS "priceVersion",
          p.updated_at::text AS "updatedAt",s.version AS "stockVersion","""+MaterialPendingImpact.stock("s.id")+"""
 AS "stockAmountPending",coalesce(e.qty_m,oi.qty_m) AS "qtyM",coalesce(e.created_at,o.posted_at)::text AS "receivedAt",
          r.id AS "requestId",coalesce(r.no,o.no) AS "requestNo",coalesce(r.title,o.title) AS "requestTitle",m.name,m.specification AS spec,m.unit,
          coalesce(g.name,'') AS "regionName",s.warehouse,s.batch,coalesce(s.expiry_date::text,'') AS "expiryDate",s.manufacturer
        """;
    private Map<String,Object> one(long receipt){
        var rows=db.queryForList(SELECT+FROM+" WHERE p.receipt_id=?",receipt);if(rows.size()!=1)throw new ServiceException("没有可补价的入库记录",404);return rows.getFirst();
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> get(long receipt){allow(false);if(receipt==0||receipt< -9007199254740991L||receipt>9007199254740991L)throw bad("入库来源编号无效");return one(receipt);}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> list(int page,int size,String state){
        allow(false);if(page<1||page>1000000||size<1||size>100||!List.of("pending","confirmed","all").contains(state))throw bad("补价筛选或分页无效");
        String where="all".equals(state)?"":" WHERE p.state=?";Object[] args="all".equals(state)?new Object[]{}:new Object[]{state};
        long total=db.queryForObject("SELECT count(*) "+FROM+where,Long.class,args);
        var params=new java.util.ArrayList<Object>(java.util.Arrays.asList(args));params.add(size);params.add((page-1L)*size);
        return Map.of("items",db.queryForList(SELECT+FROM+where+" ORDER BY p.updated_at DESC,p.receipt_id DESC LIMIT ? OFFSET ?",params.toArray()),"total",total,"page",page,"pageSize",size);
    }
    private static final String INBOUND="""
        WITH sources AS (
          SELECT e.id AS source_id,e.stock_id,e.qty_m,e.amount_cents,coalesce(e.event_date,e.created_at::date) AS business_date,
            'receipt' AS kind,r.id AS document_id,r.no AS document_no
          FROM lab_receipt e JOIN lab_request_line l ON l.id=e.line_id JOIN lab_request r ON r.id=l.request_id
          WHERE e.type='acceptance' AND NOT EXISTS(SELECT 1 FROM lab_receipt undo WHERE undo.original_id=e.id)
          UNION ALL
          SELECT -i.id,m.stock_id,i.qty_m,i.amount_cents,o.event_date,o.kind,o.id,o.no
          FROM lab_opening_item i JOIN lab_opening o ON o.id=i.opening_id JOIN lab_movement m ON m.id=i.movement_id
          WHERE o.status='posted'
        ), priced AS (
          SELECT src.*,s.material_id,s.warehouse,s.batch,coalesce(p.state,'confirmed') AS state,p.version AS price_version,
            CASE WHEN p.state='pending' THEN NULL ELSE coalesce(p.amount_cents,src.amount_cents) END AS effective_cents
          FROM sources src JOIN lab_stock s ON s.id=src.stock_id
          LEFT JOIN lab_receipt_price p ON p.receipt_id=src.source_id AND p.stock_id=src.stock_id
        )
        """;
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> inbound(int page,int size,String state,Long stockId){
        allow(false);
        if(page<1||page>1000000||size<1||size>100||!List.of("pending","confirmed","all").contains(state))throw bad("入库明细筛选或分页无效");
        var conditions=new java.util.ArrayList<String>();
        var args=new java.util.ArrayList<Object>();
        if(!"all".equals(state)){conditions.add("state=?");args.add(state);}
        if(stockId!=null){if(stockId<1)throw bad("库存编号无效");conditions.add("stock_id=?");args.add(stockId);}
        String filter=conditions.isEmpty()?"":" WHERE "+String.join(" AND ",conditions);
        long total=db.queryForObject(INBOUND+"SELECT count(*) FROM priced"+filter,Long.class,args.toArray());
        args.add(size);args.add((page-1L)*size);
        var rows=db.queryForList(INBOUND+", visible AS (SELECT * FROM priced"+filter+" ORDER BY (state='pending') DESC,business_date DESC,source_id DESC LIMIT ? OFFSET ?)"+"""
            SELECT CASE WHEN v.source_id>0 THEN v.source_id END AS "receiptId",CASE WHEN v.source_id<0 THEN -v.source_id END AS "openingItemId",
              CASE WHEN v.kind='receipt' THEN v.document_id END AS "requestId",CASE WHEN v.kind<>'receipt' THEN v.document_id END AS "openingId",
              v.kind AS "sourceKind",v.document_no AS "requestNo",v.business_date::text AS date,v.state,v.effective_cents AS "amountCents",
              v.price_version AS "priceVersion",v.qty_m AS "qtyM",v.warehouse,v.batch,m.name,m.specification AS spec,m.unit,
              averages.unit_price AS "referenceUnitPrice"
            FROM visible v JOIN lab_material m ON m.id=v.material_id
            LEFT JOIN (
              SELECT material_id,round(10 * sum(effective_cents) / nullif(sum(qty_m),0),4) AS unit_price
              FROM priced WHERE effective_cents IS NOT NULL AND material_id IN (SELECT material_id FROM visible) GROUP BY material_id
            ) averages ON averages.material_id=v.material_id
            ORDER BY (v.state='pending') DESC,v.business_date DESC,v.source_id DESC
            """,args.toArray());
        for(var row:rows)if(row.get("amountCents")!=null)row.put("amountCents",MaterialPosting.safeAmount(row.get("amountCents"),false));
        return Map.of("items",rows,"total",total,"page",page,"pageSize",size);
    }
    private static Map<Long,Long> overrides(ObjectNode body){
        var result=new java.util.TreeMap<Long,Long>();var rows=body.get("returnOverrides");
        if(rows==null||rows.isNull())return result;
        if(!rows.isArray()||rows.size()>1000)throw bad("退库纠偏明细无效");
        for(var row:rows){if(!row.isObject())throw bad("退库纠偏明细无效");long id=integer(row.get("adjustmentId"),"退库编号"),amount=scaled(row.get("amount"),2,true);if(id>9007199254740991L||result.put(id,amount)!=null)throw bad("退库编号无效或重复");}
        return result;
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> returns(long receipt){
        allow(false);if(receipt==0||receipt< -9007199254740991L||receipt>9007199254740991L)throw bad("入库来源编号无效");var price=one(receipt);long stock=number(price.get("stockId"));
        MaterialCostHistory.Inspected history;try{history=new MaterialCostHistory(db).inspect(stock);}catch(IllegalArgumentException e){throw conflict(e.getMessage());}
        var rows=db.queryForList("SELECT id AS \"adjustmentId\",movement_id AS \"movementId\",issue_id AS \"issueId\",qty_m AS \"qtyM\",event_date::text AS date,reason FROM lab_stock_adjustment WHERE stock_id=? AND kind='return' AND return_cost_mode='fixed' ORDER BY id LIMIT 1001",stock);
        if(rows.size()>1000)throw conflict("固定退库记录过多，请联系管理员核对");
        var items=new java.util.ArrayList<Map<String,Object>>();for(var row:rows){long id=number(row.get("adjustmentId")),movement=number(row.get("movementId"));if(!java.util.Objects.equals(history.fixedAdjustmentMovements().get(id),movement)||!history.replay().returns().containsKey(movement))throw conflict("固定退库来源无法核对");var item=new java.util.LinkedHashMap<>(row);item.put("amountCents",history.replay().returns().get(movement).cents());items.add(item);}
        return Map.of("items",items,"stockVersion",price.get("stockVersion"),"priceVersion",price.get("priceVersion"));
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> preview(long receipt,ObjectNode body){
        allow(false);if(receipt==0||receipt< -9007199254740991L||receipt>9007199254740991L)throw bad("入库来源编号无效");var price=one(receipt);
        long stock=integer(body.get("stockId"),"库存"),stockVersion=integer(body.get("stockVersion"),"库存版本"),priceVersion=integer(body.get("priceVersion"),"价格版本"),amount=scaled(body.get("amount"),2,true);
        if(stock!=number(price.get("stockId"))||stockVersion!=number(price.get("stockVersion"))||priceVersion!=number(price.get("priceVersion")))throw conflict("库存或价格已变化，请重新读取后核对");
        MaterialCostHistory.Preview result;try{result=new MaterialCostHistory(db).preview(stock,receipt,amount,overrides(body));}catch(IllegalArgumentException e){throw bad(e.getMessage());}
        if(java.util.Objects.equals(result.currentCents(),amount)&&result.returnOverrides().isEmpty())throw conflict("金额未变化，无需重复补价");
        return Map.of("stockChangeCents",result.change().stockCents(),"issueChanges",result.change().grossIssues().size(),"returnChanges",result.change().returns().size(),"reversalChanges",result.change().reversals().size(),"complete",result.complete(),"returnOverrides",result.returnOverrides());
    }
    @Transactional public Map<String,Object> confirm(long receipt,ObjectNode body){
        allow(true);if(receipt==0||receipt< -9007199254740991L||receipt>9007199254740991L)throw bad("入库来源编号无效");
        long stock=integer(body.get("stockId"),"库存"),stockVersion=integer(body.get("stockVersion"),"库存版本"),priceVersion=integer(body.get("priceVersion"),"价格版本");
        long cents=scaled(body.get("amount"),2,true);String reason=text(body,"reason",1000,false),key=text(body,"requestIdempotencyKey",36,false);
        // Recheck authorization above even when the idempotency layer returns a prior result.
        new MaterialPriceTransaction(db).confirm(key,new MaterialPriceTransaction.Input(stock,receipt,stockVersion,priceVersion,cents,reason,overrides(body)));
        // Never return the old idempotency snapshot: prices and permissions may have changed since it was saved.
        return one(receipt);
    }
}
