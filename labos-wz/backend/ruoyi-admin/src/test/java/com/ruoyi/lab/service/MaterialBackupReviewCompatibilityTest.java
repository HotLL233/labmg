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
        assertEquals("ruoyi-pg-v21", result.path("platformFormat").asString());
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
        var migrated=normalize(old);assertEquals("ruoyi-pg-v21",migrated.path("platformFormat").asString());
        assertEquals("fixed",migrated.path("data").path("lab_stock_adjustment").get(0).path("return_cost_mode").asString());
        assertFalse(row.has("return_cost_mode"));row.put("return_cost_mode","proportional");
        var failure=assertThrows(InvocationTargetException.class,()->normalize(old));
        assertInstanceOf(com.ruoyi.common.exception.ServiceException.class,failure.getCause());
    }
    @Test void v14AddsEmptyIncidentTablesAndCannotSmuggleThem() throws Exception {
        var source=RecordService.JSON.createObjectNode();source.put("platformFormat","ruoyi-pg-v14");source.putObject("data");
        var result=normalize(source);assertEquals("ruoyi-pg-v21",result.path("platformFormat").asString());
        assertTrue(result.path("data").path("lab_borrow_tracking").isEmpty());assertTrue(result.path("data").path("lab_borrow_event").isEmpty());assertTrue(result.path("data").path("lab_borrow_event_unit").isEmpty());
        ((ObjectNode)source.path("data")).putArray("lab_borrow_event");var error=assertThrows(InvocationTargetException.class,()->normalize(source));assertInstanceOf(com.ruoyi.common.exception.ServiceException.class,error.getCause());
    }
    @Test void v15AddsEmptyFixedReturnCorrectionsAndCannotSmuggleThem() throws Exception {
        var source=RecordService.JSON.createObjectNode();source.put("platformFormat","ruoyi-pg-v15");source.putObject("data");
        var result=normalize(source);assertEquals("ruoyi-pg-v21",result.path("platformFormat").asString());assertTrue(result.path("data").path("lab_cost_return_override").isEmpty());
        ((ObjectNode)source.path("data")).putArray("lab_cost_return_override");var error=assertThrows(InvocationTargetException.class,()->normalize(source));assertInstanceOf(com.ruoyi.common.exception.ServiceException.class,error.getCause());
    }
    @Test void v20AddsUnapprovedFieldsToPendingRequests() throws Exception {
        var source = RecordService.JSON.createObjectNode();
        source.put("platformFormat", "ruoyi-pg-v20");
        var row = source.putObject("data").putArray("lab_request").addObject();
        row.put("id", 7).put("review_requested_by", 15).put("review_requested_at", "2026-11-24T10:00:00+08:00");
        var result = normalize(source);
        assertEquals("ruoyi-pg-v21", result.path("platformFormat").asString());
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
    @Test void v5CannotSmuggleNewFields() {
        var source = oldBackup();
        ((ObjectNode) source.path("data").path("lab_request").get(0)).put("review_return_reason", "unexpected");
        var failure = assertThrows(InvocationTargetException.class, () -> normalize(source));
        assertInstanceOf(com.ruoyi.common.exception.ServiceException.class, failure.getCause());
    }
}
