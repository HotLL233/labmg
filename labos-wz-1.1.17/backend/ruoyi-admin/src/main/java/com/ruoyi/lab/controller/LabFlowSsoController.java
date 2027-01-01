package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Anonymous;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.constant.Constants;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.utils.SecurityUtils;
import com.ruoyi.framework.web.service.LabFlowSsoService;
import org.springframework.http.CacheControl;
import org.springframework.http.ResponseEntity;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.PutMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RestController;
import tools.jackson.databind.node.ObjectNode;

@RestController
@RequestMapping("/api/lab/sso")
public class LabFlowSsoController
{
    private final LabFlowSsoService ssoService;

    public LabFlowSsoController(LabFlowSsoService ssoService)
    {
        this.ssoService = ssoService;
    }

    @Anonymous
    @PostMapping("/login")
    public AjaxResult login(@RequestBody ObjectNode body)
    {
        String ticket = body == null ? "" : body.path("ticket").asString("");
        boolean remember = body != null && body.path("rememberSession").asBoolean(false);
        String token = ssoService.ssoLogin(ticket, remember);
        AjaxResult ajax = AjaxResult.success();
        ajax.put(Constants.TOKEN, token);
        return ajax;
    }

    @GetMapping("/config")
    @PreAuthorize(LabAccountController.READ)
    public ResponseEntity<AjaxResult> getConfig()
    {
        return ResponseEntity.ok()
            .cacheControl(CacheControl.noStore())
            .body(AjaxResult.success(ssoService.getConfigView()));
    }

    @PutMapping("/config")
    @PreAuthorize(LabAccountController.WRITE)
    @Log(title = "修改 LabFlow SSO 接入配置", businessType = BusinessType.UPDATE, isSaveRequestData = false, isSaveResponseData = false)
    public ResponseEntity<AjaxResult> updateConfig(@RequestBody ObjectNode body)
    {
        boolean enabled = body != null && body.path("enabled").asBoolean(false);
        String labflowBaseUrl = body == null ? "" : body.path("labflowBaseUrl").asString("");
        String ssoSecret = body == null ? "" : body.path("ssoSecret").asString("");
        boolean clearSecret = body != null && body.path("clearSecret").asBoolean(false);
        var result = ssoService.updateConfig(
            enabled,
            labflowBaseUrl,
            ssoSecret,
            clearSecret,
            SecurityUtils.getUserId(),
            SecurityUtils.getUsername());
        return ResponseEntity.ok()
            .cacheControl(CacheControl.noStore())
            .body(AjaxResult.success(result));
    }

    @PostMapping("/config/test")
    @PreAuthorize(LabAccountController.WRITE)
    public ResponseEntity<AjaxResult> testConnection(@RequestBody(required = false) ObjectNode body)
    {
        String labflowBaseUrl = body == null ? "" : body.path("labflowBaseUrl").asString("");
        String ssoSecret = body == null ? "" : body.path("ssoSecret").asString("");
        return ResponseEntity.ok()
            .cacheControl(CacheControl.noStore())
            .body(AjaxResult.success(ssoService.testConnection(labflowBaseUrl, ssoSecret)));
    }
}
