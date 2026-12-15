package com.ruoyi.lab.service;

import static org.junit.jupiter.api.Assertions.*;
import org.junit.jupiter.api.Test;

class MaterialRemainderTest {
    private MaterialRemainder read(String unit,String capacity,String remainder){
        return MaterialRemainder.read(RecordService.JSON.createObjectNode().put("measureUnit",unit).put("packageCapacity",capacity).put("measuredRemainder",remainder));
    }
    @Test void storesPhysicalMeasureAndConvertsToPackQuantity(){
        assertEquals(600,read("mL","500","300").qtyM());
        assertEquals(240,read("g","250","60").qtyM());
        assertEquals(333,read("g","3","1").qtyM());
        assertEquals("1.000",read("g","3","1").measured().toPlainString());
    }
    @Test void rejectsOutOfRangeAndMisleadingRoundedEndpoints(){
        assertThrows(com.ruoyi.common.exception.ServiceException.class,()->read("mL","500","501"));
        assertThrows(com.ruoyi.common.exception.ServiceException.class,()->read("kg","500","300"));
        assertThrows(com.ruoyi.common.exception.ServiceException.class,()->read("g","10000","0.1"));
        assertThrows(com.ruoyi.common.exception.ServiceException.class,()->read("g","10000","9999"));
    }
}
