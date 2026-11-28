package com.ruoyi.lab.controller;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.lab.service.MaterialScanService;
import java.util.Map;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController @RequestMapping("/api/lab/materials") @PreAuthorize("@ss.hasPermi('materials:read')")
public class MaterialScanController {
    private final MaterialScanService scan;public MaterialScanController(MaterialScanService scan){this.scan=scan;}
    @GetMapping("/catalog/{id}/barcodes") public AjaxResult list(@PathVariable long id,@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize){return AjaxResult.success(scan.barcodes(id,page,pageSize));}
    @PostMapping("/catalog/{id}/barcodes") @Log(title="绑定包装码",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false) public AjaxResult bind(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(scan.bind(id,b));}
    @DeleteMapping("/barcodes/{id}") @Log(title="解除包装码",businessType=BusinessType.DELETE,isSaveRequestData=false,isSaveResponseData=false) public AjaxResult unbind(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(scan.unbind(id,b));}
    @PreAuthorize("@ss.hasPermi('materials:basic')") @PostMapping("/scan/resolve") public AjaxResult resolve(@RequestBody ObjectNode b){return AjaxResult.success(scan.resolve(b));}
    @PreAuthorize("@ss.hasPermi('materials:basic')") @GetMapping("/scan/labels/{kind}/{code}") public AjaxResult resolveLabel(@PathVariable String kind,@PathVariable String code){return AjaxResult.success(scan.resolveLabel(kind,code));}
    @GetMapping("/acceptance") public AjaxResult acceptance(@RequestParam Map<String,String> f){return AjaxResult.success(scan.acceptance(f));}
}
