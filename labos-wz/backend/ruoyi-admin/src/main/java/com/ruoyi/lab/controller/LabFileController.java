package com.ruoyi.lab.controller;

import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.lab.service.RecordFileService;
import java.nio.charset.StandardCharsets;
import java.util.Map;
import org.springframework.http.*;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController
@RequestMapping("/api/lab/files")
public class LabFileController {
    private final RecordFileService files;

    public LabFileController(RecordFileService files) { this.files = files; }

    @GetMapping @PreAuthorize("@ss.hasPermi('records:read')")
    public AjaxResult list(@RequestParam("record_id") long id) { return AjaxResult.success(files.list(id)); }

    @PostMapping @PreAuthorize("@ss.hasPermi('records:write')")
    public AjaxResult add(@RequestBody ObjectNode body) { return AjaxResult.success(files.add(body)); }

    @GetMapping("/{id}/download") @PreAuthorize("@ss.hasPermi('records:read')")
    public ResponseEntity<byte[]> download(@PathVariable long id) {
        return attachment(files.download(id));
    }

    static ResponseEntity<byte[]> attachment(Map<String,Object> file) {
        return ResponseEntity.ok().cacheControl(CacheControl.noStore()).header("X-Content-Type-Options","nosniff")
            .contentType(MediaType.parseMediaType((String) file.get("mime_type")))
            .header(HttpHeaders.CONTENT_DISPOSITION,ContentDisposition.attachment()
                .filename((String) file.get("original_name"),StandardCharsets.UTF_8).build().toString())
            .body((byte[]) file.get("content"));
    }

    @DeleteMapping("/{id}") @PreAuthorize("@ss.hasPermi('records:delete')")
    public AjaxResult delete(@PathVariable long id) { return AjaxResult.success(files.delete(id)); }
}
