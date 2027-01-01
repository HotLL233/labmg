package com.ruoyi.lab.domain;

import java.math.BigDecimal;
import java.util.List;
import jakarta.validation.Valid;
import jakarta.validation.constraints.*;

/** Quantity-based first slice. Submitted requests are immutable revision 1. */
public final class MaterialInput {
    private MaterialInput() {}
    public record Catalog(@NotBlank @Pattern(regexp="[A-Z0-9_-]{1,40}") String code,
        @NotBlank @Size(max=100) String name, @NotNull @Size(max=200) String specification,
        @NotBlank @Size(max=20) String unit) {}
    public record Line(@NotNull @Positive Long materialId,
        @NotNull @DecimalMin("0.001") @Digits(integer=12,fraction=3) BigDecimal quantity) {}
    public record Request(@NotBlank @Size(max=100) String title, @NotBlank @Size(max=500) String purpose,
        @NotEmpty @Size(max=50) List<@Valid Line> lines) {}
    public record Receipt(@Min(1) int version, @NotNull @Positive Long lineId,
        @NotNull @DecimalMin("0.001") @Digits(integer=12,fraction=3) BigDecimal quantity,
        @NotNull @DecimalMin("0") @Digits(integer=13,fraction=2) BigDecimal amount,
        @NotBlank @Size(max=60) String warehouse, @NotNull @Size(max=60) String batch) {}
    public record Issue(@NotNull @Positive Long stockId,
        @NotNull @DecimalMin("0.001") @Digits(integer=12,fraction=3) BigDecimal quantity,
        @NotBlank @Size(max=500) String purpose) {}
    public record Action(@Min(1) int version, @NotNull @Size(max=500) String reason) {}
}
