package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.lab.service.MaterialArrivalService;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController @RequestMapping("/api/lab/materials") @PreAuthorize("@ss.hasPermi('materials:read')")
public class MaterialArrivalController {
    private final MaterialArrivalService arrivals;
    private final com.ruoyi.lab.service.MaterialReceiptService receipts;
    public MaterialArrivalController(MaterialArrivalService arrivals,com.ruoyi.lab.service.MaterialReceiptService receipts){this.arrivals=arrivals;this.receipts=receipts;}
    @PreAuthorize("@ss.hasPermi('materials:basic')") @GetMapping("/receipts") public AjaxResult events(@RequestParam(required=false) Long requestId,@RequestParam(required=false) Long itemId,@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize){return AjaxResult.success(receipts.events(requestId,itemId,page,pageSize));}
    @Log(title="验收差缺结案",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/requests/{id}/items/{item}/close") public AjaxResult close(@PathVariable long id,@PathVariable long item,@RequestBody ObjectNode b){return AjaxResult.success(receipts.close(id,item,b));}
    @Log(title="处理验收撤销或冲正",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/receipts/{id}/{action:reverse|withdraw}") public AjaxResult undo(@PathVariable long id,@PathVariable String action,@RequestBody ObjectNode b){return AjaxResult.success(receipts.undo(id,action.equals("reverse")?"reversal":"withdrawal",b));}
    @GetMapping("/arrivals/recipients") @PreAuthorize("@ss.hasPermi('materials:read') and @ss.hasPermi('materials:receive')")
    public AjaxResult people(){return AjaxResult.success(arrivals.recipients());}
    @GetMapping("/stock/position") public AjaxResult position(@RequestParam long catalogId,@RequestParam long regionId,@RequestParam String warehouse,@RequestParam(defaultValue="") String batch,@RequestParam(defaultValue="") String expiryDate,@RequestParam(defaultValue="") String manufacturer){return AjaxResult.success(arrivals.position(catalogId,regionId,warehouse,batch,expiryDate,manufacturer));}
    @PreAuthorize("@ss.hasPermi('materials:basic')") @GetMapping("/requests/{id}/arrivals") public AjaxResult queue(@PathVariable long id){return AjaxResult.success(arrivals.queue(id));}
    @Log(title="确认到货并入库",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/requests/{id}/receipts/confirm") public AjaxResult confirm(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(arrivals.confirm(id,b));}
    @Log(title="登记到货验收",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/requests/{id}/receipts/batch") public AjaxResult submit(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(arrivals.submit(id,b));}
    @Log(title="复核到货验收",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/arrivals/{id}/{action:approve|reject}") public AjaxResult review(@PathVariable long id,@PathVariable String action,@RequestBody ObjectNode b){return AjaxResult.success(arrivals.review(id,action,b));}
}
