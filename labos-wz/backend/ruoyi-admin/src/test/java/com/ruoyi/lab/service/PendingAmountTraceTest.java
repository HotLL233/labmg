package com.ruoyi.lab.service;

import static org.junit.jupiter.api.Assertions.*;
import java.util.Map;
import java.util.Random;
import org.junit.jupiter.api.Test;

class PendingAmountTraceTest {
    @Test void weightedMixBorrowPartialReturnAndFurtherConsumptionConserveCents() {
        var t = new PendingAmountTrace(10000, 10000);
        t.weightedOutgoing(10, 6000, true);        // 30% of source leaves with a loan
        t.returned(10, 110, 2000);              // one third of loan returns
        t.weightedOutgoing(20, 12000, false);       // three quarters of current pool consumed
        assertEquals(4000, t.onHand());
        assertEquals(Map.of("stock",20L,"exit:10",20L,"exit:20",61L), t.terminalCents(101));
        var journal=t.journalHalfUp(101);
        assertEquals(20,journal.stockCents());assertEquals(Map.of(10L,30L,20L,61L),journal.grossExits());
        assertEquals(Map.of(110L,new PendingAmountTrace.ReturnAmount(10,10)),journal.returns());
        assertEquals(Map.of(10L,20L,20L,61L),journal.outstanding());
        assertEquals(Map.of("stock",0L,"exit:10",0L,"exit:20",0L), t.terminalCents(0));
    }
    @Test void deterministicTiesAndFullyReturnedLoans() {
        var t = new PendingAmountTrace(0, 3000);
        t.weightedOutgoing(7, 1000, true);t.weightedOutgoing(9, 1000, false);
        assertEquals(Map.of("stock",1L,"exit:7",1L,"exit:9",0L),t.terminalCents(2));
        var journal=t.journalHalfUp(2);assertEquals(0,journal.stockCents());
        assertEquals(Map.of(7L,1L,9L,1L),journal.grossExits()); // Different, still conserving, rounding policy.
        t.returned(7,107,1000);
        assertEquals(Map.of("stock",67L,"exit:7",0L,"exit:9",33L),t.terminalCents(100));
    }
    @Test void independentPendingSourcesHaveIndependentExposures() {
        var first=new PendingAmountTrace(0,1000);first.otherIncoming(1000);
        var second=new PendingAmountTrace(1000,1000);
        first.weightedOutgoing(1,1000,true);second.weightedOutgoing(1,1000,true);
        first.returned(1,101,500);second.returned(1,101,500);
        assertEquals(Map.of("stock",75L,"exit:1",25L),first.terminalCents(100));
        assertEquals(Map.of("stock",75L,"exit:1",25L),second.terminalCents(100));
    }
    @Test void invalidEventsFailWithoutChangingCalculatedState() {
        var t=new PendingAmountTrace(1000,1000);t.weightedOutgoing(1,500,true);
        var before=t.terminalCents(100);long stock=t.onHand();
        assertThrows(IllegalArgumentException.class,()->t.weightedOutgoing(1,1,true));
        assertThrows(IllegalArgumentException.class,()->t.weightedOutgoing(2,stock+1,true));
        assertThrows(IllegalArgumentException.class,()->t.returned(1,101,501));
        assertThrows(IllegalArgumentException.class,()->t.returned(99,199,1));
        assertThrows(IllegalArgumentException.class,()->t.otherIncoming(0));
        assertThrows(IllegalArgumentException.class,()->t.returned(1,1,1));
        assertEquals(before,t.terminalCents(100));assertEquals(stock,t.onHand());
    }
    @Test void fractionalReturnAndReissueFlowsConserveLargeAmounts() {
        var random=new Random(1818);
        for(int run=0;run<150;run++) {
            var t=new PendingAmountTrace(3000,2000);var open=new java.util.TreeMap<Long,Long>();
            for(int i=1;i<=80;i++) {
                int action=random.nextInt(3);
                if(action==0 || (t.onHand()==0 && open.isEmpty())) t.otherIncoming(1+random.nextInt(100));
                else if(action==1 && t.onHand()>0) {
                    long q=1+random.nextInt((int)t.onHand());t.weightedOutgoing(i,q,true);open.put((long)i,q);
                } else if(!open.isEmpty()) {
                    long id=open.firstKey(),remaining=open.get(id),q=1+random.nextInt((int)remaining);
                    t.returned(id,10000+i,q);if(q==remaining)open.remove(id);else open.put(id,remaining-q);
                }
            }
            long amount=9007199254740991L;var parts=t.terminalCents(amount);
            assertEquals(amount,parts.values().stream().mapToLong(Long::longValue).sum());
            assertTrue(parts.values().stream().allMatch(x->x>=0));assertEquals(parts,t.terminalCents(amount));
            var journal=t.journalHalfUp(amount);assertEquals(amount,journal.stockCents()+journal.outstanding().values().stream().mapToLong(Long::longValue).sum());
            for(var exit:journal.grossExits().entrySet()) {
                long returned=journal.returns().values().stream().filter(r->r.exitId()==exit.getKey()).mapToLong(PendingAmountTrace.ReturnAmount::cents).sum();
                assertEquals(exit.getValue().longValue()-returned,journal.outstanding().get(exit.getKey()).longValue());
            }
            assertEquals(journal,t.journalHalfUp(amount));
        }
    }
    @Test void separateSourceRoundingIsNotEquivalentToCombinedWeightedCost() {
        var a=new PendingAmountTrace(0,1);a.otherIncoming(1);a.weightedOutgoing(1,1,false);
        var b=new PendingAmountTrace(1,1);b.weightedOutgoing(1,1,false);
        long separately=a.journalHalfUp(1).grossExits().get(1L)+b.journalHalfUp(1).grossExits().get(1L);
        assertEquals(2,separately);
        // Existing combined valuation rounds 2 cents × 1 / 2 to 1 cent, not 2.
        assertNotEquals(1,separately);
    }
    @Test void partialReturnsAndReissueHaveUniqueGrossJournalEntries() {
        var t=new PendingAmountTrace(0,3000);t.weightedOutgoing(1,2000,true);
        t.returned(1,11,1000);t.weightedOutgoing(2,2000,true);t.returned(2,12,1000);
        var j=t.journalHalfUp(5);
        assertEquals(Map.of(1L,3L,2L,4L),j.grossExits());
        assertEquals(Map.of(11L,new PendingAmountTrace.ReturnAmount(1,2),12L,new PendingAmountTrace.ReturnAmount(2,2)),j.returns());
        assertEquals(Map.of(1L,1L,2L,2L),j.outstanding());assertEquals(2,j.stockCents());
        assertEquals(java.util.List.of(1L,2L),new java.util.ArrayList<>(j.grossExits().keySet()));
        assertEquals(java.util.List.of(11L,12L),new java.util.ArrayList<>(j.returns().keySet()));
        assertThrows(UnsupportedOperationException.class,()->j.grossExits().put(3L,9L));
        assertThrows(IllegalArgumentException.class,()->t.returned(2,11,1));
        assertThrows(IllegalArgumentException.class,()->t.weightedOutgoing(12,1,true));
    }
    @Test void nonreturnableExitCannotBeReturned() {
        var t=new PendingAmountTrace(0,1000);t.weightedOutgoing(2,1000,false);
        assertThrows(IllegalArgumentException.class,()->t.returned(2,102,1));
        assertEquals(Map.of("stock",0L,"exit:2",10L),t.terminalCents(10));
    }
    @Test void randomizedWeightedFlowsAlwaysConserveAndAreRepeatable() {
        var random=new Random(20261121);
        for(int run=0;run<250;run++) {
            var t=new PendingAmountTrace(random.nextInt(1000),1+random.nextInt(1000));
            for(int i=1;i<=40;i++) {
                if(t.onHand()==0 || random.nextBoolean()) t.otherIncoming(1+random.nextInt(500));
                else t.weightedOutgoing(i,1+random.nextInt((int)t.onHand()),false);
            }
            long amount=random.nextInt(100000);var first=t.terminalCents(amount);
            assertEquals(amount,first.values().stream().mapToLong(Long::longValue).sum());assertEquals(first,t.terminalCents(amount));
        }
    }
}
