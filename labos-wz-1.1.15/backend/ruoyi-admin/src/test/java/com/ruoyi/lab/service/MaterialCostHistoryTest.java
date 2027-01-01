package com.ruoyi.lab.service;

import static org.junit.jupiter.api.Assertions.*;
import static org.mockito.ArgumentMatchers.*;
import static org.mockito.Mockito.*;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;
import org.springframework.jdbc.core.JdbcTemplate;

class MaterialCostHistoryTest {
    private JdbcTemplate fixture(long issuedCents,String issueSource) {
        JdbcTemplate db=mock(JdbcTemplate.class);
        doAnswer(invocation->{
            String sql=invocation.getArgument(0);
            if(sql.startsWith("SELECT qty_m,amount_cents FROM lab_stock"))return List.of(Map.of("qty_m",1L,"amount_cents",101L-issuedCents));
            if(sql.startsWith("SELECT id,qty_m,amount_cents,source FROM lab_movement"))return List.of(
                Map.of("id",10L,"qty_m",2L,"amount_cents",101L,"source","receipt:1"),
                Map.of("id",11L,"qty_m",-1L,"amount_cents",-issuedCents,"source",issueSource));
            if(sql.startsWith("SELECT id,type,qty_m,amount_cents,original_id"))return List.of(Map.of("id",1L,"type","acceptance","qty_m",2L,"amount_cents",101L));
            if(sql.startsWith("SELECT DISTINCT i.id"))return List.of(Map.of("id",2L,"stock_id",1L,"qty_m",1L,"status","issued"));
            if(sql.startsWith("SELECT issue_id,stock_id,qty_m"))return List.of(Map.of("issue_id",2L,"stock_id",1L,"qty_m",1L,"amount_cents",issuedCents,"movement_id",11L));
            return List.of();
        }).when(db).queryForList(anyString(),any(Object[].class));return db;
    }
    // Exact pre-override record shape used to hash existing idempotency requests.
    record OriginalPriceInput(long stockId,long receiptId,long stockVersion,long priceVersion,long amountCents,String reason) {}
    @Test void pendingOpeningAndReceiptAreDistinctSourcesAndCanBeReplayed() {
        var stock=Map.<String,Object>of("qty_m",1500L,"amount_cents",0L);
        var movements=List.<Map<String,Object>>of(Map.of("id",10L,"qty_m",2000L,"amount_cents",0L,"source","opening:3:1"),Map.of("id",11L,"qty_m",1000L,"amount_cents",0L,"source","receipt:1"),Map.of("id",12L,"qty_m",-2000L,"amount_cents",0L,"source","issue:2:1"),Map.of("id",13L,"qty_m",500L,"amount_cents",0L,"source","adjustment:4"));
        var opening=List.<Map<String,Object>>of(Map.of("id",1L,"opening_id",3L,"qty_m",2000L,"amount_cents",0L,"movement_id",10L,"amount_pending",true));
        var receipts=List.<Map<String,Object>>of(Map.of("id",1L,"type","acceptance","qty_m",1000L,"amount_cents",0L));
        var openingPrice=new java.util.LinkedHashMap<String,Object>();openingPrice.put("receipt_id",-1L);openingPrice.put("opening_movement_id",10L);openingPrice.put("state","pending");openingPrice.put("amount_cents",null);openingPrice.put("version",1);openingPrice.put("actor_id",null);
        var receiptPrice=new java.util.LinkedHashMap<String,Object>(openingPrice);receiptPrice.put("receipt_id",1L);receiptPrice.remove("opening_movement_id");
        var issues=List.<Map<String,Object>>of(Map.of("id",2L,"stock_id",1L,"qty_m",2000L,"status","issued"));
        var items=List.<Map<String,Object>>of(Map.of("issue_id",2L,"stock_id",1L,"qty_m",2000L,"amount_cents",0L,"movement_id",12L));
        var adjustments=List.<Map<String,Object>>of(Map.of("id",4L,"kind","return","direction","increase","qty_m",500L,"amount_cents",0L,"issue_id",2L,"movement_id",13L,"return_cost_mode","proportional"));
        var rows=new MaterialCostHistory.Rows(stock,movements,receipts,List.of(openingPrice,receiptPrice),List.of(),List.of(),adjustments,opening,issues,items);
        var before=MaterialCostHistory.inspectRows(1,rows);assertFalse(before.replay().complete());assertEquals(java.util.Set.of(10L,11L),before.replay().missingReceiptPrices());
        assertEquals(10L,before.receiptMovements().get(-1L));assertEquals(11L,before.receiptMovements().get(1L));
        var openingPreview=MaterialCostHistory.preview(before,-1L,1200L,Map.of());assertFalse(openingPreview.complete());assertEquals(10L,openingPreview.sourceMovementId());assertEquals(java.math.BigInteger.valueOf(1200),openingPreview.change().netCents());
        var receiptPreview=MaterialCostHistory.preview(before,1L,800L,Map.of());assertEquals(11L,receiptPreview.sourceMovementId());assertEquals(java.math.BigInteger.valueOf(800),receiptPreview.change().netCents());
        var confirmed=new java.util.LinkedHashMap<String,Object>(openingPrice);confirmed.put("state","confirmed");confirmed.put("amount_cents",1200L);confirmed.put("version",2);confirmed.put("actor_id",1L);
        var event=new java.util.LinkedHashMap<String,Object>();event.put("id",20L);event.put("receipt_id",-1L);event.put("version",2L);event.put("previous_cents",null);event.put("amount_cents",1200L);event.put("actor_id",1L);event.put("through_movement_id",13L);
        var corrections=new java.util.ArrayList<Map<String,Object>>();corrections.add(Map.of("repricing_id",20L,"movement_id",10L,"delta_cents",1200L));
        openingPreview.change().grossIssues().forEach((id,value)->{if(value!=0)corrections.add(Map.of("repricing_id",20L,"movement_id",id,"delta_cents",-value));});
        openingPreview.change().returns().forEach((id,value)->{if(value.cents()!=0)corrections.add(Map.of("repricing_id",20L,"movement_id",id,"delta_cents",value.cents()));});
        var pricedStock=Map.<String,Object>of("qty_m",1500L,"amount_cents",openingPreview.change().stockCents());
        var priced=new MaterialCostHistory.Rows(pricedStock,movements,receipts,List.of(confirmed,receiptPrice),List.of(event),corrections,adjustments,opening,issues,items);
        var after=MaterialCostHistory.inspectRows(1,priced);assertFalse(after.replay().complete());assertEquals(java.util.Set.of(11L),after.replay().missingReceiptPrices());assertEquals(1200L,after.confirmedPrices().get(10L));
        var receiptAfter=MaterialCostHistory.preview(after,1L,800L,Map.of());assertEquals(java.math.BigInteger.valueOf(800),receiptAfter.change().netCents());
        var confirmedReceipt=new java.util.LinkedHashMap<String,Object>(receiptPrice);confirmedReceipt.put("state","confirmed");confirmedReceipt.put("amount_cents",800L);confirmedReceipt.put("version",2);confirmedReceipt.put("actor_id",1L);
        var secondEvent=new java.util.LinkedHashMap<String,Object>();secondEvent.put("id",21L);secondEvent.put("receipt_id",1L);secondEvent.put("version",2L);secondEvent.put("previous_cents",null);secondEvent.put("amount_cents",800L);secondEvent.put("actor_id",1L);secondEvent.put("through_movement_id",13L);
        var bothCorrections=new java.util.ArrayList<>(corrections);bothCorrections.add(Map.of("repricing_id",21L,"movement_id",11L,"delta_cents",800L));
        receiptAfter.change().grossIssues().forEach((id,value)->{if(value!=0)bothCorrections.add(Map.of("repricing_id",21L,"movement_id",id,"delta_cents",-value));});
        receiptAfter.change().returns().forEach((id,value)->{if(value.cents()!=0)bothCorrections.add(Map.of("repricing_id",21L,"movement_id",id,"delta_cents",value.cents()));});
        var finalStock=Map.<String,Object>of("qty_m",1500L,"amount_cents",openingPreview.change().stockCents()+receiptAfter.change().stockCents());
        var both=new MaterialCostHistory.Rows(finalStock,movements,receipts,List.of(confirmed,confirmedReceipt),List.of(event,secondEvent),bothCorrections,adjustments,opening,issues,items);
        var complete=MaterialCostHistory.inspectRows(1,both);assertTrue(complete.replay().complete());assertEquals(Map.of(10L,1200L,11L,800L),complete.confirmedPrices());
        var wrongCorrections=new java.util.ArrayList<>(bothCorrections);wrongCorrections.remove(wrongCorrections.size()-1);
        var incomplete=new MaterialCostHistory.Rows(finalStock,movements,receipts,List.of(confirmed,confirmedReceipt),List.of(event,secondEvent),wrongCorrections,adjustments,opening,issues,items);
        assertThrows(IllegalArgumentException.class,()->MaterialCostHistory.inspectRows(1,incomplete));
        var zero=new java.util.LinkedHashMap<String,Object>(confirmed);zero.put("amount_cents",0L);
        var zeroEvent=new java.util.LinkedHashMap<String,Object>(event);zeroEvent.put("amount_cents",0L);
        var zeroRows=new MaterialCostHistory.Rows(stock,movements,receipts,List.of(zero,receiptPrice),List.of(zeroEvent),List.of(),adjustments,opening,issues,items);
        var zeroResult=MaterialCostHistory.inspectRows(1,zeroRows);assertEquals(Map.of(10L,0L),zeroResult.confirmedPrices());assertEquals(java.util.Set.of(11L),zeroResult.replay().missingReceiptPrices());
        var tampered=new java.util.HashMap<>(opening.getFirst());tampered.put("amount_cents",1L);
        var invalid=new MaterialCostHistory.Rows(stock,movements,receipts,List.of(openingPrice,receiptPrice),List.of(),List.of(),adjustments,List.of(tampered),issues,items);
        assertThrows(IllegalArgumentException.class,()->MaterialCostHistory.inspectRows(1,invalid));
    }
    @Test void legacyPriceIdempotencyPayloadRemainsByteIdentical() {
        var old=new OriginalPriceInput(11,12,13,14,1500,"历史确认");
        var compatible=new MaterialPriceTransaction.LegacyInput(11,12,13,14,1500,"历史确认");
        assertEquals(com.alibaba.fastjson2.JSON.toJSONString(old),com.alibaba.fastjson2.JSON.toJSONString(compatible));
    }
    @Test void knownHistoryReplaysWithoutWriting() {
        var db=fixture(51,"issue:2:1");var result=new MaterialCostHistory(db).inspect(1);
        assertEquals(50,result.replay().stockCents());assertEquals(51,result.replay().grossIssues().get(11L));
        verify(db,never()).update(anyString(),any(Object[].class));
    }
    @Test void counterfactualPreviewIsReadOnlyAndDetectsUnsafeInput() {
        var db=fixture(51,"issue:2:1");var history=new MaterialCostHistory(db);
        var preview=history.preview(1,1,201);assertEquals(101,preview.currentCents());
        assertEquals(java.math.BigInteger.valueOf(100),preview.change().netCents());
        assertEquals(50,preview.change().stockCents());assertEquals(50,preview.change().grossIssues().get(11L));
        assertThrows(IllegalArgumentException.class,()->history.preview(1,1,-1));
        assertThrows(IllegalArgumentException.class,()->history.preview(1,99,1));
        verify(db,never()).update(anyString(),any(Object[].class));
    }
    @Test void eventBoundaryExcludesLaterPendingReceipts() {
        JdbcTemplate db=mock(JdbcTemplate.class);
        var pending=new java.util.LinkedHashMap<String,Object>();pending.put("receipt_id",2L);pending.put("state","pending");pending.put("amount_cents",null);pending.put("version",1);pending.put("actor_id",null);
        var confirmed=new java.util.LinkedHashMap<String,Object>();confirmed.put("receipt_id",1L);confirmed.put("state","confirmed");confirmed.put("amount_cents",200L);confirmed.put("version",2);confirmed.put("actor_id",1L);
        var priceEvent=new java.util.LinkedHashMap<String,Object>();priceEvent.put("id",100L);priceEvent.put("receipt_id",1L);priceEvent.put("version",2);priceEvent.put("previous_cents",null);priceEvent.put("amount_cents",200L);priceEvent.put("actor_id",1L);priceEvent.put("through_movement_id",11L);
        doAnswer(invocation->{String sql=invocation.getArgument(0);
            if(sql.startsWith("SELECT qty_m,amount_cents FROM lab_stock"))return List.of(Map.of("qty_m",2L,"amount_cents",100L));
            if(sql.startsWith("SELECT id,qty_m,amount_cents,source FROM lab_movement"))return List.of(Map.of("id",10L,"qty_m",2L,"amount_cents",0L,"source","receipt:1"),Map.of("id",11L,"qty_m",-1L,"amount_cents",0L,"source","issue:3:1"),Map.of("id",12L,"qty_m",1L,"amount_cents",0L,"source","receipt:2"));
            if(sql.startsWith("SELECT id,type,qty_m,amount_cents,original_id"))return List.of(Map.of("id",1L,"type","acceptance","qty_m",2L,"amount_cents",0L),Map.of("id",2L,"type","acceptance","qty_m",1L,"amount_cents",0L));
            if(sql.startsWith("SELECT receipt_id,state,amount_cents,version"))return List.of(confirmed,pending);
            if(sql.startsWith("SELECT id,receipt_id,version,previous_cents"))return List.of(priceEvent);
            if(sql.startsWith("SELECT repricing_id,movement_id,delta_cents"))return List.of(Map.of("repricing_id",100L,"movement_id",10L,"delta_cents",200L),Map.of("repricing_id",100L,"movement_id",11L,"delta_cents",-100L));
            if(sql.startsWith("SELECT DISTINCT i.id"))return List.of(Map.of("id",3L,"stock_id",1L,"qty_m",1L,"status","issued"));
            if(sql.startsWith("SELECT issue_id,stock_id,qty_m"))return List.of(Map.of("issue_id",3L,"stock_id",1L,"qty_m",1L,"amount_cents",0L,"movement_id",11L));
            return List.of();
        }).when(db).queryForList(anyString(),any(Object[].class));
        var history=new MaterialCostHistory(db);var result=history.inspect(1);
        assertEquals(100,result.replay().stockCents());assertEquals(java.util.Set.of(12L),result.replay().missingReceiptPrices());
        var preview=history.preview(1,2,100);assertTrue(preview.complete());assertEquals(100,preview.change().stockCents());
        priceEvent.put("through_movement_id",10L);assertThrows(IllegalArgumentException.class,()->history.inspect(1));
        verify(db,never()).update(anyString(),any(Object[].class));
    }
    @Test void explicitFixedReturnCorrectionsAreVerifiedAgainstEachPriceEvent() {
        var stock=Map.<String,Object>of("qty_m",2000L,"amount_cents",2000L);
        var movements=List.<Map<String,Object>>of(Map.of("id",10L,"qty_m",2000L,"amount_cents",0L,"source","receipt:1"),Map.of("id",11L,"qty_m",-1000L,"amount_cents",0L,"source","issue:2:1"),Map.of("id",12L,"qty_m",1000L,"amount_cents",0L,"source","adjustment:7"));
        var receipts=List.<Map<String,Object>>of(Map.of("id",1L,"type","acceptance","qty_m",2000L,"amount_cents",0L));
        var prices=List.<Map<String,Object>>of(Map.of("receipt_id",1L,"state","confirmed","amount_cents",2000L,"version",2L,"actor_id",1L));
        var pricesEvents=List.<Map<String,Object>>of(Map.of("id",100L,"receipt_id",1L,"version",2L,"amount_cents",2000L,"actor_id",1L,"through_movement_id",12L));
        var corrections=List.<Map<String,Object>>of(Map.of("repricing_id",100L,"movement_id",10L,"delta_cents",2000L),Map.of("repricing_id",100L,"movement_id",11L,"delta_cents",-1000L),Map.of("repricing_id",100L,"movement_id",12L,"delta_cents",1000L));
        var adjustments=List.<Map<String,Object>>of(Map.of("id",7L,"kind","return","direction","increase","qty_m",1000L,"amount_cents",0L,"issue_id",2L,"movement_id",12L,"return_cost_mode","fixed"));
        var issues=List.<Map<String,Object>>of(Map.of("id",2L,"stock_id",1L,"qty_m",1000L,"status","issued"));var items=List.<Map<String,Object>>of(Map.of("issue_id",2L,"stock_id",1L,"qty_m",1000L,"amount_cents",0L,"movement_id",11L));
        var override=Map.<String,Object>of("repricing_id",100L,"stock_id",1L,"adjustment_id",7L,"movement_id",12L,"previous_cents",0L,"corrected_cents",1000L);
        var rows=new MaterialCostHistory.Rows(stock,movements,receipts,prices,pricesEvents,corrections,adjustments,List.of(),issues,items,List.of(override));var result=MaterialCostHistory.inspectRows(1,rows);
        assertEquals(2000,result.replay().stockCents());assertEquals(1000,result.replay().returns().get(12L).cents());assertEquals(1000,result.fixedReturnOverrides().get(12L));assertEquals(12,result.fixedAdjustmentMovements().get(7L));
        var missing=new MaterialCostHistory.Rows(stock,movements,receipts,prices,pricesEvents,corrections,adjustments,List.of(),issues,items,List.of());assertThrows(IllegalArgumentException.class,()->MaterialCostHistory.inspectRows(1,missing));
        var tampered=new java.util.HashMap<>(override);tampered.put("corrected_cents",999L);var bad=new MaterialCostHistory.Rows(stock,movements,receipts,prices,pricesEvents,corrections,adjustments,List.of(),issues,items,List.of(tampered));assertThrows(IllegalArgumentException.class,()->MaterialCostHistory.inspectRows(1,bad));
    }
    @Test void hypotheticalFixedReturnAmountsRequireExplicitValidSource() {
        var events=List.<WeightedCostReplay.Event>of(new WeightedCostReplay.Receipt(10,2000,null),new WeightedCostReplay.Issue(11,1000,true),new WeightedCostReplay.FixedReturn(12,1000,11,0));
        var before=WeightedCostReplay.calculate(0,0,events,Map.of(),Map.of());
        var inspected=new MaterialCostHistory.Inspected(1,events,Map.of(1L,10L),Map.of(),Map.of(),Map.of(7L,12L),before);
        var result=MaterialCostHistory.preview(inspected,1,2000,Map.of(7L,1000L));
        assertEquals(2000,result.change().stockCents());
        assertEquals(1000,result.change().returns().get(12L).cents());
        assertThrows(IllegalArgumentException.class,()->MaterialCostHistory.preview(inspected,1,2000,Map.of(8L,1000L)));
        assertThrows(IllegalArgumentException.class,()->MaterialCostHistory.preview(inspected,1,2000,Map.of(7L,0L)));
        assertThrows(IllegalArgumentException.class,()->MaterialCostHistory.preview(inspected,1,2000,Map.of(7L,-1L)));
        assertTrue(inspected.fixedReturnOverrides().isEmpty());
        var corrected=Map.of(12L,1000L);var prices=Map.of(10L,2000L);
        var prior=new MaterialCostHistory.Inspected(1,events,Map.of(1L,10L),prices,corrected,Map.of(7L,12L),WeightedCostReplay.calculate(0,0,events,prices,corrected));
        assertThrows(IllegalArgumentException.class,()->MaterialCostHistory.preview(prior,1,3000,Map.of()));
        assertThrows(IllegalArgumentException.class,()->MaterialCostHistory.preview(prior,1,3000,Map.of(7L,1000L)));
        var next=MaterialCostHistory.preview(prior,1,3000,Map.of(7L,1500L));
        assertEquals(500,next.change().returns().get(12L).cents());
    }
    @Test void mismatchedHistoricalCostsAndUnknownSourcesAreRejected() {
        var badCost=fixture(50,"issue:2:1");assertThrows(IllegalArgumentException.class,()->new MaterialCostHistory(badCost).inspect(1));
        var unknown=fixture(51,"unexpected:2");assertThrows(IllegalArgumentException.class,()->new MaterialCostHistory(unknown).inspect(1));
        var wrongStock=fixture(51,"issue:2:9");assertThrows(IllegalArgumentException.class,()->new MaterialCostHistory(wrongStock).inspect(1));
    }
}
