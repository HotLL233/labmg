package com.ruoyi.lab.controller;

import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.lab.service.RecordService;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;

@RestController
@RequestMapping("/api/lab")
public class LabRecordController {
    private final RecordService records;

    public LabRecordController(RecordService records) { this.records = records; }

    @GetMapping("/records") @PreAuthorize("@ss.hasPermi('records:read')")
    public AjaxResult list(@RequestParam(defaultValue="assets") String module, @RequestParam(defaultValue="") String q,
        @RequestParam(required=false) String from, @RequestParam(required=false) String to) {
        return AjaxResult.success(records.list(module,q,from,to,false));
    }

    @GetMapping("/records/{id}") @PreAuthorize("@ss.hasPermi('records:read')")
    public AjaxResult get(@PathVariable long id) { return AjaxResult.success(records.read(id)); }

    @GetMapping("/records/{id}/history") @PreAuthorize("@ss.hasPermi('records:assets:read')")
    public AjaxResult history(@PathVariable long id) { return AjaxResult.success(records.assetHistory(id)); }

    @PostMapping("/records") @PreAuthorize("@ss.hasPermi('records:write')")
    public AjaxResult add(@RequestBody String raw) { return AjaxResult.success(records.save(null,raw)); }

    @PutMapping("/records/{id}") @PreAuthorize("@ss.hasPermi('records:write')")
    public AjaxResult edit(@PathVariable long id, @RequestBody String raw) { return AjaxResult.success(records.save(id,raw)); }

    @DeleteMapping("/records/{id}") @PreAuthorize("@ss.hasPermi('records:delete')")
    public AjaxResult delete(@PathVariable long id) { return AjaxResult.success(records.remove(id)); }

    @PostMapping("/templates/{id}/import-asset") @PreAuthorize("@ss.hasPermi('records:assets:write')")
    public AjaxResult importAsset(@PathVariable long id) { return AjaxResult.success(records.importAsset(id)); }

    @GetMapping("/trash") @PreAuthorize("@ss.hasPermi('trash:read')")
    public AjaxResult trash() { return AjaxResult.success(records.trash()); }

    @PostMapping("/trash/{id}/restore") @PreAuthorize("@ss.hasPermi('trash:read') and @ss.hasPermi('trash:write')")
    public AjaxResult restore(@PathVariable long id) { return AjaxResult.success(records.restore(id)); }

    @DeleteMapping("/trash/{id}") @PreAuthorize(LabAccountController.WRITE)
    public AjaxResult purge(@PathVariable long id) { return AjaxResult.success(records.purge(id)); }
}
