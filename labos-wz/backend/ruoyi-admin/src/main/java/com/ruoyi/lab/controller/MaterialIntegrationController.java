package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Anonymous;
import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.lab.service.MaterialExpenseFeed;
import java.util.List;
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

    public MaterialIntegrationController(JdbcTemplate db, MaterialExpenseFeed expenses) {
        this.db = db;
        this.expenses = expenses;
    }

    @GetMapping("/material-expenses/credential")
    @PreAuthorize(LabAccountController.READ)
    public ResponseEntity<AjaxResult> credentialStatus() {
        return credentialResponse(Map.of("status", expenses.credentialStatus(), "manifestPath", PATH + "/manifest",
            "datasetPath", PATH + "/material-expenses"));
    }

    @PostMapping("/material-expenses/credential")
    @PreAuthorize(LabAccountController.WRITE)
    @Log(title="生成或轮换物资费用接入令牌", businessType=BusinessType.UPDATE, isSaveRequestData=false, isSaveResponseData=false)
    public ResponseEntity<AjaxResult> issueCredential() {
        return credentialResponse(Map.of("token", expenses.issueCredential(), "status", "managed"));
    }

    @DeleteMapping("/material-expenses/credential")
    @PreAuthorize(LabAccountController.WRITE)
    @Log(title="撤销物资费用接入令牌", businessType=BusinessType.UPDATE, isSaveRequestData=false, isSaveResponseData=false)
    public ResponseEntity<AjaxResult> revokeCredential() {
        expenses.revokeCredential();
        return credentialResponse(Map.of("status", "disabled"));
    }

    private ResponseEntity<AjaxResult> credentialResponse(Map<String, String> data) {
        return ResponseEntity.ok().cacheControl(CacheControl.noStore()).body(AjaxResult.success(data));
    }

    @Anonymous
    @GetMapping("/manifest")
    public AjaxResult manifest() {
        return AjaxResult.success(Map.of("appId", "labos-wz", "name", "LabOS 物资管理", "apiVersion", 1,
            "roles", List.of("admin", "LAB_MANAGER", "MATERIAL", "common"),
            "inventoryPath", PATH + "/inventory", "materialExpensesPath", PATH + "/material-expenses",
            "materialOutboundPath", PATH + "/material-outbound",
            "datasets", List.of("material-expenses", "material-outbound")));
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
        var items = db.queryForList("""
            SELECT m.id,m.code,m.name,m.specification AS spec,m.unit,coalesce(c.name,'') AS category,
                   m.tracking_mode AS "trackingMode",
                   ((SELECT coalesce(sum(s.qty_m),0) FROM lab_stock s WHERE s.material_id=m.id) * 0.001)::text AS "onHand"
            FROM lab_material m LEFT JOIN lab_material_category c ON c.id=m.category_id
            WHERE m.active AND m.id>? ORDER BY m.id LIMIT ?
            """, afterId, limit + 1);
        boolean hasMore = items.size() > limit;
        if (hasMore) items.removeLast();
        return ResponseEntity.ok().cacheControl(CacheControl.noStore()).body(AjaxResult.success(Map.of(
            "items", items, "hasMore", hasMore, "nextAfterId", items.isEmpty() ? afterId : items.getLast().get("id"))));
    }
}
