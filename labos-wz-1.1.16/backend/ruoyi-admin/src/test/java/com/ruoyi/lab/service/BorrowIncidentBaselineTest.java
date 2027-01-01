package com.ruoyi.lab.service;
import static org.junit.jupiter.api.Assertions.*;
import static com.ruoyi.lab.service.BorrowIncidentBaseline.*;
import java.util.*;
import org.junit.jupiter.api.Test;
class BorrowIncidentBaselineTest {
 @Test void oldReturnsEstablishVerifiedBaselineBeforeNewEvents(){
  var baseline=build(3000,20,50,List.of("A","B","C"),List.of(new HistoricalReturn(30,1000,List.of("B"))));
  assertEquals(1000,baseline.returnedQty());assertEquals(List.of("B"),baseline.returnedUnits());assertEquals(50,baseline.cutoff());
  var after=BorrowIncidentUnitReplay.calculate(List.of("A","B","C"),baseline.returnedUnits(),List.of(new BorrowIncidentUnitReplay.Reported(1,7,List.of("A"),BorrowIncidentReplay.Kind.LOST),new BorrowIncidentUnitReplay.Returned(2,List.of("C"))));
  assertEquals(0,after.quantities().borrowed());assertEquals(2000,after.quantities().returned());assertEquals(1000,after.quantities().lost());
 }
 @Test void ambiguousOldUnitHistoryIsRejectedRatherThanGuessed(){
  assertThrows(IllegalArgumentException.class,()->build(2000,10,50,List.of("A","B"),List.of(new HistoricalReturn(20,1000,List.of()))));
  assertThrows(IllegalArgumentException.class,()->build(2000,10,50,List.of("A","B"),List.of(new HistoricalReturn(20,1000,List.of("C")))));
  assertThrows(IllegalArgumentException.class,()->build(2000,10,50,List.of("A","B"),List.of(new HistoricalReturn(20,1000,List.of("A")),new HistoricalReturn(30,1000,List.of("A")))));
  assertThrows(IllegalArgumentException.class,()->build(2000,10,50,List.of("A"),List.of()));
 }
 @Test void databaseBaselineCannotBeInspectedWithoutTransaction(){
  var store=new BorrowIncidentBaselineStore(new MaterialPosting(null,null,null));assertThrows(IllegalStateException.class,()->store.inspectLocked(1));
 }
 @Test void unorderedFutureAndOverReturnedHistoryIsRejected(){
  assertThrows(IllegalArgumentException.class,()->build(3000,10,50,null,List.of(new HistoricalReturn(30,1000,List.of()),new HistoricalReturn(20,1000,List.of()))));
  assertThrows(IllegalArgumentException.class,()->build(3000,10,50,null,List.of(new HistoricalReturn(51,1000,List.of()))));
  assertThrows(IllegalArgumentException.class,()->build(3000,10,50,null,List.of(new HistoricalReturn(20,3001,List.of()))));
  assertThrows(IllegalArgumentException.class,()->build(3000,10,50,null,List.of(new HistoricalReturn(20,1000,List.of("A")))));
 }
}
