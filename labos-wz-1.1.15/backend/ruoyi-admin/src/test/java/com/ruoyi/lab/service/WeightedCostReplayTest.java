package com.ruoyi.lab.service;

import static org.junit.jupiter.api.Assertions.*;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.Random;
import org.junit.jupiter.api.Test;
import static com.ruoyi.lab.service.WeightedCostReplay.*;

class WeightedCostReplayTest {
    @Test void twoPendingSourcesAreRoundedTogetherAndMissingIsNotZero() {
        List<Event> events=List.of(new Receipt(1,1,null),new Receipt(2,1,null),new Issue(3,1,false));
        var none=calculate(0,0,events,Map.of());assertFalse(none.complete());assertEquals(Set.of(1L,2L),none.missingReceiptPrices());
        var first=calculate(0,0,events,Map.of(1L,1L));assertFalse(first.complete());assertEquals(Set.of(2L),first.missingReceiptPrices());
        var both=calculate(0,0,events,Map.of(1L,1L,2L,1L));assertTrue(both.complete());
        assertEquals(1,both.grossIssues().get(3L));assertEquals(1,both.stockCents());
        assertEquals(0,both.grossIssues().get(3L)-first.grossIssues().get(3L));assertEquals(1,both.stockCents()-first.stockCents());
        assertTrue(calculate(0,0,events,Map.of(1L,0L,2L,0L)).complete());
    }
    @Test void repricingAfterLoanAndPartialReturnRecomputesGrossAndReturn() {
        List<Event> events=List.of(new Receipt(1,1000,null),new Issue(2,2000,true),new Return(3,1000,2),new Issue(4,500,false));
        var before=calculate(1000,100,events,Map.of());var after=calculate(1000,100,events,Map.of(1L,101L));
        assertFalse(before.complete());assertTrue(after.complete());assertEquals(500,after.stockQuantity());
        assertEquals(201,after.grossIssues().get(2L));assertEquals(101,after.returns().get(3L).cents());
        assertEquals(51,after.grossIssues().get(4L));assertEquals(50,after.stockCents());
        long correction=(after.stockCents()-before.stockCents())+
            (after.outstandingIssues().get(2L)-before.outstandingIssues().get(2L))+
            (after.outstandingIssues().get(4L)-before.outstandingIssues().get(4L));
        assertEquals(101,correction);
        var delta=difference(before,after);assertEquals(java.math.BigInteger.valueOf(101),delta.netCents());
        assertEquals(101,delta.grossIssues().get(2L));assertEquals(51,delta.returns().get(3L).cents());
        assertEquals(50,delta.outstandingIssues().get(2L));assertEquals(26,delta.outstandingIssues().get(4L));assertEquals(25,delta.stockCents());
        var undo=difference(after,before);assertEquals(java.math.BigInteger.valueOf(-101),undo.netCents());
        assertEquals(-25,undo.stockCents());assertEquals(-51,undo.returns().get(3L).cents());
        assertEquals(java.math.BigInteger.ZERO,difference(after,after).netCents());
    }
    @Test void multiplePricesCanBeAppliedInEitherOrderWithoutDoublePosting() {
        List<Event> events=List.of(new Receipt(1,3,null),new Receipt(2,2,null),new Receipt(3,5,27L),
            new Issue(4,6,true),new Return(5,2,4),new Issue(6,3,false));
        var base=calculate(0,0,events,Map.of());var a=calculate(0,0,events,Map.of(1L,2L));
        var b=calculate(0,0,events,Map.of(2L,9L));var both=calculate(0,0,events,Map.of(1L,2L,2L,9L));
        assertFalse(base.complete());assertFalse(a.complete());assertTrue(both.complete());
        var direct=difference(base,both);var a1=difference(base,a);var a2=difference(a,both);var b1=difference(base,b);var b2=difference(b,both);
        assertEquals(java.math.BigInteger.valueOf(11),direct.netCents());
        assertEquals(direct.netCents(),a1.netCents().add(a2.netCents()));assertEquals(direct.netCents(),b1.netCents().add(b2.netCents()));
        assertEquals(direct.stockCents(),a1.stockCents()+a2.stockCents());assertEquals(direct.stockCents(),b1.stockCents()+b2.stockCents());
        for(long id:direct.grossIssues().keySet()) {
            assertEquals(direct.grossIssues().get(id),a1.grossIssues().get(id)+a2.grossIssues().get(id));
            assertEquals(direct.grossIssues().get(id),b1.grossIssues().get(id)+b2.grossIssues().get(id));
            assertEquals(direct.outstandingIssues().get(id),a1.outstandingIssues().get(id)+a2.outstandingIssues().get(id));
        }
        for(long id:direct.returns().keySet()) {
            assertEquals(direct.returns().get(id).cents(),a1.returns().get(id).cents()+a2.returns().get(id).cents());
            assertEquals(direct.returns().get(id).cents(),b1.returns().get(id).cents()+b2.returns().get(id).cents());
        }
        assertEquals(java.math.BigInteger.ZERO,difference(both,both).netCents());
    }
    @Test void explicitFixedReturnCorrectionCanResolvePendingPriceWithoutChangingOriginalHistory() {
        List<Event> history=List.of(new Receipt(1,2000,null),new Issue(2,1000,true),new FixedReturn(3,1000,2,0));
        var before=calculate(0,0,history,Map.of());assertFalse(before.complete());assertThrows(IllegalArgumentException.class,()->calculate(0,0,history,Map.of(1L,2000L)));
        var corrected=calculate(0,0,history,Map.of(1L,2000L),Map.of(3L,1000L));assertTrue(corrected.complete());assertEquals(2000,corrected.stockCents());assertEquals(1000,corrected.grossIssues().get(2L));assertEquals(1000,corrected.returns().get(3L).cents());assertEquals(0,corrected.outstandingIssues().get(2L));
        var delta=difference(before,corrected);assertEquals(java.math.BigInteger.valueOf(2000),delta.netCents());assertEquals(2000,delta.stockCents());assertEquals(1000,delta.grossIssues().get(2L));assertEquals(1000,delta.returns().get(3L).cents());assertEquals(0,((FixedReturn)history.get(2)).cents());
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,history,Map.of(1L,2000L),Map.of(3L,0L)));
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,history,Map.of(1L,2000L),Map.of(2L,1000L)));
    }
    @Test void correctingPartialFixedReturnRecomputesLaterWeightedIssuesWithoutInventingValue() {
        List<Event> history=List.of(new Receipt(1,2000,2000L),new Issue(2,1000,true),new FixedReturn(3,500,2,400),new Issue(4,500,false));
        var before=calculate(0,0,history,Map.of());var after=calculate(0,0,history,Map.of(),Map.of(3L,500L));var delta=difference(before,after);
        assertEquals(933,before.stockCents());assertEquals(1000,after.stockCents());assertEquals(67,delta.stockCents());assertEquals(100,delta.returns().get(3L).cents());assertEquals(-100,delta.outstandingIssues().get(2L));assertEquals(33,delta.outstandingIssues().get(4L));assertEquals(java.math.BigInteger.ZERO,delta.netCents());
        assertEquals(400,((FixedReturn)history.get(2)).cents());
    }
    @Test void fixedReturnOverrideRequiresKnownValidMovementAndValue() {
        List<Event> history=List.of(new Receipt(1,2000,2000L),new Issue(2,1000,true),new FixedReturn(3,500,2,400));
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,history,Map.of(),Map.of(99L,1L)));
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,history,Map.of(),Map.of(3L,-1L)));
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,history,Map.of(),Map.of(3L,1001L)));
        var mutable=new java.util.HashMap<Long,Long>();mutable.put(3L,500L);var result=calculate(0,0,history,Map.of(),mutable);mutable.put(3L,0L);assertEquals(500,result.returns().get(3L).cents());
    }
    @Test void explicitManualReturnStaysFixedWhenSourcePriceChanges() {
        List<Event> events=List.of(new Receipt(1,2000,null),new Issue(2,1000,true),new FixedReturn(3,500,2,400));
        var initial=calculate(0,0,events,Map.of(1L,2000L));var higher=calculate(0,0,events,Map.of(1L,2500L));
        assertEquals(400,initial.returns().get(3L).cents());assertEquals(400,higher.returns().get(3L).cents());
        var delta=difference(initial,higher);assertEquals(0,delta.returns().get(3L).cents());
        assertEquals(250,delta.stockCents());assertEquals(250,delta.outstandingIssues().get(2L));
        assertEquals(java.math.BigInteger.valueOf(500),delta.netCents());
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,events,Map.of(1L,600L)));
    }
    @Test void fixedThenProportionalReturnRemainConsistentAcrossRepricing() {
        List<Event> events=List.of(new Receipt(1,2000,null),new Issue(2,1000,true),new FixedReturn(3,500,2,400),
            new Issue(4,1000,true),new Return(5,500,4));
        var before=calculate(0,0,events,Map.of(1L,2000L));var after=calculate(0,0,events,Map.of(1L,2500L));
        assertEquals(934,before.stockCents());assertEquals(1100,after.stockCents());
        assertEquals(400,after.returns().get(3L).cents());assertEquals(550,after.returns().get(5L).cents());
        var delta=difference(before,after);assertEquals(166,delta.stockCents());
        assertEquals(250,delta.outstandingIssues().get(2L));assertEquals(84,delta.outstandingIssues().get(4L));
        assertEquals(0,delta.returns().get(3L).cents());assertEquals(83,delta.returns().get(5L).cents());
        assertEquals(java.math.BigInteger.valueOf(500),delta.netCents());
    }
    @Test void oldFullManualReturnCannotBeSilentlyRevalued() {
        List<Event> events=List.of(new Receipt(1,1000,100L),new Issue(2,1000,true),new FixedReturn(3,1000,2,100));
        assertTrue(calculate(0,0,events,Map.of()).complete());
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,events,Map.of(1L,200L)));
    }
    @Test void exactReceiptReversalIsRepricedAndRemainsAuditable() {
        List<Event> events=List.of(new Receipt(1,1000,null),new Receipt(2,1000,200L),new Reversal(3,1000,1),new Issue(4,1000,false));
        var before=calculate(0,0,events,Map.of());var after=calculate(0,0,events,Map.of(1L,101L));
        assertFalse(before.complete());assertTrue(after.complete());
        assertEquals(new Reversed(1,101),after.reversals().get(3L));assertEquals(200,after.grossIssues().get(4L));
        var change=difference(before,after);assertEquals(101,change.reversals().get(3L).cents());
        assertEquals(java.math.BigInteger.valueOf(101),change.netCents());assertEquals(0,change.stockCents());
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,List.of(new Receipt(1,1,1L),new Reversal(2,1,1),new Reversal(3,1,1)),Map.of()));
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,List.of(new Receipt(1,2,1L),new Reversal(2,1,1)),Map.of()));
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,List.of(new Reversal(2,1,1)),Map.of()));
    }
    @Test void unsafeRetroactiveReversalFailsRatherThanInventingNegativeStockValue() {
        List<Event> events=List.of(new Receipt(1,1,0L),new Receipt(2,1,null),new Issue(3,1,false),new Reversal(4,1,2));
        assertFalse(calculate(0,0,events,Map.of()).complete());
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,events,Map.of(2L,100L)));
    }
    @Test void explicitAdjustmentsMustNotSilentlyOverdrawOrStrandMoney() {
        var events=List.<Event>of(new Receipt(1,2000,100L),new FixedDecrease(2,1000,30));
        var result=calculate(0,0,events,Map.of());assertEquals(1000,result.stockQuantity());assertEquals(70,result.stockCents());
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,List.of(new Receipt(1,1000,100L),new FixedDecrease(2,1000,0)),Map.of()));
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,List.of(new Receipt(1,1000,100L),new FixedDecrease(2,1000,101)),Map.of()));
    }
    @Test void totalLifetimeTurnoverMayExceedSingleBalanceLimit() {
        long max=9007199254740991L;
        List<Event> events=List.of(new Receipt(1,1,max),new Issue(2,1,false),new Receipt(3,1,max),new Issue(4,1,false));
        var result=calculate(0,0,events,Map.of());assertEquals(max,result.grossIssues().get(2L));assertEquals(max,result.grossIssues().get(4L));assertEquals(0,result.stockCents());
    }
    @Test void invalidHistoryAndUnknownOverridesAreRejected() {
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,List.of(new Receipt(1,1,1L),new Issue(1,1,false)),Map.of()));
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,List.of(new Receipt(1,1,1L)),Map.of(2L,4L)));
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,List.of(new Receipt(1,1,-1L)),Map.of(1L,4L)));
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,List.of(new Receipt(1,1,1L),new Issue(2,1,false),new Return(3,1,2)),Map.of()));
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,List.of(new Receipt(1,1,1L),new Issue(2,1,true),new Return(3,2,2)),Map.of()));
        assertThrows(IllegalArgumentException.class,()->calculate(0,1,List.of(),Map.of()));
        var one=calculate(0,0,List.of(new Receipt(1,1,null)),Map.of());
        var changed=calculate(0,0,List.of(new Receipt(1,2,null)),Map.of());
        assertThrows(IllegalArgumentException.class,()->difference(one,changed));
        assertThrows(IllegalArgumentException.class,()->calculate(0,0,java.util.Arrays.asList((Event)null),Map.of()));
        var mutable=new java.util.ArrayList<Event>();mutable.add(new Receipt(1,1,null));var saved=calculate(0,0,mutable,Map.of());
        mutable.add(new Receipt(2,1,null));assertEquals(1,saved.history().size());
    }
    @Test void knownPriceReplayMatchesExistingBigDecimalIssueAndReturnRule() {
        var random=new Random(721);
        for(int run=0;run<150;run++) {
            var events=new java.util.ArrayList<Event>();var holds=new java.util.LinkedHashMap<Long,long[]>();
            var gross=new java.util.LinkedHashMap<Long,Long>();var returns=new java.util.LinkedHashMap<Long,Returned>();
            long stock=1000,cents=100,id=1;
            for(int step=0;step<80;step++) {
                int action=random.nextInt(3);
                if(action==0||stock==0&&holds.isEmpty()) {
                    long q=1+random.nextInt(100),value=random.nextInt(100);events.add(new Receipt(id++,q,value));stock+=q;cents+=value;
                } else if(action==1&&stock>0) {
                    long q=1+random.nextInt((int)stock),value=q==stock?cents:java.math.BigDecimal.valueOf(cents).multiply(java.math.BigDecimal.valueOf(q)).divide(java.math.BigDecimal.valueOf(stock),0,java.math.RoundingMode.HALF_UP).longValueExact();
                    long issue=id++;events.add(new Issue(issue,q,true));holds.put(issue,new long[]{q,value});gross.put(issue,value);stock-=q;cents-=value;
                } else if(!holds.isEmpty()) {
                    long issue=holds.keySet().iterator().next();long[] h=holds.get(issue);long q=1+random.nextInt((int)h[0]);
                    long value=q==h[0]?h[1]:java.math.BigDecimal.valueOf(h[1]).multiply(java.math.BigDecimal.valueOf(q)).divide(java.math.BigDecimal.valueOf(h[0]),0,java.math.RoundingMode.HALF_UP).longValueExact();
                    long rid=id++;events.add(new Return(rid,q,issue));returns.put(rid,new Returned(issue,value));h[0]-=q;h[1]-=value;stock+=q;cents+=value;if(h[0]==0)holds.remove(issue);
                }
            }
            var replay=calculate(1000,100,events,Map.of());assertTrue(replay.complete());
            assertEquals(stock,replay.stockQuantity());assertEquals(cents,replay.stockCents());assertEquals(gross,replay.grossIssues());assertEquals(returns,replay.returns());
        }
    }
    @Test void randomSingleSourceLatePricingConservesAndIsDeterministic() {
        var random=new Random(20261121);
        for(int n=0;n<300;n++) {
            var events=new java.util.ArrayList<Event>();events.add(new Receipt(1,5000,null));long stock=5000;long next=2;
            for(int i=0;i<50;i++) {
                if(stock==0||random.nextBoolean()){long q=1+random.nextInt(500);events.add(new Receipt(next++,q,(long)random.nextInt(300)));stock+=q;}
                else {long q=1+random.nextInt((int)stock);events.add(new Issue(next++,q,false));stock-=q;}
            }
            var old=calculate(0,0,events,Map.of());long price=random.nextInt(5000);var priced=calculate(0,0,events,Map.of(1L,price));
            assertTrue(priced.complete());assertEquals(stock,priced.stockQuantity());assertEquals(priced,calculate(0,0,events,Map.of(1L,price)));
            long oldTotal=old.stockCents()+old.outstandingIssues().values().stream().mapToLong(Long::longValue).sum();
            long newTotal=priced.stockCents()+priced.outstandingIssues().values().stream().mapToLong(Long::longValue).sum();
            assertEquals(price,newTotal-oldTotal);
            assertEquals(java.math.BigInteger.valueOf(price),difference(old,priced).netCents());
        }
    }
}
