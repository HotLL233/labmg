package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import java.math.BigDecimal;
import java.math.RoundingMode;
import java.util.Set;
import tools.jackson.databind.node.ObjectNode;

/** Physical measurement recorded alongside the existing thousandths-of-a-package ledger. */
record MaterialRemainder(String unit, BigDecimal capacity, BigDecimal measured, long qtyM) {
    static final Set<String> PACKAGE_UNITS=Set.of("瓶","袋","包","罐","桶","盒","支","管","套","件");
    static MaterialRemainder read(ObjectNode body){
        if(!body.has("measureUnit")&&!body.has("packageCapacity")&&!body.has("measuredRemainder"))return null;
        String unit=text(body,"measureUnit",2,false);
        if(!Set.of("mL","g").contains(unit))throw bad("余量单位只能为 mL 或 g");
        BigDecimal capacity=BigDecimal.valueOf(scaled(body.get("packageCapacity"),3,false),3);
        BigDecimal measured=BigDecimal.valueOf(scaled(body.get("measuredRemainder"),3,false),3);
        if(measured.compareTo(capacity)>0)throw bad("实测余量不能超过单包装净含量");
        long qty=measured.movePointRight(3).divide(capacity,0,RoundingMode.HALF_UP).longValueExact();
        if(qty==0||qty==1000&&measured.compareTo(capacity)<0)throw bad("该余量与满量或零量的差异超出库存精度，请按 mL 或 g 建档管理此物资");
        return new MaterialRemainder(unit,capacity,measured,qty);
    }
    static long quantity(ObjectNode body, MaterialRemainder measure){
        return measure==null?scaled(body.get("quantity"),3,false):measure.qtyM();
    }
}
