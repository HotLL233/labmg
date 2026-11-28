package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import java.math.BigDecimal;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.*;
import tools.jackson.databind.node.ObjectNode;

/** Manager-facing incident operations. Physical and monetary posting remains in the locked primitives. */
@Service
public class MaterialBorrowIncidentService {
    private final MaterialPosting p;private final JdbcTemplate db;private final BorrowIncidentTransaction incidents;private final BorrowStockIncidentTransaction stockIncidents;private final MaterialIssueService issues;
    public MaterialBorrowIncidentService(MaterialPosting p,BorrowIncidentTransaction incidents,BorrowStockIncidentTransaction stockIncidents,MaterialIssueService issues){this.p=p;this.db=p.db;this.incidents=incidents;this.stockIncidents=stockIncidents;this.issues=issues;}
    private void manager(){MaterialIncidentAccess.check(p,false);}
    @Transactional public Object report(long issue,ObjectNode b){manager();return incidents.report(issue,b);}
    @Transactional public Object reportStock(ObjectNode b){manager();return stockIncidents.report(b);}
    @Transactional public Object resolve(long issue,long report,ObjectNode b){manager();return incidents.resolve(issue,report,b);}
    private static long safe(Object value){try{long n=new BigDecimal(Objects.toString(value)).longValueExact();if(n<0||n>9007199254740991L)throw new ArithmeticException();return n;}catch(RuntimeException e){throw conflict("异常数量不一致，请核对流水");}}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> list(int page,int size,String state){
        manager();if(page<1||page>1000000||size<1||size>100||!Set.of("open","all").contains(state))throw bad("筛选或分页无效");
        String from=" FROM lab_borrow_event e JOIN lab_issue i ON i.id=e.issue_id JOIN lab_stock s ON s.id=i.stock_id JOIN lab_material m ON m.id=s.material_id LEFT JOIN lab_material_region g ON g.id=s.region_id JOIN sys_user u ON u.user_id=e.actor_id WHERE e.kind IN ('damage','loss','writeoff')";
        String remaining="e.qty_m-coalesce((SELECT sum(r.qty_m) FROM lab_borrow_event r WHERE r.report_id=e.id AND ((e.kind='damage' AND r.kind IN ('repair','writeoff')) OR (e.kind IN ('loss','writeoff') AND r.kind='found'))),0)";if(state.equals("open"))from+=" AND "+remaining+">0";
        long total=Objects.requireNonNull(db.queryForObject("SELECT count(*)"+from,Long.class));var rows=db.queryForList("SELECT e.id,e.issue_id AS \"issueId\",e.kind,e.qty_m AS \"qtyM\","+remaining+" AS \"openQtyM\",e.reason,e.created_at::text AS \"createdAt\",u.nick_name AS \"actorName\",s.id AS \"stockId\",m.name,m.specification AS spec,m.unit,m.tracking_mode AS \"trackingMode\",s.manufacturer,s.batch,s.warehouse,coalesce(s.expiry_date::text,'') AS \"expiryDate\",coalesce(g.name,'') AS \"regionName\",i.version AS \"issueVersion\",i.snapshot"+from+" ORDER BY e.id DESC LIMIT ? OFFSET ?",size,(page-1L)*size);
        for(var row:rows){long qty=safe(row.get("qtyM")),open=safe(row.get("openQtyM"));if(open>qty)throw conflict("异常处理数量不一致，请核对流水");row.put("qtyM",qty);row.put("openQtyM",open);var paper=com.alibaba.fastjson2.JSON.parseObject(Objects.toString(row.remove("snapshot"),"{}"));row.put("stockIncident",paper!=null&&"stock".equals(paper.getString("incidentOrigin")));}
        return Map.of("items",rows,"total",total,"page",page,"pageSize",size);
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> stock(long id){
        manager();var row=p.one("SELECT s.id,s.version,s.qty_m AS \"qtyM\",s.region_id AS \"regionId\",s.warehouse,s.batch,s.manufacturer,coalesce(s.expiry_date::text,'') AS \"expiryDate\",m.name,m.specification AS spec,m.unit,m.tracking_mode AS \"trackingMode\",m.active,coalesce(g.name,'') AS \"regionName\" FROM lab_stock s JOIN lab_material m ON m.id=s.material_id LEFT JOIN lab_material_region g ON g.id=s.region_id WHERE s.id=?",id);row.put("qtyM",safe(row.get("qtyM")));return row;
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> detail(long issue){
        manager();var data=new LinkedHashMap<String,Object>(issues.detail(issue));var rows=db.queryForList("SELECT e.id,e.sequence,e.kind,e.qty_m AS \"qtyM\",e.report_id AS \"reportId\",e.reason,e.created_at::text AS \"createdAt\",u.nick_name AS \"actorName\" FROM lab_borrow_event e JOIN sys_user u ON u.user_id=e.actor_id WHERE e.issue_id=? ORDER BY e.sequence LIMIT 1001",issue);if(rows.size()>1000)throw conflict("异常事件过多，请联系管理员核对");
        int codeCount=0;for(var row:rows){row.put("qtyM",safe(row.get("qtyM")));var codes=db.queryForList("SELECT s.code FROM lab_borrow_event_unit x JOIN lab_stock_unit s ON s.id=x.unit_id WHERE x.event_id=? ORDER BY s.code LIMIT 1001",String.class,row.get("id"));if(codes.size()>1000||(codeCount+=codes.size())>5000)throw conflict("异常单件记录过多，请联系管理员核对");row.put("unitCodes",codes);}
        for(var row:rows)if(Set.of("damage","loss","writeoff").contains(row.get("kind"))){boolean damage="damage".equals(row.get("kind"));long qty=number(row.get("qtyM")),resolved=0;@SuppressWarnings("unchecked") var remaining=new LinkedHashSet<String>((List<String>)row.get("unitCodes"));for(var action:rows)if(Objects.equals(action.get("reportId"),row.get("id"))&&(damage?Set.of("repair","writeoff").contains(action.get("kind")):"found".equals(action.get("kind")))){try{resolved=Math.addExact(resolved,number(action.get("qtyM")));}catch(ArithmeticException ex){throw conflict("异常处理数量超限");}@SuppressWarnings("unchecked") var codes=(List<String>)action.get("unitCodes");for(String code:codes)if(!remaining.remove(code))throw conflict("异常单件处理记录不一致");}if(resolved>qty)throw conflict("异常处理数量不一致");row.put("openQtyM",qty-resolved);row.put("openUnitCodes",List.copyOf(remaining));}
        data.put("events",rows);return data;
    }
}
