package com.ruoyi.lab.service;

import java.util.*;

/** Verifies one tracked loan's quantity journal against its actual immutable stock movements.
 * Money must additionally be verified by MaterialCostHistory; this class never posts or guesses it.
 */
final class BorrowIncidentJournal {
    private static final long SAFE=9007199254740991L;
    enum Kind { RETURN, DAMAGE, LOSS, REPAIR, WRITEOFF, FOUND }
    record Unit(String code,String currentState,Long currentExitMovement) {}
    record Adjustment(long id,long issueId,long stockId,long quantity,long movementId,long movementStockId,long movementQty,String movementSource,String costMode,List<String> unitCodes) {}
    record Event(long id,long sequence,Kind kind,long quantity,Long reportId,Long adjustmentId,String reason,List<String> unitCodes) {}
    record Input(long issueId,long stockId,long issuedQty,long issueMovementId,long issueMovementStockId,long issueMovementQty,String issueMovementSource,long cutoffId,long cutoffStockId,long baselineReturnedQty,boolean unit,List<Unit> issuedUnits,List<Adjustment> adjustments,List<Event> events) {}
    record Result(BorrowIncidentReplay.State quantities,BorrowIncidentUnitReplay.State units) {}
    private static IllegalArgumentException bad(String value){return new IllegalArgumentException("借用异常流水不一致："+value);}
    static Result verify(Input in){
        if(in==null||in.issueId()<1||in.issueId()>SAFE||in.stockId()<1||in.stockId()>SAFE||in.issuedQty()<1||in.issuedQty()>SAFE||in.issueMovementId()<1||in.issueMovementId()>SAFE||in.issueMovementStockId()!=in.stockId()||in.issueMovementQty()!=-in.issuedQty()||!Objects.equals(in.issueMovementSource(),"issue:"+in.issueId()+":"+in.stockId())||in.cutoffId()<in.issueMovementId()||in.cutoffId()>SAFE||in.cutoffStockId()!=in.stockId()||in.adjustments()==null||in.events()==null||in.adjustments().size()>100000||in.events().size()>100000)throw bad("借用或流水边界无效");
        var units=new LinkedHashMap<String,Unit>();if(in.unit()){
            if(in.issuedUnits()==null||in.issuedUnits().size()>1000||in.issuedQty()%1000!=0||in.issuedUnits().size()!=in.issuedQty()/1000)throw bad("原发放单件不完整");
            for(Unit u:in.issuedUnits())if(u==null||u.code()==null||u.code().isBlank()||units.put(u.code(),u)!=null)throw bad("原发放单件无效或重复");
        }else if(in.issuedUnits()!=null&&!in.issuedUnits().isEmpty())throw bad("数量型借用包含单件");
        var adjustmentById=new HashMap<Long,Adjustment>();var movementIds=new HashSet<Long>();var prior=new ArrayList<BorrowIncidentBaseline.HistoricalReturn>();var later=new HashSet<Long>();
        for(Adjustment a:in.adjustments()){
            if(a==null||a.id()<1||a.id()>SAFE||a.movementId()>SAFE||a.issueId()!=in.issueId()||a.stockId()!=in.stockId()||a.quantity()<1||a.movementId()<=in.issueMovementId()||a.movementStockId()!=in.stockId()||a.movementQty()!=a.quantity()||!Objects.equals(a.movementSource(),"adjustment:"+a.id())||a.costMode()==null||!Set.of("fixed","proportional","cumulative").contains(a.costMode())||adjustmentById.put(a.id(),a)!=null||!movementIds.add(a.movementId()))throw bad("归还调整与流水不匹配");
            List<String> actualCodes=Objects.requireNonNullElse(a.unitCodes(),List.<String>of());if(in.unit()?(a.quantity()%1000!=0||actualCodes.size()!=a.quantity()/1000||new HashSet<>(actualCodes).size()!=actualCodes.size()):!actualCodes.isEmpty())throw bad("归还单件数量或身份无效");
            if(a.movementId()<=in.cutoffId())prior.add(new BorrowIncidentBaseline.HistoricalReturn(a.movementId(),a.quantity(),a.unitCodes()));else later.add(a.id());
        }
        prior.sort(Comparator.comparingLong(BorrowIncidentBaseline.HistoricalReturn::movementId));var originalCodes=in.unit()?new ArrayList<>(units.keySet()):null;
        BorrowIncidentBaseline.Baseline baseline;try{baseline=BorrowIncidentBaseline.build(in.issuedQty(),in.issueMovementId(),in.cutoffId(),originalCodes,prior);}catch(IllegalArgumentException e){throw bad(e.getMessage());}
        if(baseline.returnedQty()!=in.baselineReturnedQty())throw bad("历史归还基线数量不一致");
        var quantities=new ArrayList<BorrowIncidentReplay.Event>();var unitEvents=new ArrayList<BorrowIncidentUnitReplay.Event>();var eventIds=new HashSet<Long>();var linkedAdjustments=new HashSet<Long>();long sequence=0;
        for(Event e:in.events()){
            if(e==null||e.id()<1||e.id()>SAFE||e.sequence()!=++sequence||e.kind()==null||e.quantity()<1||!eventIds.add(e.id()))throw bad("事件顺序或编号无效");
            List<String> codes=e.unitCodes()==null?List.of():e.unitCodes();if(in.unit()?(e.quantity()%1000!=0||codes.size()!=e.quantity()/1000):!codes.isEmpty())throw bad("事件数量与单件不一致");
            if(e.kind()!=Kind.RETURN&&(e.reason()==null||e.reason().isBlank()||e.reason().length()>1000))throw bad("异常处理缺少原因");
            if(e.kind()==Kind.RETURN||e.kind()==Kind.REPAIR||e.kind()==Kind.FOUND){
                if(e.adjustmentId()==null||!linkedAdjustments.add(e.adjustmentId()))throw bad("实际回库缺少或重复调整");Adjustment a=adjustmentById.get(e.adjustmentId());
                if(a==null||!later.contains(a.id())||a.quantity()!=e.quantity()||"fixed".equals(a.costMode())||!new HashSet<>(Objects.requireNonNullElse(a.unitCodes(),List.<String>of())).equals(new HashSet<>(codes)))throw bad("实际回库调整不匹配");
            }else if(e.adjustmentId()!=null)throw bad("未回库事件不能关联库存调整");
            if(e.kind()==Kind.RETURN){if(e.reportId()!=null)throw bad("普通归还不能关联异常");quantities.add(new BorrowIncidentReplay.Returned(e.sequence(),e.quantity()));if(in.unit())unitEvents.add(new BorrowIncidentUnitReplay.Returned(e.sequence(),codes));}
            else if(e.kind()==Kind.DAMAGE||e.kind()==Kind.LOSS){if(e.reportId()!=null)throw bad("异常登记不能关联其他异常");var kind=e.kind()==Kind.DAMAGE?BorrowIncidentReplay.Kind.DAMAGED:BorrowIncidentReplay.Kind.LOST;quantities.add(new BorrowIncidentReplay.Reported(e.sequence(),e.id(),e.quantity(),kind));if(in.unit())unitEvents.add(new BorrowIncidentUnitReplay.Reported(e.sequence(),e.id(),codes,kind));}
            else {if(e.reportId()==null)throw bad("异常处理缺少来源");var resolution=e.kind()==Kind.REPAIR?BorrowIncidentReplay.Resolution.REPAIRED:e.kind()==Kind.FOUND?BorrowIncidentReplay.Resolution.FOUND:BorrowIncidentReplay.Resolution.WRITTEN_OFF;quantities.add(new BorrowIncidentReplay.Resolved(e.sequence(),e.id(),e.reportId(),e.quantity(),resolution));if(in.unit())unitEvents.add(new BorrowIncidentUnitReplay.Resolved(e.sequence(),e.id(),e.reportId(),codes,resolution));}
        }
        if(!later.equals(linkedAdjustments))throw bad("存在未关联的新增归还流水");
        try{
            var state=BorrowIncidentReplay.calculate(in.issuedQty(),baseline.returnedQty(),in.unit(),quantities);BorrowIncidentUnitReplay.State unitState=null;
            if(in.unit()){
                unitState=BorrowIncidentUnitReplay.calculate(originalCodes,baseline.returnedUnits(),unitEvents);
                if(!state.equals(unitState.quantities()))throw bad("单件与数量状态不一致");
                for(var entry:unitState.units().entrySet()){Unit current=units.get(entry.getKey());if(entry.getValue().status()!=BorrowIncidentUnitReplay.Status.RETURNED){if(!"issued".equals(current.currentState())||!Objects.equals(current.currentExitMovement(),in.issueMovementId()))throw bad("未回库单件当前状态不匹配");}else if("issued".equals(current.currentState())&&Objects.equals(current.currentExitMovement(),in.issueMovementId()))throw bad("已回库单件仍绑定原发放流水");}
            }
            return new Result(state,unitState);
        }catch(IllegalArgumentException e){throw bad(e.getMessage());}
    }
}
