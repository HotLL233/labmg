package com.ruoyi.lab.controller;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.lab.service.MaterialBorrowIncidentService;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;
@RestController @RequestMapping("/api/lab/materials/incidents") @PreAuthorize("@ss.hasPermi('materials:read') and @ss.hasPermi('materials:issue') and @ss.hasPermi('materials:stock:adjust') and @ss.hasPermi('materials:amount:read')")
public class MaterialBorrowIncidentController {
 private final MaterialBorrowIncidentService incidents;public MaterialBorrowIncidentController(MaterialBorrowIncidentService incidents){this.incidents=incidents;}
 @GetMapping public AjaxResult list(@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize,@RequestParam(defaultValue="open") String state){return AjaxResult.success(incidents.list(page,pageSize,state));}
 @GetMapping("/stocks/{id}") public AjaxResult stockDetail(@PathVariable long id){return AjaxResult.success(incidents.stock(id));}
 @GetMapping("/issues/{issue}") public AjaxResult detail(@PathVariable long issue){return AjaxResult.success(incidents.detail(issue));}
 @Log(title="登记借用异常",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/issues/{issue}/report") public AjaxResult report(@PathVariable long issue,@RequestBody ObjectNode body){return AjaxResult.success(incidents.report(issue,body));}
 @Log(title="登记在库异常",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/stock/report") public AjaxResult stock(@RequestBody ObjectNode body){return AjaxResult.success(incidents.reportStock(body));}
 @Log(title="处理物资异常",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/issues/{issue}/reports/{report}/resolve") public AjaxResult resolve(@PathVariable long issue,@PathVariable long report,@RequestBody ObjectNode body){return AjaxResult.success(incidents.resolve(issue,report,body));}
}
