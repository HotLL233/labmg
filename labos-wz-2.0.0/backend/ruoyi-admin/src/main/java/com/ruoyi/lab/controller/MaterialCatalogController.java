package com.ruoyi.lab.controller;

import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.lab.service.MaterialCatalogService;
import java.util.Map;
import tools.jackson.databind.node.ObjectNode;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;

@RestController
@RequestMapping("/api/lab/materials")
@PreAuthorize("@ss.hasPermi('materials:read')")
public class MaterialCatalogController {
    static final String WRITE="@ss.hasPermi('materials:read') and @ss.hasPermi('materials:catalog') and (@ss.hasRole('admin') or @ss.hasRole('MATERIAL'))";
    private final MaterialCatalogService catalog;
    public MaterialCatalogController(MaterialCatalogService catalog) { this.catalog = catalog; }

    @PreAuthorize("@ss.hasPermi('materials:basic')")
    @GetMapping("/catalog")
    public AjaxResult list(@RequestParam(defaultValue="1") int page, @RequestParam(defaultValue="20") int pageSize,
            @RequestParam(defaultValue="") String q, @RequestParam(required=false) Long categoryId,
            @RequestParam(defaultValue="true") String active, @RequestParam(defaultValue="") String trackingMode) {
        return AjaxResult.success(catalog.list(page, pageSize, q, categoryId, active, trackingMode));
    }
    @PostMapping("/catalog") @Log(title="物资建档",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false)
    @PreAuthorize(WRITE)
    public AjaxResult create(@RequestHeader(value="Idempotency-Key",required=false) String key,@RequestBody ObjectNode body) { return AjaxResult.success(catalog.create(key,body)); }
    @PatchMapping("/catalog/{id}") @Log(title="物资主档资料",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    @PreAuthorize(WRITE)
    public AjaxResult edit(@PathVariable long id,@RequestBody ObjectNode body) { return AjaxResult.success(catalog.edit(id,body)); }
    @PreAuthorize("@ss.hasPermi('materials:basic')")
    @GetMapping("/catalog/{id:\\d+}") public AjaxResult detail(@PathVariable long id) { return AjaxResult.success(Map.of("catalog",catalog.master(id))); }
    @DeleteMapping("/catalog/{id}") @PreAuthorize(WRITE) @Log(title="删除未引用物资",businessType=BusinessType.DELETE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult delete(@PathVariable long id,@RequestBody ObjectNode body) { return AjaxResult.success(catalog.delete(id,body)); }
    @PutMapping("/catalog/{id}/tracking-mode") @PreAuthorize(WRITE) @Log(title="物资管理方式",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult tracking(@PathVariable long id,@RequestBody ObjectNode body) { return AjaxResult.success(catalog.tracking(id,body)); }
    @GetMapping("/catalog/{catalogId}/opening-items")
    public AjaxResult openingItems(@PathVariable long catalogId) { return AjaxResult.success(catalog.openingItems(catalogId)); }
    @GetMapping("/stock/{scope:batches|units}/{id}/opening")
    public AjaxResult opening(@PathVariable String scope,@PathVariable long id) { return AjaxResult.success(catalog.opening(scope.equals("units"),id)); }
    @PutMapping("/stock/{scope:batches|units}/{id}/opening") @Log(title="实物开封资料",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    @PreAuthorize("@ss.hasPermi('materials:read') and @ss.hasPermi('materials:opening:write')")
    public AjaxResult opening(@PathVariable String scope,@PathVariable long id,@RequestBody ObjectNode body) { return AjaxResult.success(catalog.opening(scope.equals("units"),id,body)); }
}
