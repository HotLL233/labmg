package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.lab.service.MaterialWorkbookService;
import org.springframework.http.*;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController
@RequestMapping("/api/lab/materials/catalog")
public class MaterialWorkbookController {
    private final MaterialWorkbookService sheets;
    public MaterialWorkbookController(MaterialWorkbookService sheets) {this.sheets=sheets;}
    @PostMapping("/import") @PreAuthorize(MaterialCatalogController.WRITE)
    @Log(title="物资主档导入",businessType=BusinessType.IMPORT,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult upload(@RequestBody ObjectNode input){return AjaxResult.success(sheets.importRows(input));}
    @Log(title="下载物资档案工作簿",businessType=BusinessType.EXPORT,isSaveRequestData=false,isSaveResponseData=false) @GetMapping("/{file:template|export\\.xlsx}") @PreAuthorize("@ss.hasPermi('materials:read') and @ss.hasPermi('materials:export')")
    public ResponseEntity<byte[]> download(@PathVariable String file,@RequestParam(defaultValue="") String q,@RequestParam(required=false) Long categoryId,
            @RequestParam(defaultValue="true") String active,@RequestParam(defaultValue="") String trackingMode) {
        boolean template=file.equals("template");return ResponseEntity.ok().cacheControl(CacheControl.noStore()).contentType(MediaType.parseMediaType("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"))
                .header(HttpHeaders.CONTENT_DISPOSITION,"attachment; filename=\"labos-catalog-"+(template?"template":"export")+".xlsx\"").body(sheets.workbook(template,q,categoryId,active,trackingMode));
    }
}
