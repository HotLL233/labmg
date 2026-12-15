package com.ruoyi.lab.domain;

import static org.junit.jupiter.api.Assertions.*;
import java.math.BigDecimal;
import jakarta.validation.Validation;
import org.junit.jupiter.api.Test;
import org.springframework.validation.BindException;
import org.springframework.validation.BeanPropertyBindingResult;
import org.springframework.validation.FieldError;
import com.ruoyi.framework.web.exception.GlobalExceptionHandler;

class MaterialInputTest {
    @Test void quantitiesRequirePositiveThreeDecimalPrecision() {
        try(var factory=Validation.buildDefaultValidatorFactory()) {
            var validator=factory.getValidator();
            assertTrue(validator.validate(new MaterialInput.Line(1L,new BigDecimal("1.001"))).isEmpty());
            assertFalse(validator.validate(new MaterialInput.Line(1L,new BigDecimal("1.0001"))).isEmpty());
            assertFalse(validator.validate(new MaterialInput.Line(1L,BigDecimal.ZERO)).isEmpty());
        }
    }
    @Test void amountsUseTwoDecimalsAndWarehouseCannotBeBlank() {
        try(var factory=Validation.buildDefaultValidatorFactory()) {
            var validator=factory.getValidator();
            assertTrue(validator.validate(new MaterialInput.Receipt(1,1L,BigDecimal.ONE,new BigDecimal("1.01"),"试剂库","")).isEmpty());
            assertFalse(validator.validate(new MaterialInput.Receipt(1,1L,BigDecimal.ONE,new BigDecimal("1.001"),"","")).isEmpty());
        }
    }
    @Test void validationErrorsAreBadRequestsNotInternalErrors() {
        var binding=new BeanPropertyBindingResult(new MaterialInput.Line(1L,BigDecimal.ZERO),"line");
        binding.addError(new FieldError("line","quantity","数量必须大于零"));
        var result=new GlobalExceptionHandler().handleBindException(new BindException(binding));
        assertEquals(400,result.get("code"));
    }
}
