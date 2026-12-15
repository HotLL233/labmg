package com.ruoyi.lab.service;

import static org.junit.jupiter.api.Assertions.*;

import java.io.ByteArrayInputStream;
import java.lang.reflect.Method;
import java.util.*;
import org.apache.poi.ss.usermodel.DataFormatter;
import org.apache.poi.xssf.usermodel.XSSFWorkbook;
import org.junit.jupiter.api.Test;
import tools.jackson.databind.node.ObjectNode;

class MaterialOpeningWorkbookTest {

    @Test
    void blankTemplateContainsAll20ColumnsMatchingReceiptAndCatalogViews() throws Exception {
        byte[] bytes = MaterialOpeningWorkbook.workbook(null);
        try (var book = new XSSFWorkbook(new ByteArrayInputStream(bytes))) {
            assertEquals(2, book.getNumberOfSheets());
            var sheet = book.getSheetAt(0);
            var header = sheet.getRow(0);
            assertNotNull(header);
            var actual = new ArrayList<String>();
            var fmt = new DataFormatter(Locale.ROOT);
            for (int i = 0; i < header.getLastCellNum(); i++) {
                actual.add(fmt.formatCellValue(header.getCell(i)).strip());
            }
            assertEquals(20, actual.size());
            assertEquals(MaterialOpeningWorkbook.HEAD, actual);
            assertEquals("填写说明", book.getSheetAt(1).getSheetName());
        }
    }

    @Test
    void exportWorkbookWritesAll20Fields() throws Exception {
        var item = new LinkedHashMap<String, Object>();
        item.put("name", "无水乙醇");
        item.put("spec", "500 mL/瓶");
        item.put("unit", "瓶");
        item.put("qtyM", 3000L);
        item.put("categoryName", "化学试剂");
        item.put("trackingMode", "quantity");
        item.put("manufacturer", "国药");
        item.put("regionName", "有机室");
        item.put("warehouse", "MAIN");
        item.put("location", "试剂柜 A / 第二层");
        item.put("batch", "B202612");
        item.put("expiryDate", "2027-12-31");
        item.put("amountPending", false);
        item.put("amountCents", 12550L);
        item.put("zeroAmountReason", "");
        item.put("note", "避光保存");
        item.put("casNumber", "64-17-5");
        item.put("purity", "AR >=99.7%");
        item.put("storageConditions", "阴凉通风");
        item.put("sdsUrl", "https://example.com/sds/ethanol");
        item.put("catalogRemark", "常用溶剂");

        byte[] bytes = MaterialOpeningWorkbook.workbook(Map.of("items", List.of(item)));
        try (var book = new XSSFWorkbook(new ByteArrayInputStream(bytes))) {
            var row = book.getSheetAt(0).getRow(1);
            var fmt = new DataFormatter(Locale.ROOT);
            assertEquals("无水乙醇", fmt.formatCellValue(row.getCell(0)));
            assertEquals("化学试剂", fmt.formatCellValue(row.getCell(4)));
            assertEquals("数量", fmt.formatCellValue(row.getCell(5)));
            assertEquals("125.50", fmt.formatCellValue(row.getCell(12)));
            assertEquals("避光保存", fmt.formatCellValue(row.getCell(14)));
            assertEquals("64-17-5", fmt.formatCellValue(row.getCell(15)));
            assertEquals("AR >=99.7%", fmt.formatCellValue(row.getCell(16)));
            assertEquals("阴凉通风", fmt.formatCellValue(row.getCell(17)));
            assertEquals("https://example.com/sds/ethanol", fmt.formatCellValue(row.getCell(18)));
            assertEquals("常用溶剂", fmt.formatCellValue(row.getCell(19)));
        }
    }

    @Test
    @SuppressWarnings("unchecked")
    void partialColumnsAndSparseValuesAreAccepted() throws Exception {
        Method columnsMethod = MaterialOpeningWorkbook.class.getDeclaredMethod("columns", org.apache.poi.ss.usermodel.Row.class, DataFormatter.class);
        columnsMethod.setAccessible(true);
        Method draftMethod = MaterialOpeningWorkbook.class.getDeclaredMethod("draft", MaterialOpeningService.class, Map.class);
        draftMethod.setAccessible(true);

        // 仅含 3 个必填列（并兼容别名）
        try (var book = new XSSFWorkbook()) {
            var row = book.createSheet("s").createRow(0);
            row.createCell(0).setCellValue("物资名称");
            row.createCell(1).setCellValue("单位");
            row.createCell(2).setCellValue("数量");
            row.createCell(3).setCellValue("分类");
            row.createCell(4).setCellValue("备注");
            row.createCell(5).setCellValue("纯度/浓度");
            var cols = (Map<String, Integer>) columnsMethod.invoke(null, row, new DataFormatter(Locale.ROOT));
            assertEquals(Set.of("物资名称", "单位", "实盘数量", "物资分类", "库存备注", "纯度／浓度"), cols.keySet());
        }

        // 信息不全：仅填物资名称、单位、实盘数量，其余全部留空
        var sparse = new LinkedHashMap<String, String>();
        sparse.put("物资名称", "一次性手套");
        sparse.put("单位", "盒");
        sparse.put("实盘数量", "5");
        ObjectNode draft = (ObjectNode) draftMethod.invoke(null, null, sparse);
        assertEquals("一次性手套", draft.path("name").asString());
        assertEquals("盒", draft.path("unit").asString());
        assertEquals("5", draft.path("quantity").asString());
        assertEquals("MAIN", draft.path("warehouse").asString());
        assertTrue(draft.path("amountPending").asBoolean());
        assertEquals("", draft.path("spec").asString());
        assertEquals("", draft.path("categoryName").asString());
        assertEquals("", draft.path("casNumber").asString());
        assertEquals("", draft.path("purity").asString());
        assertEquals("", draft.path("storageConditions").asString());
        assertEquals("", draft.path("sdsUrl").asString());
        assertEquals("", draft.path("catalogRemark").asString());
    }
}
