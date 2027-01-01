package com.ruoyi.lab.controller;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.lab.service.LegacyMaterialArchiveService;
import com.ruoyi.lab.service.LegacyRequestCarryService;
import com.ruoyi.lab.service.LegacyIssueCarryService;
import tools.jackson.databind.node.ObjectNode;
import java.nio.charset.StandardCharsets;
import org.springframework.http.*;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;

@RestController @RequestMapping("/api/lab/materials/legacy-archives") @PreAuthorize("@ss.hasPermi('materials:read')")
public class LegacyMaterialArchiveController {
    private final LegacyMaterialArchiveService archive;private final LegacyRequestCarryService carry;private final LegacyIssueCarryService issueCarry;public LegacyMaterialArchiveController(LegacyMaterialArchiveService archive,LegacyRequestCarryService carry,LegacyIssueCarryService issueCarry){this.archive=archive;this.carry=carry;this.issueCarry=issueCarry;}
    @GetMapping public AjaxResult list(){return AjaxResult.success(archive.archives());}
    @GetMapping("/issues") public AjaxResult issues(@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize){return AjaxResult.success(archive.issueList(page,pageSize));}
    @GetMapping("/issues/{issueId}") public AjaxResult issueById(@PathVariable long issueId){return AjaxResult.success(archive.issue(null,issueId));}
    @GetMapping("/{id}/issues/{issueId}") public AjaxResult issue(@PathVariable long id,@PathVariable long issueId){return AjaxResult.success(archive.issue(id,issueId));}
    @Log(title="承接旧领用申请",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/{id}/issues/{issueId}/carry") @PreAuthorize("@ss.hasPermi('materials:read') and @ss.hasPermi('materials:apply')") public AjaxResult carryIssue(@PathVariable long id,@PathVariable long issueId,@RequestBody ObjectNode body){return AjaxResult.success(issueCarry.carry(id,issueId,body));}
    @GetMapping("/requests") public AjaxResult requests(@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize){return AjaxResult.success(archive.requestList(page,pageSize));}
    @Log(title="承接旧物资申报",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/requests/{requestId}/carry") @PreAuthorize("@ss.hasPermi('materials:read') and @ss.hasPermi('materials:apply')") public AjaxResult carry(@PathVariable long requestId,@RequestBody ObjectNode body){return AjaxResult.success(carry.carry(requestId,null,body));}
    @Log(title="承接旧归档申报",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/{id}/requests/{requestId}/carry") @PreAuthorize("@ss.hasPermi('materials:read') and @ss.hasPermi('materials:apply')") public AjaxResult carryInArchive(@PathVariable long id,@PathVariable long requestId,@RequestBody ObjectNode body){return AjaxResult.success(carry.carry(requestId,id,body));}
    @GetMapping("/requests/{requestId}/workbench") public AjaxResult workbench(@PathVariable long requestId,@RequestParam(required=false) Long archiveId){return AjaxResult.success(archive.workbench(requestId,archiveId));}
    @GetMapping("/{id}/requests/{requestId}/attachments/{file}/download") public ResponseEntity<byte[]> requestFile(@PathVariable long id,@PathVariable long requestId,@PathVariable long file){var result=archive.requestFile(id,requestId,file);return ResponseEntity.ok().cacheControl(CacheControl.noStore()).header("X-Content-Type-Options","nosniff").contentType(MediaType.APPLICATION_OCTET_STREAM).header(HttpHeaders.CONTENT_DISPOSITION,ContentDisposition.attachment().filename((String)result.get("name"),StandardCharsets.UTF_8).build().toString()).body((byte[])result.get("content"));}
    @GetMapping("/{id}/tables") public AjaxResult tables(@PathVariable long id){return AjaxResult.success(archive.tables(id));}
    @GetMapping("/{id}/tables/{table}") public AjaxResult rows(@PathVariable long id,@PathVariable String table,@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize,@RequestParam(defaultValue="") String q){return AjaxResult.success(archive.table(id,table,page,pageSize,q));}
    @GetMapping("/{id}/requests/{requestId}/snapshot") public AjaxResult snapshot(@PathVariable long id,@PathVariable long requestId,@RequestParam(required=false) Integer revision){return AjaxResult.success(archive.snapshot(id,requestId,revision));}
    @GetMapping("/{id}/requests/{requestId}/snapshot/export.xlsx") public ResponseEntity<byte[]> workbook(@PathVariable long id,@PathVariable long requestId,@RequestParam int revision) throws java.io.IOException {return ResponseEntity.ok().cacheControl(CacheControl.noStore()).contentType(MediaType.parseMediaType("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")).header(HttpHeaders.CONTENT_DISPOSITION,"attachment; filename=\"legacy-request-r"+revision+".xlsx\"").body(archive.snapshotWorkbook(id,requestId,revision));}
    @GetMapping("/{id}/attachments/{file}/download") public ResponseEntity<byte[]> file(@PathVariable long id,@PathVariable long file){var result=archive.file(id,file);return ResponseEntity.ok().cacheControl(CacheControl.noStore()).header("X-Content-Type-Options","nosniff").contentType(MediaType.APPLICATION_OCTET_STREAM).header(HttpHeaders.CONTENT_DISPOSITION,ContentDisposition.attachment().filename((String)result.get("name"),StandardCharsets.UTF_8).build().toString()).body((byte[])result.get("content"));}
}
