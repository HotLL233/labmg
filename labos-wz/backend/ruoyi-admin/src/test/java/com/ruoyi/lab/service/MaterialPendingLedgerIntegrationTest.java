package com.ruoyi.lab.service;

import static org.junit.jupiter.api.Assertions.*;
import java.math.BigInteger;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.EnabledIfEnvironmentVariable;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.jdbc.datasource.DataSourceTransactionManager;
import org.springframework.jdbc.datasource.DriverManagerDataSource;
import org.springframework.transaction.TransactionDefinition;
import org.springframework.transaction.support.TransactionTemplate;

/** Simulates pending and repricing only inside a transaction rolled back in an isolated DB. */
@EnabledIfEnvironmentVariable(named="LABOS_COST_REPLAY_ISOLATED",matches="1")
class MaterialPendingLedgerIntegrationTest {
    @Test void pendingAndConfirmedHistoryReplayWithoutPersistingFixtures() {
        String url=System.getenv("LABOS_COST_REPLAY_JDBC"),password=System.getenv("LABOS_COST_REPLAY_OWNER_PASSWORD");
        String rawStock=System.getenv("LABOS_PENDING_TRACE_STOCK_ID"),rawReceipt=System.getenv("LABOS_PENDING_TRACE_RECEIPT_ID"),rawOther=System.getenv("LABOS_PENDING_TRACE_OTHER_RECEIPT_ID"),rawIssue=System.getenv("LABOS_PENDING_TRACE_ISSUE_ID"),rawUndoStock=System.getenv("LABOS_EFFECTIVE_UNDO_STOCK_ID"),rawUndoReceipt=System.getenv("LABOS_EFFECTIVE_UNDO_RECEIPT_ID"),rawUnitStock=System.getenv("LABOS_EFFECTIVE_UNIT_STOCK_ID"),rawUnitReceipt=System.getenv("LABOS_EFFECTIVE_UNIT_RECEIPT_ID"),rawUnit=System.getenv("LABOS_EFFECTIVE_UNIT_ID"),unitCode=System.getenv("LABOS_EFFECTIVE_UNIT_CODE");
        assertNotNull(url);assertTrue(url.matches("jdbc:postgresql://127\\.0\\.0\\.1:[0-9]{4,5}/labos"));
        int port=Integer.parseInt(url.substring(url.lastIndexOf(':')+1,url.lastIndexOf('/')));
        assertFalse(java.util.Set.of(5432,55432,6379,56379,8088,18080).contains(port));
        assertNotNull(password);for(String id:new String[]{rawStock,rawReceipt,rawOther,rawIssue,rawUndoStock,rawUndoReceipt,rawUnitStock,rawUnitReceipt,rawUnit})assertTrue(id!=null&&id.matches("[1-9][0-9]*"));
        long stock=Long.parseLong(rawStock),receipt=Long.parseLong(rawReceipt),otherReceipt=Long.parseLong(rawOther),issue=Long.parseLong(rawIssue),undoStock=Long.parseLong(rawUndoStock),undoReceipt=Long.parseLong(rawUndoReceipt),unitStock=Long.parseLong(rawUnitStock),unitReceipt=Long.parseLong(rawUnitReceipt),unitId=Long.parseLong(rawUnit);
        assertTrue(unitCode!=null&&!unitCode.isBlank()&&unitCode.length()<=200);
        var ds=new DriverManagerDataSource(url,"labos_owner",password);var jdbc=new JdbcTemplate(ds);
        var tx=new TransactionTemplate(new DataSourceTransactionManager(ds));tx.setIsolationLevel(TransactionDefinition.ISOLATION_REPEATABLE_READ);
        var principal=new com.ruoyi.common.core.domain.model.LoginUser(1L,100L,new com.ruoyi.common.core.domain.entity.SysUser(),java.util.Set.of("*:*:*"));
        org.springframework.security.core.context.SecurityContextHolder.getContext().setAuthentication(new org.springframework.security.authentication.UsernamePasswordAuthenticationToken(principal,null,java.util.List.of()));
        var writer=new MaterialPriceTransaction(jdbc);var usedKey=new java.util.concurrent.atomic.AtomicReference<String>();
        long originalStockVersion=jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock);
        long originalStockQuantity=jdbc.queryForObject("SELECT qty_m FROM lab_stock WHERE id=?",Long.class,stock);
        assertThrows(IllegalStateException.class,()->writer.confirm(java.util.UUID.randomUUID().toString(),new MaterialPriceTransaction.Input(stock,receipt,1,1,2000,"隔离验证")));
        try {tx.executeWithoutResult(status->{
            try {
                long source=jdbc.queryForObject("SELECT id FROM lab_movement WHERE stock_id=? AND source=?",Long.class,stock,"receipt:"+receipt);
                long otherSource=jdbc.queryForObject("SELECT id FROM lab_movement WHERE stock_id=? AND source=?",Long.class,stock,"receipt:"+otherReceipt);
                long out=jdbc.queryForObject("SELECT movement_id FROM lab_issue_item WHERE issue_id=? AND stock_id=?",Long.class,issue,stock);
                long back=jdbc.queryForObject("SELECT movement_id FROM lab_stock_adjustment WHERE issue_id=? AND stock_id=? AND kind='return'",Long.class,issue,stock);
                assertEquals(0,jdbc.queryForObject("SELECT amount_cents FROM lab_stock WHERE id=?",Long.class,stock));
                jdbc.update("INSERT INTO lab_receipt_price(receipt_id,stock_id,state) VALUES(?,?,'pending')",receipt,stock);
                jdbc.update("INSERT INTO lab_receipt_price(receipt_id,stock_id,state) VALUES(?,?,'pending')",otherReceipt,stock);
                var reader=new MaterialCostHistory(jdbc);var pending=reader.inspect(stock);
                assertFalse(pending.replay().complete());assertEquals(java.util.Set.of(source,otherSource),pending.replay().missingReceiptPrices());
                var proposed=reader.preview(stock,receipt,2000);assertNull(proposed.currentCents());assertFalse(proposed.complete());assertEquals(java.util.Set.of(otherSource),proposed.missingMovements());
                assertEquals(BigInteger.valueOf(2000),proposed.change().netCents());assertEquals(1750,proposed.change().stockCents());
                assertEquals(500,proposed.change().grossIssues().get(out));assertEquals(250,proposed.change().returns().get(back).cents());
                long stockVersion=jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock);
                String firstKey=java.util.UUID.randomUUID().toString();usedKey.set(firstKey);var first=new MaterialPriceTransaction.Input(stock,receipt,stockVersion,1,2000,"隔离重放");
                Object firstResult=writer.confirm(firstKey,first);Object retried=writer.confirm(firstKey,first);
                assertFalse(com.alibaba.fastjson2.JSON.parseObject(com.alibaba.fastjson2.JSON.toJSONString(firstResult)).getBooleanValue("complete"));
                assertEquals(com.alibaba.fastjson2.JSON.parseObject(com.alibaba.fastjson2.JSON.toJSONString(firstResult)),com.alibaba.fastjson2.JSON.parseObject(com.alibaba.fastjson2.JSON.toJSONString(retried)));
                jdbc.update("UPDATE sys_user SET status='1' WHERE user_id=1");
                var disabled=assertThrows(com.ruoyi.common.exception.ServiceException.class,()->writer.confirm(firstKey,first));assertEquals(403,disabled.getCode());
                jdbc.update("UPDATE sys_user SET status='0' WHERE user_id=1");
                assertThrows(com.ruoyi.common.exception.ServiceException.class,()->writer.confirm(firstKey,new MaterialPriceTransaction.Input(stock,receipt,stockVersion,1,2001,"隔离重放")));
                assertThrows(com.ruoyi.common.exception.ServiceException.class,()->writer.confirm(java.util.UUID.randomUUID().toString(),first));
                long v2=jdbc.queryForObject("SELECT id FROM lab_cost_repricing WHERE receipt_id=? AND version=2",Long.class,receipt);
                assertEquals(3,jdbc.queryForObject("SELECT count(*) FROM lab_cost_correction WHERE repricing_id=?",Long.class,v2));
                var unchanged=new MaterialPriceTransaction.Input(stock,receipt,stockVersion+1,2,2000,"金额不变");
                var samePrice=assertThrows(com.ruoyi.common.exception.ServiceException.class,()->writer.confirm(java.util.UUID.randomUUID().toString(),unchanged));assertEquals(409,samePrice.getCode());
                assertEquals(1,jdbc.queryForObject("SELECT count(*) FROM lab_cost_repricing WHERE receipt_id=?",Long.class,receipt));
                assertEquals(1,jdbc.queryForObject("SELECT count(*) FROM lab_audit_event WHERE entity='material_receipt' AND entity_id=? AND action='REPRICE'",Long.class,Long.toString(receipt)));
                var confirmed=reader.inspect(stock);assertFalse(confirmed.replay().complete());assertEquals(1750,confirmed.replay().stockCents());
                var perms=org.mockito.Mockito.mock(com.ruoyi.framework.web.service.PermissionService.class);
                org.mockito.Mockito.when(perms.hasPermi(org.mockito.ArgumentMatchers.anyString())).thenReturn(true);
                org.mockito.Mockito.when(perms.hasRole(org.mockito.ArgumentMatchers.anyString())).thenReturn(true);
                var posting=new MaterialPosting(jdbc,perms,new MaterialService(jdbc));var adjustmentService=new MaterialAdjustmentService(posting);
                var issueService=new MaterialIssueService(posting,adjustmentService);
                var requestService=org.mockito.Mockito.mock(MaterialRequestService.class);
                var receiptService=new MaterialReceiptService(posting,requestService);var stockService=new MaterialStockService(jdbc,perms);
                var arrivals=new MaterialArrivalService(posting,requestService,org.mockito.Mockito.mock(MaterialCatalogService.class),org.mockito.Mockito.mock(MaterialLocationService.class));
                var issueBefore=(java.util.Map<?,?>)issueService.detail(issue).get("issue");assertEquals(true,issueBefore.get("amountPending"));assertFalse(issueBefore.containsKey("amountCents"));
                var stockBefore=stockRow(stockService,stock);assertEquals(true,stockBefore.get("amountPending"));assertFalse(stockBefore.containsKey("amountCents"));
                var movementBefore=movementRow(stockService,out);assertEquals(true,movementBefore.get("amountPending"));assertFalse(movementBefore.containsKey("amountCents"));
                long receiptOrder=jdbc.queryForObject("SELECT l.request_id FROM lab_receipt e JOIN lab_request_line l ON l.id=e.line_id WHERE e.id=?",Long.class,receipt);
                long otherOrder=jdbc.queryForObject("SELECT l.request_id FROM lab_receipt e JOIN lab_request_line l ON l.id=e.line_id WHERE e.id=?",Long.class,otherReceipt);
                var firstReceipt=receiptRow(receiptService,receiptOrder,receipt);var secondReceipt=receiptRow(receiptService,otherOrder,otherReceipt);
                assertEquals(2000L,firstReceipt.get("amountCents"));assertEquals(true,secondReceipt.get("amountPending"));assertFalse(secondReceipt.containsKey("amountCents"));
                var firstArrival=arrivalItem(arrivals,receiptOrder);var secondArrival=arrivalItem(arrivals,otherOrder);
                assertEquals("20.00",firstArrival.path("amount").asString());assertFalse(firstArrival.path("amountPending").asBoolean());
                assertTrue(secondArrival.path("amountPending").asBoolean());assertFalse(secondArrival.has("amount"));assertFalse(secondArrival.has("zeroAmountReason"));
                assertFalse(((java.util.Map<?,?>)secondReceipt.get("snapshot")).containsKey("zeroAmountReason"));
                org.mockito.Mockito.when(perms.hasPermi("materials:amount:read")).thenReturn(false);
                var hiddenIssue=(java.util.Map<?,?>)issueService.detail(issue).get("issue");var hiddenStock=stockRow(stockService,stock);var hiddenReceipt=receiptRow(receiptService,otherOrder,otherReceipt);
                for(var hidden:java.util.List.of(hiddenIssue,hiddenStock,hiddenReceipt)){assertFalse(hidden.containsKey("amountCents"));assertFalse(hidden.containsKey("amountPending"));}
                var hiddenArrival=arrivalItem(arrivals,otherOrder);assertFalse(hiddenArrival.has("amount"));assertFalse(hiddenArrival.has("amountPending"));assertFalse(hiddenArrival.has("zeroAmountReason"));
                assertFalse(hiddenReceipt.containsKey("zeroAmountReason"));assertFalse(((java.util.Map<?,?>)hiddenReceipt.get("snapshot")).containsKey("zeroAmountReason"));
                org.mockito.Mockito.when(perms.hasPermi("materials:amount:read")).thenReturn(true);
                var reports=new MaterialReportService(requestService,receiptService,issueService,stockService,perms);
                var backupService=new MaterialBackupService(posting,org.mockito.Mockito.mock(MaterialDictionaryService.class));
                var pendingBackup=backupService.backup();assertEquals("ruoyi-pg-v21",pendingBackup.path("platformFormat").asString());
                long matching=0;for(var entry:pendingBackup.path("data").path("lab_receipt_price"))if(entry.path("receipt_id").asLong()==receipt||entry.path("receipt_id").asLong()==otherReceipt)matching++;assertEquals(2,matching);
                assertPendingStockReport(reports,true);assertMixedStockReport(reports,jdbc,stock,true);
                assertEquals(originalStockQuantity,jdbc.queryForObject("SELECT qty_m FROM lab_stock WHERE id=?",Long.class,stock));
                assertEquals(500,confirmed.replay().grossIssues().get(out));assertEquals(250,confirmed.replay().returns().get(back).cents());
                assertEquals(0,jdbc.queryForObject("SELECT amount_cents FROM lab_movement WHERE id=?",Long.class,out));
                var increased=reader.preview(stock,receipt,2500);assertEquals(2000,increased.currentCents());assertEquals(438,increased.change().stockCents());
                assertEquals(125,increased.change().grossIssues().get(out));assertEquals(63,increased.change().returns().get(back).cents());
                assertFalse(increased.complete());assertEquals(java.util.Set.of(otherSource),increased.missingMovements());
                long versionAfterFirst=jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock);
                Object zeroConfirmed=writer.confirm(java.util.UUID.randomUUID().toString(),new MaterialPriceTransaction.Input(stock,otherReceipt,versionAfterFirst,1,0,"隔离零价确认"));
                assertTrue(com.alibaba.fastjson2.JSON.parseObject(com.alibaba.fastjson2.JSON.toJSONString(zeroConfirmed)).getBooleanValue("complete"));
                assertTrue(reader.inspect(stock).replay().complete());
                assertEquals("0.00",arrivalItem(arrivals,otherOrder).path("amount").asString());assertFalse(arrivalItem(arrivals,otherOrder).path("amountPending").asBoolean());
                var zeroReceipt=receiptRow(receiptService,otherOrder,otherReceipt);assertEquals(false,zeroReceipt.get("amountPending"));assertEquals(0L,zeroReceipt.get("amountCents"));
                var issueKnown=(java.util.Map<?,?>)issueService.detail(issue).get("issue");assertEquals(false,issueKnown.get("amountPending"));assertEquals(500L,issueKnown.get("amountCents"));
                assertEquals(1750L,stockRow(stockService,stock).get("amountCents"));assertPendingStockReport(reports,false);assertMixedStockReport(reports,jdbc,stock,false);
                assertEquals(2000L,movementRow(stockService,source).get("amountCents"));assertEquals(-500L,movementRow(stockService,out).get("amountCents"));assertEquals(250L,movementRow(stockService,back).get("amountCents"));
                long issueVersion=jdbc.queryForObject("SELECT version FROM lab_issue WHERE id=?",Long.class,issue);
                var returnBody=RecordService.JSON.createObjectNode();returnBody.put("version",issueVersion);returnBody.put("quantity","0.5");returnBody.put("note","");returnBody.put("requestIdempotencyKey",java.util.UUID.randomUUID().toString());
                issueService.returnBorrow(issue,returnBody);
                assertEquals(250L,jdbc.queryForObject("SELECT amount_cents FROM lab_stock_adjustment WHERE issue_id=? ORDER BY id DESC LIMIT 1",Long.class,issue));
                assertEquals(2000L,stockRow(stockService,stock).get("amountCents"));assertTrue(reader.inspect(stock).replay().complete());
                long versionAfterSecond=jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock);
                writer.confirm(java.util.UUID.randomUUID().toString(),new MaterialPriceTransaction.Input(stock,receipt,versionAfterSecond,2,0,"隔离回退"));
                long v3=jdbc.queryForObject("SELECT id FROM lab_cost_repricing WHERE receipt_id=? AND version=3",Long.class,receipt);
                var zero=reader.inspect(stock);assertTrue(zero.replay().complete());assertEquals(0,zero.confirmedPrices().get(source));
                assertEquals(0,reader.preview(stock,receipt,2000).currentCents());
                jdbc.update("UPDATE lab_cost_repricing SET through_movement_id=? WHERE id=?",source,v2);
                assertThrows(IllegalArgumentException.class,()->reader.inspect(stock));
                jdbc.update("UPDATE lab_cost_repricing SET through_movement_id=? WHERE id=?",back,v2);
                assertTrue(reader.inspect(stock).replay().complete());
                // Equal-and-opposite corruption leaves the final ledger unchanged; per-event replay must still detect it.
                jdbc.update("UPDATE lab_cost_correction SET delta_cents=-499 WHERE repricing_id=? AND movement_id=?",v2,out);
                jdbc.update("UPDATE lab_cost_correction SET delta_cents=499 WHERE repricing_id=? AND movement_id=?",v3,out);
                assertThrows(IllegalArgumentException.class,()->reader.inspect(stock));
                var inconsistent=assertThrows(com.ruoyi.common.exception.ServiceException.class,()->posting.validateTrackedCost(stock));assertEquals(409,inconsistent.getCode());
                long beforeBlocked=jdbc.queryForObject("SELECT count(*) FROM lab_cost_repricing WHERE receipt_id=?",Long.class,receipt);
                long corruptVersion=jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock);
                var blocked=assertThrows(com.ruoyi.common.exception.ServiceException.class,()->writer.confirm(java.util.UUID.randomUUID().toString(),new MaterialPriceTransaction.Input(stock,receipt,corruptVersion,3,1000,"错误流水禁止补价")));
                assertEquals(409,blocked.getCode());assertEquals(beforeBlocked,jdbc.queryForObject("SELECT count(*) FROM lab_cost_repricing WHERE receipt_id=?",Long.class,receipt));
                jdbc.update("UPDATE lab_cost_correction SET delta_cents=-500 WHERE repricing_id=? AND movement_id=?",v2,out);
                jdbc.update("UPDATE lab_cost_correction SET delta_cents=500 WHERE repricing_id=? AND movement_id=?",v3,out);
                assertTrue(reader.inspect(stock).replay().complete());
                exerciseUndoAfterPricing(jdbc,writer,reader,receiptService,undoStock,undoReceipt);
                exerciseUnitAfterPricing(jdbc,writer,reader,issueService,stockService,unitStock,unitReceipt,unitId,unitCode);
                var correctedBackup=backupService.backup();assertTrue(correctedBackup.path("data").path("lab_cost_repricing").size()>=5);assertTrue(correctedBackup.path("data").path("lab_cost_correction").size()>=6);
                jdbc.update("UPDATE lab_cost_repricing SET previous_cents=1999 WHERE id=?",v3);
                assertThrows(IllegalArgumentException.class,()->reader.inspect(stock));
            } finally {status.setRollbackOnly();}
        });} finally {org.springframework.security.core.context.SecurityContextHolder.clearContext();}
        assertEquals(0,jdbc.queryForObject("SELECT count(*) FROM lab_receipt_price WHERE receipt_id IN (?,?,?,?)",Long.class,receipt,otherReceipt,undoReceipt,unitReceipt));
        assertEquals(0,jdbc.queryForObject("SELECT count(*) FROM lab_audit_event WHERE entity='material_receipt' AND entity_id=? AND action='REPRICE'",Long.class,Long.toString(receipt)));
        assertEquals(0,jdbc.queryForObject("SELECT count(*) FROM lab_cost_repricing WHERE stock_id=?",Long.class,stock));
        assertEquals(0,jdbc.queryForObject("SELECT count(*) FROM lab_cost_correction WHERE stock_id=?",Long.class,stock));
        assertEquals(0,jdbc.queryForObject("SELECT count(*) FROM lab_idempotency WHERE actor_id=1 AND key=?::uuid",Long.class,usedKey.get()));
        assertEquals(originalStockVersion,jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock));
        assertEquals(originalStockQuantity,jdbc.queryForObject("SELECT qty_m FROM lab_stock WHERE id=?",Long.class,stock));
        assertEquals(0,jdbc.queryForObject("SELECT amount_cents FROM lab_stock WHERE id=?",Long.class,stock));
    }
    @SuppressWarnings("unchecked") private static java.util.Map<String,Object> stockRow(MaterialStockService service,long id) {
        var rows=(java.util.List<java.util.Map<String,Object>>)service.batches(java.util.Map.of("batch","HISTORY-PENDING-TRACE","detail","1")).get("items");
        return rows.stream().filter(r->((Number)r.get("id")).longValue()==id).findFirst().orElseThrow();
    }
    @SuppressWarnings("unchecked") private static java.util.Map<String,Object> movementRow(MaterialStockService service,long id) {
        var rows=(java.util.List<java.util.Map<String,Object>>)service.movements(java.util.Map.of("batch","HISTORY-PENDING-TRACE","pageSize","200")).get("items");
        return rows.stream().filter(r->((Number)r.get("id")).longValue()==id).findFirst().orElseThrow();
    }
    @SuppressWarnings("unchecked") private static java.util.Map<String,Object> receiptRow(MaterialReceiptService service,long order,long id) {
        var rows=(java.util.List<java.util.Map<String,Object>>)service.events(order,null,1,20).get("items");
        return rows.stream().filter(r->((Number)r.get("id")).longValue()==id).findFirst().orElseThrow();
    }
    @SuppressWarnings("unchecked") private static tools.jackson.databind.JsonNode arrivalItem(MaterialArrivalService service,long order) {
        var arrivals=(java.util.List<java.util.Map<String,Object>>)service.queue(order).get("items");
        return ((tools.jackson.databind.JsonNode)arrivals.getFirst().get("items")).get(0);
    }
    private static void assertMixedStockReport(MaterialReportService reports,JdbcTemplate jdbc,long stock,boolean pending) {
        var identity=jdbc.queryForMap("SELECT material_id,region_id,warehouse FROM lab_stock WHERE id=?",stock);
        var filter=java.util.Map.of("type","stock","catalogId",identity.get("material_id").toString(),"regionId",identity.get("region_id").toString(),"warehouse",identity.get("warehouse").toString());
        try(var input=new java.io.ByteArrayInputStream(reports.workbook(filter));var book=org.apache.poi.ss.usermodel.WorkbookFactory.create(input)) {
            var summary=book.getSheet("库存");int last=summary.getRow(0).getLastCellNum()-1;var amount=summary.getRow(1).getCell(last);
            boolean otherPending=Boolean.TRUE.equals(jdbc.queryForObject("SELECT EXISTS(SELECT 1 FROM lab_stock s JOIN lab_receipt_price p ON p.stock_id=s.id WHERE s.material_id=? AND s.region_id=? AND s.warehouse=? AND s.id<>? AND p.state='pending')",Boolean.class,identity.get("material_id"),identity.get("region_id"),identity.get("warehouse"),stock));
            if(pending||otherPending)assertEquals("待补",amount.getStringCellValue());else assertEquals(org.apache.poi.ss.usermodel.CellType.NUMERIC,amount.getCellType());
            var importSheet=book.getSheet("库存导入明细");boolean found=false;
            for(int i=1;i<=importSheet.getLastRowNum();i++){var row=importSheet.getRow(i);if(row!=null&&row.getCell(7)!=null&&"HISTORY-PENDING-TRACE".equals(row.getCell(7).getStringCellValue()))found=true;}
            assertEquals(!pending,found);
        }catch(java.io.IOException e){throw new AssertionError(e);}
    }
    private static void assertPendingStockReport(MaterialReportService reports,boolean pending) {
        try(var input=new java.io.ByteArrayInputStream(reports.workbook(java.util.Map.of("type","stock","batch","HISTORY-PENDING-TRACE")));var book=org.apache.poi.ss.usermodel.WorkbookFactory.create(input)) {
            var sheet=book.getSheet("批次库存");int last=sheet.getRow(0).getLastCellNum()-1;var cell=sheet.getRow(1).getCell(last);
            if(pending){assertEquals("待补",cell.getStringCellValue());assertEquals(0,book.getSheet("库存导入明细").getLastRowNum());}
            else{assertEquals(17.5,cell.getNumericCellValue());assertEquals(1,book.getSheet("库存导入明细").getLastRowNum());}
        }catch(java.io.IOException e){throw new AssertionError(e);}
    }
    @SuppressWarnings("unchecked") private static void exerciseUnitAfterPricing(JdbcTemplate jdbc,MaterialPriceTransaction writer,MaterialCostHistory reader,MaterialIssueService issues,MaterialStockService stocks,long stock,long receipt,long unitId,String code) {
        jdbc.update("INSERT INTO lab_receipt_price(receipt_id,stock_id,state) VALUES(?,?,'pending')",receipt,stock);
        var identity=jdbc.queryForMap("SELECT material_id,region_id,warehouse,batch,coalesce(expiry_date::text,'') AS expiry FROM lab_stock WHERE id=?",stock);
        var create=RecordService.JSON.createObjectNode();create.put("catalogId",((Number)identity.get("material_id")).longValue());create.put("regionId",((Number)identity.get("region_id")).longValue());
        create.put("warehouse",(String)identity.get("warehouse"));create.put("batch",(String)identity.get("batch"));create.put("expiryDate",(String)identity.get("expiry"));create.put("stockId",stock);create.put("quantity","1");create.put("purpose","逐件补价测试");create.put("borrow",true);create.put("expectedReturnDate",java.time.LocalDate.now(java.time.ZoneId.of("Asia/Shanghai")).plusDays(7).toString());create.put("requestIdempotencyKey",java.util.UUID.randomUUID().toString());
        var request=(java.util.Map<?,?>)((java.util.Map<?,?>)issues.create(create)).get("issue");long issue=((Number)request.get("id")).longValue();
        var dispatch=RecordService.JSON.createObjectNode();dispatch.put("version",((Number)request.get("version")).longValue());dispatch.putArray("unitCodes").add(code);dispatch.put("requestIdempotencyKey",java.util.UUID.randomUUID().toString());issues.dispatch(issue,dispatch);
        var pending=(java.util.List<java.util.Map<String,Object>>)stocks.unitTrace(unitId).get("items");assertFalse(pending.isEmpty());assertTrue(pending.stream().allMatch(r->Boolean.TRUE.equals(r.get("amountPending"))&&!r.containsKey("amountCents")));
        long version=jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock);writer.confirm(java.util.UUID.randomUUID().toString(),new MaterialPriceTransaction.Input(stock,receipt,version,1,2000,"逐件隔离补价"));
        var priced=(java.util.List<java.util.Map<String,Object>>)stocks.unitTrace(unitId).get("items");assertTrue(priced.stream().anyMatch(r->((Number)r.get("amountCents")).longValue()==-1000));
        long issueVersion=jdbc.queryForObject("SELECT version FROM lab_issue WHERE id=?",Long.class,issue);var back=RecordService.JSON.createObjectNode();back.put("version",issueVersion);back.put("quantity","1");back.put("note","");back.putArray("unitCodes").add(code);back.put("requestIdempotencyKey",java.util.UUID.randomUUID().toString());issues.returnBorrow(issue,back);
        assertEquals(1000L,jdbc.queryForObject("SELECT amount_cents FROM lab_stock_adjustment WHERE issue_id=? AND kind='return'",Long.class,issue));
        assertEquals("in_stock",jdbc.queryForObject("SELECT state FROM lab_stock_unit WHERE id=?",String.class,unitId));assertEquals(2000L,jdbc.queryForObject("SELECT amount_cents FROM lab_stock WHERE id=?",Long.class,stock));
        version=jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock);writer.confirm(java.util.UUID.randomUUID().toString(),new MaterialPriceTransaction.Input(stock,receipt,version,2,2500,"逐件隔离调价"));
        assertEquals(2500L,jdbc.queryForObject("SELECT amount_cents FROM lab_stock WHERE id=?",Long.class,stock));assertTrue(reader.inspect(stock).replay().complete());
        var trace=(java.util.List<java.util.Map<String,Object>>)stocks.unitTrace(unitId).get("items");assertTrue(trace.stream().anyMatch(r->((Number)r.get("amountCents")).longValue()==-1250));assertTrue(trace.stream().anyMatch(r->((Number)r.get("amountCents")).longValue()==1250));
    }
    private static void exerciseUndoAfterPricing(JdbcTemplate jdbc,MaterialPriceTransaction writer,MaterialCostHistory reader,MaterialReceiptService receipts,long stock,long receipt) {
        jdbc.update("INSERT INTO lab_receipt_price(receipt_id,stock_id,state) VALUES(?,?,'pending')",receipt,stock);
        long stockVersion=jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock);
        writer.confirm(java.util.UUID.randomUUID().toString(),new MaterialPriceTransaction.Input(stock,receipt,stockVersion,1,2000,"隔离冲正前补价"));
        var row=jdbc.queryForMap("SELECT r.id AS request_id,r.version AS request_version,l.version AS line_version FROM lab_receipt e JOIN lab_request_line l ON l.id=e.line_id JOIN lab_request r ON r.id=l.request_id WHERE e.id=?",receipt);
        var body=RecordService.JSON.createObjectNode();body.put("requestVersion",((Number)row.get("request_version")).longValue());body.put("version",((Number)row.get("line_version")).longValue());body.put("reason","隔离有效金额冲正");body.put("requestIdempotencyKey",java.util.UUID.randomUUID().toString());
        receipts.undo(receipt,"reversal",body);
        assertEquals(0L,jdbc.queryForObject("SELECT qty_m FROM lab_stock WHERE id=?",Long.class,stock));assertEquals(0L,jdbc.queryForObject("SELECT amount_cents FROM lab_stock WHERE id=?",Long.class,stock));
        assertEquals(-2000L,jdbc.queryForObject("SELECT amount_cents FROM lab_receipt WHERE original_id=?",Long.class,receipt));assertTrue(reader.inspect(stock).replay().complete());
        long afterUndo=jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock);
        writer.confirm(java.util.UUID.randomUUID().toString(),new MaterialPriceTransaction.Input(stock,receipt,afterUndo,2,2500,"隔离冲正后调价"));
        assertEquals(0L,jdbc.queryForObject("SELECT amount_cents FROM lab_stock WHERE id=?",Long.class,stock));var trace=reader.inspect(stock);assertTrue(trace.replay().complete());assertEquals(2500L,trace.replay().reversals().values().iterator().next().cents());
        long order=((Number)row.get("request_id")).longValue();assertEquals(2500L,receiptRow(receipts,order,receipt).get("amountCents"));
        long reversalId=jdbc.queryForObject("SELECT id FROM lab_receipt WHERE original_id=?",Long.class,receipt);assertEquals(-2500L,receiptRow(receipts,order,reversalId).get("amountCents"));
    }
}
