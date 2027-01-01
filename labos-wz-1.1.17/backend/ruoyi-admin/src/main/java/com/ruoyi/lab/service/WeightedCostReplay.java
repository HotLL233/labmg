package com.ruoyi.lab.service;

import java.math.BigInteger;
import java.util.Collections;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;

/**
 * Complete-batch weighted-cost calculator used by the cost-history validator.
 * Missing receipt prices are tracked explicitly; interim cents must not be presented as a
 * final amount. Callers must provide an isolated snapshot or hold the stock lock, start before
 * the earliest unresolved source and supply every subsequent event; inconsistent histories fail.
 */
final class WeightedCostReplay {
    private static final long SAFE = 9007199254740991L;
    sealed interface Event permits Receipt, Issue, Return, FixedReturn, FixedDecrease, Reversal { long id(); long quantity(); }
    record Receipt(long id,long quantity,Long cents) implements Event {}
    record Issue(long id,long quantity,boolean returnable) implements Event {}
    record Return(long id,long quantity,long issueId,boolean cumulative) implements Event {
        Return(long id,long quantity,long issueId){this(id,quantity,issueId,false);}
    }
    record FixedReturn(long id,long quantity,long issueId,long cents) implements Event {}
    record FixedDecrease(long id,long quantity,long cents) implements Event {}
    record Reversal(long id,long quantity,long receiptId) implements Event {}
    record Reversed(long receiptId,long cents) {}
    record Returned(long issueId,long cents) {}
    record Result(long stockQuantity,long stockCents,Map<Long,Long> grossIssues,
                  Map<Long,Returned> returns,Map<Long,Long> outstandingIssues,
                  Map<Long,Long> fixedDecreases,Map<Long,Reversed> reversals,Set<Long> missingReceiptPrices,
                  long openingQuantity,long openingCents,List<Event> history) {
        boolean complete() { return missingReceiptPrices.isEmpty(); }
    }
    record ReturnChange(long issueId,long cents) {}
    record ReversalChange(long receiptId,long cents) {}
    record Change(long stockCents,Map<Long,Long> grossIssues,Map<Long,ReturnChange> returns,
                  Map<Long,Long> outstandingIssues,Map<Long,ReversalChange> reversals,BigInteger netCents) {}
    private record Holding(Issue issue,long quantity,long cents) {}
    private static void positive(long value,String field) {
        if (value <= 0 || value > SAFE) throw new IllegalArgumentException(field+"无效");
    }
    private static long nonnegative(long value,String field) {
        if (value < 0 || value > SAFE) throw new IllegalArgumentException(field+"无效"); return value;
    }
    private static long plus(long a,long b,String field) {
        return nonnegative(Math.addExact(a,b),field);
    }
    private static long share(long cents,long part,long total) {
        if(part<=0||part>total)throw new IllegalArgumentException("分摊数量无效");
        var div=BigInteger.valueOf(cents).multiply(BigInteger.valueOf(part)).divideAndRemainder(BigInteger.valueOf(total));
        return div[0].longValueExact()+(div[1].shiftLeft(1).compareTo(BigInteger.valueOf(total))>=0?1:0);
    }
    static long cumulativeReturnCents(long issuedCents,long issuedQty,long returnedCents,long returnedQty,long qty) {
        // Older fixed or proportional returns can already exceed the cumulative target.
        // Keep their recorded value and let subsequent returns absorb the difference.
        return Math.max(0,share(issuedCents,returnedQty+qty,issuedQty)-returnedCents);
    }
    /** Overrides are keyed by receipt ID; zero is an explicit zero price, absence is not. */
    static Result calculate(long openingQuantity,long openingCents,List<Event> history,Map<Long,Long> overrides) {
        return calculate(openingQuantity,openingCents,history,overrides,Map.of());
    }
    /** Hypothetical fixed-return values, keyed by original movement; no source row is modified. */
    static Result calculate(long openingQuantity,long openingCents,List<Event> history,Map<Long,Long> overrides,Map<Long,Long> fixedReturnOverrides) {
        nonnegative(openingQuantity,"期初数量");nonnegative(openingCents,"期初金额");
        if(openingQuantity==0&&openingCents!=0)throw new IllegalArgumentException("无库存不能有期初金额");
        if(history==null||overrides==null||fixedReturnOverrides==null)throw new IllegalArgumentException("流水或补价清单无效");
        for(var entry:fixedReturnOverrides.entrySet())if(entry.getKey()==null||entry.getKey()<1||entry.getKey()>SAFE||entry.getValue()==null||entry.getValue()<0||entry.getValue()>SAFE)throw new IllegalArgumentException("固定退库纠偏清单无效");
        fixedReturnOverrides=Map.copyOf(fixedReturnOverrides);
        // Freeze caller-owned data so a later correction comparison cannot observe mutated history.
        history=Collections.unmodifiableList(new ArrayList<>(history));
        long stock=openingQuantity,cents=openingCents;BigInteger total=BigInteger.valueOf(openingCents);
        var ids=new HashSet<Long>();var receipts=new HashSet<Long>();var fixedReturns=new HashSet<Long>();var reversedReceipts=new HashSet<Long>();var missing=new TreeSet<Long>();
        var receiptQuantities=new HashMap<Long,Long>();var receiptValues=new HashMap<Long,Long>();
        var holdings=new LinkedHashMap<Long,Holding>();var issues=new LinkedHashMap<Long,Long>();
        var returns=new LinkedHashMap<Long,Returned>();var fixed=new LinkedHashMap<Long,Long>();var reversals=new LinkedHashMap<Long,Reversed>();
        for(Event event:history) {
            if(event==null)throw new IllegalArgumentException("流水无效");positive(event.id(),"流水编号");positive(event.quantity(),"数量");
            if(!ids.add(event.id()))throw new IllegalArgumentException("流水编号重复");
            if(event instanceof Receipt in) {
                receipts.add(in.id);if(in.cents!=null)nonnegative(in.cents,"原到货金额");Long value=overrides.containsKey(in.id)?overrides.get(in.id):in.cents;
                if(overrides.containsKey(in.id)&&value==null)throw new IllegalArgumentException("补价不能为空");
                stock=plus(stock,in.quantity,"库存数量");
                receiptQuantities.put(in.id,in.quantity);receiptValues.put(in.id,value==null?0L:nonnegative(value,"到货金额"));
                if(value==null)missing.add(in.id);else {cents=plus(cents,value,"库存金额");total=total.add(BigInteger.valueOf(value));}
            } else if(event instanceof Issue out) {
                if(out.quantity>stock)throw new IllegalArgumentException("出库数量超过库存");
                long value=share(cents,out.quantity,stock);stock-=out.quantity;cents-=value;
                holdings.put(out.id,new Holding(out,out.quantity,value));issues.put(out.id,value);
            } else if(event instanceof Return back) {
                Holding h=holdings.get(back.issueId);
                if(h==null||!h.issue.returnable||back.quantity>h.quantity)throw new IllegalArgumentException("归还来源或数量无效");
                long gross=issues.get(back.issueId);
                long value=back.cumulative?cumulativeReturnCents(gross,h.issue.quantity,gross-h.cents,h.issue.quantity-h.quantity,back.quantity):share(h.cents,back.quantity,h.quantity);
                stock=plus(stock,back.quantity,"库存数量");cents=plus(cents,value,"库存金额");
                holdings.put(back.issueId,new Holding(h.issue,h.quantity-back.quantity,h.cents-value));returns.put(back.id,new Returned(back.issueId,value));
            } else if(event instanceof FixedReturn back) {
                Holding h=holdings.get(back.issueId);nonnegative(back.cents,"固定退库金额");fixedReturns.add(back.id);long value=fixedReturnOverrides.getOrDefault(back.id,back.cents);
                if(h==null||!h.issue.returnable||back.quantity>h.quantity||value>h.cents||(back.quantity==h.quantity&&value!=h.cents))throw new IllegalArgumentException("固定退库金额或数量与原发放不符");
                stock=plus(stock,back.quantity,"库存数量");cents=plus(cents,value,"库存金额");
                holdings.put(back.issueId,new Holding(h.issue,h.quantity-back.quantity,h.cents-value));returns.put(back.id,new Returned(back.issueId,value));
            } else if(event instanceof Reversal undo) {
                Long originalQuantity=receiptQuantities.get(undo.receiptId),originalCents=receiptValues.get(undo.receiptId);
                if(originalQuantity==null||originalCents==null||originalQuantity!=undo.quantity||!reversedReceipts.add(undo.receiptId))throw new IllegalArgumentException("冲正来源或数量无效");
                if(undo.quantity>stock||originalCents>cents||(undo.quantity==stock&&originalCents!=cents))throw new IllegalArgumentException("原价冲正与当前库存金额不符");
                stock-=undo.quantity;cents-=originalCents;reversals.put(undo.id,new Reversed(undo.receiptId,originalCents));
            } else if(event instanceof FixedDecrease out) {
                nonnegative(out.cents,"调整金额");
                if(out.quantity>stock||out.cents>cents||(out.quantity==stock&&out.cents!=cents))throw new IllegalArgumentException("固定金额调整与余额不符");
                stock-=out.quantity;cents-=out.cents;fixed.put(out.id,out.cents);
            }
        }
        if(!receipts.containsAll(overrides.keySet()))throw new IllegalArgumentException("补价引用了不存在的到货");
        if(!fixedReturns.containsAll(fixedReturnOverrides.keySet()))throw new IllegalArgumentException("纠偏引用了不存在的固定退库流水");
        var outstanding=new LinkedHashMap<Long,Long>();BigInteger accounted=BigInteger.valueOf(cents);
        for(var entry:holdings.entrySet()){outstanding.put(entry.getKey(),entry.getValue().cents);accounted=accounted.add(BigInteger.valueOf(entry.getValue().cents));}
        for(long value:fixed.values())accounted=accounted.add(BigInteger.valueOf(value));
        for(var value:reversals.values())accounted=accounted.add(BigInteger.valueOf(value.cents));
        if(!accounted.equals(total))throw new IllegalStateException("重放金额不守恒");
        return new Result(stock,cents,Collections.unmodifiableMap(issues),Collections.unmodifiableMap(returns),
            Collections.unmodifiableMap(outstanding),Collections.unmodifiableMap(fixed),Collections.unmodifiableMap(reversals),Collections.unmodifiableSet(missing),openingQuantity,openingCents,history);
    }
    /** Signed per-event differences for the same immutable quantity history, never postings. */
    static Change difference(Result before,Result after) {
        if(before==null||after==null||before.openingQuantity!=after.openingQuantity||before.openingCents!=after.openingCents||
            !before.history.equals(after.history)||before.stockQuantity!=after.stockQuantity||
            !before.grossIssues.keySet().equals(after.grossIssues.keySet())||!before.returns.keySet().equals(after.returns.keySet())||
            !before.outstandingIssues.keySet().equals(after.outstandingIssues.keySet())||!before.reversals.keySet().equals(after.reversals.keySet())||!before.fixedDecreases.equals(after.fixedDecreases))throw new IllegalArgumentException("两次重放的数量历史不一致");
        var gross=new LinkedHashMap<Long,Long>();var returns=new LinkedHashMap<Long,ReturnChange>();var outstanding=new LinkedHashMap<Long,Long>();
        for(var entry:before.grossIssues.entrySet())gross.put(entry.getKey(),Math.subtractExact(after.grossIssues.get(entry.getKey()),entry.getValue()));
        var returnedByIssue=new HashMap<Long,BigInteger>();
        for(var entry:before.returns.entrySet()){
            Returned old=entry.getValue(),now=after.returns.get(entry.getKey());
            if(old.issueId!=now.issueId)throw new IllegalArgumentException("归还来源不一致");
            long delta=Math.subtractExact(now.cents,old.cents);returns.put(entry.getKey(),new ReturnChange(old.issueId,delta));
            returnedByIssue.merge(old.issueId,BigInteger.valueOf(delta),BigInteger::add);
        }
        var reversalDeltas=new LinkedHashMap<Long,ReversalChange>();
        long stock=Math.subtractExact(after.stockCents,before.stockCents);BigInteger total=BigInteger.valueOf(stock);
        for(var entry:before.reversals.entrySet()) {
            Reversed old=entry.getValue(),now=after.reversals.get(entry.getKey());
            if(old.receiptId!=now.receiptId)throw new IllegalArgumentException("冲正来源不一致");
            long delta=Math.subtractExact(now.cents,old.cents);reversalDeltas.put(entry.getKey(),new ReversalChange(old.receiptId,delta));total=total.add(BigInteger.valueOf(delta));
        }
        for(var entry:before.outstandingIssues.entrySet()){
            Long next=after.outstandingIssues.get(entry.getKey());if(next==null)throw new IllegalArgumentException("出库历史不一致");
            long delta=Math.subtractExact(next,entry.getValue());outstanding.put(entry.getKey(),delta);total=total.add(BigInteger.valueOf(delta));
            BigInteger returned=returnedByIssue.getOrDefault(entry.getKey(),BigInteger.ZERO);
            if(!BigInteger.valueOf(gross.get(entry.getKey())).subtract(returned).equals(BigInteger.valueOf(delta)))throw new IllegalStateException("发放与归还差额不守恒");
        }
        return new Change(stock,Collections.unmodifiableMap(gross),Collections.unmodifiableMap(returns),Collections.unmodifiableMap(outstanding),Collections.unmodifiableMap(reversalDeltas),total);
    }
}
