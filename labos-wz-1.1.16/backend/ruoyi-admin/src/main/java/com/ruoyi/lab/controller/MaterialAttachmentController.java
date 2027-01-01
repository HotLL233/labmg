package com.ruoyi.lab.controller;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.lab.service.MaterialAttachmentService;
import java.nio.charset.StandardCharsets;
import org.springframework.http.*;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController @RequestMapping("/api/lab/materials") @PreAuthorize("@ss.hasPermi('materials:basic')")
public class MaterialAttachmentController {
    private final MaterialAttachmentService files;public MaterialAttachmentController(MaterialAttachmentService files){this.files=files;}
    @GetMapping("/arrivals/{id}/documents") public AjaxResult list(@PathVariable long id){return AjaxResult.success(files.documents(id));}
    @Log(title="保存到货资料",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/arrivals/{id}/documents") public AjaxResult save(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(files.save(id,b));}
    @GetMapping("/{kind:requests|receipts}/{id}/attachments") public AjaxResult list(@PathVariable String kind,@PathVariable long id){return AjaxResult.success(files.attachments(kind,id));}
    @Log(title="上传物资附件",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/{kind:requests|receipts}/{id}/attachments") public AjaxResult add(@PathVariable String kind,@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(files.attach(kind,id,b));}
    @Log(title="删除物资附件",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @DeleteMapping("/attachments/{id}") public AjaxResult remove(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(files.remove(id,b));}
    @GetMapping("/attachments/{id}/download") public ResponseEntity<byte[]> download(@PathVariable long id){var f=files.download(id);return ResponseEntity.ok().cacheControl(CacheControl.noStore()).header("X-Content-Type-Options","nosniff").contentType(MediaType.parseMediaType((String)f.get("mime_type"))).header(HttpHeaders.CONTENT_DISPOSITION,ContentDisposition.attachment().filename((String)f.get("name"),StandardCharsets.UTF_8).build().toString()).body((byte[])f.get("content"));}
}
