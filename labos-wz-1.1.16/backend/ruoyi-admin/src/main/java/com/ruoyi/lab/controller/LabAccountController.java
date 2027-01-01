package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.lab.service.LabAccountService;
import java.util.Map;
import org.springframework.http.*;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController @RequestMapping("/api/lab/users")
public class LabAccountController {
    static final String READ="@ss.hasRole('admin')",WRITE=READ;
    private final LabAccountService accounts;public LabAccountController(LabAccountService accounts){this.accounts=accounts;}
    @GetMapping @PreAuthorize(READ) public AjaxResult list(){return AjaxResult.success(accounts.list());}
    @Log(title="本人修改密码",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    @PutMapping("/me/password") @PreAuthorize("isAuthenticated()") public AjaxResult changeOwnPassword(@RequestBody Map<String,String> b){accounts.changeOwnPassword(b.get("oldPassword"),b.get("newPassword"));return AjaxResult.success();}
    @Log(title="新增人员账号",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false) @PostMapping @PreAuthorize(WRITE) public AjaxResult add(@RequestBody ObjectNode b){return AjaxResult.success(accounts.save(null,b));}
    @Log(title="修改人员账号",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PutMapping("/{id}") @PreAuthorize(WRITE) public AjaxResult update(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(accounts.save(id,b));}
    @Log(title="删除人员账号",businessType=BusinessType.DELETE,isSaveRequestData=false,isSaveResponseData=false) @DeleteMapping("/{id}") @PreAuthorize(WRITE) public AjaxResult delete(@PathVariable long id){return AjaxResult.success(accounts.delete(id));}
    @Log(title="导入人员账号",businessType=BusinessType.IMPORT,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/import") @PreAuthorize(WRITE) public AjaxResult importRows(@RequestBody ObjectNode b){return AjaxResult.success(accounts.importRows(b));}
    @Log(title="导出人员账号",businessType=BusinessType.EXPORT,isSaveRequestData=false,isSaveResponseData=false) @GetMapping("/export") @PreAuthorize(READ) public ResponseEntity<byte[]> export(){return ResponseEntity.ok().cacheControl(CacheControl.noStore()).contentType(MediaType.parseMediaType("text/csv;charset=UTF-8")).header(HttpHeaders.CONTENT_DISPOSITION,"attachment; filename=\"labos-users.csv\"").body(accounts.export());}
}
