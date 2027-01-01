package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.WeightedCostReplay.*;
import java.math.BigInteger;
import java.util.*;

/**
 * Read-only chronological verification prototype for explicit fixed-return amount corrections
 * tied to receipt repricing. Original movements and return modes are never mutated.
 */
final class FixedReturnCorrectionReplay {
    private static final long SAFE=9007199254740991L,MAX_WORK=5000000L;
    record ReturnCorrection(long movementId,long previousCents,long correctedCents) {}
    record PriceEvent(long id,long receiptMovementId,long version,Long previousCents,long amountCents,long throughMovementId,List<ReturnCorrection> returns,Map<Long,Long> deltas) {}
    record State(Map<Long,Long> prices,Map<Long,Long> correctedReturns,Result replay) {}
    private static IllegalArgumentException bad(String message){return new IllegalArgumentException("固定退库纠偏无法核对："+message);}
    private static void value(long n,String name){if(n<0||n>SAFE)throw bad(name+"无效");}
    private static void add(Map<Long,Long> output,long id,long delta){if(delta!=0&&output.put(id,delta)!=null)throw bad("更正流水重复");}
    static State verify(List<Event> history,List<PriceEvent> changes){
        if(history==null||changes==null||history.size()>100000||changes.size()>100000)throw bad("流水数量无效");
        var receipts=new HashMap<Long,Receipt>();var fixed=new HashMap<Long,FixedReturn>();long previousMovement=0;
        for(Event e:history){if(e==null||e.id()<=previousMovement||e.id()>SAFE)throw bad("原流水顺序无效");previousMovement=e.id();if(e instanceof Receipt r)receipts.put(r.id(),r);if(e instanceof FixedReturn r)fixed.put(r.id(),r);}
        var prices=new HashMap<Long,Long>();var versions=new HashMap<Long,Long>();var corrected=new HashMap<Long,Long>();long previousEvent=0,previousCutoff=0,work=0;
        for(PriceEvent change:changes){
            if(change==null||change.id()<=previousEvent||change.id()>SAFE||change.throughMovementId()<previousCutoff||change.returns()==null||change.deltas()==null)throw bad("事件顺序或内容无效");previousEvent=change.id();previousCutoff=change.throughMovementId();
            var source=receipts.get(change.receiptMovementId());if(source==null||source.cents()!=null||source.id()>change.throughMovementId())throw bad("待补来源或流水边界无效");
            long expectedVersion=versions.getOrDefault(source.id(),1L)+1;if(change.version()!=expectedVersion)throw bad("价格版本不连续");Long oldPrice=prices.get(source.id());if(!Objects.equals(oldPrice,change.previousCents()))throw bad("原价格不连续");value(change.amountCents(),"确认金额");
            var prefix=new ArrayList<Event>();boolean cutoff=false;for(Event e:history){if(e.id()>change.throughMovementId())break;prefix.add(e);if(e.id()==change.throughMovementId())cutoff=true;}
            if(!cutoff||(work+=prefix.size())>MAX_WORK)throw bad("流水边界不存在或重放超过上限");
            var nextFixed=new HashMap<>(corrected);var touched=new HashSet<Long>();for(ReturnCorrection c:change.returns()){
                if(c==null||!touched.add(c.movementId()))throw bad("退库纠偏重复");var original=fixed.get(c.movementId());if(original==null||original.id()>change.throughMovementId())throw bad("退库纠偏来源不在边界内");
                long expected=corrected.getOrDefault(c.movementId(),original.cents());value(c.previousCents(),"原退库金额");value(c.correctedCents(),"纠正退库金额");if(c.previousCents()!=expected||c.correctedCents()==expected)throw bad("退库纠偏版本或金额无效");nextFixed.put(c.movementId(),c.correctedCents());
            }
            if(Objects.equals(oldPrice,change.amountCents())&&touched.isEmpty())throw bad("无实际变更");
            var nextPrices=new HashMap<>(prices);nextPrices.put(source.id(),change.amountCents());Result before,after;
            try{before=calculate(0,0,prefix,prices,corrected);after=calculate(0,0,prefix,nextPrices,nextFixed);}catch(RuntimeException e){throw bad("金额、数量或退库余额无法安全重放");}
            Change delta=difference(before,after);long priceDelta=change.amountCents()-(oldPrice==null?0:oldPrice);if(!delta.netCents().equals(BigInteger.valueOf(priceDelta)))throw bad("纠偏差额不守恒");
            var expected=new LinkedHashMap<Long,Long>();add(expected,source.id(),priceDelta);for(var row:delta.grossIssues().entrySet())add(expected,row.getKey(),-row.getValue());for(var row:delta.returns().entrySet())add(expected,row.getKey(),row.getValue().cents());for(var row:delta.reversals().entrySet())add(expected,row.getKey(),-row.getValue().cents());
            if(!expected.equals(change.deltas()))throw bad("逐笔更正与重放不一致");
            prices=nextPrices;corrected=nextFixed;versions.put(source.id(),expectedVersion);
        }
        Result finalReplay;try{finalReplay=calculate(0,0,history,prices,corrected);}catch(RuntimeException e){throw bad("最终流水无法安全重放");}return new State(Map.copyOf(prices),Map.copyOf(corrected),finalReplay);
    }
}
