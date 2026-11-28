package com.ruoyi.lab.controller;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.lab.service.MaterialInventoryCountService;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;
@RestController @RequestMapping("/api/lab/materials/inventory-counts") @PreAuthorize("@ss.hasPermi('materials:stock:adjust') and @ss.hasPermi('materials:amount:read')")
public class MaterialInventoryCountController {
 private final MaterialInventoryCountService counts; public MaterialInventoryCountController(MaterialInventoryCountService counts){this.counts=counts;}
 @GetMapping public AjaxResult list(@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize){return AjaxResult.success(counts.list(page,pageSize));}
 @GetMapping("/{id}") public AjaxResult detail(@PathVariable long id){return AjaxResult.success(counts.detail(id));}
 @Log(title="创建盘点单",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false) @PostMapping public AjaxResult create(@RequestBody ObjectNode body){return AjaxResult.success(counts.create(body));}
 @Log(title="追加盘点批次",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/{id}/lines") public AjaxResult add(@PathVariable long id,@RequestBody ObjectNode body){return AjaxResult.success(counts.addLines(id,body));}
 @Log(title="移除盘点批次",businessType=BusinessType.DELETE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/{id}/lines/{lineId}/remove") public AjaxResult remove(@PathVariable long id,@PathVariable long lineId,@RequestBody ObjectNode body){return AjaxResult.success(counts.removeLine(id,lineId,body));}
 @Log(title="登记盘点明细",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PutMapping("/{id}/lines/{lineId}") public AjaxResult save(@PathVariable long id,@PathVariable long lineId,@RequestBody ObjectNode body){return AjaxResult.success(counts.saveLine(id,lineId,body));}
 @Log(title="刷新盘点明细",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/{id}/lines/{lineId}/refresh") public AjaxResult refresh(@PathVariable long id,@PathVariable long lineId,@RequestBody ObjectNode body){return AjaxResult.success(counts.refreshLine(id,lineId,body));}
 @Log(title="确认盘点单",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/{id}/submit") public AjaxResult submit(@PathVariable long id,@RequestBody ObjectNode body){return AjaxResult.success(counts.submit(id,body));}
 @Log(title="取消盘点单",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/{id}/cancel") public AjaxResult cancel(@PathVariable long id,@RequestBody ObjectNode body){return AjaxResult.success(counts.cancel(id,body));}
}
