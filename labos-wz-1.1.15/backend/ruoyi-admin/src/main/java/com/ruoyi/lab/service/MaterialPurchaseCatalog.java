package com.ruoyi.lab.service;

import com.ruoyi.common.exception.ServiceException;
import java.io.IOException;
import java.io.InputStream;
import java.util.*;
import org.apache.poi.hssf.usermodel.HSSFWorkbook;
import org.apache.poi.ss.usermodel.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

@Service
public class MaterialPurchaseCatalog {
    public static final long MAX_BYTES = 8L * 1024 * 1024;
    private static final int MAX_ROWS = 20000;
    private static final List<String> HEADERS = List.of("存货编码", "存货名称", "规格型号", "主计量单位名称", "存货大类编码", "存货大类名称", "是否采购");
    private static final String FIELDS = "code,name,specification AS spec,unit,category_code AS \"categoryCode\",category_name AS \"categoryName\",purchasable";
    private final JdbcTemplate db;

    public MaterialPurchaseCatalog(JdbcTemplate db) { this.db = db; }

    @Transactional(readOnly = true, isolation = org.springframework.transaction.annotation.Isolation.REPEATABLE_READ)
    public Map<String,Object> list(String query, int page) {
        String keyword = query.strip();
        if (keyword.length() > 200 || page < 1 || page > 1000) throw bad("查询参数无效");
        String filter = " FROM lab_purchase_catalog WHERE strpos(lower(concat_ws(' ',code,name,specification,category_name)),lower(?))>0";
        var total = db.queryForObject("SELECT count(*)" + filter, Long.class, keyword);
        var items = db.queryForList("SELECT " + FIELDS + filter + " ORDER BY (code=?) DESC,purchasable DESC,code LIMIT 30 OFFSET ?", keyword, keyword, (page - 1) * 30);
        return Map.of("items", items, "total", total, "pageSize", 30);
    }

    @Transactional
    public Map<String,Object> replace(InputStream stream, long size) {
        if (size < 8 || size > MAX_BYTES) throw bad("请选择不超过 8 MiB 的公司存货档案 .xls 文件");
        var rows = read(stream);
        db.queryForList("SELECT pg_advisory_xact_lock(74265,1)");
        db.update("DELETE FROM lab_purchase_catalog");
        db.batchUpdate("INSERT INTO lab_purchase_catalog(code,name,specification,unit,category_code,category_name,purchasable) VALUES(?,?,?,?,?,?,?)", rows);
        return Map.of("imported", rows.size());
    }

    private static List<Object[]> read(InputStream stream) {
        try (var book = new HSSFWorkbook(stream)) {
            if (book.getNumberOfSheets() != 1) throw bad("请选择含一个存货档案工作表的公司导出文件");
            Sheet sheet = book.getSheetAt(0);
            Row header = sheet.getRow(0);
            if (header == null || sheet.getLastRowNum() > MAX_ROWS) throw bad("缺少表头，或明细超过 20,000 行");
            var format = new DataFormatter(Locale.ROOT);
            var columns = new HashMap<String,Integer>();
            for (Cell cell : header) {
                String label = readCell(cell, format);
                if (HEADERS.contains(label) && columns.putIfAbsent(label, cell.getColumnIndex()) != null) throw bad("表头重复：" + label);
            }
            for (String label : HEADERS) if (!columns.containsKey(label)) throw bad("缺少表头：" + label);
            var codes = new HashSet<String>();
            var rows = new ArrayList<Object[]>();
            for (Row row : sheet) {
                if (row.getRowNum() == 0) continue;
                var values = new ArrayList<String>();
                for (String label : HEADERS) values.add(readCell(row.getCell(columns.get(label)), format));
                if (values.stream().allMatch(String::isEmpty)) continue;
                String code = values.get(0), name = values.get(1), spec = values.get(2), unit = values.get(3);
                String categoryCode = values.get(4), categoryName = values.get(5), purchase = values.get(6);
                if (!code.matches("[A-Za-z0-9][A-Za-z0-9._/-]{0,63}") || !codes.add(code.toLowerCase(Locale.ROOT)) || name.isEmpty() || name.length() > 200
                    || spec.length() > 200 || unit.isEmpty() || unit.length() > 30 || categoryCode.length() > 64 || categoryName.length() > 200
                    || !Set.of("是", "否").contains(purchase)) throw bad("第 " + (row.getRowNum() + 1) + " 行编码重复，或档案字段无效");
                rows.add(new Object[]{code, name, spec, unit, categoryCode, categoryName, "是".equals(purchase)});
            }
            if (rows.isEmpty()) throw bad("存货档案没有数据行");
            return rows;
        } catch (ServiceException error) {
            throw error;
        } catch (IOException | RuntimeException error) {
            throw bad("无法读取公司存货档案，请使用 Excel 97–2003 .xls 原文件");
        }
    }

    private static String readCell(Cell cell, DataFormatter format) {
        if (cell == null) return "";
        if (cell.getCellType() == CellType.FORMULA || cell.getCellType() == CellType.ERROR)
            throw bad("单元格 " + cell.getAddress() + " 含公式或错误值，请粘贴为值后重试");
        return format.formatCellValue(cell).strip();
    }

    private static ServiceException bad(String message) { return new ServiceException(message, 400); }
}
