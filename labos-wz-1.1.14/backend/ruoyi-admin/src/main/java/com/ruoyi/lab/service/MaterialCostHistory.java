package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.WeightedCostReplay.*;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.springframework.jdbc.core.JdbcTemplate;

/**
 * Read-only cost-ledger validator; it has no direct controller.
 * Database callers must provide a repeatable-read snapshot, or hold the stock lock for a write.
 * Unsupported, ambiguous or inconsistent historical records are rejected rather than guessed.
 */
final class MaterialCostHistory {
    private static final int MAX_MOVEMENTS=100000;
    record Inspected(long stockId,List<Event> events,Map<Long,Long> receiptMovements,Map<Long,Long> confirmedPrices,Map<Long,Long> fixedReturnOverrides,Map<Long,Long> fixedAdjustmentMovements,Result replay) {}
    record ReturnOverride(long adjustmentId,long movementId,long previousCents,long correctedCents) {}
    record Preview(long stockId,long receiptId,long sourceMovementId,long throughMovementId,Long currentCents,long proposedCents,boolean complete,java.util.Set<Long> missingMovements,Change change,List<ReturnOverride> returnOverrides) {}
    private final JdbcTemplate db;
    MaterialCostHistory(JdbcTemplate db) { this.db=db; }
    private static IllegalArgumentException bad(String message){return new IllegalArgumentException("金额流水不能安全重放："+message);}
    private static long n(Object value){if(!(value instanceof Number))throw bad("缺少整数");try{long n=new java.math.BigDecimal(value.toString()).longValueExact();if(n< -9007199254740991L||n>9007199254740991L)throw new ArithmeticException();return n;}catch(RuntimeException e){throw bad("整数超出安全范围");}}
    private static long signed(Object value){try{long n=new java.math.BigDecimal(value.toString()).longValueExact();if(n< -9007199254740991L||n>9007199254740991L)throw new ArithmeticException();return n;}catch(RuntimeException e){throw bad("金额更正超出安全范围");}}
    private static long id(String value){try{long id=Long.parseLong(value);if(id<1||id>9007199254740991L||!Long.toString(id).equals(value))throw new NumberFormatException();return id;}catch(NumberFormatException e){throw bad("来源编号无效");}}
    private static Map<Long,Map<String,Object>> index(List<Map<String,Object>> rows,String key){
        var result=new HashMap<Long,Map<String,Object>>();for(var row:rows){if(row.get(key)==null)continue;long id=n(row.get(key));if(result.put(id,row)!=null)throw bad("来源记录重复");}return result;
    }
    private static Map<String,Object> require(Map<Long,Map<String,Object>> rows,long id,String type){var row=rows.get(id);if(row==null)throw bad(type+"来源不存在");return row;}
    private static void same(long expected,Object value,String field){if(expected!=n(value))throw bad(field+"不一致");}
    Inspected inspect(long stockId) {
        if(stockId<1||stockId>9007199254740991L)throw bad("库存编号无效");
        var stock=db.queryForList("SELECT qty_m,amount_cents FROM lab_stock WHERE id=?",stockId);
        if(stock.size()!=1)throw bad("库存不存在");
        var rows=new Rows(stock.getFirst(),
            db.queryForList("SELECT id,qty_m,amount_cents,source FROM lab_movement WHERE stock_id=? ORDER BY id LIMIT ?",stockId,MAX_MOVEMENTS+1),
            db.queryForList("SELECT id,type,qty_m,amount_cents,original_id FROM lab_receipt WHERE stock_id=?",stockId),
            db.queryForList("SELECT receipt_id,state,amount_cents,version,actor_id,opening_movement_id FROM lab_receipt_price WHERE stock_id=?",stockId),
            db.queryForList("SELECT id,receipt_id,version,previous_cents,amount_cents,actor_id,through_movement_id FROM lab_cost_repricing WHERE stock_id=? ORDER BY id",stockId),
            db.queryForList("SELECT repricing_id,movement_id,delta_cents FROM lab_cost_correction WHERE stock_id=? ORDER BY repricing_id,movement_id",stockId),
            db.queryForList("SELECT id,kind,direction,qty_m,amount_cents,issue_id,movement_id,return_cost_mode FROM lab_stock_adjustment WHERE stock_id=?",stockId),
            db.queryForList("SELECT id,opening_id,qty_m,amount_cents,movement_id,amount_pending FROM lab_opening_item WHERE movement_id IN (SELECT id FROM lab_movement WHERE stock_id=?)",stockId),
            db.queryForList("SELECT DISTINCT i.id,i.stock_id,i.qty_m,i.status FROM lab_issue i LEFT JOIN lab_issue_item x ON x.issue_id=i.id WHERE i.stock_id=? OR x.stock_id=?",stockId,stockId),
            db.queryForList("SELECT issue_id,stock_id,qty_m,amount_cents,movement_id FROM lab_issue_item WHERE stock_id=?",stockId),
            db.queryForList("SELECT repricing_id,stock_id,adjustment_id,movement_id,previous_cents,corrected_cents FROM lab_cost_return_override WHERE stock_id=? ORDER BY repricing_id,adjustment_id",stockId));
        return inspectRows(stockId,rows);
    }
    record Rows(Map<String,Object> stock,List<Map<String,Object>> movements,List<Map<String,Object>> receipts,
                List<Map<String,Object>> prices,List<Map<String,Object>> priceEvents,List<Map<String,Object>> corrections,
                List<Map<String,Object>> adjustments,List<Map<String,Object>> openings,List<Map<String,Object>> issues,List<Map<String,Object>> issueItems,List<Map<String,Object>> returnOverrides) {
        Rows(Map<String,Object> stock,List<Map<String,Object>> movements,List<Map<String,Object>> receipts,List<Map<String,Object>> prices,List<Map<String,Object>> priceEvents,List<Map<String,Object>> corrections,List<Map<String,Object>> adjustments,List<Map<String,Object>> openings,List<Map<String,Object>> issues,List<Map<String,Object>> issueItems){this(stock,movements,receipts,prices,priceEvents,corrections,adjustments,openings,issues,issueItems,List.of());}
    }
    static Inspected inspectRows(long stockId,Rows rows) {
        if(stockId<1||stockId>9007199254740991L||rows==null||rows.stock()==null)throw bad("库存不存在");
        var movements=rows.movements();if(movements.size()>MAX_MOVEMENTS)throw bad("单批次流水超过重放上限");
        long lastMove=0;for(var movement:movements){long current=n(movement.get("id"));if(current<=lastMove)throw bad("库存流水顺序或编号重复");lastMove=current;}
        long lastEvent=0;for(var event:rows.priceEvents()){long current=n(event.get("id"));if(current<=lastEvent)throw bad("补价事件顺序或编号重复");lastEvent=current;}
        var receipts=index(rows.receipts(),"id");var prices=index(rows.prices(),"receipt_id");var priceEvents=rows.priceEvents();
        var eventIndex=index(priceEvents,"id");var eventCorrections=new HashMap<Long,Map<Long,Long>>();var correctionTotals=new HashMap<Long,java.math.BigInteger>();
        for(var row:rows.corrections()){
            long event=n(row.get("repricing_id")),move=n(row.get("movement_id")),delta=signed(row.get("delta_cents"));
            if(delta==0||!eventIndex.containsKey(event)||eventCorrections.computeIfAbsent(event,k->new HashMap<>()).put(move,delta)!=null)throw bad("价格更正来源或金额无效");
            correctionTotals.merge(move,java.math.BigInteger.valueOf(delta),java.math.BigInteger::add);
        }
        var confirmed=new HashMap<Long,Long>();var seenCorrections=new java.util.HashSet<Long>();var seenPrices=new java.util.HashSet<Long>();
        var adjustments=index(rows.adjustments(),"id");var openings=index(rows.openings(),"id");var issues=index(rows.issues(),"id");var issueItems=index(rows.issueItems(),"movement_id");
        var overrideEvents=new HashMap<Long,List<FixedReturnCorrectionReplay.ReturnCorrection>>();var fixedAdjustmentMovements=new HashMap<Long,Long>();var overrideMovements=new java.util.HashSet<Long>();var overridePairs=new java.util.HashSet<String>();
        for(var row:rows.returnOverrides()){
            long event=n(row.get("repricing_id")),adjustment=n(row.get("adjustment_id")),move=n(row.get("movement_id")),previous=n(row.get("previous_cents")),corrected=n(row.get("corrected_cents"));
            if(n(row.get("stock_id"))!=stockId||!eventIndex.containsKey(event)||!overridePairs.add(event+":"+adjustment)||previous<0||corrected<0||previous==corrected)throw bad("固定退库纠偏记录无效");
            var original=require(adjustments,adjustment,"固定退库纠偏");if(!"return".equals(original.get("kind"))||!"fixed".equals(original.get("return_cost_mode"))||n(original.get("movement_id"))!=move)throw bad("纠偏来源不是对应的固定退库");
            overrideMovements.add(move);overrideEvents.computeIfAbsent(event,k->new ArrayList<>()).add(new FixedReturnCorrectionReplay.ReturnCorrection(move,previous,corrected));
        }
        var issueMovement=new HashMap<Long,Long>();var receiptMovement=new HashMap<Long,Long>();
        var expectedIssues=new LinkedHashMap<Long,Long>();var expectedReturns=new LinkedHashMap<Long,Long>();var expectedReversals=new LinkedHashMap<Long,Long>();
        var events=new ArrayList<Event>();
        for(var m:movements) {
            long move=n(m.get("id")),q=n(m.get("qty_m")),c=n(m.get("amount_cents"));Object sourceValue=m.get("source");
            if(!(sourceValue instanceof String raw)||raw.length()>100)throw bad("流水来源格式无效");
            if(move<1||move>9007199254740991L||q< -9007199254740991L||q>9007199254740991L||c< -9007199254740991L||c>9007199254740991L)throw bad("流水数值超范围");
            long correction=correctionTotals.containsKey(move)?signed(correctionTotals.get(move)):0;
            if(correctionTotals.containsKey(move))seenCorrections.add(move);
            long effective;try{effective=Math.addExact(c,correction);}catch(ArithmeticException e){throw bad("更正后金额超范围");}
            if(effective< -9007199254740991L||effective>9007199254740991L)throw bad("更正后金额超范围");
            String[] parts=raw.split(":",-1);if(parts.length<2)throw bad("流水来源格式无效");long source=id(parts[1]);
            switch(parts[0]) {
                case "opening" -> {
                    if(parts.length!=3||q<=0||c<0)throw bad("期初流水无效");long line=id(parts[2]);var o=require(openings,line,"期初");
                    same(source,o.get("opening_id"),"期初单");same(move,o.get("movement_id"),"期初流水");same(q,o.get("qty_m"),"期初数量");same(c,o.get("amount_cents"),"期初金额");
                    // Negative internal keys distinguish opening-item IDs from receipt IDs.
                    long priceKey=-line;var price=prices.get(priceKey);
                    if(Boolean.TRUE.equals(o.get("amount_pending"))!=(price!=null))throw bad("期初待补标记与补价记录不一致");
                    if(price!=null)same(move,price.get("opening_movement_id"),"期初补价来源");
                    if(price==null){if(correctionTotals.containsKey(move))throw bad("普通期初不应有价格更正");events.add(new Receipt(move,q,c));}
                    else {
                        if(receiptMovement.put(priceKey,move)!=null||c!=0)throw bad("待补期初流水无效");
                        seenPrices.add(priceKey);if(!(price.get("state") instanceof String priceState))throw bad("期初价格状态无效");
                        if("pending".equals(priceState)){if(price.get("amount_cents")!=null||effective!=0)throw bad("待补期初价格记录不一致");}
                        else if("confirmed".equals(priceState)){long value=n(price.get("amount_cents"));if(value<0||value>9007199254740991L||effective!=value)throw bad("确认期初价格与更正流水不一致");confirmed.put(move,value);}
                        else throw bad("期初价格状态无效");events.add(new Receipt(move,q,null));
                    }
                }
                case "receipt" -> {
                    if(parts.length!=2||q<=0||c<0)throw bad("验收流水无效");var r=require(receipts,source,"验收");
                    if(!"acceptance".equals(r.get("type")))throw bad("验收事件类型不匹配");same(q,r.get("qty_m"),"验收数量");same(c,r.get("amount_cents"),"验收金额");
                    if(receiptMovement.put(source,move)!=null)throw bad("验收流水重复");
                    var price=prices.get(source);
                    if(price==null){if(correctionTotals.containsKey(move))throw bad("普通验收不应有价格更正");events.add(new Receipt(move,q,c));}
                    else {
                        seenPrices.add(source);if(c!=0)throw bad("待补验收的原始金额必须为零");if(!(price.get("state") instanceof String state))throw bad("价格状态无效");
                        if("pending".equals(state)){if(price.get("amount_cents")!=null||effective!=0)throw bad("待补价格记录不一致");}
                        else if("confirmed".equals(state)){long value=n(price.get("amount_cents"));if(value<0||value>9007199254740991L||effective!=value)throw bad("确认价格与更正流水不一致");confirmed.put(move,value);}
                        else throw bad("价格状态无效");events.add(new Receipt(move,q,null));
                    }
                }
                case "issue" -> {
                    if((parts.length!=2&&parts.length!=3)||q>=0||c>0||effective>0)throw bad("领用流水无效");var issue=require(issues,source,"领用");
                    if(!"issued".equals(issue.get("status")))throw bad("领用状态不匹配");
                    if(parts.length==3){same(stockId,id(parts[2]),"领用库存");var item=require(issueItems,move,"领用明细");same(source,item.get("issue_id"),"领用单");same(-q,item.get("qty_m"),"领用数量");same(-c,item.get("amount_cents"),"领用金额");}
                    else {same(stockId,issue.get("stock_id"),"旧领用库存");same(-q,issue.get("qty_m"),"旧领用数量");}
                    if(issueMovement.put(source,move)!=null)throw bad("领用库存来源重复");events.add(new Issue(move,-q,true));expectedIssues.put(move,-effective);
                }
                case "adjustment" -> {
                    if(parts.length!=2||q==0||(q>0&&c<0)||(q<0&&c>0))throw bad("调整流水无效");var a=require(adjustments,source,"调整");
                    same(move,a.get("movement_id"),"调整流水");same(Math.abs(q),a.get("qty_m"),"调整数量");same(Math.abs(c),a.get("amount_cents"),"调整金额");
                    if(!(q>0?"increase":"decrease").equals(a.get("direction")))throw bad("调整方向不匹配");
                    if("return".equals(a.get("kind"))) {
                        if(q<=0||a.get("issue_id")==null||effective<0)throw bad("退库来源或金额无效");
                        Long issue=issueMovement.get(n(a.get("issue_id")));if(issue==null)throw bad("退库缺少原发放流水");
                        if(!(a.get("return_cost_mode") instanceof String mode))throw bad("退库金额模式无效");
                        switch(mode){
                            case "proportional", "cumulative" -> events.add(new Return(move,q,issue,mode.equals("cumulative")));
                            case "fixed" -> {
                                if(correctionTotals.containsKey(move)&&!overrideMovements.contains(move))throw bad("固定退库缺少明确纠偏记录");
                                if(fixedAdjustmentMovements.put(source,move)!=null)throw bad("固定退库来源重复");
                                events.add(new FixedReturn(move,q,issue,c));
                            }
                            default -> throw bad("退库金额模式无效");
                        }
                        expectedReturns.put(move,effective);
                    }
                    else {if(correctionTotals.containsKey(move))throw bad("固定调整不应有自动金额更正");if(q>0)events.add(new Receipt(move,q,c));else events.add(new FixedDecrease(move,-q,-c));}
                }
                case "reversal", "withdrawal" -> {
                    if(parts.length!=2||q>=0||c>0||effective>0)throw bad("冲正流水无效");var r=require(receipts,source,"冲正");
                    if(!parts[0].equals(r.get("type"))||r.get("original_id")==null)throw bad("冲正类型或来源不匹配");same(q,r.get("qty_m"),"冲正数量");same(c,r.get("amount_cents"),"冲正金额");
                    Long original=receiptMovement.get(n(r.get("original_id")));if(original==null)throw bad("冲正缺少原验收流水");events.add(new Reversal(move,-q,original));expectedReversals.put(move,-effective);
                }
                default -> throw bad("不支持的流水类型："+parts[0]);
            }
        }
        if(!seenPrices.equals(prices.keySet())||!seenCorrections.equals(correctionTotals.keySet()))throw bad("价格或更正缺少对应流水");
        var chains=new HashMap<Long,List<Map<String,Object>>>();
        for(var event:priceEvents){long receipt=n(event.get("receipt_id"));if(!prices.containsKey(receipt))throw bad("补价事件缺少价格记录");chains.computeIfAbsent(receipt,k->new ArrayList<>()).add(event);}
        for(var item:prices.entrySet()){
            long receipt=item.getKey(),sourceMove=receiptMovement.get(receipt);var price=item.getValue();var chain=chains.getOrDefault(receipt,List.of());
            if("pending".equals(price.get("state"))){if(n(price.get("version"))!=1||price.get("actor_id")!=null||!chain.isEmpty())throw bad("待补价格历史无效");continue;}
            long version=1;Long previous=null,lastActor=null;
            for(var event:chain){long eventId=n(event.get("id")),next=n(event.get("version"));if(next!=++version)throw bad("补价版本不连续");
                Object stored=event.get("previous_cents");if(previous==null?stored!=null:stored==null||n(stored)!=previous)throw bad("补价前金额不连续");
                long value=signed(event.get("amount_cents"));if(value<0)throw bad("补价金额无效");lastActor=n(event.get("actor_id"));
                long delta=value-(previous==null?0:previous);Long sourceDelta=eventCorrections.getOrDefault(eventId,Map.of()).get(sourceMove);
                if(delta==0?sourceDelta!=null:sourceDelta==null||sourceDelta!=delta)throw bad("补价源流水更正不一致");previous=value;
            }
            if(previous==null||version!=n(price.get("version"))||previous!=n(price.get("amount_cents"))||price.get("actor_id")==null||lastActor!=n(price.get("actor_id")))throw bad("补价记录与当前状态不一致");
        }
        // Verify the ordered price and explicitly authorized fixed-return corrections together.
        var changes=new ArrayList<FixedReturnCorrectionReplay.PriceEvent>();
        for(var event:priceEvents){long eventId=n(event.get("id")),receipt=n(event.get("receipt_id"));Long source=receiptMovement.get(receipt);if(source==null)throw bad("补价源流水缺失");Object previous=event.get("previous_cents");
            changes.add(new FixedReturnCorrectionReplay.PriceEvent(eventId,source,n(event.get("version")),previous==null?null:n(previous),n(event.get("amount_cents")),n(event.get("through_movement_id")),overrideEvents.getOrDefault(eventId,List.of()),eventCorrections.getOrDefault(eventId,Map.of())));
        }
        FixedReturnCorrectionReplay.State checked;try{checked=FixedReturnCorrectionReplay.verify(events,changes);}catch(IllegalArgumentException|IllegalStateException e){throw bad("补价历史无法安全重放："+e.getMessage());}
        if(!checked.prices().equals(confirmed))throw bad("补价最终状态与事件不一致");Result replay=checked.replay();
        same(replay.stockQuantity(),rows.stock().get("qty_m"),"库存数量");same(replay.stockCents(),rows.stock().get("amount_cents"),"库存金额");
        for(var e:expectedIssues.entrySet())if(!e.getValue().equals(replay.grossIssues().get(e.getKey())))throw bad("历史发放金额不符合加权口径");
        for(var e:expectedReturns.entrySet())if(replay.returns().get(e.getKey())==null||e.getValue()!=replay.returns().get(e.getKey()).cents())throw bad("历史退库金额不符合原发放口径");
        for(var e:expectedReversals.entrySet())if(replay.reversals().get(e.getKey())==null||e.getValue()!=replay.reversals().get(e.getKey()).cents())throw bad("历史冲正金额不符合原验收");
        return new Inspected(stockId,List.copyOf(events),Map.copyOf(receiptMovement),Map.copyOf(confirmed),checked.correctedReturns(),Map.copyOf(fixedAdjustmentMovements),replay);
    }
    private static void putDelta(Map<Long,Long> target,long id,long cents){
        if(cents!=0&&target.put(id,cents)!=null)throw bad("补价更正流水重复");
    }
    /** Calculate a signed correction without writing; caller holds the stock lock before posting. */
    Preview preview(long stockId,long receiptId,long proposedCents) {
        return preview(inspect(stockId),receiptId,proposedCents,Map.of());
    }
    /** Explicit return amounts are hypothetical only; posting requires separate authorization and audit. */
    Preview preview(long stockId,long receiptId,long proposedCents,Map<Long,Long> correctedReturns) {
        return preview(inspect(stockId),receiptId,proposedCents,correctedReturns);
    }
    static Preview preview(Inspected history,long receiptId,long proposedCents,Map<Long,Long> correctedReturns) {
        if(proposedCents<0||proposedCents>9007199254740991L)throw bad("补价金额超范围");
        if(correctedReturns==null||correctedReturns.size()>MAX_MOVEMENTS)throw bad("固定退库纠偏参数无效");
        long stockId=history.stockId();Long movement=history.receiptMovements().get(receiptId);
        if(movement==null)throw bad("入库来源不属于该库存");
        Receipt receipt=null;for(Event e:history.events())if(e instanceof Receipt r&&r.id()==movement){receipt=r;break;}
        if(receipt==null)throw bad("入库原价不可确定");
        Long current=receipt.cents()==null?history.confirmedPrices().get(movement):receipt.cents();
        var updated=new HashMap<>(history.confirmedPrices());updated.put(movement,proposedCents);
        var fixed=new HashMap<>(history.fixedReturnOverrides());
        var originals=new HashMap<Long,Long>();for(Event e:history.events())if(e instanceof FixedReturn r)originals.put(r.id(),r.cents());
        if(correctedReturns.keySet().stream().anyMatch(java.util.Objects::isNull))throw bad("固定退库纠偏参数无效");
        var overrides=new ArrayList<ReturnOverride>();
        for(var correction:new java.util.TreeMap<>(correctedReturns).entrySet()){
            Long adjustment=correction.getKey(),value=correction.getValue();
            if(adjustment==null||value==null||value<0||value>9007199254740991L)throw bad("固定退库纠偏金额无效");
            Long move=history.fixedAdjustmentMovements().get(adjustment),original=move==null?null:originals.get(move);
            if(original==null)throw bad("固定退库不属于该库存或来源无效");
            long previous=fixed.getOrDefault(move,original);
            if(value==previous)throw bad("固定退库纠偏金额未变化");
            overrides.add(new ReturnOverride(adjustment,move,previous,value));fixed.put(move,value);
        }
        Result after;try{after=calculate(0,0,history.events(),updated,fixed);}catch(RuntimeException e){throw bad("补价后历史流水无法安全重放，请核对手工退库、冲正及库存金额后再处理");}
        Change change=difference(history.replay(),after);
        var expected=java.math.BigInteger.valueOf(proposedCents).subtract(java.math.BigInteger.valueOf(current==null?0:current));
        if(!change.netCents().equals(expected))throw bad("补价差额不守恒");
        if(history.events().isEmpty())throw bad("没有可确定的流水边界");
        long through=history.events().getLast().id();
        return new Preview(stockId,receiptId,movement,through,current,proposedCents,after.complete(),after.missingReceiptPrices(),change,List.copyOf(overrides));
    }
}
