package com.ruoyi.lab.controller;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.lab.service.MaterialBackupService;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController @RequestMapping("/api/lab/materials") @PreAuthorize("@ss.hasPermi('materials:read')")
public class MaterialBackupController {
    private final MaterialBackupService backup;private final com.ruoyi.lab.service.LegacyMaterialArchiveService legacy;
    public MaterialBackupController(MaterialBackupService backup,com.ruoyi.lab.service.LegacyMaterialArchiveService legacy){this.backup=backup;this.legacy=legacy;}
    @Log(title="导出物资完整备份",businessType=BusinessType.EXPORT,isSaveRequestData=false,isSaveResponseData=false) @GetMapping("/backup") public AjaxResult backup(){return AjaxResult.success(backup.backup());}
    @PostMapping("/backup/preflight") public AjaxResult preflight(@RequestBody ObjectNode b){return AjaxResult.success(b.has("platformFormat")?backup.preview(b):legacy.preview(b));}
    @PostMapping("/restore") @Log(title="恢复物资完整备份",businessType=BusinessType.IMPORT,isSaveRequestData=false,isSaveResponseData=false) public AjaxResult restore(@RequestBody ObjectNode b){return AjaxResult.success(b.has("platformFormat")?backup.restore(b):legacy.restore(b));}
}
