package com.ruoyi.lab.controller;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.lab.service.MaterialIssueService;
import java.util.Map;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController @RequestMapping("/api/lab/materials/issues") @PreAuthorize("@ss.hasPermi('materials:basic')")
public class MaterialIssueController {
    private final MaterialIssueService issues;public MaterialIssueController(MaterialIssueService issues){this.issues=issues;}
    @GetMapping public AjaxResult list(@RequestParam Map<String,String> filters){return AjaxResult.success(issues.list(filters));}
    @GetMapping("/recipients") public AjaxResult people(){return AjaxResult.success(issues.recipients());}
    @GetMapping("/{id:\\d+}") public AjaxResult detail(@PathVariable long id){return AjaxResult.success(issues.detail(id));}
    @Log(title="创建领用申请",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping public AjaxResult create(@RequestBody ObjectNode b){return AjaxResult.success(issues.create(b));}
    @Log(title="确认领用归还",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/{id}/return-borrow") public AjaxResult returnBorrow(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(issues.returnBorrow(id,b));}
    @Log(title="确认物资归还",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/{id}/return") public AjaxResult returnStock(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(issues.returnStock(id,b));}
    @Log(title="批准并发放领用",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/{id}/dispatch") public AjaxResult dispatch(@PathVariable long id,@RequestBody ObjectNode b){return AjaxResult.success(issues.dispatch(id,b));}
    @Log(title="处理领用申请",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false) @PostMapping("/{id}/{action:issue|reject|cancel|approve|review-reject}") public AjaxResult action(@PathVariable long id,@PathVariable String action,@RequestBody ObjectNode b){return AjaxResult.success(issues.action(id,action,b));}
}
