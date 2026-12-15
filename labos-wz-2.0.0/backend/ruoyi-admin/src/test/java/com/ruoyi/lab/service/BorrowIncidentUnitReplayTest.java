package com.ruoyi.lab.service;
import static org.junit.jupiter.api.Assertions.*;
import static com.ruoyi.lab.service.BorrowIncidentUnitReplay.*;
import java.util.*;
import org.junit.jupiter.api.Test;
class BorrowIncidentUnitReplayTest {
 @Test void exactUnitsFollowLossRepairReturnAndWriteoff(){
  var events=List.<Event>of(new Reported(3,10,List.of("A","B"),BorrowIncidentReplay.Kind.DAMAGED),new Reported(4,11,List.of("C"),BorrowIncidentReplay.Kind.LOST),new Resolved(5,10,List.of("A"),BorrowIncidentReplay.Resolution.REPAIRED),new Resolved(6,10,List.of("B"),BorrowIncidentReplay.Resolution.WRITTEN_OFF),new Returned(7,List.of("D")));
  var state=calculate(List.of("A","B","C","D"),events);assertEquals(Status.RETURNED,state.units().get("A").status());assertEquals(Status.LOST,state.units().get("B").status());assertEquals(Status.LOST,state.units().get("C").status());assertEquals(Status.RETURNED,state.units().get("D").status());assertEquals(2000,state.quantities().returned());assertEquals(2000,state.quantities().lost());assertEquals(0,state.quantities().borrowed());
 }
 @Test void wrongOrRepeatedUnitsCannotBeClosedOrReturned(){
  assertThrows(IllegalArgumentException.class,()->calculate(List.of("A","B"),List.of(new Reported(2,10,List.of("A"),BorrowIncidentReplay.Kind.LOST),new Returned(3,List.of("A")))));
  assertThrows(IllegalArgumentException.class,()->calculate(List.of("A","B"),List.of(new Reported(2,10,List.of("A"),BorrowIncidentReplay.Kind.DAMAGED),new Resolved(3,11,List.of("A"),BorrowIncidentReplay.Resolution.REPAIRED))));
  assertThrows(IllegalArgumentException.class,()->calculate(List.of("A","B"),List.of(new Reported(2,10,List.of("C"),BorrowIncidentReplay.Kind.DAMAGED))));
  assertThrows(IllegalArgumentException.class,()->calculate(List.of("A","B"),List.of(new Returned(2,List.of("A","A")))));
  assertThrows(IllegalArgumentException.class,()->calculate(List.of("A","A"),List.of()));
  assertThrows(IllegalArgumentException.class,()->calculate(List.of("A","B"),List.of(new Reported(2,10,List.of("A"),BorrowIncidentReplay.Kind.DAMAGED),new Reported(3,10,List.of("B"),BorrowIncidentReplay.Kind.DAMAGED))));
 }
 @Test void verifiedHistoricalBaselineCannotBeReturnedOrReportedAgain(){
  var state=calculate(List.of("A","B","C"),List.of("A"),List.of(new Reported(1,5,List.of("B"),BorrowIncidentReplay.Kind.DAMAGED),new Returned(2,List.of("C"))));
  assertEquals(2000,state.quantities().returned());assertEquals(1000,state.quantities().damaged());assertEquals(Status.RETURNED,state.units().get("A").status());
  assertThrows(IllegalArgumentException.class,()->calculate(List.of("A","B"),List.of("A"),List.of(new Reported(1,5,List.of("A"),BorrowIncidentReplay.Kind.LOST))));
  assertThrows(IllegalArgumentException.class,()->calculate(List.of("A","B"),List.of("A","A"),List.of()));
  assertThrows(IllegalArgumentException.class,()->calculate(List.of("A","B"),List.of("C"),List.of()));
 }
 @Test void foundUnitMustMatchItsSpecificLossOrWriteoffEvent(){
  var events=List.<Event>of(new Reported(1,100,List.of("A"),BorrowIncidentReplay.Kind.LOST),new Reported(2,101,List.of("B"),BorrowIncidentReplay.Kind.DAMAGED),new Resolved(3,201,101,List.of("B"),BorrowIncidentReplay.Resolution.WRITTEN_OFF),new Resolved(4,301,201,List.of("B"),BorrowIncidentReplay.Resolution.FOUND),new Resolved(5,302,100,List.of("A"),BorrowIncidentReplay.Resolution.FOUND));
  var state=calculate(List.of("A","B"),events);assertEquals(2000,state.quantities().returned());assertEquals(0,state.quantities().lost());
  assertThrows(IllegalArgumentException.class,()->calculate(List.of("A","B"),List.of(new Reported(1,100,List.of("A"),BorrowIncidentReplay.Kind.LOST),new Resolved(2,200,100,List.of("B"),BorrowIncidentReplay.Resolution.FOUND))));
  assertThrows(IllegalArgumentException.class,()->calculate(List.of("A"),List.of(new Reported(1,100,List.of("A"),BorrowIncidentReplay.Kind.LOST),new Resolved(2,200,100,List.of("A"),BorrowIncidentReplay.Resolution.FOUND),new Resolved(3,201,100,List.of("A"),BorrowIncidentReplay.Resolution.FOUND))));
 }
 @Test void returnedUnitCannotReappearOnSameLoan(){
  assertThrows(IllegalArgumentException.class,()->calculate(List.of("A"),List.of(new Reported(2,10,List.of("A"),BorrowIncidentReplay.Kind.DAMAGED),new Resolved(3,10,List.of("A"),BorrowIncidentReplay.Resolution.REPAIRED),new Returned(4,List.of("A")))));
 }
}
