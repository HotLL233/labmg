package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.node.ObjectNode;

@Service
public class MaterialAdjustmentService {
    private final MaterialPosting p; private final JdbcTemplate db;
    public MaterialAdjustmentService(MaterialPosting p){this.p=p;this.db=p.db;}
    @Transactional public Object adjust(ObjectNode b){
        p.allowStockAdjustment();
        return p.mutations.once(text(b,"requestIdempotencyKey",36,false),"stock/adjustment",b.toString(),()->post(b,false,false));
    }
    /** Called inside the original issue or incident transaction, which owns the operation key. */
    Map<String,Object> postReturn(ObjectNode b,boolean deferGuest){
        return post(b,true,deferGuest);
    }
    private Map<String,Object> post(ObjectNode b,boolean fromIssue,boolean deferGuest){
            long catalog=integer(b.get("catalogId"),"物资"),region=integer(b.get("regionId"),"区域");
            String kind=b.has("adjustKind")?text(b,"adjustKind",20,false):"adjustment",direction=text(b,"direction",12,false);
            if(!Set.of("adjustment","inventory","return","abnormal").contains(kind)||!Set.of("increase","decrease").contains(direction))throw bad("调整类型或方向无效");
            boolean returning=kind.equals("return");
            if(returning&&!direction.equals("increase"))throw bad("退库必须增加库存");
            if(returning&&!fromIssue&&(!b.hasNonNull("stockId")||!b.hasNonNull("stockVersion")))throw bad("退库必须核对原单批次及库存版本");
            var opened=MaterialPosting.date(b.get("bottleOpenedOn"),true);
            var measure=MaterialRemainder.read(b);if(measure!=null&&opened==null)throw bad("登记实测余量须填写开封日期");
            if(opened!=null&&(!returning||opened.isAfter(java.time.LocalDate.now(java.time.ZoneId.of("Asia/Shanghai")))))throw bad("仅退库可登记开封日期，日期不能晚于今天");
            String reason=text(b,"reason",1000,false),batch=text(b,"batch",60,true),manufacturer=text(b,"manufacturer",300,true),warehouse=text(b,"warehouse",50,false),note=text(b,"note",2000,true);
            if(!MaterialDictionaryService.warehouseCodes().contains(warehouse))throw bad("仓库无效");
            var date=MaterialPosting.date(b.get("date"),false);var expiry=MaterialPosting.date(b.get("expiryDate"),true);
            long qty=MaterialRemainder.quantity(b,measure),cents=returning?0:scaled(b.get("amount"),2,true);
            var master=p.one("SELECT tracking_mode,unit FROM lab_material WHERE id=? AND active FOR SHARE",catalog);p.one("SELECT id FROM lab_material_region WHERE id=? AND active FOR SHARE",region);
            boolean unit=master.get("tracking_mode").equals("unit");
            if(opened!=null&&(unit||!(measure==null?"瓶".equals(master.get("unit")):MaterialRemainder.PACKAGE_UNITS.contains(master.get("unit")))||qty>1000))throw bad("开封余量仅适用于按数量管理的单个包装，逐件物资不能折算");if(unit&&(qty%1000!=0||qty>1000000))throw bad("逐件须为整数且每次最多1000件");
            long stock=p.stock(catalog,region,warehouse,batch,expiry,manufacturer);p.validateTrackedCost(stock);var current=p.one("SELECT qty_m,amount_cents,version FROM lab_stock WHERE id=?",stock);
            if(b.hasNonNull("stockId")&&integer(b.get("stockId"),"库存")!=stock)throw conflict("库存身份已变化");
            if(b.hasNonNull("stockVersion")&&integer(b.get("stockVersion"),"库存版本")!=number(current.get("version")))throw conflict("库存版本已变化，请刷新批次并重新核对数量后再提交。");
            boolean down=direction.equals("decrease");long balance=number(current.get("qty_m")),amount=number(current.get("amount_cents"));
            if(b.has("physicalCount")&&!b.get("physicalCount").isBoolean())throw bad("盘点标记无效");
            if(b.path("physicalCount").asBoolean(false)){
                if(!kind.equals("inventory")||!b.hasNonNull("stockId")||!b.hasNonNull("stockVersion"))throw bad("实盘必须绑定库存和版本");
                long counted=scaled(b.get("countedQuantity"),3,true),difference=counted-balance;
                if(difference==0||Math.abs(difference)!=qty||(difference<0)!=down)throw conflict("实盘数量与差异不一致，请重新核对");
                if(unit&&counted%1000!=0)throw bad("逐件实盘数量必须为整数");
                if(unit&&difference>0)throw conflict("逐件盘盈请先核对借出、归还及单件码，不能直接新增单件");
                String trace="盘点账面="+java.math.BigDecimal.valueOf(balance,3).stripTrailingZeros().toPlainString()+"，实盘="+java.math.BigDecimal.valueOf(counted,3).stripTrailingZeros().toPlainString()+"，库存版本="+number(current.get("version"));
                note=trace+(note.isEmpty()?"":"；"+note);if(note.length()>2000)throw bad("盘点备注过长，请缩短后重试");
            }
            if(down&&qty==balance&&Boolean.TRUE.equals(db.queryForObject("SELECT "+MaterialPendingImpact.stock("?"),Boolean.class,stock)))throw conflict("该批次金额待补，暂不能以固定金额调整清零；请先补价后处理。");
            if(down&&(qty>balance||cents>amount||(qty==balance&&cents!=amount)))throw conflict("调整超过余额或清零时未结清金额");
            java.time.LocalDate returnOpened=null;
            if(b.has("unopened")&&(!returning||!b.path("unopened").isBoolean()||b.path("unopened").asBoolean(false)&&opened!=null))throw bad("未开封标记与归还信息不一致");
            Long issue=null,issueMovement=null,issueRemainingAfter=null;if(returning){
                issue=integer(b.get("issueId"),"原领用单");var issued=p.one("SELECT stock_id,qty_m,status,snapshot,cast(timezone('Asia/Shanghai',processed_at) AS date) AS sent_on FROM lab_issue WHERE id=? FOR UPDATE",issue);
                if(!"issued".equals(issued.get("status")))throw conflict("原领用单未发放");
                boolean borrow=issued.get("snapshot")!=null&&"borrow".equals(com.alibaba.fastjson2.JSON.parseObject((String)issued.get("snapshot")).getString("usage"));
                if(!fromIssue&&borrow)throw conflict("借用物资请从原借用单点击确认归还，不能使用通用退库。");
                var sources=db.queryForList("SELECT x.*, "+MaterialPosting.RETURNED_QTY+" AS returned_qty FROM ("+MaterialPosting.RETURN_SOURCES+") x WHERE x.issue_id=? AND x.stock_id=?",issue,stock);
                if(sources.size()!=1||(borrow&&!Boolean.TRUE.equals(sources.getFirst().get("exact_line"))))throw conflict("原发放流水缺失或与该批次不符，请先核对");
                var source=sources.getFirst();issueMovement=number(source.get("movement_id"));
                if(!b.path("unopened").asBoolean(false)){
                    returnOpened=db.queryForObject("""
                        SELECT least(coalesce(?::date,?::date,cast(timezone('Asia/Shanghai',m.created_at) AS date)),
                         (SELECT min(coalesce(a.return_opened_on,a.bottle_opened_on)) FROM lab_movement_use u
                          JOIN lab_stock_adjustment a ON a.movement_id=u.inbound_id WHERE u.outbound_id=m.id))
                        FROM lab_movement m WHERE m.id=?
                        """,java.time.LocalDate.class,opened,issued.get("sent_on"),issueMovement);
                }
                long issueQty=number(source.get("qty_m")),returnedQty=number(source.get("returned_qty"));
                long issuedMoney=-p.effectiveMovementAmount(issueMovement),returnedMoney=p.returnedAmount(issue,stock);
                long remaining=issueQty-returnedQty;
                if(qty>remaining||returnedMoney>issuedMoney)throw conflict("退库数量或金额超过原单未退余额，请核对流水");
                cents=WeightedCostReplay.cumulativeReturnCents(issuedMoney,issueQty,returnedMoney,returnedQty,qty);
                issueRemainingAfter=remaining-qty;
                if(!unit&&b.has("unitCodes")&&(!b.get("unitCodes").isArray()||!b.get("unitCodes").isEmpty()))throw bad("数量型物资不能指定单件码");
            }
            List<Map<String,Object>> units=new ArrayList<>();if(unit&&(down||kind.equals("return"))){var codes=b.get("unitCodes");if(codes==null||!codes.isArray()||codes.size()!=qty/1000||codes.size()>1000)throw bad("单件码数量须等于调整数量");
                var unique=new TreeSet<String>();for(var n:codes){if(!n.isString()||n.stringValue().isBlank()||!unique.add(n.stringValue().strip()))throw bad("单件码无效或重复");}
                for(String code:unique){var u=p.one("SELECT id,state,exit_movement_id FROM lab_stock_unit WHERE code=? AND stock_id=? FOR UPDATE",code,stock);
                    if(down&&!"in_stock".equals(u.get("state"))||kind.equals("return")&&(!"issued".equals(u.get("state"))||!Objects.equals(u.get("exit_movement_id"),issueMovement)))throw conflict("单件状态或原领用不匹配");units.add(u);}
            }
            long action=db.queryForObject("INSERT INTO lab_stock_adjustment(stock_id,kind,direction,qty_m,amount_cents,issue_id,reason,event_date,note,actor_id,return_cost_mode,bottle_opened_on,bottle_balance_m,remainder_unit,package_capacity,measured_remainder,return_opened_on) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING id",Long.class,stock,kind,direction,qty,cents,issue,reason,date,note,actor(),returning?"cumulative":"fixed",opened==null?null:returnOpened,opened==null?null:qty,measure==null?null:measure.unit(),measure==null?null:measure.capacity(),measure==null?null:measure.measured(),returnOpened);
            long movement=p.move(stock,down?-qty:qty,down?-cents:cents,"adjustment:"+action);db.update("UPDATE lab_stock_adjustment SET movement_id=? WHERE id=?",movement,action);
            if(down)p.allocate(stock,movement,qty);
            if(unit){if(down||kind.equals("return")){for(var u:units){long uid=number(u.get("id"));String state=down?"reversed":"in_stock";db.update("UPDATE lab_stock_unit SET state=?,exit_movement_id=?,opened_date=least(opened_date,?::date),version=version+1 WHERE id=?",state,down?movement:null,returnOpened,uid);db.update("INSERT INTO lab_stock_unit_event(unit_id,movement_id,state) VALUES(?,?,?) ON CONFLICT DO NOTHING",uid,movement,state);}}
                else for(long i=0;i<qty/1000;i++){long uid=db.queryForObject("INSERT INTO lab_stock_unit(stock_id,source_movement_id) VALUES(?,?) RETURNING id",Long.class,stock,movement);db.update("INSERT INTO lab_stock_unit_event(unit_id,movement_id,state) VALUES(?,?,'in_stock') ON CONFLICT DO NOTHING",uid,movement);}}
            if(issueRemainingAfter!=null&&!deferGuest){long left=issueRemainingAfter;
                db.update("UPDATE lab_issue SET version=version+1 WHERE id=?",issue);
                db.update("UPDATE lab_guest_borrow SET status=CASE WHEN ?=0 THEN 'returned' ELSE status END,return_requested_at=CASE WHEN ?=0 OR coalesce(return_requested_m,0)<=? THEN NULL ELSE return_requested_at END,return_requested_m=CASE WHEN ?=0 OR coalesce(return_requested_m,0)<=? THEN NULL ELSE return_requested_m-? END,version=version+1 WHERE issue_id=? AND status='issued'",left,left,qty,left,qty,qty,issue);
            }
            return Map.of("id",action,"movementId",movement,"stockId",stock,"kind",kind);
    }
}
