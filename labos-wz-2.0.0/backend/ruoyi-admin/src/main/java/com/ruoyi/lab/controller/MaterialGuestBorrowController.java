package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.lab.service.MaterialGuestBorrowService;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController @RequestMapping("/api/lab/materials/guest-borrows")
@PreAuthorize("@ss.hasPermi('materials:read') and @ss.hasPermi('materials:issue') and @ss.hasRole('MATERIAL')")
public class MaterialGuestBorrowController {
    private final MaterialGuestBorrowService guests;
    public MaterialGuestBorrowController(MaterialGuestBorrowService guests){this.guests=guests;}
    @GetMapping public AjaxResult list(@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize){return AjaxResult.success(guests.list(page,pageSize));}
    @Log(title="启用无账号领用标签",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    @PostMapping("/labels/prepare") public AjaxResult prepare(@RequestBody ObjectNode b){return AjaxResult.success(guests.prepareLabel(b));}
    @Log(title="停用无账号领用标签",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    @PostMapping("/labels/revoke") public AjaxResult revoke(@RequestBody ObjectNode b){return AjaxResult.success(guests.revokeLabel(b));}
    @Log(title="批准无账号领用",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    @PostMapping("/{id}/approve") public AjaxResult approve(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(guests.approve(id,b));}
    @Log(title="驳回无账号领用",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    @PostMapping("/{id}/reject") public AjaxResult reject(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(guests.reject(id,b));}
}
