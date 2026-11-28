package com.ruoyi.lab.controller;

import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.lab.service.AssetServiceHistory;
import org.springframework.http.ResponseEntity;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController
@RequestMapping("/api/lab/records/{assetId}/service-history")
public class LabAssetServiceController {
    private final AssetServiceHistory history;

    public LabAssetServiceController(AssetServiceHistory history) { this.history = history; }

    @GetMapping @PreAuthorize("@ss.hasPermi('records:assets:read')")
    public AjaxResult list(@PathVariable long assetId, @RequestParam(defaultValue="all") String kind,
                          @RequestParam(defaultValue="1") int page, @RequestParam(required=false) Long focus) {
        return AjaxResult.success(history.list(assetId,kind,page,focus));
    }

    @PostMapping @PreAuthorize("@ss.hasPermi('records:assets:write')")
    public AjaxResult add(@PathVariable long assetId, @RequestBody ObjectNode body) {
        return AjaxResult.success(history.add(assetId,body));
    }

    @PostMapping("/{eventId}/end") @PreAuthorize("@ss.hasPermi('records:assets:write')")
    public AjaxResult end(@PathVariable long assetId, @PathVariable long eventId, @RequestBody ObjectNode body) {
        return AjaxResult.success(history.end(assetId,eventId,body));
    }

    @PostMapping("/{eventId}/files") @PreAuthorize("@ss.hasPermi('records:assets:write')")
    public AjaxResult upload(@PathVariable long assetId, @PathVariable long eventId, @RequestBody ObjectNode body) {
        return AjaxResult.success(history.upload(assetId,eventId,body));
    }

    @GetMapping("/{eventId}/files/{fileId}/download") @PreAuthorize("@ss.hasPermi('records:assets:read')")
    public ResponseEntity<byte[]> download(@PathVariable long assetId, @PathVariable long eventId, @PathVariable long fileId) {
        return LabFileController.attachment(history.download(assetId,eventId,fileId));
    }
}
