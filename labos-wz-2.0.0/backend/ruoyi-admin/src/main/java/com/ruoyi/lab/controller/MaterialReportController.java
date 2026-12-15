package com.ruoyi.lab.controller;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.core.domain.AjaxResult;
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
    @GetMapping("/requests/{id}/paper") @PreAuthorize("@ss.hasPermi('materials:basic')")
    public AjaxResult paper(@PathVariable long id,@RequestParam int revision,@RequestParam String kind,@RequestParam(defaultValue="blank") String source){return AjaxResult.success(report.paper(id,revision,kind,source));}
    @Log(title="导出物资打印单据",businessType=BusinessType.EXPORT,isSaveRequestData=false,isSaveResponseData=false)
    @GetMapping("/requests/{id}/paper.xlsx") @PreAuthorize("@ss.hasPermi('materials:read') and @ss.hasPermi('materials:export')")
    public ResponseEntity<byte[]> paperExcel(@PathVariable long id,@RequestParam int revision,@RequestParam String kind,@RequestParam(defaultValue="blank") String source){
        var paper=report.paper(id,revision,kind,source);
        return ResponseEntity.ok().cacheControl(CacheControl.noStore()).contentType(MediaType.parseMediaType("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"))
            .header(HttpHeaders.CONTENT_DISPOSITION,"attachment; filename=\"labos-"+kind+"-"+id+"-r"+paper.revision()+".xlsx\"").body(MaterialReportService.paperWorkbook(paper));
    }
}
