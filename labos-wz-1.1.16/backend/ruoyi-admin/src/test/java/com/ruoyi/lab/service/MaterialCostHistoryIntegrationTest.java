package com.ruoyi.lab.service;

import static org.junit.jupiter.api.Assertions.*;
import java.util.Arrays;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.EnabledIfEnvironmentVariable;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.jdbc.datasource.DataSourceTransactionManager;
import org.springframework.jdbc.datasource.DriverManagerDataSource;
import org.springframework.transaction.TransactionDefinition;
import org.springframework.transaction.support.TransactionTemplate;

/** Explicitly opt-in, read-only verification against a disposable smoke database only. */
@EnabledIfEnvironmentVariable(named="LABOS_COST_REPLAY_ISOLATED",matches="1")
class MaterialCostHistoryIntegrationTest {
    @Test void replayMatchesIsolatedStockAndDoesNotWrite() {
        String url=System.getenv("LABOS_COST_REPLAY_JDBC"),password=System.getenv("LABOS_COST_REPLAY_PASSWORD"),ids=System.getenv("LABOS_COST_REPLAY_IDS");
        assertNotNull(url);assertTrue(url.matches("jdbc:postgresql://127\\.0\\.0\\.1:[0-9]{4,5}/labos"));
        int port=Integer.parseInt(url.substring(url.lastIndexOf(':')+1,url.lastIndexOf('/')));
        assertFalse(java.util.Set.of(5432,55432,6379,56379,8088,18080).contains(port));
        assertNotNull(password);assertNotNull(ids);assertTrue(ids.matches("[1-9][0-9]*(,[1-9][0-9]*)*"));
        String fixedId=System.getenv("LABOS_COST_REPLAY_FIXED_STOCK_ID");if(fixedId!=null)assertTrue(fixedId.matches("[1-9][0-9]*"));
        String previewId=System.getenv("LABOS_COST_REPLAY_PREVIEW_STOCK_ID");if(previewId!=null)assertTrue(previewId.matches("[1-9][0-9]*"));
        var ds=new DriverManagerDataSource(url,"labos_app",password);var jdbc=new JdbcTemplate(ds);
        var tx=new TransactionTemplate(new DataSourceTransactionManager(ds));tx.setReadOnly(true);tx.setIsolationLevel(TransactionDefinition.ISOLATION_REPEATABLE_READ);
        tx.executeWithoutResult(status->{
            int maskedCount=0,hypotheticalCount=0;
            for(long id:Arrays.stream(ids.split(",")).mapToLong(Long::parseLong).toArray()) {
                var inspected=new MaterialCostHistory(jdbc).inspect(id);assertEquals(id,inspected.stockId());
                assertTrue(inspected.replay().complete());assertFalse(inspected.events().isEmpty());
                assertThrows(UnsupportedOperationException.class,()->inspected.events().clear());
                var acceptanceMoves=new java.util.HashSet<>(inspected.receiptMovements().values());
                var masked=new java.util.ArrayList<WeightedCostReplay.Event>();var prices=new java.util.HashMap<Long,Long>();
                for(var event:inspected.events()) {
                    if(event instanceof WeightedCostReplay.Receipt receipt && acceptanceMoves.contains(receipt.id())) {
                        assertNotNull(receipt.cents());prices.put(receipt.id(),receipt.cents());
                        masked.add(new WeightedCostReplay.Receipt(receipt.id(),receipt.quantity(),null));maskedCount++;
                    } else masked.add(event);
                }
                var historyReader=new MaterialCostHistory(jdbc);
                for(var entry:inspected.receiptMovements().entrySet()) {
                    long originalPrice=prices.get(entry.getValue());
                    var unchanged=historyReader.preview(id,entry.getKey(),originalPrice);
                    assertEquals(java.math.BigInteger.ZERO,unchanged.change().netCents());
                    assertEquals(originalPrice,unchanged.currentCents());
                    assertThrows(IllegalArgumentException.class,()->historyReader.preview(id,entry.getKey(),-1));
                }
                if(fixedId!=null&&id==Long.parseLong(fixedId)) {
                    assertEquals(1,inspected.events().stream().filter(e->e instanceof WeightedCostReplay.FixedReturn).count());
                    var receipt=inspected.receiptMovements().entrySet().iterator().next();long originalPrice=prices.get(receipt.getValue());
                    var increased=historyReader.preview(id,receipt.getKey(),originalPrice+500);
                    assertEquals(250,increased.change().stockCents());assertEquals(0,increased.change().returns().values().iterator().next().cents());
                    assertEquals(java.math.BigInteger.valueOf(500),increased.change().netCents());
                    assertThrows(IllegalArgumentException.class,()->historyReader.preview(id,receipt.getKey(),600));
                }
                var restored=WeightedCostReplay.calculate(0,0,masked,prices);var original=inspected.replay();
                assertTrue(restored.complete());assertEquals(original.stockQuantity(),restored.stockQuantity());assertEquals(original.stockCents(),restored.stockCents());
                assertEquals(original.grossIssues(),restored.grossIssues());assertEquals(original.returns(),restored.returns());
                assertEquals(original.outstandingIssues(),restored.outstandingIssues());assertEquals(original.reversals(),restored.reversals());
                boolean ordinary=masked.stream().noneMatch(e->e instanceof WeightedCostReplay.FixedDecrease || e instanceof WeightedCostReplay.FixedReturn || e instanceof WeightedCostReplay.Reversal);
                if(ordinary&&!prices.isEmpty()) {
                    var unpriced=WeightedCostReplay.calculate(0,0,masked,java.util.Map.of());assertFalse(unpriced.complete());
                    assertEquals(prices.keySet(),unpriced.missingReceiptPrices());
                    var change=WeightedCostReplay.difference(unpriced,restored);
                    var expected=prices.values().stream().map(java.math.BigInteger::valueOf).reduce(java.math.BigInteger.ZERO,java.math.BigInteger::add);
                    assertEquals(expected,change.netCents());hypotheticalCount++;
                    if(previewId!=null&&id==Long.parseLong(previewId)) {
                        assertEquals(1,prices.size());assertEquals(1,inspected.replay().returns().size());
                        var receipt=inspected.receiptMovements().entrySet().iterator().next();long originalPrice=prices.get(receipt.getValue());
                        var upward=historyReader.preview(id,receipt.getKey(),originalPrice+500);var downward=historyReader.preview(id,receipt.getKey(),originalPrice-500);
                        assertEquals(java.math.BigInteger.valueOf(500),upward.change().netCents());assertEquals(java.math.BigInteger.valueOf(-500),downward.change().netCents());
                        assertEquals(375,upward.change().stockCents());assertEquals(250,upward.change().grossIssues().values().iterator().next());
                        assertEquals(125,upward.change().returns().values().iterator().next().cents());
                        assertEquals(original.stockCents(),new MaterialCostHistory(jdbc).inspect(id).replay().stockCents());
                    }
                }
            }
            assertTrue(maskedCount>0,"fixture must contain real acceptance movements");
            assertTrue(hypotheticalCount>0,"fixture must contain a receipt with ordinary weighted borrow/return");
        });
    }
}
