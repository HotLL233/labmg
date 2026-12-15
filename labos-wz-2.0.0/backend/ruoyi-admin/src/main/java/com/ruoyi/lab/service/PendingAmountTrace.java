package com.ruoyi.lab.service;

import java.math.BigInteger;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.Map;
import java.util.TreeMap;

/**
 * Exact weighted-value trace for one as-yet-unpriced inbound source in one stock identity.
 * This is calculation only: it does not post, change a price, or make pending amounts usable.
 * Only ordinary weighted issue and proportional issue-return are represented. Explicit-amount
 * stock adjustments, receipt reversals, missing attribution, and corrections are NOT modeled;
 * an eventual integration must reject or explicitly handle those events, never guess. Callers
 * must replay a complete, ordered history under the same stock lock.
 */
final class PendingAmountTrace {
    private static final long SAFE = 9007199254740991L;
    // ponytail: bounded exact fractions; switch to a persisted, audited allocation ledger before increasing this ceiling.
    private static final int MAX_FRACTION_BITS = 8192;

    private record Fraction(BigInteger n, BigInteger d) {
        private static final Fraction ZERO = new Fraction(BigInteger.ZERO, BigInteger.ONE);
        private static final Fraction ONE = new Fraction(BigInteger.ONE, BigInteger.ONE);
        Fraction {
            if (d.signum() <= 0 || n.signum() < 0) throw new IllegalArgumentException("无效的金额来源比例");
            BigInteger gcd = n.gcd(d); n = n.divide(gcd); d = d.divide(gcd);
            if (n.bitLength() > MAX_FRACTION_BITS || d.bitLength() > MAX_FRACTION_BITS)
                throw new IllegalArgumentException("金额来源比例过于复杂，需人工核对");
        }
        Fraction add(Fraction other) { return new Fraction(n.multiply(other.d).add(other.n.multiply(d)), d.multiply(other.d)); }
        Fraction subtract(Fraction other) { return new Fraction(n.multiply(other.d).subtract(other.n.multiply(d)), d.multiply(other.d)); }
        Fraction share(long part, long total) { return new Fraction(n.multiply(BigInteger.valueOf(part)), d.multiply(BigInteger.valueOf(total))); }
    }
    private record Holding(long remaining, Fraction fraction, boolean returnable) {}
    private record Remainder(String key, BigInteger remainder, BigInteger divisor) {}
    private sealed interface Event permits Incoming, Outgoing, Returned {}
    private record Incoming(long quantity) implements Event {}
    private record Outgoing(long id, long quantity) implements Event {}
    private record Returned(long id, long exitId, long quantity) implements Event {}
    record ReturnAmount(long exitId, long cents) {}
    record Journal(long stockCents, Map<Long,Long> grossExits, Map<Long,ReturnAmount> returns, Map<Long,Long> outstanding) {}
    private record CashHolding(long quantity, long cents) {}
    private final long initialQuantity;
    private final List<Event> events = new ArrayList<>();
    private final Set<Long> movementIds = new HashSet<>();
    private long onHand;
    private Fraction inStock = Fraction.ONE;
    private final Map<Long, Holding> exits = new TreeMap<>();

    /** knownBefore is stock already present before this source arrives, not an amount. */
    PendingAmountTrace(long knownBefore, long sourceQty) {
        if (knownBefore < 0 || knownBefore > SAFE) throw new IllegalArgumentException("初始库存数量无效");
        positive(sourceQty);
        onHand = addQuantity(knownBefore, sourceQty);
        initialQuantity = onHand;
    }
    private static void positive(long quantity) {
        if (quantity <= 0 || quantity > SAFE) throw new IllegalArgumentException("数量必须为正且在安全范围内");
    }
    private static long addQuantity(long left, long right) {
        long result = Math.addExact(left, right);
        if (result > SAFE) throw new IllegalArgumentException("库存数量超限");
        return result;
    }
    /** An unrelated inbound quantity dilutes subsequent weighted outgoing shares. */
    void otherIncoming(long quantity) { positive(quantity); long next = addQuantity(onHand, quantity); events.add(new Incoming(quantity)); onHand = next; }
    /** Every exit ID is unique even after its entire quantity has been returned. */
    void weightedOutgoing(long id, long quantity, boolean returnable) {
        positive(id); positive(quantity);
        if (movementIds.contains(id)) throw new IllegalArgumentException("流水编号重复");
        if (quantity > onHand) throw new IllegalArgumentException("出库数量超过库存");
        Fraction share = inStock.share(quantity, onHand);
        Fraction rest = inStock.subtract(share);
        exits.put(id, new Holding(quantity, share, returnable));
        events.add(new Outgoing(id, quantity)); movementIds.add(id);
        inStock = rest; onHand -= quantity;
    }
    /** Return a proportion of the corresponding exit's remaining value exposure to stock. */
    void returned(long id, long returnId, long quantity) {
        positive(id); positive(returnId); positive(quantity);
        if (movementIds.contains(returnId)) throw new IllegalArgumentException("流水编号重复");
        Holding previous = exits.get(id);
        if (previous == null || !previous.returnable || quantity > previous.remaining)
            throw new IllegalArgumentException("归还来源或数量无效");
        long newStock = addQuantity(onHand, quantity);
        Fraction share = previous.fraction.share(quantity, previous.remaining);
        Fraction rest = previous.fraction.subtract(share);
        Fraction next = inStock.add(share);
        exits.put(id, new Holding(previous.remaining - quantity, rest, true));
        events.add(new Returned(returnId, id, quantity)); movementIds.add(returnId);
        inStock = next; onHand = newStock;
    }
    long onHand() { return onHand; }

    /**
     * Experimental per-source replay using the existing half-up issue/return rule.
     * Gross exit and individual return values reconcile exactly with outstanding and stock.
     * Independently rounding multiple sources is NOT equivalent to rounding their combined
     * value. Neither this policy nor terminalCents is approved for production posting yet.
     */
    Journal journalHalfUp(long amountCents) {
        if (amountCents < 0 || amountCents > SAFE) throw new IllegalArgumentException("金额超限");
        long quantity = initialQuantity, stockCents = amountCents;
        var holdings = new TreeMap<Long,CashHolding>();
        var gross = new LinkedHashMap<Long,Long>(); var returns = new LinkedHashMap<Long,ReturnAmount>();
        for (Event event : events) {
            if (event instanceof Incoming in) quantity = addQuantity(quantity, in.quantity);
            else if (event instanceof Outgoing out) {
                long cents = splitHalfUp(stockCents, out.quantity, quantity);
                stockCents -= cents; quantity -= out.quantity;
                holdings.put(out.id, new CashHolding(out.quantity, cents)); gross.put(out.id, cents);
            } else if (event instanceof Returned back) {
                CashHolding h = holdings.get(back.exitId);
                if (h == null || back.quantity > h.quantity) throw new IllegalStateException("归还流水不一致");
                long cents = splitHalfUp(h.cents, back.quantity, h.quantity);
                stockCents = Math.addExact(stockCents, cents); quantity = addQuantity(quantity, back.quantity);
                holdings.put(back.exitId, new CashHolding(h.quantity - back.quantity, h.cents - cents));
                returns.put(back.id, new ReturnAmount(back.exitId, cents));
            }
        }
        if (quantity != onHand) throw new IllegalStateException("数量流水不一致");
        var outstanding = new LinkedHashMap<Long,Long>(); long sum = stockCents;
        for (var e : holdings.entrySet()) { outstanding.put(e.getKey(),e.getValue().cents); sum = Math.addExact(sum,e.getValue().cents); }
        if (sum != amountCents) throw new IllegalStateException("逐笔金额不守恒");
        return new Journal(stockCents, Collections.unmodifiableMap(gross), Collections.unmodifiableMap(returns), Collections.unmodifiableMap(outstanding));
    }
    private static long splitHalfUp(long cents, long part, long total) {
        if (part <= 0 || part > total) throw new IllegalStateException("分摊数量无效");
        BigInteger[] result = BigInteger.valueOf(cents).multiply(BigInteger.valueOf(part)).divideAndRemainder(BigInteger.valueOf(total));
        return result[0].longValueExact() + (result[1].shiftLeft(1).compareTo(BigInteger.valueOf(total)) >= 0 ? 1 : 0);
    }

    /**
     * Split a newly confirmed source amount among current stock and outstanding exits.
     * Largest-remainder rounding conserves integer cents. Ties use stock first, then exit ID.
     * These terminal allocations alone do not replace gross issue/return correction journals.
     */
    Map<String, Long> terminalCents(long amountCents) {
        if (amountCents < 0 || amountCents > SAFE) throw new IllegalArgumentException("金额超限");
        var pieces = new LinkedHashMap<String, Fraction>();
        pieces.put("stock", inStock);
        for (var item : exits.entrySet()) pieces.put("exit:" + item.getKey(), item.getValue().fraction);
        Fraction sum = Fraction.ZERO;
        for (var fraction : pieces.values()) sum = sum.add(fraction);
        if (!sum.equals(Fraction.ONE)) throw new IllegalStateException("金额来源比例不守恒");
        var result = new LinkedHashMap<String, Long>();
        var remainders = new ArrayList<Remainder>();
        long allocated = 0;
        for (var item : pieces.entrySet()) {
            Fraction f = item.getValue();
            BigInteger[] div = f.n.multiply(BigInteger.valueOf(amountCents)).divideAndRemainder(f.d);
            long cents = div[0].longValueExact();
            result.put(item.getKey(), cents); allocated = Math.addExact(allocated, cents);
            remainders.add(new Remainder(item.getKey(), div[1], f.d));
        }
        // Stable sort preserves the stock/exit-ID order for equal remainders.
        remainders.sort((a,b) -> b.remainder.multiply(a.divisor).compareTo(a.remainder.multiply(b.divisor)));
        long left = amountCents - allocated;
        if (left < 0 || left > remainders.size()) throw new IllegalStateException("金额分摊尾差无效");
        for (int i=0; i<left; i++) result.compute(remainders.get(i).key, (key,value) -> value + 1);
        return result;
    }
}
