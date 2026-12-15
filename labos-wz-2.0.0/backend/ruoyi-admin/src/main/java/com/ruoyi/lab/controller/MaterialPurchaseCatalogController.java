package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.lab.service.MaterialPurchaseCatalog;
import java.io.IOException;
import java.util.Locale;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;
import org.springframework.web.multipart.MultipartFile;

@RestController
@RequestMapping("/api/lab/materials/purchase-catalog")
public class MaterialPurchaseCatalogController {
    private final MaterialPurchaseCatalog catalog;

    public MaterialPurchaseCatalogController(MaterialPurchaseCatalog catalog) { this.catalog = catalog; }

    @GetMapping
    @PreAuthorize("@ss.hasPermi('materials:basic')")
    public AjaxResult list(@RequestParam(defaultValue = "") String q, @RequestParam(defaultValue = "1") int page) {
        return AjaxResult.success(catalog.list(q, page));
    }

    @PostMapping("/import")
    @PreAuthorize(MaterialCatalogController.WRITE)
    @Log(title = "更新公司存货档案", businessType = BusinessType.IMPORT, isSaveRequestData = false, isSaveResponseData = false)
    public AjaxResult upload(@RequestParam("file") MultipartFile file) {
        String filename = file.getOriginalFilename();
        if (filename == null || !filename.toLowerCase(Locale.ROOT).endsWith(".xls"))
            throw new ServiceException("请选择公司导出的 .xls 存货档案", 400);
        try (var input = file.getInputStream()) {
            return AjaxResult.success(catalog.replace(input, file.getSize()));
        } catch (IOException error) {
            throw new ServiceException("无法读取上传文件", 400);
        }
    }
}
