package com.ruoyi.lab.service;
import static org.junit.jupiter.api.Assertions.*;
import static com.ruoyi.lab.service.BorrowIncidentJournal.*;
import java.util.*;
import org.junit.jupiter.api.Test;
class BorrowIncidentJournalTest {
 private static Adjustment returned(long id,long qty,long move,String mode,List<String> codes){return new Adjustment(id,1,2,qty,move,2,qty,"adjustment:"+id,mode,codes);}
 private static Input quantity(List<Adjustment> adjustments,List<Event> events){return new Input(1,2,3000,10,2,-3000,"issue:1:2",20,2,1000,false,List.of(),adjustments,events);}
 @Test void verifiedLegacyLossRepairAndReturnConserveQuantities(){
  var rows=List.of(returned(101,1000,15,"fixed",List.of()),returned(102,1000,25,"proportional",List.of()),returned(103,1000,26,"proportional",List.of()));
  var events=List.of(new Event(201,1,Kind.DAMAGE,1000,null,null,"损坏",List.of()),new Event(202,2,Kind.RETURN,1000,null,102L,"",List.of()),new Event(203,3,Kind.REPAIR,1000,201L,103L,"修复",List.of()));
  var result=verify(quantity(rows,events));assertEquals(3000,result.quantities().returned());assertEquals(0,result.quantities().borrowed());assertEquals(0,result.quantities().damaged());assertNull(result.units());
 }
 @Test void pendingPriceReplaysActualRepairsButNotLosses(){
  var rows=List.of(returned(101,1000,15,"fixed",List.of()),returned(103,1000,26,"proportional",List.of()));
  var events=List.of(new Event(201,1,Kind.DAMAGE,1000,null,null,"损坏",List.of()),new Event(202,2,Kind.LOSS,1000,null,null,"丢失",List.of()),new Event(203,3,Kind.REPAIR,1000,201L,103L,"修复",List.of()));
  var state=verify(quantity(rows,events)).quantities();assertEquals(2000,state.returned());assertEquals(1000,state.lost());assertEquals(1000,state.financiallyUnreturned());
  var history=List.<WeightedCostReplay.Event>of(new WeightedCostReplay.Receipt(1,3000,null),new WeightedCostReplay.Issue(2,3000,true),new WeightedCostReplay.FixedReturn(3,1000,2,300),new WeightedCostReplay.Return(4,1000,2));
  var before=WeightedCostReplay.calculate(0,0,history,Map.of(1L,1001L));var after=WeightedCostReplay.calculate(0,0,history,Map.of(1L,1200L));
  assertEquals(300,before.returns().get(3L).cents());assertEquals(300,after.returns().get(3L).cents());assertEquals(351,before.returns().get(4L).cents());assertEquals(450,after.returns().get(4L).cents());assertEquals(350,before.outstandingIssues().get(2L));assertEquals(450,after.outstandingIssues().get(2L));assertEquals(java.math.BigInteger.valueOf(199),WeightedCostReplay.difference(before,after).netCents());
 }
 @Test void unitJournalChecksActualReturnMovementsAndUnreturnedIdentity(){
  var units=List.of(new Unit("A","in_stock",null),new Unit("B","issued",10L),new Unit("C","issued",80L));
  var rows=List.of(returned(101,1000,15,"fixed",List.of("A")),returned(102,1000,25,"proportional",List.of("C")));
  var events=List.of(new Event(201,1,Kind.LOSS,1000,null,null,"丢失",List.of("B")),new Event(202,2,Kind.RETURN,1000,null,102L,"",List.of("C")));
  var input=new Input(1,2,3000,10,2,-3000,"issue:1:2",20,2,1000,true,units,rows,events);var state=verify(input);assertEquals(1000,state.quantities().lost());assertEquals(2000,state.quantities().returned());
  var badUnits=List.of(new Unit("A","in_stock",null),new Unit("B","in_stock",null),new Unit("C","in_stock",null));assertThrows(IllegalArgumentException.class,()->verify(new Input(1,2,3000,10,2,-3000,"issue:1:2",20,2,1000,true,badUnits,rows,events)));
  var wrongReturn=List.of(returned(101,1000,15,"fixed",List.of("A")),returned(102,1000,25,"proportional",List.of("B")));assertThrows(IllegalArgumentException.class,()->verify(new Input(1,2,3000,10,2,-3000,"issue:1:2",20,2,1000,true,units,wrongReturn,events)));
 }
 @Test void missingDuplicateOrInventedLinksAreRejected(){
  var prior=returned(101,1000,15,"fixed",List.of());var later=returned(102,1000,25,"proportional",List.of());var ret=new Event(201,1,Kind.RETURN,1000,null,102L,"",List.of());
  assertThrows(IllegalArgumentException.class,()->verify(quantity(List.of(prior,later),List.of())));
  assertThrows(IllegalArgumentException.class,()->verify(quantity(List.of(prior,later),List.of(ret,new Event(202,2,Kind.RETURN,1000,null,102L,"",List.of())))));
  assertThrows(IllegalArgumentException.class,()->verify(quantity(List.of(prior,returned(102,1000,25,"fixed",List.of())),List.of(ret))));
  assertThrows(IllegalArgumentException.class,()->verify(quantity(List.of(prior,later),List.of(new Event(201,2,Kind.RETURN,1000,null,102L,"",List.of())))));
  assertThrows(IllegalArgumentException.class,()->verify(quantity(List.of(prior),List.of(new Event(201,1,Kind.REPAIR,1000,999L,102L,"修复",List.of())))));
  assertThrows(IllegalArgumentException.class,()->verify(quantity(List.of(prior,new Adjustment(102,1,9,1000,25,9,1000,"adjustment:102","proportional",List.of())),List.of(ret))));
 }
}
