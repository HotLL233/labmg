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
    @Transactional public Object adjust(ObjectNode b){return adjust(b,false,false);}
    @Transactional public Object adjustBorrow(ObjectNode b){return adjust(b,true,false);}
    @Transactional public Object adjustRepair(ObjectNode b){return adjust(b,true,true);}
    private Object adjust(ObjectNode b,boolean proportional,boolean deferGuest){
        p.allow("materials:stock:adjust");p.allow("materials:amount:read");require(p.perms.hasRole("MATERIAL"));
        return p.mutations.once(text(b,"requestIdempotencyKey",36,false),deferGuest?"stock/adjustment/repair":proportional?"stock/adjustment/borrow":"stock/adjustment",b.toString(),()->{
            long catalog=integer(b.get("catalogId"),"物资"),region=integer(b.get("regionId"),"区域");
            String kind=b.has("adjustKind")?text(b,"adjustKind",20,false):"adjustment",direction=text(b,"direction",12,false);
            if(!Set.of("adjustment","inventory","return","abnormal").contains(kind)||!Set.of("increase","decrease").contains(direction))throw bad("调整类型或方向无效");
            if(kind.equals("return")&&!direction.equals("increase"))throw bad("退库必须增加库存");
            var opened=MaterialPosting.date(b.get("bottleOpenedOn"),true);
            var measure=MaterialRemainder.read(b);if(measure!=null&&opened==null)throw bad("登记实测余量须填写开封日期");
            if(opened!=null&&(!kind.equals("return")||opened.isAfter(java.time.LocalDate.now(java.time.ZoneId.of("Asia/Shanghai")))))throw bad("仅退库可登记开封日期，日期不能晚于今天");
            boolean automatic=proportional||opened!=null;
            if(automatic&&!kind.equals("return"))throw bad("比例金额仅适用于退库");
            String reason=text(b,"reason",1000,false),batch=text(b,"batch",60,true),manufacturer=text(b,"manufacturer",300,true),warehouse=text(b,"warehouse",50,false),note=text(b,"note",2000,true);
            if(!MaterialDictionaryService.warehouseCodes().contains(warehouse))throw bad("仓库无效");
            var date=MaterialPosting.date(b.get("date"),false);var expiry=MaterialPosting.date(b.get("expiryDate"),true);
            long qty=MaterialRemainder.quantity(b,measure),cents=opened!=null&&!proportional?0:scaled(b.get("amount"),2,true);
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
            Long issue=null,issueMovement=null,issueRemainingAfter=null;if(kind.equals("return")){
                issue=integer(b.get("issueId"),"原领用单");var issued=p.one("SELECT stock_id,qty_m,status,snapshot FROM lab_issue WHERE id=? FOR UPDATE",issue);
                if(!"issued".equals(issued.get("status")))throw conflict("原领用单未发放");
                boolean borrow=issued.get("snapshot")!=null&&"borrow".equals(com.alibaba.fastjson2.JSON.parseObject((String)issued.get("snapshot")).getString("usage"));
                if(proportional&&!borrow)throw conflict("比例退库必须关联借用单");
                if(!proportional&&borrow)throw conflict("借用物资请从原借用单点击确认归还，不能使用通用退库。");
                if(!automatic&&Boolean.TRUE.equals(db.queryForObject("SELECT "+MaterialPendingImpact.stock("?"),Boolean.class,stock)))throw conflict("该批次金额待补，暂不能人工固定金额退库；请先补价。");
                var issuedItems=db.queryForList("SELECT movement_id,qty_m,amount_cents FROM lab_issue_item WHERE issue_id=? AND stock_id=?",issue,stock);long issueQty,issuedMoney;
                if(issuedItems.isEmpty()){
                    if(number(issued.get("stock_id"))!=stock)throw conflict("原领用单不包含该批次");
                    var original=p.one("SELECT id,amount_cents FROM lab_movement WHERE source=?","issue:"+issue);issueMovement=number(original.get("id"));issueQty=number(issued.get("qty_m"));issuedMoney=-p.effectiveMovementAmount(issueMovement);
                }else{var original=issuedItems.getFirst();issueMovement=number(original.get("movement_id"));issueQty=number(original.get("qty_m"));issuedMoney=-p.effectiveMovementAmount(issueMovement);}
                var returned=p.one("SELECT coalesce(sum(qty_m),0) AS q FROM lab_stock_adjustment WHERE issue_id=? AND stock_id=?",issue,stock);
                long remaining=issueQty-number(returned.get("q")),money=issuedMoney-p.returnedAmount(issue,stock);if(issuedMoney<0)throw conflict("原发放有效金额无效");
                if(qty>remaining||money<0||(!automatic&&(cents>money||(qty==remaining&&cents!=money))))throw conflict("退库数量或金额超过原领用单未退余额");
                if(automatic){long expected=qty==remaining?money:java.math.BigDecimal.valueOf(money).multiply(java.math.BigDecimal.valueOf(qty)).divide(java.math.BigDecimal.valueOf(remaining),0,java.math.RoundingMode.HALF_UP).longValueExact();if(proportional&&cents!=expected)throw conflict("借用归还金额与原单比例不一致");cents=expected;}
                issueRemainingAfter=remaining-qty;
            }
            List<Map<String,Object>> units=new ArrayList<>();if(unit&&(down||kind.equals("return"))){var codes=b.get("unitCodes");if(codes==null||!codes.isArray()||codes.size()!=qty/1000||codes.size()>1000)throw bad("单件码数量须等于调整数量");
                var unique=new TreeSet<String>();for(var n:codes){if(!n.isString()||n.stringValue().isBlank()||!unique.add(n.stringValue().strip()))throw bad("单件码无效或重复");}
                for(String code:unique){var u=p.one("SELECT id,state,exit_movement_id FROM lab_stock_unit WHERE code=? AND stock_id=? FOR UPDATE",code,stock);
                    if(down&&!"in_stock".equals(u.get("state"))||kind.equals("return")&&(!"issued".equals(u.get("state"))||!Objects.equals(u.get("exit_movement_id"),issueMovement)))throw conflict("单件状态或原领用不匹配");units.add(u);}
            }
            long action=db.queryForObject("INSERT INTO lab_stock_adjustment(stock_id,kind,direction,qty_m,amount_cents,issue_id,reason,event_date,note,actor_id,return_cost_mode,bottle_opened_on,bottle_balance_m,remainder_unit,package_capacity,measured_remainder) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING id",Long.class,stock,kind,direction,qty,cents,issue,reason,date,note,actor(),automatic?"proportional":"fixed",opened,opened==null?null:qty,measure==null?null:measure.unit(),measure==null?null:measure.capacity(),measure==null?null:measure.measured());
            long movement=p.move(stock,down?-qty:qty,down?-cents:cents,"adjustment:"+action);db.update("UPDATE lab_stock_adjustment SET movement_id=? WHERE id=?",movement,action);
            if(down)p.allocate(stock,movement,qty);
            if(unit){if(down||kind.equals("return")){for(var u:units){long uid=number(u.get("id"));String state=down?"reversed":"in_stock";db.update("UPDATE lab_stock_unit SET state=?,exit_movement_id=?,version=version+1 WHERE id=?",state,down?movement:null,uid);db.update("INSERT INTO lab_stock_unit_event(unit_id,movement_id,state) VALUES(?,?,?) ON CONFLICT DO NOTHING",uid,movement,state);}}
                else for(long i=0;i<qty/1000;i++){long uid=db.queryForObject("INSERT INTO lab_stock_unit(stock_id,source_movement_id) VALUES(?,?) RETURNING id",Long.class,stock,movement);db.update("INSERT INTO lab_stock_unit_event(unit_id,movement_id,state) VALUES(?,?,'in_stock') ON CONFLICT DO NOTHING",uid,movement);}}
            if(issueRemainingAfter!=null&&!deferGuest){long left=issueRemainingAfter;
                db.update("UPDATE lab_guest_borrow SET status=CASE WHEN ?=0 THEN 'returned' ELSE status END,return_requested_at=CASE WHEN ?=0 OR coalesce(return_requested_m,0)<=? THEN NULL ELSE return_requested_at END,return_requested_m=CASE WHEN ?=0 OR coalesce(return_requested_m,0)<=? THEN NULL ELSE return_requested_m-? END,version=version+1 WHERE issue_id=? AND status='issued'",left,left,qty,left,qty,qty,issue);
            }
            return Map.of("id",action,"movementId",movement,"stockId",stock,"kind",kind);
        });
    }
}
