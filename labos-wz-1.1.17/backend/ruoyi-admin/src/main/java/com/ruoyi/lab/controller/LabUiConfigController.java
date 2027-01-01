package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.lab.service.LabUiConfigService;
import com.ruoyi.lab.service.LabUiConfigService.Panel;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController
@RequestMapping("/api/lab")
public class LabUiConfigController {
    private final LabUiConfigService service;
    public LabUiConfigController(LabUiConfigService service) { this.service = service; }

    // Both the editor and the shell read all rows, including hidden ones; authorization lives on business endpoints.
    @GetMapping("/ui-config/{panel:nav|dashboard}")
    @PreAuthorize("@ss.hasAnyPermi('materials:basic,materials:read,materials:stock:view,records:read,dashboard:read,permissions:read,audit:read,trash:read,backup:read,backup:restore,export:read')")
    public AjaxResult list(@PathVariable Panel panel) { return AjaxResult.success(service.list(panel)); }
    @GetMapping("/ui-config/{panel:nav|dashboard}/{key}") @PreAuthorize(LabAccountController.READ)
    public AjaxResult row(@PathVariable Panel panel,@PathVariable String key) { return AjaxResult.success(service.row(panel,key,false)); }
    @Log(title="新增导航",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/ui-config/nav") @PreAuthorize(LabAccountController.WRITE)
    public AjaxResult add(@RequestBody ObjectNode body) { return AjaxResult.success(service.save(Panel.nav,null,body)); }
    @Log(title="修改界面配置",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PutMapping("/ui-config/{panel:nav|dashboard}/{key}") @PreAuthorize(LabAccountController.WRITE)
    public AjaxResult edit(@PathVariable Panel panel,@PathVariable String key,@RequestBody ObjectNode body) { return AjaxResult.success(service.save(panel,key,body)); }
    @Log(title="删除导航",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @DeleteMapping("/ui-config/nav/{key}") @PreAuthorize(LabAccountController.WRITE)
    public AjaxResult delete(@PathVariable String key) { service.removeNav(key); return AjaxResult.success(); }
    @Log(title="重置界面配置",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/ui-config/{panel:nav|dashboard}/reset") @PreAuthorize(LabAccountController.WRITE)
    public AjaxResult reset(@PathVariable Panel panel) { return AjaxResult.success(service.reset(panel)); }
}
