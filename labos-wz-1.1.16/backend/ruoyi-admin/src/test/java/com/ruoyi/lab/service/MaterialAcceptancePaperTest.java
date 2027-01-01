package com.ruoyi.lab.service;

import static org.junit.jupiter.api.Assertions.*;
import static org.mockito.Mockito.*;

import com.alibaba.fastjson2.JSON;
import java.math.BigDecimal;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;

class MaterialAcceptancePaperTest {
    private final MaterialRequestService requests = mock(MaterialRequestService.class);
    private final MaterialReceiptService receipts = mock(MaterialReceiptService.class);
    private final MaterialReportService reports = new MaterialReportService(requests, receipts, null, null, null);

    @Test
    void summaryKeepsSeparateBatchesAndDoesNotCountReversedQuantity() {
        request();
        when(receipts.paperSources(7L)).thenReturn(List.of(
            Map.of("key", "arrival-11", "revision", 2, "operator", "甲", "reviewer", "乙"),
            Map.of("key", "arrival-12", "revision", 2, "operator", "甲", "reviewer", "乙")));
        when(receipts.paperEvents(7L, "summary")).thenReturn(List.of(
            event(3, 12, "acceptance", 1000, 0, true, "B"),
            event(2, 11, "rejection", 0, 1000, false, "A"),
            event(1, 11, "acceptance", 2000, 0, false, "A")));

        var paper = reports.paper(7L, 2, "acceptance", "summary");

        assertEquals("summary", paper.source());
        assertEquals(2, paper.rows().size());
        assertEquals("B", paper.rows().getFirst().get(6));
        assertEquals(new BigDecimal("0.000"), paper.rows().getFirst().get(4));
        assertTrue(paper.rows().getFirst().get(9).toString().contains("冲正"));
        assertEquals("A", paper.rows().getLast().get(6));
        assertEquals(new BigDecimal("3.000"), paper.rows().getLast().get(3));
        assertEquals(new BigDecimal("2.000"), paper.rows().getLast().get(4));
        assertEquals(new BigDecimal("1.000"), paper.rows().getLast().get(5));
        assertTrue(paper.facts().contains("验收填写人：甲　　复核人：乙"));
    }

    @Test
    void summaryBeforeFirstReceiptShowsPrintableBlankLines() {
        request();
        when(receipts.paperSources(7L)).thenReturn(List.of());

        var paper = reports.paper(7L, 2, "acceptance", "summary");

        assertEquals(1, paper.rows().size());
        assertEquals("", paper.rows().getFirst().get(4));
        verify(receipts, never()).paperEvents(7L, "summary");
    }

    private void request() {
        when(requests.detail(7L)).thenReturn(Map.of("revision", 2));
        when(requests.fixedPaper(7L, 2)).thenReturn(JSON.parseObject("""
            {"no":"SQ-7","creatorName":"申报人","items":[{"name":"物资 A","unit":"件"}]}
            """));
    }

    private static Map<String, Object> event(long id, long arrival, String type, long accepted, long rejected, boolean reversed, String batch) {
        return Map.of("id", id, "arrivalId", arrival, "itemId", 15L, "type", type, "qtyM", accepted, "rejectedQtyM", rejected,
            "reversed", reversed, "batch", batch, "snapshot", Map.of("name", "物资 A", "unit", "件", "warehouse", "normal"));
    }
}
