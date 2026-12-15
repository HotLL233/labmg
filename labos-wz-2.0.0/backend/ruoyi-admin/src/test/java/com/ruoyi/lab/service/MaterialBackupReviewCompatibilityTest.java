package com.ruoyi.lab.service;

import static org.junit.jupiter.api.Assertions.*;
import java.lang.reflect.InvocationTargetException;
import org.junit.jupiter.api.Test;
import tools.jackson.databind.node.ObjectNode;

class MaterialBackupReviewCompatibilityTest {
    private final MaterialBackupService service = new MaterialBackupService(new MaterialPosting(null, null, null), null);
    private ObjectNode normalize(ObjectNode input) throws Exception {
        var method = MaterialBackupService.class.getDeclaredMethod("normalize", ObjectNode.class);
        method.setAccessible(true);
        return (ObjectNode) method.invoke(service, input);
    }
    private ObjectNode oldBackup() {
        var root = RecordService.JSON.createObjectNode();
        root.put("platformFormat", "ruoyi-pg-v5");
        var data=root.putObject("data");data.putArray("lab_request").addObject().put("id", 7);data.putArray("lab_stock").addObject().put("id", 9);data.putArray("lab_stock_unit");data.putArray("lab_stock_adjustment");
        return root;
    }
    @Test void v5AddsEmptyReviewFieldsWithoutChangingOriginal() throws Exception {
        var source = oldBackup(); var result = normalize(source);
        var row = result.path("data").path("lab_request").get(0);
        assertEquals("ruoyi-pg-v24", result.path("platformFormat").asString());
        assertTrue(result.path("data").path("lab_material_family").isArray());
        assertTrue(result.path("data").path("lab_material_family_member").isArray());
        assertFalse(result.path("data").path("lab_stock").get(0).path("public_borrow_enabled").asBoolean());
        assertFalse(result.path("data").path("lab_stock").get(0).path("public_scan_enabled").asBoolean());
        assertTrue(result.path("data").path("lab_stock").get(0).path("public_borrow_id").isString());
        assertTrue(result.path("data").path("lab_guest_borrow").isArray());
        assertTrue(result.path("data").path("lab_receipt_price").isArray());
        assertTrue(result.path("data").path("lab_cost_repricing").isArray());
        assertTrue(result.path("data").path("lab_cost_correction").isArray());
        assertTrue(row.path("collaborative_deadline").isNull());
        assertTrue(row.path("collaborative_department_id").isNull());
        assertTrue(result.path("departments").isArray());
        assertFalse(row.path("review_required").asBoolean());
        assertTrue(row.path("review_requested_by").isNull());
        assertTrue(row.path("review_requested_at").isNull());
        assertTrue(row.path("review_returned_by").isNull());
        assertTrue(row.path("review_returned_at").isNull());
        assertEquals("", row.path("review_return_reason").asString());
        assertFalse(source.path("data").path("lab_request").get(0).has("review_requested_at"));
    }
    @Test void v10CannotSmugglePricingTables() {
        var v10=RecordService.JSON.createObjectNode();v10.put("platformFormat","ruoyi-pg-v10");var data=v10.putObject("data");
        data.putArray("lab_receipt_price");
        var injected=assertThrows(InvocationTargetException.class,()->normalize(v10));
        assertInstanceOf(com.ruoyi.common.exception.ServiceException.class,injected.getCause());
    }
    @Test void v11LegacyReturnsRemainFixedAndCannotSmuggleMode() throws Exception {
        var old=RecordService.JSON.createObjectNode();old.put("platformFormat","ruoyi-pg-v11");
        var data=old.putObject("data");data.putArray("lab_cost_repricing");
        var row=data.putArray("lab_stock_adjustment").addObject();row.put("id",7);
        var migrated=normalize(old);assertEquals("ruoyi-pg-v24",migrated.path("platformFormat").asString());
        assertEquals("fixed",migrated.path("data").path("lab_stock_adjustment").get(0).path("return_cost_mode").asString());
        assertFalse(row.has("return_cost_mode"));row.put("return_cost_mode","proportional");
        var failure=assertThrows(InvocationTargetException.class,()->normalize(old));
        assertInstanceOf(com.ruoyi.common.exception.ServiceException.class,failure.getCause());
    }
    @Test void v14AddsEmptyIncidentTablesAndCannotSmuggleThem() throws Exception {
        var source=RecordService.JSON.createObjectNode();source.put("platformFormat","ruoyi-pg-v14");source.putObject("data");
        var result=normalize(source);assertEquals("ruoyi-pg-v24",result.path("platformFormat").asString());
        assertTrue(result.path("data").path("lab_borrow_tracking").isEmpty());assertTrue(result.path("data").path("lab_borrow_event").isEmpty());assertTrue(result.path("data").path("lab_borrow_event_unit").isEmpty());
        ((ObjectNode)source.path("data")).putArray("lab_borrow_event");var error=assertThrows(InvocationTargetException.class,()->normalize(source));assertInstanceOf(com.ruoyi.common.exception.ServiceException.class,error.getCause());
    }
    @Test void v15AddsEmptyFixedReturnCorrectionsAndCannotSmuggleThem() throws Exception {
        var source=RecordService.JSON.createObjectNode();source.put("platformFormat","ruoyi-pg-v15");source.putObject("data");
        var result=normalize(source);assertEquals("ruoyi-pg-v24",result.path("platformFormat").asString());assertTrue(result.path("data").path("lab_cost_return_override").isEmpty());
        ((ObjectNode)source.path("data")).putArray("lab_cost_return_override");var error=assertThrows(InvocationTargetException.class,()->normalize(source));assertInstanceOf(com.ruoyi.common.exception.ServiceException.class,error.getCause());
    }
    @Test void v20AddsUnapprovedFieldsToPendingRequests() throws Exception {
        var source = RecordService.JSON.createObjectNode();
        source.put("platformFormat", "ruoyi-pg-v20");
        var row = source.putObject("data").putArray("lab_request").addObject();
        row.put("id", 7).put("review_requested_by", 15).put("review_requested_at", "2026-11-24T10:00:00+08:00");
        var result = normalize(source);
        assertEquals("ruoyi-pg-v24", result.path("platformFormat").asString());
        var migrated = result.path("data").path("lab_request").get(0);
        assertEquals(15, migrated.path("review_requested_by").asInt());
        assertEquals(row.path("review_requested_at"), migrated.path("review_requested_at"));
        assertTrue(migrated.path("review_required").asBoolean());
        assertTrue(migrated.path("review_approved_by").isNull());
        assertTrue(migrated.path("review_approved_at").isNull());
        assertFalse(row.has("review_approved_by"));
        row.put("review_approved_by", 1);
        var failure = assertThrows(InvocationTargetException.class, () -> normalize(source));
        assertInstanceOf(com.ruoyi.common.exception.ServiceException.class, failure.getCause());
    }
    @Test void v21AddsEmptyOpeningDraftCatalogFields() throws Exception {
        var source = RecordService.JSON.createObjectNode();
        source.put("platformFormat", "ruoyi-pg-v21");
        var row = source.putObject("data").putArray("lab_opening_item").addObject();
        row.put("id", 3).put("draft_name", "乙醇").put("draft_unit", "瓶");
        var result = normalize(source);
        assertEquals("ruoyi-pg-v24", result.path("platformFormat").asString());
        var migrated = result.path("data").path("lab_opening_item").get(0);
        for (String key : java.util.List.of("draft_category", "draft_cas_number", "draft_purity", "draft_storage_conditions", "draft_sds_url", "draft_catalog_remark")) {
            assertEquals("", migrated.path(key).asString());
            assertFalse(row.has(key));
        }
        row.put("draft_category", "试剂");
        var failure = assertThrows(InvocationTargetException.class, () -> normalize(source));
        assertInstanceOf(com.ruoyi.common.exception.ServiceException.class, failure.getCause());
    }
    @Test void v22KeepsDepartmentMappingsAndLegacyPersonalScope() throws Exception {
        var source = RecordService.JSON.createObjectNode().put("platformFormat", "ruoyi-pg-v22");
        var rows = source.putObject("data").putArray("lab_request");
        rows.addObject().put("id", 7).put("collaborative_department_id", 100).put("collaborative_deadline", "2026-12-23T10:00:00+08:00");
        rows.addObject().put("id", 8).putNull("collaborative_department_id").putNull("collaborative_deadline");
        source.putArray("departments").addObject().put("id", 100).putArray("path").add("实验室");
        var result = normalize(source);
        assertEquals("ruoyi-pg-v24", result.path("platformFormat").asString());
        assertEquals(source.path("data"), result.path("data"));
        assertEquals(source.path("departments"), result.path("departments"));
    }
    @Test void v23AddsEmptyWatchAndOpeningFields() throws Exception {
        var source=RecordService.JSON.createObjectNode().put("platformFormat","ruoyi-pg-v23");
        var data=source.putObject("data");
        var line=data.putArray("lab_request_line").addObject().put("id",1);
        var adjustment=data.putArray("lab_stock_adjustment").addObject().put("id",2);
        var migrated=normalize(source).path("data");
        for(String key:java.util.List.of("watch_key","reference_unit_price","reference_price_state"))assertTrue(migrated.path("lab_request_line").get(0).path(key).isNull());
        assertTrue(migrated.path("lab_stock_adjustment").get(0).path("return_opened_on").isNull());
        assertFalse(adjustment.has("return_opened_on"));
        line.put("watch_key","idle-1");
        var failure=assertThrows(InvocationTargetException.class,()->normalize(source));
        assertInstanceOf(com.ruoyi.common.exception.ServiceException.class,failure.getCause());
    }
    @Test void v5CannotSmuggleNewFields() {
        var source = oldBackup();
        ((ObjectNode) source.path("data").path("lab_request").get(0)).put("review_return_reason", "unexpected");
        var failure = assertThrows(InvocationTargetException.class, () -> normalize(source));
        assertInstanceOf(com.ruoyi.common.exception.ServiceException.class, failure.getCause());
    }
}
