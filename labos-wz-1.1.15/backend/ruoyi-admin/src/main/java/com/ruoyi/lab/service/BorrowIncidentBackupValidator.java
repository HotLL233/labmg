package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.bad;
import java.util.*;
import tools.jackson.databind.JsonNode;

/** Reconstructs incident journals from backup rows. Does not validate monetary cost or write data. */
final class BorrowIncidentBackupValidator {
    private static final long SAFE=9007199254740991L;
    private static long number(JsonNode n,String field,boolean zero,boolean signed){
        if(n==null||!n.isIntegralNumber()||!n.canConvertToLong())throw bad("借用异常缺少有效整数："+field);long value=n.longValue();
        if(value>(long)SAFE||value<(signed?-SAFE:zero?0:1))throw bad("借用异常整数超限："+field);return value;
    }
    private static long id(JsonNode n,String field){return number(n,field,false,false);}
    private static String string(JsonNode n,String field,int max,boolean optional){if(n==null||!n.isString())throw bad("借用异常缺少文本："+field);String value=n.asString();if(value.length()>max||(!optional&&value.isBlank())||value.codePoints().anyMatch(Character::isISOControl))throw bad("借用异常文本无效："+field);return value;}
    private static Map<Long,JsonNode> byId(JsonNode data,String table){var rows=new HashMap<Long,JsonNode>();for(JsonNode row:data.path(table)){long id=id(row.get("id"),table+".id");if(rows.put(id,row)!=null)throw bad("借用异常关联编号重复："+table);}return rows;}
    private static JsonNode get(Map<Long,JsonNode> rows,long id,String label){var row=rows.get(id);if(row==null)throw bad("借用异常关联不存在："+label);return row;}
    private static Long optionalId(JsonNode row,String name){return row.hasNonNull(name)?id(row.get(name),name):null;}
    private static String key(long movement,String state){return movement+":"+state;}
    /** Complements the existing guest schema checks with the actual physical loan balance. */
    static void verifyGuestPhysical(JsonNode data,Map<Long,BorrowIncidentJournal.Result> states){
        if(states==null)throw bad("借用异常状态缺失");for(JsonNode guest:data.path("lab_guest_borrow")){if(!guest.hasNonNull("issue_id"))continue;long issue=id(guest.get("issue_id"),"游客借用单");var result=states.get(issue);if(result==null)continue;var state=result.quantities();String status=string(guest.get("status"),"游客状态",20,false);
            if(!Set.of("issued","returned").contains(status)||status.equals("returned")!=(state.financiallyUnreturned()==0))throw bad("游客借用异常状态不一致");
            if(guest.hasNonNull("return_requested_m")&&id(guest.get("return_requested_m"),"游客归还申请")>state.borrowed())throw bad("游客归还申请超过实际借出数量");
        }
    }
    static Map<Long,BorrowIncidentJournal.Result> verify(JsonNode data){
        var tracks=data.path("lab_borrow_tracking");var eventRows=data.path("lab_borrow_event");var unitRows=data.path("lab_borrow_event_unit");
        if(!tracks.isArray()||!eventRows.isArray()||!unitRows.isArray())throw bad("借用异常表缺失");
        if(tracks.isEmpty()&&eventRows.isEmpty()&&unitRows.isEmpty())return Map.of();
        var issues=byId(data,"lab_issue");var stocks=byId(data,"lab_stock");var materials=byId(data,"lab_material");var moves=byId(data,"lab_movement");var units=byId(data,"lab_stock_unit");var adjustments=byId(data,"lab_stock_adjustment");var events=byId(data,"lab_borrow_event");
        var issueItems=new HashMap<Long,List<JsonNode>>();for(JsonNode row:data.path("lab_issue_item"))issueItems.computeIfAbsent(id(row.get("issue_id"),"issue_id"),k->new ArrayList<>()).add(row);
        var returns=new HashMap<Long,List<JsonNode>>();for(var row:adjustments.values())if("return".equals(row.path("kind").asString(""))&&row.hasNonNull("issue_id"))returns.computeIfAbsent(id(row.get("issue_id"),"issue_id"),k->new ArrayList<>()).add(row);
        var stockUnitEvents=new HashMap<String,List<Long>>();for(JsonNode row:data.path("lab_stock_unit_event")){
            long unit=id(row.get("unit_id"),"unit_id"),move=id(row.get("movement_id"),"movement_id");String state=string(row.get("state"),"单件状态",30,false);get(units,unit,"单件");get(moves,move,"流水");stockUnitEvents.computeIfAbsent(key(move,state),k->new ArrayList<>()).add(unit);
        }
        var eventUnits=new HashMap<Long,List<Long>>();var unitPairs=new HashSet<String>();for(JsonNode row:unitRows){long event=id(row.get("event_id"),"event_id"),unit=id(row.get("unit_id"),"unit_id");get(events,event,"异常事件");get(units,unit,"单件");if(!unitPairs.add(event+":"+unit))throw bad("借用异常单件关联重复");eventUnits.computeIfAbsent(event,k->new ArrayList<>()).add(unit);}
        var eventGroups=new HashMap<Long,List<JsonNode>>();for(JsonNode row:eventRows)eventGroups.computeIfAbsent(id(row.get("issue_id"),"issue_id"),k->new ArrayList<>()).add(row);
        var seen=new HashSet<Long>();var results=new HashMap<Long,BorrowIncidentJournal.Result>();
        for(JsonNode tracking:tracks){
            long issueId=id(tracking.get("issue_id"),"issue_id"),stockId=id(tracking.get("stock_id"),"stock_id"),cutoff=id(tracking.get("baseline_cutoff_movement_id"),"历史边界"),baseline=number(tracking.get("baseline_return_qty_m"),"历史归还",true,false);
            if(!seen.add(issueId))throw bad("借用异常基线重复");var issue=get(issues,issueId,"借用单");var stock=get(stocks,stockId,"库存");var material=get(materials,id(stock.get("material_id"),"物资"),"物资");var boundary=get(moves,cutoff,"历史边界");
            if(id(issue.get("stock_id"),"借用库存")!=stockId||id(boundary.get("stock_id"),"边界库存")!=stockId||!"issued".equals(issue.path("status").asString("")))throw bad("借用异常库存或状态无效");
            JsonNode paper;try{paper=RecordService.object(string(issue.get("snapshot"),"借用快照",100000,false));}catch(RuntimeException ex){throw bad("借用异常快照无效");}if(!"borrow".equals(paper.path("usage").asString(""))||!"exact-v1".equals(paper.path("stockSelection").asString("")))throw bad("借用异常缺少明确原库存");
            long qty=id(issue.get("qty_m"),"借用数量");var items=issueItems.getOrDefault(issueId,List.of());if(items.size()!=1)throw bad("借用异常缺少唯一发放明细");var item=items.getFirst();if(id(item.get("stock_id"),"发放库存")!=stockId||id(item.get("qty_m"),"发放数量")!=qty)throw bad("借用异常发放明细不一致");
            long issueMoveId=id(item.get("movement_id"),"发放流水");var issueMove=get(moves,issueMoveId,"发放流水");String mode=string(material.get("tracking_mode"),"管理方式",20,false);if(!Set.of("unit","quantity").contains(mode))throw bad("借用异常物资管理方式无效");boolean unit=mode.equals("unit");
            var issuedUnits=new ArrayList<BorrowIncidentJournal.Unit>();if(unit)for(long uid:stockUnitEvents.getOrDefault(key(issueMoveId,"issued"),List.of())){var u=get(units,uid,"发放单件");if(id(u.get("stock_id"),"单件库存")!=stockId)throw bad("原发放单件跨库存");issuedUnits.add(new BorrowIncidentJournal.Unit(string(u.get("code"),"单件码",128,false),string(u.get("state"),"单件状态",30,false),optionalId(u,"exit_movement_id")));}
            var returnRecords=new ArrayList<BorrowIncidentJournal.Adjustment>();for(JsonNode a:returns.getOrDefault(issueId,List.of())){
                long aid=id(a.get("id"),"调整"),movement=id(a.get("movement_id"),"调整流水"),amount=id(a.get("qty_m"),"归还数量");var m=get(moves,movement,"归还流水");var codes=new ArrayList<String>();
                if(unit)for(long uid:stockUnitEvents.getOrDefault(key(movement,"in_stock"),List.of())){var u=get(units,uid,"归还单件");if(id(u.get("stock_id"),"单件库存")!=stockId)throw bad("归还单件跨库存");codes.add(string(u.get("code"),"单件码",128,false));}
                returnRecords.add(new BorrowIncidentJournal.Adjustment(aid,issueId,id(a.get("stock_id"),"调整库存"),amount,movement,id(m.get("stock_id"),"流水库存"),number(m.get("qty_m"),"流水数量",false,true),string(m.get("source"),"流水来源",100,false),string(a.get("return_cost_mode"),"归还金额方式",20,false),codes));
            }
            var journal=new ArrayList<BorrowIncidentJournal.Event>();var list=new ArrayList<>(eventGroups.getOrDefault(issueId,List.of()));list.sort(Comparator.comparingLong(row->id(row.get("sequence"),"事件顺序")));
            for(JsonNode e:list){long eid=id(e.get("id"),"事件ID"),sequence=id(e.get("sequence"),"事件顺序"),amount=id(e.get("qty_m"),"事件数量");id(e.get("actor_id"),"事件操作人");try{java.time.OffsetDateTime.parse(string(e.get("created_at"),"事件时间",80,false));}catch(java.time.format.DateTimeParseException ex){throw bad("借用异常事件时间无效");}String kind=string(e.get("kind"),"事件类型",20,false);BorrowIncidentJournal.Kind parsed;try{parsed=BorrowIncidentJournal.Kind.valueOf(kind.toUpperCase(Locale.ROOT));}catch(IllegalArgumentException ex){throw bad("借用异常事件类型无效");}
                var codes=new ArrayList<String>();for(long uid:eventUnits.getOrDefault(eid,List.of())){var u=get(units,uid,"事件单件");if(id(u.get("stock_id"),"单件库存")!=stockId)throw bad("事件单件跨库存");codes.add(string(u.get("code"),"单件码",128,false));}
                journal.add(new BorrowIncidentJournal.Event(eid,sequence,parsed,amount,optionalId(e,"report_id"),optionalId(e,"adjustment_id"),string(e.get("reason"),"原因",1000,true),codes));
            }
            try{var input=new BorrowIncidentJournal.Input(issueId,stockId,qty,issueMoveId,id(issueMove.get("stock_id"),"发放流水库存"),number(issueMove.get("qty_m"),"发放流水数量",false,true),string(issueMove.get("source"),"发放流水来源",100,false),cutoff,id(boundary.get("stock_id"),"边界库存"),baseline,unit,issuedUnits,returnRecords,journal);results.put(issueId,BorrowIncidentJournal.verify(input));}
            catch(IllegalArgumentException|IllegalStateException ex){throw bad("借用异常核验失败："+ex.getMessage());}
        }
        for(long issue:eventGroups.keySet())if(!seen.contains(issue))throw bad("借用异常事件缺少追踪基线");return Collections.unmodifiableMap(results);
    }
}
