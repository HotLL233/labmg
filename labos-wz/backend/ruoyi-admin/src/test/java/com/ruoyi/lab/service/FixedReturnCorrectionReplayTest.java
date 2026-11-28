package com.ruoyi.lab.service;
import static org.junit.jupiter.api.Assertions.*;
import static com.ruoyi.lab.service.WeightedCostReplay.*;
import static com.ruoyi.lab.service.FixedReturnCorrectionReplay.*;
import java.util.*;
import org.junit.jupiter.api.Test;
class FixedReturnCorrectionReplayTest {
 private List<Event> history(){return List.of(new Receipt(1,2000,null),new Issue(2,1000,true),new FixedReturn(3,1000,2,0));}
 private PriceEvent first(){return new PriceEvent(1,1,2,null,2000,3,List.of(new ReturnCorrection(3,0,1000)),Map.of(1L,2000L,2L,-1000L,3L,1000L));}
 @Test void explicitCorrectionAndLaterCorrectionReproduceEveryMovement(){
  var second=new PriceEvent(2,1,3,2000L,3000,3,List.of(new ReturnCorrection(3,1000,1500)),Map.of(1L,1000L,2L,-500L,3L,500L));
  var result=verify(history(),List.of(first(),second));assertEquals(3000,result.replay().stockCents());assertEquals(1500,result.replay().returns().get(3L).cents());assertEquals(1500,result.correctedReturns().get(3L));assertEquals(0,((FixedReturn)history().get(2)).cents());
 }
 @Test void samePriceCanHaveAuditedRedistributionIfPriorPriceWasValid(){
  List<Event> h=List.of(new Receipt(1,2000,null),new Issue(2,1000,true),new FixedReturn(3,500,2,0),new Issue(4,500,false));
  // Initial explicit source 2000 with a fixed zero return; issue 4 has value 333.
  var initial=new PriceEvent(1,1,2,null,2000,4,List.of(),Map.of(1L,2000L,2L,-1000L,4L,-333L));
  var correction=new PriceEvent(2,1,3,2000L,2000,4,List.of(new ReturnCorrection(3,0,500)),Map.of(3L,500L,4L,-167L));
  var finalState=verify(h,List.of(initial,correction));assertEquals(1000,finalState.replay().stockCents());assertEquals(500,finalState.replay().returns().get(3L).cents());
 }
 @Test void multiplePendingSourcesAndLaterDownwardCorrectionKeepRoundingAndHistory(){
  List<Event> h=List.of(new Receipt(1,1000,null),new Receipt(2,1000,null),new Issue(3,1000,true),new FixedReturn(4,1000,3,0));
  var first=new PriceEvent(1,1,2,null,1001,4,List.of(new ReturnCorrection(4,0,501)),Map.of(1L,1001L,3L,-501L,4L,501L));
  var second=new PriceEvent(2,2,2,null,999,4,List.of(new ReturnCorrection(4,501,1000)),Map.of(2L,999L,3L,-499L,4L,499L));
  var third=new PriceEvent(3,1,3,1001L,0,4,List.of(new ReturnCorrection(4,1000,500)),Map.of(1L,-1001L,3L,500L,4L,-500L));
  var result=verify(h,List.of(first,second,third));assertEquals(999,result.replay().stockCents());assertEquals(500,result.replay().returns().get(4L).cents());assertEquals(0,result.replay().outstandingIssues().get(3L));
 }
 @Test void multipleFixedReturnsMustAllBeCorrectedWhenTheirSharedIssueIsFullyReturned(){
  List<Event> h=List.of(new Receipt(1,3000,null),new Issue(2,2000,true),new FixedReturn(3,1000,2,0),new FixedReturn(4,1000,2,0));
  var event=new PriceEvent(1,1,2,null,3000,4,List.of(new ReturnCorrection(3,0,1000),new ReturnCorrection(4,0,1000)),Map.of(1L,3000L,2L,-2000L,3L,1000L,4L,1000L));
  var result=verify(h,List.of(event));assertEquals(3000,result.replay().stockCents());assertEquals(0,result.replay().outstandingIssues().get(2L));
  var incomplete=new PriceEvent(1,1,2,null,3000,4,List.of(new ReturnCorrection(3,0,1000)),Map.of(1L,3000L,2L,-2000L,3L,1000L));assertThrows(IllegalArgumentException.class,()->verify(h,List.of(incomplete)));
 }
 @Test void tamperingOrMissingExplicitCorrectionFailsClosed(){
  assertThrows(IllegalArgumentException.class,()->verify(history(),List.of(new PriceEvent(1,1,2,null,2000,3,List.of(),Map.of()))));
  assertThrows(IllegalArgumentException.class,()->verify(history(),List.of(new PriceEvent(1,1,2,null,2000,3,List.of(new ReturnCorrection(3,0,1000)),Map.of(1L,2000L,2L,-999L,3L,999L)))));
  assertThrows(IllegalArgumentException.class,()->verify(history(),List.of(new PriceEvent(1,1,2,null,2000,3,List.of(new ReturnCorrection(3,1,1000)),Map.of(1L,2000L,2L,-1000L,3L,1000L)))));
  assertThrows(IllegalArgumentException.class,()->verify(history(),List.of(new PriceEvent(1,1,2,null,2000,2,List.of(new ReturnCorrection(3,0,1000)),Map.of()))));
  assertThrows(IllegalArgumentException.class,()->verify(history(),List.of(first(),new PriceEvent(2,1,3,1900L,3000,3,List.of(new ReturnCorrection(3,1000,1500)),Map.of(1L,1000L,2L,-500L,3L,500L)))));
 }
}
