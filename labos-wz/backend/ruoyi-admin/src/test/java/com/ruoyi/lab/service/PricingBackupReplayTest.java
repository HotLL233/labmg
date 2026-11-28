package com.ruoyi.lab.service;

import static org.junit.jupiter.api.Assertions.*;
import java.lang.reflect.InvocationTargetException;
import java.math.BigInteger;
import java.util.HashMap;
import java.util.Map;
import org.junit.jupiter.api.Test;
import tools.jackson.databind.node.ObjectNode;

class PricingBackupReplayTest {
    private final MaterialBackupService service=new MaterialBackupService(new MaterialPosting(null,null,null),null);
    private ObjectNode data(){return (ObjectNode)RecordService.JSON.readTree("""
        {"lab_stock":[{"id":1,"qty_m":1,"amount_cents":100}],
         "lab_movement":[{"id":10,"stock_id":1,"qty_m":2,"amount_cents":0,"source":"receipt:1"},{"id":11,"stock_id":1,"qty_m":-1,"amount_cents":0,"source":"issue:3:1"}],
         "lab_receipt":[{"id":1,"stock_id":1,"type":"acceptance","qty_m":2,"amount_cents":0,"original_id":null}],
         "lab_receipt_price":[{"receipt_id":1,"stock_id":1,"state":"confirmed","amount_cents":200,"version":2,"actor_id":1}],
         "lab_cost_repricing":[{"id":100,"stock_id":1,"receipt_id":1,"version":2,"previous_cents":null,"amount_cents":200,"actor_id":1,"through_movement_id":11,"reason":"补价"}],
         "lab_cost_correction":[{"id":201,"stock_id":1,"repricing_id":100,"movement_id":10,"delta_cents":200},{"id":202,"stock_id":1,"repricing_id":100,"movement_id":11,"delta_cents":-100}],
         "lab_stock_adjustment":[],"lab_opening_item":[],
         "lab_issue":[{"id":3,"stock_id":1,"qty_m":1,"status":"issued"}],
         "lab_issue_item":[{"issue_id":3,"stock_id":1,"qty_m":1,"amount_cents":0,"movement_id":11}]}
        """);}
    private Map<Long,BigInteger[]> validate(ObjectNode data) throws Exception {
        var method=MaterialBackupService.class.getDeclaredMethod("validatePricingLedger",tools.jackson.databind.JsonNode.class,Map.class,Map.class);method.setAccessible(true);
        var stock=new HashMap<Long,BigInteger[]>();stock.put(1L,new BigInteger[]{BigInteger.ONE,BigInteger.valueOf(100),BigInteger.ONE});
        var movement=new HashMap<Long,BigInteger[]>();movement.put(1L,new BigInteger[]{BigInteger.ONE,BigInteger.ZERO});
        method.invoke(service,data,stock,movement);return movement;
    }
    @Test void validatedCorrectionsReconcileStockAndKeepOriginalAmounts() throws Exception {
        var data=data();var values=validate(data);assertEquals(BigInteger.valueOf(100),values.get(1L)[1]);
        assertEquals(0,data.path("lab_movement").get(0).path("amount_cents").asLong());
    }
    @Test void balancedButWrongCorrectionsAndWrongBoundaryAreRejected() {
        var balanced=data();((ObjectNode)balanced.path("lab_cost_correction").get(0)).put("delta_cents",201);((ObjectNode)balanced.path("lab_cost_correction").get(1)).put("delta_cents",-101);
        assertThrows(InvocationTargetException.class,()->validate(balanced));
        var cutoff=data();((ObjectNode)cutoff.path("lab_cost_repricing").get(0)).put("through_movement_id",10);
        assertThrows(InvocationTargetException.class,()->validate(cutoff));
        var control=data();((ObjectNode)control.path("lab_cost_repricing").get(0)).put("reason","伪造\n原因");
        assertThrows(InvocationTargetException.class,()->validate(control));
    }
    @Test void fixedReturnOverrideMustMatchItsStockEventAndEveryMovement() throws Exception {
        var d=data();((ObjectNode)d.path("lab_stock").get(0)).put("qty_m",2).put("amount_cents",200);
        ((tools.jackson.databind.node.ArrayNode)d.get("lab_movement")).addObject().put("id",12).put("stock_id",1).put("qty_m",1).put("amount_cents",0).put("source","adjustment:7");
        ((ObjectNode)d.path("lab_cost_repricing").get(0)).put("through_movement_id",12);
        ((tools.jackson.databind.node.ArrayNode)d.get("lab_cost_correction")).addObject().put("id",203).put("stock_id",1).put("repricing_id",100).put("movement_id",12).put("delta_cents",100);
        ((tools.jackson.databind.node.ArrayNode)d.get("lab_stock_adjustment")).addObject().put("id",7).put("stock_id",1).put("kind","return").put("direction","increase").put("qty_m",1).put("amount_cents",0).put("issue_id",3).put("movement_id",12).put("return_cost_mode","fixed");
        d.putArray("lab_cost_return_override").addObject().put("repricing_id",100).put("stock_id",1).put("adjustment_id",7).put("movement_id",12).put("previous_cents",0).put("corrected_cents",100);
        assertEquals(BigInteger.valueOf(200),validate(d).get(1L)[1]);
        var wrongStock=d.deepCopy();((ObjectNode)wrongStock.path("lab_cost_return_override").get(0)).put("stock_id",2);assertThrows(InvocationTargetException.class,()->validate(wrongStock));
        var wrongEvent=d.deepCopy();((ObjectNode)wrongEvent.path("lab_cost_return_override").get(0)).put("repricing_id",101);assertThrows(InvocationTargetException.class,()->validate(wrongEvent));
        var wrongBefore=d.deepCopy();((ObjectNode)wrongBefore.path("lab_cost_return_override").get(0)).put("previous_cents",1);assertThrows(InvocationTargetException.class,()->validate(wrongBefore));
        var wrongAfter=d.deepCopy();((ObjectNode)wrongAfter.path("lab_cost_return_override").get(0)).put("corrected_cents",99);assertThrows(InvocationTargetException.class,()->validate(wrongAfter));
        var duplicate=d.deepCopy();((tools.jackson.databind.node.ArrayNode)duplicate.get("lab_cost_return_override")).add(duplicate.path("lab_cost_return_override").get(0).deepCopy());assertThrows(InvocationTargetException.class,()->validate(duplicate));
        var missing=d.deepCopy();((tools.jackson.databind.node.ArrayNode)missing.get("lab_cost_return_override")).removeAll();assertThrows(InvocationTargetException.class,()->validate(missing));
    }
    @Test void missingPriceAndCrossStockOrDuplicateCorrectionsAreRejected() {
        var noPrice=data();((tools.jackson.databind.node.ArrayNode)noPrice.get("lab_receipt_price")).removeAll();
        assertThrows(InvocationTargetException.class,()->validate(noPrice));
        var malformed=data();((ObjectNode)malformed.path("lab_receipt_price").get(0)).put("state",42);
        var malformedFailure=assertThrows(InvocationTargetException.class,()->validate(malformed));assertInstanceOf(com.ruoyi.common.exception.ServiceException.class,malformedFailure.getCause());
        var malformedSource=data();((ObjectNode)malformedSource.path("lab_movement").get(0)).put("source",42);
        var sourceFailure=assertThrows(InvocationTargetException.class,()->validate(malformedSource));assertInstanceOf(com.ruoyi.common.exception.ServiceException.class,sourceFailure.getCause());
        var cross=data();((ObjectNode)cross.path("lab_cost_correction").get(1)).put("stock_id",2);
        assertThrows(InvocationTargetException.class,()->validate(cross));
        var duplicate=data();((ObjectNode)duplicate.path("lab_cost_correction").get(1)).put("id",201);
        assertThrows(InvocationTargetException.class,()->validate(duplicate));
    }
}
