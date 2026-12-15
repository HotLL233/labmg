package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Anonymous;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.lab.service.MaterialExpenseFeed;
import com.ruoyi.lab.service.MaterialBusinessFeed;
import com.ruoyi.lab.service.MaterialLedgerFeed;
import java.util.List;
import java.util.LinkedHashMap;
import java.util.Map;
import org.springframework.http.CacheControl;
import org.springframework.http.ResponseEntity;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;

@RestController
@RequestMapping(MaterialIntegrationController.PATH)
public class MaterialIntegrationController {
    static final String PATH = "/api/lab/integration/v1";
    private final JdbcTemplate db;
    private final MaterialExpenseFeed expenses;
    private final MaterialBusinessFeed business;
    private final MaterialLedgerFeed ledger;

    public MaterialIntegrationController(JdbcTemplate db, MaterialExpenseFeed expenses, MaterialBusinessFeed business, MaterialLedgerFeed ledger) {
        this.db = db;
        this.expenses = expenses;
        this.business = business;
        this.ledger = ledger;
    }

    @GetMapping("/connections")
    @PreAuthorize(LabAccountController.READ)
    public ResponseEntity<AjaxResult> connections() {
        return credentialResponse(Map.of("items", expenses.connections(), "manifestPath", PATH + "/manifest",
            "datasetPath", PATH + "/material-expenses"));
    }

    @PostMapping("/connections")
    @PreAuthorize(LabAccountController.WRITE)
    @Log(title="新增物资 API 接入", businessType=BusinessType.INSERT, isSaveRequestData=false, isSaveResponseData=false)
    public ResponseEntity<AjaxResult> createConnection(@RequestBody ConnectionInput input) {
        return credentialResponse(expenses.createConnection(input.name(), input.enabled(), input.businessData()));
    }

    @PatchMapping("/connections/{id}")
    @PreAuthorize(LabAccountController.WRITE)
    @Log(title="修改物资 API 接入", businessType=BusinessType.UPDATE, isSaveRequestData=false, isSaveResponseData=false)
    public ResponseEntity<AjaxResult> updateConnection(@PathVariable long id, @RequestParam long version, @RequestBody ConnectionInput input) {
        return credentialResponse(expenses.updateConnection(id, version, input.name(), input.enabled(), input.businessData()));
    }

    @PostMapping("/connections/{id}/rotate")
    @PreAuthorize(LabAccountController.WRITE)
    @Log(title="轮换物资 API 密钥", businessType=BusinessType.UPDATE, isSaveRequestData=false, isSaveResponseData=false)
    public ResponseEntity<AjaxResult> rotateConnection(@PathVariable long id, @RequestParam long version) {
        return credentialResponse(expenses.rotateConnection(id, version));
    }

    @DeleteMapping("/connections/{id}")
    @PreAuthorize(LabAccountController.WRITE)
    @Log(title="删除物资 API 接入", businessType=BusinessType.DELETE, isSaveRequestData=false, isSaveResponseData=false)
    public ResponseEntity<AjaxResult> deleteConnection(@PathVariable long id, @RequestParam long version) {
        expenses.deleteConnection(id, version);
        return credentialResponse(Map.of("deleted", true));
    }

    public record ConnectionInput(String name, Boolean enabled, Boolean businessData) {}

    private ResponseEntity<AjaxResult> credentialResponse(Map<String, ?> data) {
        return ResponseEntity.ok().cacheControl(CacheControl.noStore()).body(AjaxResult.success(data));
    }

    @Anonymous
    @GetMapping("/manifest")
    public AjaxResult manifest() {
        var manifest = new LinkedHashMap<String, Object>();
        manifest.put("appId", "labos-wz");
        manifest.put("name", "LabOS 物资管理");
        manifest.put("apiVersion", 1);
        manifest.put("roles", List.of("admin", "LAB_MANAGER", "MATERIAL", "common", "INVENTORY_VIEWER"));
        manifest.put("inventoryPath", PATH + "/inventory");
        manifest.put("materialExpensesPath", PATH + "/material-expenses");
        manifest.put("materialOutboundPath", PATH + "/material-outbound");
        manifest.put("materialLedgerPath", PATH + "/material-ledger");
        manifest.put("datasets", List.of("material-ledger", "material-expenses", "material-outbound"));
        manifest.put("businessDatasets", business.datasets());
        manifest.put("businessDatasetPath", PATH + "/datasets/{name}");
        return AjaxResult.success(manifest);
    }

    @Anonymous
    @GetMapping("/material-ledger")
    public ResponseEntity<AjaxResult> materialLedger(
            @RequestHeader(value="X-LabOS-Integration-Token", required=false) String token,
            @RequestParam(defaultValue="") String snapshot, @RequestParam(defaultValue="movements") String stream,
            @RequestParam(defaultValue="0") long afterId, @RequestParam(defaultValue="100") int limit) {
        try {
            return ResponseEntity.ok().cacheControl(CacheControl.noStore()).body(AjaxResult.success(ledger.page(token, snapshot, stream, afterId, limit)));
        } catch (ServiceException failure) {
            int code = failure.getCode() == null ? 422 : failure.getCode();
            return ResponseEntity.status(code).cacheControl(CacheControl.noStore()).body(AjaxResult.error(code, failure.getMessage()));
        }
    }

    @Anonymous
    @GetMapping("/datasets/{name}")
    public ResponseEntity<AjaxResult> businessData(@PathVariable String name,
            @RequestHeader(value="X-LabOS-Integration-Token",required=false) String token,
            @RequestParam(defaultValue="") String snapshot,
            @RequestParam(defaultValue="0") long afterId,@RequestParam(defaultValue="100") int limit){
        try{return credentialResponse(business.page(token,name,snapshot,afterId,limit));}
        catch(ServiceException failure){int code=failure.getCode()==null?400:failure.getCode();return ResponseEntity.status(code).cacheControl(CacheControl.noStore()).body(AjaxResult.error(code,failure.getMessage()));}
    }

    public ResponseEntity<AjaxResult> businessData(String name, String token, long afterId, int limit){
        return businessData(name, token, "", afterId, limit);
    }

    @Anonymous
    @GetMapping("/material-expenses")
    public ResponseEntity<AjaxResult> materialExpenses(
            @RequestHeader(value="X-LabOS-Integration-Token", required=false) String token,
            @RequestParam(defaultValue="") String month, @RequestParam(defaultValue="") String snapshot,
            @RequestParam(defaultValue="0") long afterId, @RequestParam(defaultValue="100") int limit) {
        try {
            return ResponseEntity.ok().cacheControl(CacheControl.noStore()).body(AjaxResult.success(expenses.authorizedPage(token, month, snapshot, afterId, limit)));
        } catch (ServiceException e) {
            int code = e.getCode() == null ? 422 : e.getCode();
            return ResponseEntity.status(code).cacheControl(CacheControl.noStore()).body(AjaxResult.error(code, e.getMessage()));
        }
    }

    @Anonymous
    @GetMapping("/material-outbound")
    public ResponseEntity<AjaxResult> materialOutbound(
            @RequestHeader(value="X-LabOS-Integration-Token", required=false) String token,
            @RequestParam(defaultValue="") String snapshot,
            @RequestParam(defaultValue="0") long afterId, @RequestParam(defaultValue="100") int limit) {
        try {
            return ResponseEntity.ok().cacheControl(CacheControl.noStore()).body(AjaxResult.success(expenses.authorizedOutboundPage(token, snapshot, afterId, limit)));
        } catch (ServiceException e) {
            int code = e.getCode() == null ? 422 : e.getCode();
            return ResponseEntity.status(code).cacheControl(CacheControl.noStore()).body(AjaxResult.error(code, e.getMessage()));
        }
    }

    @GetMapping("/inventory")
    @PreAuthorize("@ss.hasPermi('materials:basic')")
    public ResponseEntity<AjaxResult> inventory(@RequestParam(defaultValue="0") long afterId,
            @RequestParam(defaultValue="50") int limit) {
        if (afterId < 0 || limit < 1 || limit > 200) {
            throw new ServiceException("afterId 须为非负整数，limit 须为 1 至 200", 400);
        }
        var items = db.queryForList(MaterialBusinessFeed.INVENTORY_SELECT + " AND m.id>? ORDER BY m.id LIMIT ?", afterId, limit + 1);
        boolean hasMore = items.size() > limit;
        if (hasMore) items.removeLast();
        return ResponseEntity.ok().cacheControl(CacheControl.noStore()).body(AjaxResult.success(Map.of(
            "items", items, "hasMore", hasMore, "nextAfterId", items.isEmpty() ? afterId : items.getLast().get("id"))));
    }
}
