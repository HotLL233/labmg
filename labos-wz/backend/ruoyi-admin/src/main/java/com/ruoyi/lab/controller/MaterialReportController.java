package com.ruoyi.lab.controller;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.lab.service.MaterialReportService;
import java.util.Map;
import org.springframework.http.*;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;

@RestController @RequestMapping("/api/lab/materials")
public class MaterialReportController {
    private final MaterialReportService report;public MaterialReportController(MaterialReportService report){this.report=report;}
    @Log(title="导出物资业务报表",businessType=BusinessType.EXPORT,isSaveRequestData=false,isSaveResponseData=false) @GetMapping("/export.xlsx") @PreAuthorize("@ss.hasPermi('materials:read') and @ss.hasPermi('materials:export')")
    public ResponseEntity<byte[]> export(@RequestParam Map<String,String> f){return ResponseEntity.ok().cacheControl(CacheControl.noStore()).contentType(MediaType.parseMediaType("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")).header(HttpHeaders.CONTENT_DISPOSITION,"attachment; filename=\"labos-report.xlsx\"").body(report.workbook(f));}
}
