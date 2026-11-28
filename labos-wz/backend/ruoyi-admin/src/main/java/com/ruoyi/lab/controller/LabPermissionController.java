package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.lab.service.LabPermissionService;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController @RequestMapping("/api/lab/permissions")
public class LabPermissionController {
    private final LabPermissionService service;public LabPermissionController(LabPermissionService service){this.service=service;}
    @GetMapping @PreAuthorize(LabAccountController.READ) public AjaxResult index(){return AjaxResult.success(service.index());}
    @GetMapping("/roles") @PreAuthorize(LabAccountController.READ) public AjaxResult roles(){return AjaxResult.success(service.index().get("roles"));}
    @PutMapping("/roles/{role}") @PreAuthorize(LabAccountController.WRITE)
    @Log(title="修改角色权限", businessType=BusinessType.UPDATE, isSaveRequestData=false, isSaveResponseData=false)
    public AjaxResult save(@PathVariable String role, @RequestBody ObjectNode body) {
        return AjaxResult.success(service.save(role, body));
    }
    @RequestMapping(path={"/roles","/roles/{role}"}, method={RequestMethod.POST,RequestMethod.DELETE})
    @PreAuthorize(LabAccountController.WRITE)
    public AjaxResult fixedRoles(){throw new ServiceException("内置角色不可新增或删除",403);}
}
