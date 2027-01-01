package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Anonymous;
import com.ruoyi.common.constant.Constants;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.framework.web.service.LabFlowSsoService;
import org.springframework.web.bind.annotation.PostMapping;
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
}
