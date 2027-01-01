package com.ruoyi.lab.service;
import static org.junit.jupiter.api.Assertions.*;
import org.junit.jupiter.api.Test;
import tools.jackson.databind.node.ObjectNode;
class BorrowIncidentBackupValidatorTest {
 private ObjectNode sample(){
  var data=RecordService.JSON.createObjectNode();
  var issue=data.putArray("lab_issue").addObject();issue.put("id",1);issue.put("stock_id",2);issue.put("qty_m",3000);issue.put("status","issued");issue.put("snapshot","{\"usage\":\"borrow\",\"stockSelection\":\"exact-v1\"}");
  var stock=data.putArray("lab_stock").addObject();stock.put("id",2);stock.put("material_id",3);
  var material=data.putArray("lab_material").addObject();material.put("id",3);material.put("tracking_mode","quantity");
  var item=data.putArray("lab_issue_item").addObject();item.put("issue_id",1);item.put("stock_id",2);item.put("qty_m",3000);item.put("movement_id",10);
  var moves=data.putArray("lab_movement");movement(moves.addObject(),10,2,-3000,"issue:1:2");movement(moves.addObject(),15,2,1000,"adjustment:101");movement(moves.addObject(),20,2,1000,"opening:1:1");movement(moves.addObject(),25,2,1000,"adjustment:103");
  var adjustments=data.putArray("lab_stock_adjustment");adjustment(adjustments.addObject(),101,15,"fixed");adjustment(adjustments.addObject(),103,25,"proportional");
  data.putArray("lab_stock_unit");data.putArray("lab_stock_unit_event");
  var t=data.putArray("lab_borrow_tracking").addObject();t.put("issue_id",1);t.put("stock_id",2);t.put("baseline_cutoff_movement_id",20);t.put("baseline_return_qty_m",1000);
  var events=data.putArray("lab_borrow_event");event(events.addObject(),201,1,"damage",null,null,"损坏");event(events.addObject(),202,2,"loss",null,null,"丢失");event(events.addObject(),203,3,"repair",201L,103L,"修复");data.putArray("lab_borrow_event_unit");return data;
 }
 private void movement(ObjectNode n,long id,long stock,long qty,String source){n.put("id",id);n.put("stock_id",stock);n.put("qty_m",qty);n.put("source",source);}
 private void adjustment(ObjectNode n,long id,long move,String mode){n.put("id",id);n.put("issue_id",1);n.put("stock_id",2);n.put("kind","return");n.put("qty_m",1000);n.put("movement_id",move);n.put("return_cost_mode",mode);}
 private void event(ObjectNode n,long id,long seq,String kind,Long report,Long adjustment,String reason){n.put("id",id);n.put("issue_id",1);n.put("sequence",seq);n.put("kind",kind);n.put("qty_m",1000);if(report==null)n.putNull("report_id");else n.put("report_id",report);if(adjustment==null)n.putNull("adjustment_id");else n.put("adjustment_id",adjustment);n.put("reason",reason);n.put("actor_id",1);n.put("created_at","2026-11-22T00:00:00Z");}
 @Test void validJournalUsesRealLegacyAndRepairMovements(){var state=BorrowIncidentBackupValidator.verify(sample()).get(1L).quantities();assertEquals(2000,state.returned());assertEquals(1000,state.lost());assertEquals(0,state.borrowed());}
 @Test void tamperedBaselinesAndUnlinkedReturnsFailClosed(){
  var b=sample();((ObjectNode)b.path("lab_borrow_tracking").get(0)).put("baseline_return_qty_m",0);var badBaseline=b;assertThrows(RuntimeException.class,()->BorrowIncidentBackupValidator.verify(badBaseline));
  b=sample();((ObjectNode)b.path("lab_borrow_event").get(2)).putNull("adjustment_id");var missing=b;assertThrows(RuntimeException.class,()->BorrowIncidentBackupValidator.verify(missing));
  b=sample();((ObjectNode)b.path("lab_borrow_event").get(2)).put("sequence",4);var skipped=b;assertThrows(RuntimeException.class,()->BorrowIncidentBackupValidator.verify(skipped));
  b=sample();((ObjectNode)b.path("lab_stock_adjustment").get(1)).put("return_cost_mode","fixed");var wrongMode=b;assertThrows(RuntimeException.class,()->BorrowIncidentBackupValidator.verify(wrongMode));
 }
 private ObjectNode unitSample(){
  var data=sample();((ObjectNode)data.path("lab_material").get(0)).put("tracking_mode","unit");var units=((ObjectNode)data).withArray("lab_stock_unit");
  for(int index=0;index<3;index++){var u=units.addObject();u.put("id",31+index);u.put("stock_id",2);u.put("code",String.valueOf((char)('A'+index)));u.put("state",index==1?"issued":"in_stock");if(index==1)u.put("exit_movement_id",10);else u.putNull("exit_movement_id");}
  var stockEvents=((ObjectNode)data).withArray("lab_stock_unit_event");for(int index=0;index<3;index++){var e=stockEvents.addObject();e.put("unit_id",31+index);e.put("movement_id",10);e.put("state","issued");}
  var first=stockEvents.addObject();first.put("unit_id",31);first.put("movement_id",15);first.put("state","in_stock");var repaired=stockEvents.addObject();repaired.put("unit_id",33);repaired.put("movement_id",25);repaired.put("state","in_stock");
  var links=((ObjectNode)data).withArray("lab_borrow_event_unit");for(long[] pair:new long[][]{{201,33},{202,32},{203,33}}){var link=links.addObject();link.put("event_id",pair[0]);link.put("unit_id",pair[1]);}return data;
 }
 @Test void exactUnitEventsAreCheckedAgainstReturnMovementsAndCurrentIdentity(){
  var valid=unitSample();var result=BorrowIncidentBackupValidator.verify(valid).get(1L);assertEquals(1000,result.quantities().lost());assertEquals(BorrowIncidentUnitReplay.Status.LOST,result.units().units().get("B").status());
  var wrong=unitSample();((ObjectNode)wrong.path("lab_borrow_event_unit").get(2)).put("unit_id",32);assertThrows(RuntimeException.class,()->BorrowIncidentBackupValidator.verify(wrong));
  var returnedWrong=unitSample();((ObjectNode)returnedWrong.path("lab_stock_unit_event").get(4)).put("unit_id",32);assertThrows(RuntimeException.class,()->BorrowIncidentBackupValidator.verify(returnedWrong));
  var stateWrong=unitSample();((ObjectNode)stateWrong.path("lab_stock_unit").get(1)).put("state","in_stock");assertThrows(RuntimeException.class,()->BorrowIncidentBackupValidator.verify(stateWrong));
 }
 @Test void guestRequestCannotIncludeLostOrDamagedItems(){
  var data=sample();var guest=data.putArray("lab_guest_borrow").addObject();guest.put("issue_id",1);guest.put("status","issued");guest.putNull("return_requested_m");var states=BorrowIncidentBackupValidator.verify(data);BorrowIncidentBackupValidator.verifyGuestPhysical(data,states);
  guest.put("return_requested_m",1000);assertThrows(com.ruoyi.common.exception.ServiceException.class,()->BorrowIncidentBackupValidator.verifyGuestPhysical(data,states));guest.putNull("return_requested_m");guest.put("status","returned");assertThrows(com.ruoyi.common.exception.ServiceException.class,()->BorrowIncidentBackupValidator.verifyGuestPhysical(data,states));
 }
 @Test void crossStockOrUnknownEventUnitsAreRejected(){
  var cross=sample();((ObjectNode)cross.path("lab_movement").get(3)).put("stock_id",9);assertThrows(RuntimeException.class,()->BorrowIncidentBackupValidator.verify(cross));
  var invalidTime=sample();((ObjectNode)invalidTime.path("lab_borrow_event").get(0)).put("created_at","invalid");assertThrows(com.ruoyi.common.exception.ServiceException.class,()->BorrowIncidentBackupValidator.verify(invalidTime));
  var invalidSnapshot=sample();((ObjectNode)invalidSnapshot.path("lab_issue").get(0)).put("snapshot","{");assertThrows(com.ruoyi.common.exception.ServiceException.class,()->BorrowIncidentBackupValidator.verify(invalidSnapshot));
  var unknown=sample();var link=((ObjectNode)unknown).withArray("lab_borrow_event_unit").addObject();link.put("event_id",201);link.put("unit_id",999);assertThrows(RuntimeException.class,()->BorrowIncidentBackupValidator.verify(unknown));
 }
}
