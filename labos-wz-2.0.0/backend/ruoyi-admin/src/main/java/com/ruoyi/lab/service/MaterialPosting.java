package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.framework.web.service.PermissionService;
import java.time.LocalDate;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import tools.jackson.databind.JsonNode;

/** Shared posting primitives. A caller must hold a transaction for all mutations and row locks. */
@Service
public class MaterialPosting {
    static final String RETURN_SOURCES="""
        SELECT x.issue_id,x.stock_id,x.qty_m,x.movement_id,true AS exact_line
        FROM lab_issue_item x JOIN lab_movement m ON m.id=x.movement_id AND m.stock_id=x.stock_id
            AND m.qty_m=-x.qty_m AND m.amount_cents=-x.amount_cents AND m.source IN ('issue:'||x.issue_id||':'||x.stock_id,'issue:'||x.issue_id)
        WHERE NOT EXISTS (SELECT 1 FROM lab_movement d WHERE d.stock_id=x.stock_id AND d.id<>m.id
            AND d.source IN ('issue:'||x.issue_id||':'||x.stock_id,'issue:'||x.issue_id))
        UNION ALL
        SELECT i.id,i.stock_id,i.qty_m,m.id,false
        FROM lab_issue i JOIN lab_movement m ON m.stock_id=i.stock_id AND m.source='issue:'||i.id AND m.qty_m=-i.qty_m AND m.amount_cents<=0
        WHERE NOT EXISTS (SELECT 1 FROM lab_issue_item x WHERE x.issue_id=i.id)
          AND NOT EXISTS (SELECT 1 FROM lab_movement d WHERE d.stock_id=i.stock_id AND d.source=m.source AND d.id<>m.id)
        """;
    static final String RETURNED_QTY="""
        coalesce((SELECT sum(a.qty_m) FROM lab_stock_adjustment a WHERE a.issue_id=x.issue_id AND a.stock_id=x.stock_id AND a.kind='return'),0)
        """;
    final JdbcTemplate db; final PermissionService perms; final MaterialService mutations;
    public MaterialPosting(JdbcTemplate db,PermissionService perms,MaterialService mutations){this.db=db;this.perms=perms;this.mutations=mutations;}
    Map<String,Object> one(String query,Object... args){var rows=db.queryForList(query,args);if(rows.isEmpty())throw new ServiceException("记录不存在",404);return rows.getFirst();}
    void allow(String key){require(perms.hasPermi(key));}
    boolean canAdjustStock(){return perms.hasRole("MATERIAL")&&perms.hasPermi("materials:stock:adjust")&&perms.hasPermi("materials:amount:read");}
    void allowStockAdjustment(){allow("materials:stock:adjust");allow("materials:amount:read");require(perms.hasRole("MATERIAL"));}
    private static final String PERSON="""
        SELECT u.user_id AS id,u.nick_name AS name,p.post_id AS post,p.post_name AS "postName" FROM sys_user u JOIN sys_user_post up ON up.user_id=u.user_id
        JOIN sys_post p ON p.post_id=up.post_id JOIN sys_config c ON c.config_value=p.post_code
        WHERE u.status='0' AND u.del_flag='0' AND p.status='0' AND c.config_key=?
        """;
    Map<String,Object> person(String domain,String duty,long id){var rows=db.queryForList(PERSON+" AND u.user_id=? FOR SHARE","lab.material."+domain+".post."+duty,id);
        if(rows.size()!=1)throw new ServiceException("人员不在已配置的启用岗位："+duty,403);return rows.getFirst();}
    List<Map<String,Object>> recipients(String domain){return db.queryForList(PERSON+" ORDER BY u.nick_name,u.user_id","lab.material."+domain+".post.recipient");}
    static LocalDate date(JsonNode n,boolean optional){String v=n==null?"":n.asString("");if(v.isEmpty()&&optional)return null;
        try{if(!v.matches("\\d{4}-\\d{2}-\\d{2}"))throw new IllegalArgumentException();return LocalDate.parse(v);}catch(RuntimeException e){throw bad("日期须为有效的 YYYY-MM-DD");}}
    /** Caller must already hold the stock row lock. Only tracked cost histories need replay. */
    void validateTrackedCost(long stockId){
        boolean tracked=Boolean.TRUE.equals(db.queryForObject("SELECT EXISTS(SELECT 1 FROM lab_receipt_price WHERE stock_id=?)",Boolean.class,stockId));
        if(tracked)try{new MaterialCostHistory(db).inspect(stockId);}catch(IllegalArgumentException e){throw conflict("库存金额流水不一致："+e.getMessage());}
    }
    /** Effective signed ledger amount; correction entries never alter the original movement. */
    long effectiveMovementAmount(long movementId){
        var value=db.queryForObject("SELECT m.amount_cents+coalesce((SELECT sum(c.delta_cents) FROM lab_cost_correction c WHERE c.movement_id=m.id),0) FROM lab_movement m WHERE m.id=?",java.math.BigDecimal.class,movementId);
        return safeAmount(value,true);
    }
    static long safeAmount(Object value,boolean signed){
        try{long result=new java.math.BigDecimal(value.toString()).longValueExact();if(result>9007199254740991L||result<(signed?-9007199254740991L:0L))throw new ArithmeticException();return result;}
        catch(RuntimeException e){throw conflict("有效金额超范围或流水不一致，请先核对");}
    }
    long returnedAmount(long issueId,long stockId){
        var amount=db.queryForObject("SELECT coalesce(sum(a.amount_cents+coalesce((SELECT sum(c.delta_cents) FROM lab_cost_correction c WHERE c.movement_id=a.movement_id),0)),0) FROM lab_stock_adjustment a WHERE a.issue_id=? AND a.stock_id=? AND a.kind='return'",java.math.BigDecimal.class,issueId,stockId);
        return safeAmount(amount,false);
    }
    long stock(long material,long region,String warehouse,String batch,LocalDate expiry,String manufacturer){return db.queryForObject("SELECT lab_stock_row(?,?,?,?,?::date,?)",Long.class,material,region,warehouse,batch,expiry,manufacturer);}
    static final String OPEN_BOTTLES="SELECT id,stock_id AS \"stockId\",bottle_opened_on::text AS \"openedDate\",bottle_balance_m AS \"remainingQtyM\",remainder_unit AS \"measureUnit\",trim_scale(measured_remainder)::text AS \"measuredRemainder\" FROM lab_stock_adjustment WHERE bottle_balance_m>0";
    long move(long stock,long qty,long cents,String source){return move(stock,qty,cents,source,null);}
    long move(long stock,long qty,long cents,String source,Long openedBottle){if(qty==0)throw bad("流水数量不能为零");
        if(qty<0){
            var current=one("SELECT qty_m FROM lab_stock WHERE id=? FOR UPDATE",stock);
            long opened=db.queryForObject("SELECT coalesce(sum(bottle_balance_m),0) FROM lab_stock_adjustment WHERE stock_id=? AND bottle_balance_m>0",Long.class,stock);
            if(openedBottle!=null){
                var chosen=one(OPEN_BOTTLES+" AND stock_id=? AND id=?",stock,openedBottle);
                if(number(chosen.get("remainingQtyM"))!=-qty)throw conflict("发放数量必须等于该瓶剩余量");
                opened+=qty;
            }
            if(opened>0&&number(current.get("qty_m"))+qty<opened)throw conflict("本次扣减会占用已登记的开封余量；请从领用单选中对应开封瓶发放");
        }
        if(db.update("UPDATE lab_stock SET qty_m=qty_m+?,amount_cents=amount_cents+?,version=version+1 WHERE id=? AND qty_m+? BETWEEN 0 AND 9007199254740991 AND amount_cents+? BETWEEN 0 AND 9007199254740991",qty,cents,stock,qty,cents)!=1) throw conflict("库存数量或金额不足或超过上限");
        long movement=db.queryForObject("INSERT INTO lab_movement(stock_id,qty_m,amount_cents,source,actor_id,location_snapshot) SELECT id,?,?,?,?,location FROM lab_stock WHERE id=? RETURNING id",Long.class,qty,cents,source,actor(),stock);
        if(openedBottle!=null&&db.update("UPDATE lab_stock_adjustment SET bottle_balance_m=0,bottle_exit_movement_id=? WHERE id=? AND stock_id=? AND bottle_balance_m=?",movement,openedBottle,stock,-qty)!=1)throw conflict("开封瓶状态已变化，请刷新领用单");
        return movement;
    }
    /** Allocate an outgoing quantity in FIFO order while the stock row is locked.
     * Legacy outflows without attribution consume the oldest remaining sources conservatively.
     */
    void allocate(long stock,long outbound,long quantity) {
        long legacy=db.queryForObject("SELECT coalesce(sum(-m.qty_m),0) FROM lab_movement m WHERE m.stock_id=? AND m.id<? AND m.qty_m<0 AND NOT EXISTS(SELECT 1 FROM lab_movement_use u WHERE u.outbound_id=m.id)",java.math.BigDecimal.class,stock,outbound).longValueExact();
        var bottles=db.queryForList("SELECT movement_id,qty_m FROM lab_stock_adjustment WHERE stock_id=? AND bottle_exit_movement_id=?",stock,outbound);
        if(!bottles.isEmpty()){
            var bottle=bottles.getFirst();long inbound=number(bottle.get("movement_id"));
            if(number(bottle.get("qty_m"))!=quantity||inbound>=outbound||!db.queryForList("SELECT outbound_id FROM lab_movement_use WHERE inbound_id=?",inbound).isEmpty())throw conflict("开封瓶来源分摊不一致");
            db.update("INSERT INTO lab_movement_use(inbound_id,outbound_id,qty_m) VALUES(?,?,?)",inbound,outbound,quantity);return;
        }
        long need=quantity;
        for(var in:db.queryForList("SELECT m.id,m.qty_m,coalesce((SELECT sum(u.qty_m) FROM lab_movement_use u WHERE u.inbound_id=m.id),0) AS used FROM lab_movement m WHERE m.stock_id=? AND m.id<? AND m.qty_m>0 AND NOT EXISTS(SELECT 1 FROM lab_stock_adjustment b WHERE b.movement_id=m.id AND b.bottle_balance_m>0) ORDER BY m.id",stock,outbound)){
            long available=number(in.get("qty_m"))-((java.math.BigDecimal)in.get("used")).longValueExact();if(available<0)throw conflict("库存来源分摊数据无效");
            long skip=Math.min(legacy,available);legacy-=skip;available-=skip;long take=Math.min(need,available);
            if(take>0){db.update("INSERT INTO lab_movement_use(inbound_id,outbound_id,qty_m) VALUES(?,?,?)",in.get("id"),outbound,take);need-=take;}
        }
        if(legacy!=0||need!=0)throw conflict("库存历史来源不足，须先核对流水后再出库");
    }
}
