package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.lab.service.MaterialFamilyService;
import java.util.Map;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController @RequestMapping("/api/lab/materials") @PreAuthorize("@ss.hasPermi('materials:basic')")
public class MaterialFamilyController {
    private final MaterialFamilyService families;
    public MaterialFamilyController(MaterialFamilyService families){this.families=families;}
    @GetMapping("/families") public AjaxResult list(@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize,@RequestParam(defaultValue="") String q){return AjaxResult.success(families.list(page,pageSize,q));}
    @GetMapping("/inventory/families") public AjaxResult inventory(@RequestParam Map<String,String> filters){return AjaxResult.success(families.inventory(filters));}
    @PreAuthorize(MaterialCatalogController.WRITE)
    @Log(title="新增物资品种",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/families") public AjaxResult create(@RequestBody ObjectNode b){return AjaxResult.success(families.create(b));}
    @PreAuthorize(MaterialCatalogController.WRITE)
    @Log(title="修改物资品种",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PutMapping("/families/{id}") public AjaxResult rename(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(families.rename(id,b));}
    @PreAuthorize(MaterialCatalogController.WRITE)
    @Log(title="调整物资品种关联",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/families/membership") public AjaxResult membership(@RequestBody ObjectNode b){return AjaxResult.success(families.membership(b));}
}
