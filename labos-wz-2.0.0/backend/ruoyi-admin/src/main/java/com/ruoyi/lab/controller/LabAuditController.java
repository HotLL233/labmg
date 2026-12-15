package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.lab.service.LabAuditService;
import java.util.Map;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.util.MultiValueMap;
import org.springframework.web.bind.annotation.*;

@RestController
@RequestMapping("/api/lab/audit")
public class LabAuditController {
    private final LabAuditService service;
    public LabAuditController(LabAuditService service) { this.service=service; }

    @GetMapping @PreAuthorize("@ss.hasPermi('audit:read')")
    public AjaxResult list(@RequestParam(required=false) String entity,@RequestParam(required=false) String entityId,
        @RequestParam(required=false) Integer page,@RequestParam(required=false) Integer pageSize) {
        return AjaxResult.success(service.list(entity,entityId,page,pageSize));
    }
    @GetMapping("/operations") @PreAuthorize("@ss.hasPermi('audit:read')")
    public AjaxResult operations(@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize) { return AjaxResult.success(service.operations(page,pageSize)); }
    @GetMapping("/logins") @PreAuthorize("@ss.hasPermi('audit:read')")
    public AjaxResult logins(@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize) { return AjaxResult.success(service.logins(page,pageSize)); }
    @DeleteMapping("/{id}") @PreAuthorize("@ss.hasPermi('audit:delete')") @Log(title="删除实验室审计日志",businessType=BusinessType.DELETE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult remove(@PathVariable long id) { service.remove(id); return AjaxResult.success(Map.of("ok",true)); }
    @DeleteMapping @PreAuthorize("@ss.hasPermi('audit:delete')") @Log(title="清理实验室审计日志",businessType=BusinessType.CLEAN,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult clear(@RequestParam MultiValueMap<String,String> filters) { return AjaxResult.success(Map.of("ok",true,"deleted",service.clear(filters))); }
}
