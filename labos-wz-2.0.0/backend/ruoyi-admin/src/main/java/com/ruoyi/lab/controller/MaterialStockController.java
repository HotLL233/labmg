package com.ruoyi.lab.controller;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.lab.service.MaterialStockService;
import java.util.Map;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController @RequestMapping("/api/lab/materials/stock") @PreAuthorize("@ss.hasPermi('materials:read')")
public class MaterialStockController {
    private final MaterialStockService stock;
    private final com.ruoyi.lab.service.MaterialAdjustmentService adjustments;
    private final com.ruoyi.lab.service.MaterialLocationService locations;
    public MaterialStockController(MaterialStockService stock,com.ruoyi.lab.service.MaterialAdjustmentService adjustments,com.ruoyi.lab.service.MaterialLocationService locations){this.stock=stock;this.adjustments=adjustments;this.locations=locations;}
    @Log(title="修改库存库位",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PutMapping("/location") public AjaxResult location(@RequestBody ObjectNode b){return AjaxResult.success(locations.put(b));}
    @GetMapping("/location/history") public AjaxResult locationHistory(@RequestParam long catalogId,@RequestParam long regionId,@RequestParam String warehouse,@RequestParam(defaultValue="") String batch,@RequestParam(defaultValue="") String expiryDate){return AjaxResult.success(locations.history(catalogId,regionId,warehouse,batch,expiryDate));}
    @PreAuthorize("@ss.hasPermi('materials:basic')") @GetMapping("/units") public AjaxResult units(@RequestParam Map<String,String> filters){return AjaxResult.success(stock.units(filters));}
    @GetMapping("/units/{id}/movements") public AjaxResult unitTrace(@PathVariable long id){return AjaxResult.success(stock.unitTrace(id));}
    @GetMapping("/movements") public AjaxResult movements(@RequestParam Map<String,String> filters){return AjaxResult.success(stock.movements(filters));}
    @Log(title="库存调整",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/adjustments") public AjaxResult adjust(@RequestBody ObjectNode b){return AjaxResult.success(adjustments.adjust(b));}
    static final String VIEW="@ss.hasAnyPermi('materials:basic,materials:stock:view')";
    @PreAuthorize(VIEW) @GetMapping("/batches") public AjaxResult batches(@RequestParam Map<String,String> filters){return AjaxResult.success(stock.batches(filters));}
    @PreAuthorize(VIEW) @GetMapping("/specifications") public AjaxResult specifications(@RequestParam Map<String,String> filters){return AjaxResult.success(stock.specifications(filters));}
}
