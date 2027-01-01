package com.ruoyi.lab.controller;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.lab.service.MaterialOpeningService;
import java.util.Map;
import org.springframework.http.*;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController @RequestMapping("/api/lab/materials") @PreAuthorize("@ss.hasPermi('materials:read')")
public class MaterialOpeningController {
    private final MaterialOpeningService openings;public MaterialOpeningController(MaterialOpeningService openings){this.openings=openings;}
    @GetMapping("/openings") public AjaxResult list(@RequestParam Map<String,String> f){return AjaxResult.success(openings.list(f));}
    @GetMapping("/openings/{id:\\d+}") public AjaxResult detail(@PathVariable long id){return AjaxResult.success(openings.get(id));}
    @PostMapping("/openings/quick") @Log(title="期初快速建库",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false) public AjaxResult quick(@RequestBody ObjectNode b){return AjaxResult.success(openings.quick(b));}
    @PostMapping("/openings") @Log(title="新建期初或补录",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false) public AjaxResult create(@RequestBody ObjectNode b){return AjaxResult.success(openings.create(b));}
    @PatchMapping("/openings/{id:\\d+}") @Log(title="编辑期初表头",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) public AjaxResult header(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(openings.header(id,b,false));}
    @DeleteMapping("/openings/{id:\\d+}") @Log(title="删除期初草稿",businessType=BusinessType.DELETE,isSaveRequestData=false,isSaveResponseData=false) public AjaxResult delete(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(openings.header(id,b,true));}
    @PostMapping("/openings/{id}/items") @Log(title="新增期初明细",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false) public AjaxResult add(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(openings.item(id,null,b,false));}
    @PutMapping("/openings/{id}/items/{item}") @Log(title="编辑期初明细",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) public AjaxResult edit(@PathVariable long id,@PathVariable long item,@RequestBody ObjectNode b){return AjaxResult.success(openings.item(id,item,b,false));}
    @DeleteMapping("/openings/{id}/items/{item}") @Log(title="删除期初明细",businessType=BusinessType.DELETE,isSaveRequestData=false,isSaveResponseData=false) public AjaxResult remove(@PathVariable long id,@PathVariable long item,@RequestBody ObjectNode b){return AjaxResult.success(openings.item(id,item,b,true));}
    @PostMapping("/openings/{id}/post") @Log(title="期初或补录整单入库",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) public AjaxResult post(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(openings.post(id,b));}
    @PostMapping("/stock/opening/close") @Log(title="关闭期初",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) public AjaxResult close(@RequestBody ObjectNode b){return AjaxResult.success(openings.close(b));}
    @PostMapping("/stock/opening/reopen") @PreAuthorize("@ss.hasPermi('materials:basic')")
    @Log(title="重新开启期初",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) public AjaxResult reopen(@RequestBody ObjectNode b){return AjaxResult.success(openings.reopen(b));}
    @PostMapping("/openings/{id}/import") @Log(title="导入期初明细",businessType=BusinessType.IMPORT,isSaveRequestData=false,isSaveResponseData=false) public AjaxResult upload(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(openings.importRows(id,b));}
    @Log(title="下载期初模板",businessType=BusinessType.EXPORT,isSaveRequestData=false,isSaveResponseData=false) @GetMapping("/openings/template.xlsx") public ResponseEntity<byte[]> template(){return download(null);}
    @Log(title="导出期初单",businessType=BusinessType.EXPORT,isSaveRequestData=false,isSaveResponseData=false) @GetMapping("/openings/{id}/export.xlsx") public ResponseEntity<byte[]> export(@PathVariable long id){return download(id);}
    private ResponseEntity<byte[]> download(Long id){return ResponseEntity.ok().cacheControl(CacheControl.noStore()).contentType(MediaType.parseMediaType("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")).header(HttpHeaders.CONTENT_DISPOSITION,"attachment; filename=\"labos-opening.xlsx\"").body(openings.workbook(id));}
}
