package com.ruoyi.lab.service;
import static org.junit.jupiter.api.Assertions.*;
import static com.ruoyi.lab.service.BorrowIncidentReplay.*;
import java.math.BigInteger;
import java.util.*;
import org.junit.jupiter.api.Test;
class BorrowIncidentReplayTest {
 @Test void lossDamageAndRepairPreservePhysicalAndFinancialQuantities(){
  var events=List.<Event>of(new Reported(3,101,1000,Kind.DAMAGED),new Reported(4,102,1000,Kind.LOST),new Returned(5,1000),new Resolved(6,101,1000,Resolution.REPAIRED));
  var state=calculate(3000,true,events);assertEquals(0,state.borrowed());assertEquals(2000,state.returned());assertEquals(0,state.damaged());assertEquals(1000,state.lost());assertEquals(1000,state.financiallyUnreturned());
  assertEquals(1000,state.incidents().get(101L).repaired());assertEquals(1000,state.incidents().get(102L).writtenOff());
  // Incident declarations do not post stock. The two real returns (including repair)
  // remain proportional to the economic issue balance, which still includes the lost item.
  var history=List.<WeightedCostReplay.Event>of(new WeightedCostReplay.Receipt(1,3000,null),new WeightedCostReplay.Issue(2,3000,true),new WeightedCostReplay.Return(3,1000,2),new WeightedCostReplay.Return(4,1000,2));
  var missing=WeightedCostReplay.calculate(0,0,history,Map.of());var priced=WeightedCostReplay.calculate(0,0,history,Map.of(1L,1000L));
  assertFalse(missing.complete());assertEquals(333,priced.returns().get(3L).cents());assertEquals(334,priced.returns().get(4L).cents());assertEquals(333,priced.outstandingIssues().get(2L));assertEquals(667,priced.stockCents());
  assertEquals(BigInteger.valueOf(1000),WeightedCostReplay.difference(missing,priced).netCents());
 }
 @Test void historicalBaselinePrecedesNewIncidentEvents(){
  var state=calculate(3000,1000,true,List.of(new Reported(1,9,1000,Kind.DAMAGED),new Returned(2,1000)));
  assertEquals(0,state.borrowed());assertEquals(2000,state.returned());assertEquals(1000,state.damaged());assertEquals(1000,state.financiallyUnreturned());
  assertThrows(IllegalArgumentException.class,()->calculate(3000,4000,true,List.of()));
  assertThrows(IllegalArgumentException.class,()->calculate(3000,500,true,List.of()));
  assertThrows(IllegalArgumentException.class,()->calculate(3000,2000,true,List.of(new Reported(1,9,2000,Kind.LOST))));
 }
 @Test void partialRepairThenWriteoffNeverDuplicatesInventory(){
  var state=calculate(5000,false,List.of(new Reported(10,1,3000,Kind.DAMAGED),new Resolved(11,1,1000,Resolution.REPAIRED),new Resolved(12,1,1000,Resolution.WRITTEN_OFF),new Returned(13,1000)));
  assertEquals(1000,state.borrowed());assertEquals(2000,state.returned());assertEquals(1000,state.damaged());assertEquals(1000,state.lost());assertEquals(3000,state.financiallyUnreturned());
 }
 @Test void legacyFixedReturnRemainsFixedWhileSubsequentLossAndReturnAreRepriced(){
  var state=calculate(3000,true,List.of(new Returned(1,1000),new Reported(2,19,1000,Kind.LOST),new Returned(3,1000)));
  assertEquals(0,state.borrowed());assertEquals(2000,state.returned());assertEquals(1000,state.lost());assertEquals(1000,state.financiallyUnreturned());
  var events=List.<WeightedCostReplay.Event>of(new WeightedCostReplay.Receipt(1,3000,null),new WeightedCostReplay.Issue(2,3000,true),new WeightedCostReplay.FixedReturn(3,1000,2,300),new WeightedCostReplay.Return(4,1000,2));
  var initial=WeightedCostReplay.calculate(0,0,events,Map.of(1L,1001L));var corrected=WeightedCostReplay.calculate(0,0,events,Map.of(1L,1200L));
  assertEquals(300,initial.returns().get(3L).cents());assertEquals(300,corrected.returns().get(3L).cents());assertEquals(351,initial.returns().get(4L).cents());assertEquals(450,corrected.returns().get(4L).cents());
  assertEquals(350,initial.outstandingIssues().get(2L));assertEquals(450,corrected.outstandingIssues().get(2L));assertEquals(BigInteger.valueOf(199),WeightedCostReplay.difference(initial,corrected).netCents());
 }
 @Test void lostOrWrittenOffItemsCanBeFoundOnlyAgainstTheirOwnLossEvent(){
  var direct=calculate(2000,true,List.of(new Reported(1,100,2000,Kind.LOST),new Resolved(2,200,100,1000,Resolution.FOUND)));
  assertEquals(1000,direct.returned());assertEquals(1000,direct.lost());assertEquals(1000,direct.lossLots().get(100L).open());assertEquals(1000,direct.financiallyUnreturned());
  var written=calculate(2000,true,List.of(new Reported(1,101,2000,Kind.DAMAGED),new Resolved(2,201,101,2000,Resolution.WRITTEN_OFF),new Resolved(3,301,201,1000,Resolution.FOUND)));
  assertEquals(1000,written.returned());assertEquals(1000,written.lost());assertEquals(1000,written.lossLots().get(201L).open());assertEquals(0,written.damaged());
  assertThrows(IllegalArgumentException.class,()->calculate(2000,true,List.of(new Reported(1,101,2000,Kind.DAMAGED),new Resolved(2,201,101,2000,Resolution.WRITTEN_OFF),new Resolved(3,301,101,1000,Resolution.FOUND))));
  assertThrows(IllegalArgumentException.class,()->calculate(2000,true,List.of(new Reported(1,100,1000,Kind.LOST),new Resolved(2,200,100,2000,Resolution.FOUND))));
  var history=List.<WeightedCostReplay.Event>of(new WeightedCostReplay.Receipt(1,2000,null),new WeightedCostReplay.Issue(2,2000,true),new WeightedCostReplay.Return(3,1000,2));
  var missing=WeightedCostReplay.calculate(0,0,history,Map.of());var priced=WeightedCostReplay.calculate(0,0,history,Map.of(1L,2000L));assertFalse(missing.complete());assertEquals(1000,priced.stockCents());assertEquals(1000,priced.outstandingIssues().get(2L));
 }
 @Test void multipleWriteoffLotsRemainSeparatelyTraceable(){
  var history=List.<Event>of(new Reported(1,100,3000,Kind.DAMAGED),new Resolved(2,201,100,1000,Resolution.WRITTEN_OFF),new Resolved(3,202,100,1000,Resolution.WRITTEN_OFF),new Resolved(4,301,201,1000,Resolution.FOUND));
  var state=calculate(3000,true,history);assertEquals(1000,state.returned());assertEquals(1000,state.damaged());assertEquals(1000,state.lost());assertEquals(0,state.lossLots().get(201L).open());assertEquals(1000,state.lossLots().get(202L).open());
  var duplicate=new ArrayList<Event>(history);duplicate.add(new Resolved(5,302,201,1000,Resolution.FOUND));assertThrows(IllegalArgumentException.class,()->calculate(3000,true,duplicate));
 }
 @Test void invalidOrderDuplicationOverReturnAndLostRepairAreRejected(){
  assertThrows(IllegalArgumentException.class,()->calculate(1000,true,List.of(new Reported(2,1,1000,Kind.LOST),new Returned(3,1000))));
  assertThrows(IllegalArgumentException.class,()->calculate(1000,true,List.of(new Reported(2,1,1000,Kind.LOST),new Resolved(3,1,1000,Resolution.REPAIRED))));
  assertThrows(IllegalArgumentException.class,()->calculate(2000,true,List.of(new Reported(2,1,1000,Kind.DAMAGED),new Reported(3,1,1000,Kind.DAMAGED))));
  assertThrows(IllegalArgumentException.class,()->calculate(2000,true,List.of(new Reported(2,1,1000,Kind.DAMAGED),new Resolved(3,1,2000,Resolution.REPAIRED))));
  assertThrows(IllegalArgumentException.class,()->calculate(2000,true,List.of(new Returned(2,500))));
  assertThrows(IllegalArgumentException.class,()->calculate(2000,false,List.of(new Returned(3,1),new Returned(2,1))));
 }
 @Test void randomizedValidSequencesConserveEveryUnit(){
  Random random=new Random(19);for(int trial=0;trial<250;trial++){
   long total=100,version=0,next=1;var events=new ArrayList<Event>();
   for(int step=0;step<100;step++){
    var state=calculate(total,false,events);var open=state.incidents().entrySet().stream().filter(e->e.getValue().openDamage()>0).toList();int action=random.nextInt(4);
    if(action==0&&state.borrowed()>0)events.add(new Returned(++version,1+random.nextInt((int)state.borrowed())));
    else if(action<3&&state.borrowed()>0)events.add(new Reported(++version,next++,1+random.nextInt((int)state.borrowed()),action==1?Kind.DAMAGED:Kind.LOST));
    else if(!open.isEmpty()){var selected=open.get(random.nextInt(open.size()));events.add(new Resolved(++version,selected.getKey(),1+random.nextInt((int)selected.getValue().openDamage()),random.nextBoolean()?Resolution.REPAIRED:Resolution.WRITTEN_OFF));}
    var now=calculate(total,false,events);assertEquals(total,now.borrowed()+now.returned()+now.damaged()+now.lost());assertEquals(total-now.returned(),now.financiallyUnreturned());
   }
  }
 }
}
