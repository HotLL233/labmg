package com.ruoyi.lab.service;

import java.util.*;

/** Exact identities accompanying a single loan's quantity replay; never mutates stock. */
final class BorrowIncidentUnitReplay {
    private static final long SAFE=9007199254740991L;
    enum Status { BORROWED, RETURNED, DAMAGED, LOST }
    record Unit(Status status,Long incidentId) {}
    sealed interface Event permits Returned,Reported,Resolved { long sequence(); List<String> codes(); }
    record Returned(long sequence,List<String> codes) implements Event {}
    record Reported(long sequence,long incidentId,List<String> codes,BorrowIncidentReplay.Kind kind) implements Event {}
    record Resolved(long sequence,long eventId,long incidentId,List<String> codes,BorrowIncidentReplay.Resolution resolution) implements Event {
        Resolved(long sequence,long incidentId,List<String> codes,BorrowIncidentReplay.Resolution resolution){this(sequence,SAFE-sequence,incidentId,codes,resolution);}
    }
    record State(Map<String,Unit> units,BorrowIncidentReplay.State quantities) {}
    private static List<String> checked(List<String> codes){
        if(codes==null||codes.isEmpty()||codes.size()>1000)throw new IllegalArgumentException("单件码数量无效");var unique=new HashSet<String>();
        for(String code:codes)if(code==null||code.isBlank()||code.length()>128||!code.equals(code.strip())||!unique.add(code))throw new IllegalArgumentException("单件码无效或重复");
        return List.copyOf(codes);
    }
    static State calculate(List<String> issued,List<Event> events){return calculate(issued,List.of(),events);}
    /** Baseline identities must already be proven by the historical return movement records. */
    static State calculate(List<String> issued,List<String> baselineReturned,List<Event> events){
        var originals=checked(issued);if(baselineReturned==null||baselineReturned.size()>originals.size())throw new IllegalArgumentException("历史归还单件基线无效");if(events==null||events.size()>100000)throw new IllegalArgumentException("单件事件无效或过多");
        var units=new LinkedHashMap<String,Unit>();for(String code:originals)units.put(code,new Unit(Status.BORROWED,null));var baseline=new HashSet<String>();for(String code:baselineReturned){if(code==null||!baseline.add(code)||!units.containsKey(code))throw new IllegalArgumentException("历史归还单件基线无效");units.put(code,new Unit(Status.RETURNED,null));}var quantities=new ArrayList<BorrowIncidentReplay.Event>();long previous=0;
        for(Event event:events){
            if(event==null||event.sequence()<=previous)throw new IllegalArgumentException("单件事件版本无效或未排序");previous=event.sequence();var codes=checked(event.codes());long qty=codes.size()*1000L;
            if(event instanceof Returned r){for(String code:codes)if(!new Unit(Status.BORROWED,null).equals(units.get(code)))throw new IllegalArgumentException("归还单件不属于借出未还");for(String code:codes)units.put(code,new Unit(Status.RETURNED,null));quantities.add(new BorrowIncidentReplay.Returned(r.sequence(),qty));}
            else if(event instanceof Reported r){
                if(r.kind()==null)throw new IllegalArgumentException("异常类型无效");for(String code:codes)if(!new Unit(Status.BORROWED,null).equals(units.get(code)))throw new IllegalArgumentException("异常单件不属于借出未还");
                Status status=r.kind()==BorrowIncidentReplay.Kind.DAMAGED?Status.DAMAGED:Status.LOST;for(String code:codes)units.put(code,new Unit(status,r.incidentId()));quantities.add(new BorrowIncidentReplay.Reported(r.sequence(),r.incidentId(),qty,r.kind()));
            } else if(event instanceof Resolved r){
                if(r.resolution()==null)throw new IllegalArgumentException("处理类型无效");Status expected=r.resolution()==BorrowIncidentReplay.Resolution.FOUND?Status.LOST:Status.DAMAGED;for(String code:codes)if(!new Unit(expected,r.incidentId()).equals(units.get(code)))throw new IllegalArgumentException("单件不属于该待处理异常记录");
                Status status=r.resolution()==BorrowIncidentReplay.Resolution.WRITTEN_OFF?Status.LOST:Status.RETURNED;long link=r.resolution()==BorrowIncidentReplay.Resolution.WRITTEN_OFF?r.eventId():r.incidentId();for(String code:codes)units.put(code,new Unit(status,link));quantities.add(new BorrowIncidentReplay.Resolved(r.sequence(),r.eventId(),r.incidentId(),qty,r.resolution()));
            }
        }
        var state=BorrowIncidentReplay.calculate(originals.size()*1000L,baseline.size()*1000L,true,quantities);
        if(units.values().stream().filter(u->u.status()==Status.BORROWED).count()*1000!=state.borrowed()||units.values().stream().filter(u->u.status()==Status.DAMAGED).count()*1000!=state.damaged()||units.values().stream().filter(u->u.status()==Status.LOST).count()*1000!=state.lost()||units.values().stream().filter(u->u.status()==Status.RETURNED).count()*1000!=state.returned())throw new IllegalStateException("单件状态与借用数量不一致");
        return new State(Collections.unmodifiableMap(units),state);
    }
}
