package com.ruoyi.lab.service;

import java.util.*;

/**
 * Quantity-only replay for one loan. It does not post stock or value an incident.
 * Events must be ordered by the loan's lock-assigned per-loan sequence, not by client clock or unrelated IDs.
 * A repaired item is returned to stock; a written-off/lost item remains financially issued.
 */
final class BorrowIncidentReplay {
    private static final long SAFE=9007199254740991L;
    enum Kind { DAMAGED, LOST }
    enum Resolution { REPAIRED, WRITTEN_OFF, FOUND }
    sealed interface Event permits Returned, Reported, Resolved { long sequence(); long quantity(); }
    record Returned(long sequence,long quantity) implements Event {}
    record Reported(long sequence,long incidentId,long quantity,Kind kind) implements Event {}
    record Resolved(long sequence,long eventId,long incidentId,long quantity,Resolution resolution) implements Event {
        Resolved(long sequence,long incidentId,long quantity,Resolution resolution){this(sequence,SAFE-sequence,incidentId,quantity,resolution);}
    }
    record Incident(long quantity,long openDamage,long repaired,long writtenOff,Kind kind) {}
    record LossLot(long reportId,long quantity,long open) {}
    record State(long issued,long borrowed,long returned,long damaged,long lost,Map<Long,Incident> incidents,Map<Long,LossLot> lossLots) {
        /** Economic issue balance includes physical loss/damage until an actual stock return. */
        long financiallyUnreturned(){return issued-returned;}
    }
    private static void quantity(long qty,boolean unit){if(qty<1||qty>SAFE||(unit&&qty%1000!=0))throw new IllegalArgumentException("数量无效");}
    static State calculate(long issued,boolean unit,List<Event> events){return calculate(issued,0,unit,events);}
    /** A fixed historical return baseline precedes every newly journaled event. */
    static State calculate(long issued,long baselineReturned,boolean unit,List<Event> events){
        quantity(issued,unit);if(baselineReturned<0||baselineReturned>issued||(unit&&baselineReturned%1000!=0))throw new IllegalArgumentException("历史归还基线无效");if(events==null||events.size()>100000)throw new IllegalArgumentException("借用事件无效或过多");
        long borrowed=issued-baselineReturned,returned=baselineReturned,damaged=0,lost=0,version=0;var incidents=new LinkedHashMap<Long,Incident>();var lossLots=new LinkedHashMap<Long,LossLot>();var eventIds=new HashSet<Long>();
        for(Event e:events){
            if(e==null||e.sequence()<=version||e.sequence()>SAFE)throw new IllegalArgumentException("借用事件版本无效或未排序");version=e.sequence();quantity(e.quantity(),unit);
            if(e instanceof Returned r){if(r.quantity()>borrowed)throw new IllegalArgumentException("归还数量超过借出未还");borrowed-=r.quantity();returned+=r.quantity();}
            else if(e instanceof Reported r){
                if(r.incidentId()<1||r.incidentId()>SAFE||r.kind()==null||!eventIds.add(r.incidentId())||incidents.containsKey(r.incidentId())||r.quantity()>borrowed)throw new IllegalArgumentException("异常来源或数量无效");
                borrowed-=r.quantity();if(r.kind()==Kind.DAMAGED){damaged+=r.quantity();incidents.put(r.incidentId(),new Incident(r.quantity(),r.quantity(),0,0,r.kind()));}
                else {lost+=r.quantity();incidents.put(r.incidentId(),new Incident(r.quantity(),0,0,r.quantity(),r.kind()));lossLots.put(r.incidentId(),new LossLot(r.incidentId(),r.quantity(),r.quantity()));}
            } else if(e instanceof Resolved r){
                if(r.eventId()<1||r.eventId()>SAFE||!eventIds.add(r.eventId())||r.resolution()==null)throw new IllegalArgumentException("处理事件编号无效或重复");
                if(r.resolution()==Resolution.FOUND){var lot=lossLots.get(r.incidentId());if(lot==null||r.quantity()>lot.open())throw new IllegalArgumentException("找回来源或数量无效");var old=incidents.get(lot.reportId());if(old==null||r.quantity()>old.writtenOff())throw new IllegalArgumentException("找回记录与原异常不一致");
                    lost-=r.quantity();returned+=r.quantity();lossLots.put(r.incidentId(),new LossLot(lot.reportId(),lot.quantity(),lot.open()-r.quantity()));incidents.put(lot.reportId(),new Incident(old.quantity(),old.openDamage(),old.repaired()+r.quantity(),old.writtenOff()-r.quantity(),old.kind()));
                }else{Incident old=incidents.get(r.incidentId());if(old==null||old.kind()!=Kind.DAMAGED||r.quantity()>old.openDamage())throw new IllegalArgumentException("处理来源或数量无效");
                    damaged-=r.quantity();long repaired=old.repaired(),written=old.writtenOff();if(r.resolution()==Resolution.REPAIRED){returned+=r.quantity();repaired+=r.quantity();}else {lost+=r.quantity();written+=r.quantity();lossLots.put(r.eventId(),new LossLot(r.incidentId(),r.quantity(),r.quantity()));}
                    incidents.put(r.incidentId(),new Incident(old.quantity(),old.openDamage()-r.quantity(),repaired,written,old.kind()));}
            }
            if(borrowed<0||returned<0||damaged<0||lost<0||borrowed+returned+damaged+lost!=issued)throw new IllegalStateException("借用数量不守恒");
        }
        return new State(issued,borrowed,returned,damaged,lost,Collections.unmodifiableMap(incidents),Collections.unmodifiableMap(lossLots));
    }
}
