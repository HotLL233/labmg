package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import com.ruoyi.common.utils.SecurityUtils;
import java.math.BigInteger;
import java.util.LinkedHashMap;
import java.util.Map;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.transaction.support.TransactionSynchronizationManager;

/**
 * Internal transactional posting primitive used by MaterialPriceService.
 * Callers MUST check the material-manager role and amount permission before calling,
 * including on idempotent replays. All caller operations must be transactional.
 */
final class MaterialPriceTransaction {
    private static final long SAFE=9007199254740991L;
    private final JdbcTemplate db;private final MaterialService once;
    record Input(long stockId,long receiptId,long stockVersion,long priceVersion,long amountCents,String reason,Map<Long,Long> returnOverrides) {
        Input(long stockId,long receiptId,long stockVersion,long priceVersion,long amountCents,String reason){this(stockId,receiptId,stockVersion,priceVersion,amountCents,reason,Map.of());}
    }
    record LegacyInput(long stockId,long receiptId,long stockVersion,long priceVersion,long amountCents,String reason) {}
    MaterialPriceTransaction(JdbcTemplate db){this.db=db;this.once=new MaterialService(db);}
    Object confirm(String key,Input input){
        if(!TransactionSynchronizationManager.isActualTransactionActive())throw new IllegalStateException("补价必须在事务中执行");
        if(input==null||input.stockId()<1||input.stockId()>SAFE||input.receiptId()==0||input.receiptId()< -SAFE||input.receiptId()>SAFE||input.stockVersion()<1||input.stockVersion()>SAFE||input.priceVersion()<1||input.priceVersion()>Integer.MAX_VALUE||input.amountCents()<0||input.amountCents()>SAFE)throw bad("补价参数无效");
        String reason=input.reason()==null?"":input.reason().strip();
        if(reason.isEmpty()||reason.length()>1000||reason.codePoints().anyMatch(Character::isISOControl))throw bad("补价原因不能为空且不得超过1000字");
        if(input.returnOverrides()==null||input.returnOverrides().size()>1000)throw bad("固定退库纠偏参数无效");
        var overrides=new java.util.TreeMap<Long,Long>();for(var item:input.returnOverrides().entrySet()){
            Long id=item.getKey(),value=item.getValue();if(id==null||id<1||id>SAFE||value==null||value<0||value>SAFE)throw bad("固定退库纠偏参数无效");overrides.put(id,value);
        }
        Input canonical=new Input(input.stockId(),input.receiptId(),input.stockVersion(),input.priceVersion(),input.amountCents(),reason,java.util.Collections.unmodifiableMap(overrides));
        long actor=SecurityUtils.getUserId();
        // Recheck even for a cached idempotent response; a concurrent account disable waits for this transaction.
        var users=db.queryForList("SELECT coalesce(nullif(nick_name,''),user_name) AS actor_name FROM sys_user WHERE user_id=? AND status='0' AND del_flag='0' FOR SHARE",actor);
        require(users.size()==1);String actorName=(String)users.getFirst().get("actor_name");
        Object identity=overrides.isEmpty()?new LegacyInput(canonical.stockId(),canonical.receiptId(),canonical.stockVersion(),canonical.priceVersion(),canonical.amountCents(),canonical.reason()):canonical;
        return once.once(key,(input.receiptId()<0?"opening/price/"+(-input.receiptId()):"receipt/price/"+input.receiptId()),identity,()->post(canonical,actor,actorName));
    }
    private Object post(Input input,long actor,String actorName){
        db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");
        var stocks=db.queryForList("SELECT id,qty_m,amount_cents,version FROM lab_stock WHERE id=? FOR UPDATE",input.stockId());
        if(stocks.size()!=1)throw conflict("库存不存在");var stock=stocks.getFirst();
        if(number(stock.get("version"))!=input.stockVersion()||input.stockVersion()>=Integer.MAX_VALUE)throw conflict("库存版本已变化或已达上限，请重新读取");
        var prices=db.queryForList("SELECT receipt_id,stock_id,state,amount_cents,version FROM lab_receipt_price WHERE receipt_id=? AND stock_id=? FOR UPDATE",input.receiptId(),input.stockId());
        if(prices.size()!=1)throw conflict("待补入库记录不存在或库存身份不匹配");var price=prices.getFirst();
        long version=number(price.get("version"));if(version!=input.priceVersion()||version>=Integer.MAX_VALUE)throw conflict("价格版本已变化，请重新读取");
        MaterialCostHistory.Preview preview;try{preview=new MaterialCostHistory(db).preview(input.stockId(),input.receiptId(),input.amountCents(),input.returnOverrides());}
        catch(IllegalArgumentException e){throw conflict(e.getMessage());}
        Long previous=(Long)price.get("amount_cents");if(!java.util.Objects.equals(previous,preview.currentCents()))throw conflict("价格状态与流水不一致");
        if(previous!=null&&previous==input.amountCents()&&preview.returnOverrides().isEmpty())throw conflict("金额未变化，无需重复补价");
        var movements=new LinkedHashMap<Long,Long>();
        put(movements,preview.sourceMovementId(),input.amountCents()-(previous==null?0:previous));
        for(var e:preview.change().grossIssues().entrySet())put(movements,e.getKey(),-e.getValue());
        for(var e:preview.change().returns().entrySet())put(movements,e.getKey(),e.getValue().cents());
        for(var e:preview.change().reversals().entrySet())put(movements,e.getKey(),-e.getValue().cents());
        BigInteger sum=movements.values().stream().map(BigInteger::valueOf).reduce(BigInteger.ZERO,BigInteger::add);
        if(!sum.equals(BigInteger.valueOf(preview.change().stockCents())))throw conflict("补价差额与库存不守恒");
        long balance=number(stock.get("amount_cents")),quantity=number(stock.get("qty_m")),updated;
        try{updated=Math.addExact(balance,preview.change().stockCents());}catch(ArithmeticException e){throw conflict("补价后金额超范围");}
        if(updated<0||updated>SAFE||(quantity==0&&updated!=0))throw conflict("补价后库存金额不合理，请先核对流水");
        long event=db.queryForObject("INSERT INTO lab_cost_repricing(receipt_id,stock_id,version,previous_cents,amount_cents,reason,actor_id,through_movement_id) VALUES(?,?,?,?,?,?,?,?) RETURNING id",Long.class,input.receiptId(),input.stockId(),version+1,previous,input.amountCents(),input.reason(),actor,preview.throughMovementId());
        for(var e:movements.entrySet())db.update("INSERT INTO lab_cost_correction(repricing_id,stock_id,movement_id,delta_cents) VALUES(?,?,?,?)",event,input.stockId(),e.getKey(),e.getValue());
        for(var correction:preview.returnOverrides())db.update("INSERT INTO lab_cost_return_override(repricing_id,stock_id,adjustment_id,movement_id,previous_cents,corrected_cents) VALUES(?,?,?,?,?,?)",event,input.stockId(),correction.adjustmentId(),correction.movementId(),correction.previousCents(),correction.correctedCents());
        if(db.update("UPDATE lab_stock SET amount_cents=?,version=version+1 WHERE id=? AND version=?",updated,input.stockId(),input.stockVersion())!=1)throw conflict("库存版本已变化");
        if(db.update("UPDATE lab_receipt_price SET state='confirmed',amount_cents=?,version=version+1,actor_id=?,updated_at=now() WHERE receipt_id=? AND version=?",input.amountCents(),actor,input.receiptId(),version)!=1)throw conflict("价格版本已变化");
        try{new MaterialCostHistory(db).inspect(input.stockId());}catch(IllegalArgumentException e){throw conflict("补价后核验失败，事务已回滚："+e.getMessage());}
        db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) VALUES('REPRICE',?,?,?,?,?)",input.receiptId()<0?"material_opening_item":"material_receipt",Long.toString(Math.abs(input.receiptId())),actor,actorName,(input.receiptId()<0?"期初或补录金额从":"验收金额从")+(previous==null?"待补":previous+"分")+"变更为"+input.amountCents()+"分；固定退库明确纠偏"+preview.returnOverrides().size()+"笔（详见事件"+event+"）；原因："+input.reason());
        return Map.of("receiptId",input.receiptId(),"stockId",input.stockId(),"priceVersion",version+1,"stockVersion",input.stockVersion()+1,"eventId",event,"complete",preview.complete());
    }
    private static void put(Map<Long,Long> values,long id,long delta){
        if(delta< -SAFE||delta>SAFE)throw conflict("补价更正超范围");
        if(delta!=0&&values.put(id,delta)!=null)throw conflict("补价流水重复");
    }
}
