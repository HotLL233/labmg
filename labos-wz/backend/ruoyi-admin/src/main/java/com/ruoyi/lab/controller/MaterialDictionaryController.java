package com.ruoyi.lab.controller;

import tools.jackson.databind.node.ObjectNode;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.lab.service.MaterialDictionaryService;
import com.ruoyi.lab.service.MaterialDictionaryService.Kind;
import java.util.Map;
import org.springframework.core.Ordered;
import org.springframework.core.annotation.Order;
import org.springframework.dao.DuplicateKeyException;
import org.springframework.http.ResponseEntity;
import org.springframework.http.converter.HttpMessageNotReadableException;
import org.springframework.security.access.AccessDeniedException;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import org.springframework.web.method.annotation.MethodArgumentTypeMismatchException;

@RestController
@RequestMapping("/api/lab/materials")
@PreAuthorize("@ss.hasPermi('materials:read')")
public class MaterialDictionaryController {
    private final MaterialDictionaryService service;
    public MaterialDictionaryController(MaterialDictionaryService service) { this.service=service; }

    @PreAuthorize("@ss.hasPermi('materials:basic')") @GetMapping("/meta") public AjaxResult meta() { return AjaxResult.success(service.meta()); }

    @PreAuthorize("@ss.hasPermi('materials:basic')")
    @GetMapping("/{kind:categories|regions}")
    public AjaxResult basicList(@PathVariable Kind kind,@RequestParam(defaultValue="1") int page,
        @RequestParam(defaultValue="20") int pageSize,@RequestParam(defaultValue="") String q,@RequestParam(defaultValue="true") String active) {
        return AjaxResult.success(service.list(kind,page,pageSize,q,active));
    }
    @GetMapping("/suppliers")
    public AjaxResult suppliers(@RequestParam(defaultValue="1") int page,@RequestParam(defaultValue="20") int pageSize,
        @RequestParam(defaultValue="") String q,@RequestParam(defaultValue="true") String active) {
        return AjaxResult.success(service.list(Kind.suppliers,page,pageSize,q,active));
    }
    @GetMapping("/{kind:categories|regions|suppliers}/{id}")
    public AjaxResult get(@PathVariable Kind kind,@PathVariable long id) { return AjaxResult.success(service.get(kind,id)); }
    @PostMapping("/{kind:categories|regions|suppliers}") @Log(title="新增物资字典",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult create(@PathVariable Kind kind,@RequestBody ObjectNode body) { return AjaxResult.success(service.save(kind,null,body,false)); }
    @PatchMapping("/{kind:categories|regions|suppliers}/{id}") @Log(title="维护物资字典",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult patch(@PathVariable Kind kind,@PathVariable long id,@RequestBody ObjectNode body) { return AjaxResult.success(service.save(kind,id,body,false)); }
    @PatchMapping("/categories/{id}/profile") @Log(title="修改分类资料类型",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult profile(@PathVariable long id,@RequestBody ObjectNode body) { return AjaxResult.success(service.save(Kind.categories,id,body,true)); }
    @DeleteMapping("/{kind:categories|regions|suppliers}/{id}") @Log(title="停用物资字典",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult retire(@PathVariable Kind kind,@PathVariable long id,@RequestBody(required=false) ObjectNode body) { return AjaxResult.success(service.retire(kind,id,body)); }

    @GetMapping("/storage-places") public AjaxResult places() {
        var items=service.places(); return AjaxResult.success(Map.of("items",items,"total",items.size()));
    }
    @PostMapping("/storage-places") @Log(title="新增库位",businessType=BusinessType.INSERT,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult createPlace(@RequestBody ObjectNode body) { return AjaxResult.success(service.savePlace(null,body,false)); }
    @PatchMapping("/storage-places/{id}") @Log(title="维护库位",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult updatePlace(@PathVariable long id,@RequestBody ObjectNode body) { return AjaxResult.success(service.savePlace(id,body,false)); }
    @DeleteMapping("/storage-places/{id}") @Log(title="删除库位",businessType=BusinessType.DELETE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult deletePlace(@PathVariable long id,@RequestBody ObjectNode body) { return AjaxResult.success(service.savePlace(id,body,true)); }

    @GetMapping("/{scope:regions|storage-places}/{id}/environment")
    public AjaxResult environment(@PathVariable String scope,@PathVariable long id) { return AjaxResult.success(service.environment(scope.equals("regions"),id)); }
    @PutMapping("/{scope:regions|storage-places}/{id}/environment") @Log(title="登记仓储环境限值",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult environment(@PathVariable String scope,@PathVariable long id,@RequestBody ObjectNode body) { return AjaxResult.success(service.setEnvironment(scope.equals("regions"),id,body)); }
    @GetMapping("/catalog/{id}/thresholds")
    public AjaxResult thresholds(@PathVariable long id) { return AjaxResult.success(service.thresholds(id)); }
    @PutMapping("/catalog/{id}/thresholds") @Log(title="登记物资预警阈值",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult thresholds(@PathVariable long id,@RequestBody ObjectNode body) { return AjaxResult.success(service.setThresholds(id,body)); }
}

/** Preserve the RuoYi response envelope while returning real HTTP status codes on these new routes. */
@RestControllerAdvice(assignableTypes={MaterialIntegrationController.class,MaterialBorrowIncidentController.class,MaterialInventoryCountController.class,MaterialPriceController.class,LegacyMaterialArchiveController.class,MaterialBackupController.class,MaterialReportController.class,MaterialScanController.class,MaterialOpeningController.class,MaterialIssueController.class,MaterialStockController.class,MaterialAttachmentController.class,MaterialArrivalController.class,MaterialRequestController.class,MaterialDictionaryController.class,MaterialCatalogController.class,MaterialPurchaseCatalogController.class,MaterialNumberController.class,MaterialWorkbookController.class,LabAccountController.class,LabPermissionController.class,LabUiConfigController.class,LabAuditController.class,LabRecordController.class,LabFileController.class,LabAssetServiceController.class})
@Order(Ordered.HIGHEST_PRECEDENCE)
class MaterialDictionaryErrors {
    @ExceptionHandler(com.ruoyi.lab.service.LabAccountService.Validation.class)
    ResponseEntity<AjaxResult> accounts(com.ruoyi.lab.service.LabAccountService.Validation e){var r=AjaxResult.error(400,e.getMessage());r.put("errors",e.errors);return ResponseEntity.badRequest().body(r);}
    @ExceptionHandler(com.ruoyi.lab.service.MaterialWorkbookService.RowErrors.class)
    ResponseEntity<AjaxResult> workbook(com.ruoyi.lab.service.MaterialWorkbookService.RowErrors e) {
        var reply=AjaxResult.error(400,e.getMessage());reply.put("errors",e.errors);return ResponseEntity.badRequest().body(reply);
    }
    private ResponseEntity<AjaxResult> error(int status,String message) { return ResponseEntity.status(status).body(AjaxResult.error(status,message)); }
    @ExceptionHandler(ServiceException.class) ResponseEntity<AjaxResult> service(ServiceException ex) { return error(ex.getCode(),ex.getMessage()); }
    @ExceptionHandler(AccessDeniedException.class) ResponseEntity<AjaxResult> denied() { return error(403,"没有执行此操作的权限"); }
    @ExceptionHandler(DuplicateKeyException.class) ResponseEntity<AjaxResult> duplicate() { return error(409,"同名选项已存在"); }
    @ExceptionHandler({HttpMessageNotReadableException.class,MethodArgumentTypeMismatchException.class})
    ResponseEntity<AjaxResult> invalid() { return error(400,"请求参数格式无效"); }
}

/** Keep the specific conflict/validation handlers above; an unexpected DB failure is not HTTP success. */
@RestControllerAdvice(assignableTypes={MaterialIntegrationController.class,MaterialBorrowIncidentController.class,MaterialInventoryCountController.class,MaterialPriceController.class,LegacyMaterialArchiveController.class,MaterialBackupController.class,MaterialReportController.class,MaterialScanController.class,MaterialOpeningController.class,MaterialIssueController.class,MaterialStockController.class,MaterialAttachmentController.class,MaterialArrivalController.class,MaterialRequestController.class,MaterialPurchaseCatalogController.class,LabUiConfigController.class,LabAuditController.class,LabPermissionController.class,LabRecordController.class,LabFileController.class,LabAssetServiceController.class})
@Order(Ordered.HIGHEST_PRECEDENCE + 1)
class LabStorageErrors {
    @ExceptionHandler(org.springframework.dao.DataAccessException.class)
    ResponseEntity<AjaxResult> database(org.springframework.dao.DataAccessException ex) {
        org.slf4j.LoggerFactory.getLogger(LabStorageErrors.class).error("实验室数据操作失败",ex);
        return ResponseEntity.internalServerError().body(AjaxResult.error(500,"数据操作失败，请核对服务器记录"));
    }
}
