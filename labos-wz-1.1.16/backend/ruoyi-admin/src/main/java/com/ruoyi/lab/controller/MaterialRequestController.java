package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.lab.service.MaterialRequestService;
import com.ruoyi.lab.service.MaterialRequestPaper;
import org.springframework.http.*;
import java.io.IOException;
import java.util.Map;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController
@RequestMapping("/api/lab/materials/requests")
@PreAuthorize("@ss.hasPermi('materials:basic')")
public class MaterialRequestController {
    private static final String SUBMIT = "@ss.hasPermi('materials:read') and @ss.hasPermi('materials:request:submit') and @ss.hasRole('MATERIAL')";
    private final MaterialRequestService requests;
    public MaterialRequestController(MaterialRequestService requests) { this.requests=requests; }
    @GetMapping public AjaxResult list(@RequestParam Map<String,String> filters) { return AjaxResult.success(requests.list(filters)); }
    @GetMapping("/{id}") public AjaxResult detail(@PathVariable long id) { return AjaxResult.success(requests.detail(id)); }
    @GetMapping("/{id}/summary.xlsx") @Log(title="导出共同申报汇总",businessType=BusinessType.EXPORT,isSaveRequestData=false,isSaveResponseData=false)
    @PreAuthorize("@ss.hasPermi('materials:read') and @ss.hasPermi('materials:export')")
    public ResponseEntity<byte[]> summary(@PathVariable long id) throws IOException {
        var data=requests.detail(id);
        return ResponseEntity.ok().cacheControl(CacheControl.noStore()).contentType(MediaType.parseMediaType("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"))
            .header(HttpHeaders.CONTENT_DISPOSITION,"attachment; filename=\"labos-department-summary-"+id+".xlsx\"").body(MaterialRequestPaper.departmentSummary(data));
    }
    @GetMapping("/{id}/snapshot") public AjaxResult snapshot(@PathVariable long id,@RequestParam(required=false) Integer revision) { return AjaxResult.success(requests.snapshot(id,revision)); }
    @GetMapping("/{id}/snapshot/export.xlsx")
    @PreAuthorize("@ss.hasPermi('materials:read') and @ss.hasPermi('materials:export')")
    public ResponseEntity<byte[]> export(@PathVariable long id,@RequestParam(required=false) Integer revision,@RequestParam(defaultValue="") String viewUrl) throws IOException {
        if(revision==null)throw new com.ruoyi.common.exception.ServiceException("导出必须指定固定修订版",400);
        var paper=requests.fixedPaper(id,revision);
        return ResponseEntity.ok().contentType(MediaType.parseMediaType("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"))
            .header(HttpHeaders.CONTENT_DISPOSITION,"attachment; filename=\"labos-request-"+id+"-r"+revision+".xlsx\"").cacheControl(CacheControl.noStore()).body(MaterialRequestPaper.workbook(paper,viewUrl));
    }
    @PostMapping @Log(title="创建申报草稿",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false)
    @PreAuthorize("@ss.hasPermi('materials:basic')")
    public AjaxResult create(@RequestHeader(value="Idempotency-Key",required=false) String key,@RequestBody ObjectNode b) { return AjaxResult.success(requests.create(key,b)); }
    @PostMapping("/batch-draft") @Log(title="批量保存申报草稿",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false)
    @PreAuthorize("@ss.hasPermi('materials:basic')")
    public AjaxResult batchDraft(@RequestHeader(value="Idempotency-Key",required=false) String key,@RequestBody ObjectNode b) {return AjaxResult.success(requests.batchDraft(key,b));}
    @RequestMapping(value="/{id}",method={RequestMethod.PATCH,RequestMethod.PUT}) @Log(title="编辑申报表头",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult header(@PathVariable long id,@RequestHeader(value="Idempotency-Key",required=false) String key,@RequestBody ObjectNode b) { return AjaxResult.success(requests.changeExisting(id,key,"header/"+id,b,()->requests.header(id,b))); }
    @PostMapping("/{id}/items") @Log(title="新增申报明细",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult add(@PathVariable long id,@RequestHeader(value="Idempotency-Key",required=false) String key,@RequestBody ObjectNode b) { return AjaxResult.success(requests.changeExisting(id,key,"add/"+id,b,()->requests.item(id,null,b,false))); }
    @RequestMapping(value="/{id}/items/{item}",method={RequestMethod.PATCH,RequestMethod.PUT,RequestMethod.DELETE}) @Log(title="维护申报明细",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult item(@PathVariable long id,@PathVariable long item,@RequestHeader(value="Idempotency-Key",required=false) String key,@RequestBody ObjectNode b,jakarta.servlet.http.HttpServletRequest request) { return AjaxResult.success(requests.changeExisting(id,key,request.getMethod()+"/"+id+"/"+item,b,()->requests.item(id,item,b,request.getMethod().equals("DELETE")))); }
    @PostMapping("/{id}/items/{item}/catalog")
    @PreAuthorize(MaterialCatalogController.WRITE)
    @Log(title="申报明细建档并关联",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult createAndLink(@PathVariable long id,@PathVariable long item,@RequestHeader(value="Idempotency-Key",required=false) String key,@RequestBody ObjectNode b) {
        return AjaxResult.success(requests.changeExisting(id,key,"catalog/"+id+"/"+item,b,()->requests.createAndLink(id,item,b)));
    }
    @GetMapping("/{id}/revisions") public AjaxResult history(@PathVariable long id) { return AjaxResult.success(requests.history(id)); }
    @PostMapping("/{id}/cancel") @Log(title="作废物资申报",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    @PreAuthorize("@ss.hasPermi('materials:read') and @ss.hasPermi('materials:request:edit_submitted') and @ss.hasRole('MATERIAL')")
    public AjaxResult cancel(@PathVariable long id,@RequestHeader(value="Idempotency-Key",required=false) String key,@RequestBody ObjectNode b) { return AjaxResult.success(requests.changeExisting(id,key,"cancel/"+id,b,()->requests.cancel(id,b))); }
    @DeleteMapping("/{id}") @Log(title="删除申报草稿",businessType=BusinessType.DELETE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult delete(@PathVariable long id,@RequestHeader(value="Idempotency-Key",required=false) String key,@RequestBody ObjectNode b) { return AjaxResult.success(requests.changeExisting(id,key,"delete/"+id,b,()->requests.deleteDraft(id,b))); }
    @PostMapping("/{id}/review/{action:request|withdraw|approve|return}") @Log(title="办理申报复核申请",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult reviewAction(@PathVariable long id,@PathVariable String action,@RequestHeader(value="Idempotency-Key",required=false) String key,@RequestBody ObjectNode b) { return AjaxResult.success(requests.reviewAction(id,key,action,b)); }
    @PostMapping("/{id}/reopen") @Log(title="调整共同申报截止时间",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    @PreAuthorize(SUBMIT)
    public AjaxResult reopen(@PathVariable long id,@RequestBody ObjectNode b) { return AjaxResult.success(requests.reopenShared(id,b)); }
    @PostMapping("/{id}/submit") @Log(title="正式提交申报",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    @PreAuthorize(SUBMIT)
    public AjaxResult submit(@PathVariable long id,@RequestHeader(value="Idempotency-Key",required=false) String key,@RequestBody ObjectNode b) { return AjaxResult.success(requests.submit(id,key,b)); }
}
