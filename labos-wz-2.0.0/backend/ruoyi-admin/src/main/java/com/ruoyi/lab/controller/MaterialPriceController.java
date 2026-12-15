package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.lab.service.MaterialPriceService;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController @RequestMapping("/api/lab/materials")
@PreAuthorize("@ss.hasPermi('materials:receive') and @ss.hasPermi('materials:amount:read')")
public class MaterialPriceController {
    private final MaterialPriceService prices;
    public MaterialPriceController(MaterialPriceService prices){this.prices=prices;}
    @GetMapping("/prices") public AjaxResult list(@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize,@RequestParam(defaultValue="pending") String state){return AjaxResult.success(prices.list(page,pageSize,state));}
    @GetMapping("/inbound") public AjaxResult inbound(@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize,@RequestParam(defaultValue="all") String state,@RequestParam(required=false) Long stockId){return AjaxResult.success(prices.inbound(page,pageSize,state,stockId));}
    private static long key(String source,long id){
        if(id<=0||id>9007199254740991L)throw new com.ruoyi.common.exception.ServiceException("入库来源编号无效",400);
        return switch(source){case "receipts" -> id;case "opening-items" -> -id;default -> throw new com.ruoyi.common.exception.ServiceException("未知的补价来源",404);};
    }
    @GetMapping("/{source:receipts|opening-items}/{id}/price") public AjaxResult get(@PathVariable String source,@PathVariable long id){return AjaxResult.success(prices.get(key(source,id)));}
    @GetMapping("/{source:receipts|opening-items}/{id}/price/returns") public AjaxResult returns(@PathVariable String source,@PathVariable long id){return AjaxResult.success(prices.returns(key(source,id)));}
    @PostMapping("/{source:receipts|opening-items}/{id}/price/preview") public AjaxResult preview(@PathVariable String source,@PathVariable long id,@RequestBody ObjectNode body){return AjaxResult.success(prices.preview(key(source,id),body));}
    @Log(title="确认入库金额",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    @PostMapping("/{source:receipts|opening-items}/{id}/price") public AjaxResult confirm(@PathVariable String source,@PathVariable long id,@RequestBody ObjectNode body){return AjaxResult.success(prices.confirm(key(source,id),body));}
}
