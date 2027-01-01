package com.ruoyi.lab.service;

/** Conservative SQL predicates for unknown receipt prices that can still affect stock. */
final class MaterialPendingImpact {
    private MaterialPendingImpact() {}
    /** A pending source is neutral only after its verified full reversal and before any output. */
    static String outstanding(String alias,String beforeMovement) {
        if(!java.util.Set.of("pending","other","p").contains(alias)||beforeMovement!=null&&!beforeMovement.equals("x.movement_id"))throw new IllegalArgumentException("invalid SQL alias");
        String cutoff=beforeMovement==null?"":" AND returned.id < "+beforeMovement;
        return """
            NOT EXISTS (
              SELECT 1 FROM lab_receipt origin
              JOIN lab_movement incoming ON incoming.stock_id=origin.stock_id AND incoming.source=concat('receipt:',origin.id)
              JOIN lab_receipt undo ON undo.original_id=origin.id AND undo.stock_id=origin.stock_id AND undo.type IN ('reversal','withdrawal')
              JOIN lab_movement returned ON returned.stock_id=undo.stock_id AND returned.source=concat(undo.type,':',undo.id)
              WHERE $p.receipt_id>0 AND origin.id=$p.receipt_id AND origin.stock_id=$p.stock_id AND origin.type='acceptance' AND origin.qty_m>0 AND origin.amount_cents=0
                AND incoming.qty_m=origin.qty_m AND incoming.amount_cents=0 AND undo.qty_m=-origin.qty_m AND undo.amount_cents=0
                AND returned.qty_m=undo.qty_m AND returned.amount_cents=0 AND returned.id>incoming.id $cutoff
                AND NOT EXISTS(SELECT 1 FROM lab_movement intervening WHERE intervening.stock_id=origin.stock_id AND intervening.id>incoming.id AND intervening.id<returned.id AND intervening.qty_m<0 AND NOT ($NEUTRAL_INTERVENING))
                AND NOT EXISTS(SELECT 1 FROM lab_movement duplicate WHERE duplicate.stock_id=origin.stock_id AND ((duplicate.source=incoming.source AND duplicate.id<>incoming.id) OR (duplicate.source=returned.source AND duplicate.id<>returned.id)))
                AND NOT EXISTS(SELECT 1 FROM lab_cost_correction c WHERE c.movement_id IN (incoming.id,returned.id))
            )
            """.replace("$p",alias).replace("$cutoff",cutoff).replace("$NEUTRAL_INTERVENING",neutralReversal("intervening"));
    }
    /** A fully linked receipt reversal removes its own value, not the value of other receipts. */
    static String neutralReversal(String movement) {
        if(!java.util.Set.of("intervening","later","m").contains(movement))throw new IllegalArgumentException("invalid SQL movement alias");
        return """
            EXISTS (
              SELECT 1 FROM lab_receipt neutral_undo
              JOIN lab_receipt neutral_origin ON neutral_origin.id=neutral_undo.original_id AND neutral_origin.stock_id=neutral_undo.stock_id
              JOIN lab_movement neutral_in ON neutral_in.stock_id=neutral_origin.stock_id AND neutral_in.source=concat('receipt:',neutral_origin.id)
              LEFT JOIN lab_receipt_price neutral_price ON neutral_price.receipt_id=neutral_origin.id AND neutral_price.stock_id=neutral_origin.stock_id
              WHERE neutral_undo.stock_id=$m.stock_id AND neutral_undo.type IN ('reversal','withdrawal') AND $m.source=concat(neutral_undo.type,':',neutral_undo.id)
                AND neutral_origin.type='acceptance' AND neutral_origin.qty_m>0 AND neutral_origin.amount_cents>=0
                AND neutral_in.qty_m=neutral_origin.qty_m AND neutral_in.amount_cents=neutral_origin.amount_cents
                AND neutral_undo.qty_m=-neutral_origin.qty_m AND $m.qty_m=neutral_undo.qty_m AND $m.amount_cents=neutral_undo.amount_cents AND $m.id>neutral_in.id
                AND (
                  ((neutral_price.receipt_id IS NULL OR neutral_price.state='pending')
                    AND neutral_undo.amount_cents=-neutral_origin.amount_cents
                    AND (neutral_price.receipt_id IS NULL OR neutral_origin.amount_cents=0)
                    AND NOT EXISTS(SELECT 1 FROM lab_cost_correction nc WHERE nc.movement_id IN (neutral_in.id,$m.id)))
                  OR (neutral_price.state='confirmed' AND neutral_origin.amount_cents=0
                    AND neutral_in.amount_cents+coalesce((SELECT sum(nc.delta_cents) FROM lab_cost_correction nc WHERE nc.movement_id=neutral_in.id),0)=neutral_price.amount_cents
                    AND $m.amount_cents+coalesce((SELECT sum(nc.delta_cents) FROM lab_cost_correction nc WHERE nc.movement_id=$m.id),0)=-neutral_price.amount_cents)
                )
            )
            """.replace("$m",movement);
    }
    static String stock(String stockExpression) {
        if(!java.util.Set.of("?","s.id").contains(stockExpression))throw new IllegalArgumentException("invalid SQL stock expression");
        return "EXISTS(SELECT 1 FROM lab_receipt_price pending WHERE pending.stock_id="+stockExpression+" AND pending.state='pending' AND "+outstanding("pending",null)+")";
    }
    /** x is an original issue movement, which may predate a later pending receipt. */
    static String issue() {
        return """
            EXISTS (SELECT 1 FROM lab_receipt_price p WHERE p.stock_id=x.stock_id AND p.state='pending'
              AND (CASE WHEN p.receipt_id<0 THEN p.opening_movement_id<=x.movement_id ELSE NOT EXISTS (
                  SELECT 1 FROM lab_movement m WHERE m.stock_id=p.stock_id AND m.source=concat('receipt:',p.receipt_id) AND m.id>x.movement_id) END)
              AND $PENDING_BEFORE)
            """.replace("$PENDING_BEFORE",outstanding("p","x.movement_id"));
    }
    static String returnLine() {
        return "SELECT "+issue()+" FROM ("+MaterialPosting.RETURN_SOURCES+") x";
    }
}
