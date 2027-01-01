package com.ruoyi.lab.service;
import static org.junit.jupiter.api.Assertions.*;
import org.junit.jupiter.api.Test;
class BorrowIncidentMetricsTest {
 @Test void borrowedAndFinancialBalancesRemainDistinctAcrossRepairAndLoss(){
  var open=BorrowIncidentMetrics.calculate(3000,1000,1000,1000,0,0);assertEquals(0,open.borrowed());assertEquals(1000,open.damaged());assertEquals(1000,open.lost());assertEquals(2000,open.financiallyUnreturned());
  var repaired=BorrowIncidentMetrics.calculate(3000,2000,1000,1000,1000,0);assertEquals(0,repaired.borrowed());assertEquals(0,repaired.damaged());assertEquals(1000,repaired.lost());assertEquals(1000,repaired.financiallyUnreturned());
  var written=BorrowIncidentMetrics.calculate(3000,1000,1000,1000,0,1000);assertEquals(0,written.borrowed());assertEquals(0,written.damaged());assertEquals(2000,written.lost());
 }
 @Test void foundQuantityMovesFromLossToReturnedWithoutReopeningTheLoan(){
  var found=BorrowIncidentMetrics.calculate(2000,1000,2000,0,0,2000,1000);assertEquals(0,found.borrowed());assertEquals(1000,found.lost());assertEquals(1000,found.returned());assertEquals(1000,found.financiallyUnreturned());
  assertThrows(com.ruoyi.common.exception.ServiceException.class,()->BorrowIncidentMetrics.calculate(2000,1000,0,0,0,0,1000));
 }
 @Test void impossibleTotalsAreRejected(){
  assertThrows(com.ruoyi.common.exception.ServiceException.class,()->BorrowIncidentMetrics.calculate(2000,1000,2000,0,0,0));
  assertThrows(com.ruoyi.common.exception.ServiceException.class,()->BorrowIncidentMetrics.calculate(2000,0,1000,0,0,2000));
  assertThrows(com.ruoyi.common.exception.ServiceException.class,()->BorrowIncidentMetrics.calculate(2000,0,0,0,1000,0));
 }
}
