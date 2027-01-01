package com.ruoyi.lab.service;

import java.util.*;

/** Constructs a verifiable pre-journal return baseline for one existing loan.
 * Callers must supply every linked legacy return and prove stock/issue ownership under lock.
 */
final class BorrowIncidentBaseline {
    private static final long SAFE=9007199254740991L;
    record HistoricalReturn(long movementId,long quantity,List<String> unitCodes) {}
    record Baseline(long returnedQty,List<String> returnedUnits,long cutoff) {}
    static Baseline build(long issuedQty,long issueMovement,long cutoff,List<String> issuedUnits,List<HistoricalReturn> returns){
        if(issuedQty<1||issuedQty>SAFE||issueMovement<1||issueMovement>SAFE||cutoff<issueMovement||cutoff>SAFE||returns==null||returns.size()>100000)throw new IllegalArgumentException("历史借用基线无效");
        boolean unit=issuedUnits!=null;Set<String> originals=new HashSet<>();if(unit){
            if(issuedQty%1000!=0||issuedUnits.size()!=issuedQty/1000||issuedUnits.size()>1000)throw new IllegalArgumentException("历史发放单件不完整");
            for(String code:issuedUnits)if(code==null||code.isBlank()||code.length()>128||!code.equals(code.strip())||!originals.add(code))throw new IllegalArgumentException("历史发放单件无效或重复");
        }
        long qty=0,previous=issueMovement;var returned=new LinkedHashSet<String>();
        for(var r:returns){
            if(r==null||r.movementId()<=previous||r.movementId()>cutoff||r.quantity()<1||r.quantity()>SAFE)throw new IllegalArgumentException("历史归还流水顺序或数量无效");previous=r.movementId();
            if(r.quantity()>issuedQty-qty)throw new IllegalArgumentException("历史归还超过原发放数量");qty+=r.quantity();
            List<String> codes=r.unitCodes()==null?List.of():r.unitCodes();
            if(unit){if(r.quantity()%1000!=0||codes.size()!=r.quantity()/1000)throw new IllegalArgumentException("历史归还单件凭据不完整，请人工核对");for(String code:codes)if(code==null||!originals.contains(code)||!returned.add(code))throw new IllegalArgumentException("历史归还单件不属于原发放或重复");}
            else if(!codes.isEmpty())throw new IllegalArgumentException("数量型借用不能包含单件码");
        }
        return new Baseline(qty,List.copyOf(returned),cutoff);
    }
}
