package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.utils.SecurityUtils;
import com.ruoyi.framework.web.service.PermissionService;
import com.ruoyi.lab.service.MaterialNoticeService;
import com.ruoyi.lab.service.MaterialWatchService;
import java.util.Map;
import org.springframework.http.CacheControl;
import org.springframework.http.ResponseEntity;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController
@RequestMapping("/api/lab")
public class MaterialWatchController {
    static final String KEEPER="@ss.hasRole('admin') or (@ss.hasRole('MATERIAL') and @ss.hasPermi('materials:thresholds:write'))";
    static final String INBOX="@ss.hasAnyRoles('admin,MATERIAL')";
    private final MaterialWatchService watch;
    private final MaterialNoticeService notices;
    private final PermissionService permissions;
    public MaterialWatchController(MaterialWatchService watch,MaterialNoticeService notices,PermissionService permissions){this.watch=watch;this.notices=notices;this.permissions=permissions;}

    @GetMapping("/materials/watch") @PreAuthorize("@ss.hasPermi('materials:basic')")
    public AjaxResult list(@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize){
        return AjaxResult.success(watch.warnings(page,pageSize,SecurityUtils.isAdmin()||permissions.hasRole("MATERIAL")&&permissions.hasPermi("materials:thresholds:write")));
    }
    @GetMapping("/materials/watch/{key}") @PreAuthorize("@ss.hasPermi('materials:basic')")
    public AjaxResult candidate(@PathVariable String key){
        var row=watch.candidate(key);
        row.put("requested",row.remove("requestId")!=null);row.remove("requestStatus");row.remove("note");
        return AjaxResult.success(row);
    }
    @GetMapping("/materials/watch/reference-price/{catalog}") @PreAuthorize("@ss.hasPermi('materials:basic')")
    public AjaxResult reference(@PathVariable long catalog){return AjaxResult.success(watch.referencePrice(catalog));}
    @GetMapping("/materials/watch/settings") @PreAuthorize(KEEPER)
    public AjaxResult settings(){return AjaxResult.success(watch.settings());}
    @PutMapping("/materials/watch/settings") @PreAuthorize(KEEPER)
    @Log(title="库存预警设置",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult settings(@RequestBody ObjectNode body){return AjaxResult.success(watch.saveSettings(body));}
    @PutMapping("/materials/watch/rules/{kind}/{target}") @PreAuthorize(KEEPER)
    @Log(title="物资闲置规则",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult rule(@PathVariable String kind,@PathVariable long target,@RequestBody ObjectNode body){return AjaxResult.success(watch.rule(kind,target,body));}
    @PostMapping("/materials/watch/{key}/actions") @PreAuthorize(KEEPER)
    @Log(title="处理库存预警",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult handle(@PathVariable String key,@RequestBody ObjectNode body){watch.handle(key,body);return AjaxResult.success();}
    @GetMapping("/materials/watch/deferred") @PreAuthorize(KEEPER)
    public AjaxResult deferred(){return AjaxResult.success(watch.actions(null,true));}
    @GetMapping("/materials/watch/history/{stock}") @PreAuthorize("@ss.hasPermi('materials:read')")
    public AjaxResult history(@PathVariable long stock,@RequestParam(defaultValue="1") int page){return AjaxResult.success(watch.history(stock,page));}

    @GetMapping("/notifications") @PreAuthorize(INBOX)
    public ResponseEntity<AjaxResult> inbox(){return noCache(AjaxResult.success(notices.inbox()));}
    @PostMapping("/notifications/{month}/read") @PreAuthorize(INBOX)
    public AjaxResult read(@PathVariable String month){notices.markRead(month);return AjaxResult.success();}
    @GetMapping("/notifications/channel") @PreAuthorize(LabAccountController.READ)
    public ResponseEntity<AjaxResult> channel(){return noCache(AjaxResult.success(watch.settings()));}
    @PutMapping("/notifications/channel") @PreAuthorize(LabAccountController.WRITE)
    @Log(title="钉钉通知渠道",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public ResponseEntity<AjaxResult> channel(@RequestBody ObjectNode body){return noCache(AjaxResult.success(notices.robot(body)));}
    @PostMapping("/notifications/channel/test") @PreAuthorize(LabAccountController.WRITE)
    @Log(title="测试钉钉通知",businessType=BusinessType.OTHER,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult test(){notices.testRobot();return AjaxResult.success(Map.of("sent",true));}

    private ResponseEntity<AjaxResult> noCache(AjaxResult value){return ResponseEntity.ok().cacheControl(CacheControl.noStore()).body(value);}
}
