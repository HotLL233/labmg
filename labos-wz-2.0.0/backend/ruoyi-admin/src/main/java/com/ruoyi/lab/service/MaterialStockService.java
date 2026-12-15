package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.bad;
import static com.ruoyi.lab.service.MaterialRequestService.number;
import java.math.BigDecimal;
import java.time.LocalDate;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Isolation;
import org.springframework.transaction.annotation.Transactional;

@Service
public class MaterialStockService {
    private static final long SAFE=9007199254740991L;
    private final JdbcTemplate db;
    private final com.ruoyi.framework.web.service.PermissionService perms;
    public MaterialStockService(JdbcTemplate db,com.ruoyi.framework.web.service.PermissionService perms){this.db=db;this.perms=perms;}
    private static int page(String value,int fallback,int max){
        if(value==null||value.isEmpty())return fallback;
        try{int n=Integer.parseInt(value);if(n<1||n>max)throw new NumberFormatException();return n;}catch(NumberFormatException e){throw bad("分页参数无效");}
    }
    private static long id(String value){try{long n=Long.parseLong(value);if(n<1||n>SAFE)throw new NumberFormatException();return n;}catch(NumberFormatException e){throw bad("筛选编号无效");}}
    private static long safe(Object value){try{long n=new BigDecimal(value.toString()).longValueExact();if(n>SAFE||n< -SAFE)throw new ArithmeticException();return n;}catch(ArithmeticException e){throw bad("库存数值超出安全整数范围");}}

    private static final String STOCK_TABLES=" FROM lab_stock s JOIN lab_material m ON m.id=s.material_id LEFT JOIN lab_material_category c ON c.id=m.category_id LEFT JOIN lab_material_region g ON g.id=s.region_id";
    private static final String SPECIFICATION_GROUP="lower(btrim(m.name)), lower(btrim(m.specification)), lower(btrim(m.unit)), m.tracking_mode";
    private static final String VIEWER_SCOPE="""
        EXISTS (SELECT 1 FROM sys_role role WHERE role.role_key='INVENTORY_VIEWER' AND role.status='0' AND role.del_flag='0'
          AND (role.wz_inventory_scope->>'mode'='all' OR (role.wz_inventory_scope->>'mode'='selected'
            AND (role.wz_inventory_scope->'regionIds'='[]'::jsonb OR role.wz_inventory_scope->'regionIds' @> jsonb_build_array(s.region_id))
            AND (role.wz_inventory_scope->'warehouses'='[]'::jsonb OR role.wz_inventory_scope->'warehouses' @> jsonb_build_array(s.warehouse)))))
        """;

    private void applyViewerScope(List<String> where){
        if(!perms.hasPermi("materials:basic")){where.add("m.active");where.add(VIEWER_SCOPE);}
    }

    private static void stockSearch(Map<String,String> filter,List<String> where,List<Object> args){
        for(var entry:Map.of("catalogId","s.material_id","regionId","s.region_id","categoryId","m.category_id").entrySet()){
            String value=filter.getOrDefault(entry.getKey(),"");
            if(!value.isEmpty()){where.add(entry.getValue()+"=?");args.add(id(value));}
        }
        String warehouse=filter.getOrDefault("warehouse","");
        if(warehouse.length()>300)throw bad("筛选值过长");
        if(!warehouse.isEmpty()){where.add("s.warehouse=?");args.add(warehouse);}
        String query=filter.getOrDefault("q","").strip();
        if(query.length()>200)throw bad("关键词过长");
        if(!query.isEmpty()){
            where.add("strpos(lower(concat_ws(' ',m.code,m.name,m.specification,c.name,g.name)),lower(?))>0");
            args.add(query);
        }
    }

    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> specifications(Map<String,String> filter){
        int page=page(filter.get("page"),1,1000000),size=page(filter.get("pageSize"),20,200);
        var where=new ArrayList<String>();var args=new ArrayList<Object>();
        applyViewerScope(where);
        stockSearch(filter,where,args);
        String from=STOCK_TABLES+(where.isEmpty()?"":" WHERE "+String.join(" AND ",where))+" GROUP BY "+SPECIFICATION_GROUP;
        long total=db.queryForObject("SELECT count(*) FROM (SELECT min(m.id)"+from+") groups",Long.class,args.toArray());
        args.add(size);args.add((page-1L)*size);
        var rows=db.queryForList("""
            SELECT min(m.id) AS id, min(m.name) AS name, min(m.specification) AS spec, min(m.unit) AS unit,
                   m.tracking_mode AS "trackingMode", sum(s.qty_m) AS "qtyM", count(*) AS "batchCount"
            """+from+" ORDER BY min(m.name),min(m.specification),min(m.unit),m.tracking_mode,min(m.id) LIMIT ? OFFSET ?",args.toArray());
        for(var row:rows)row.put("qtyM",safe(row.get("qtyM")));
        return Map.of("items",rows,"total",total,"page",page,"pageSize",size);
    }

    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> batches(Map<String,String> filter){
        int page=page(filter.get("page"),1,1000000),size=page(filter.get("pageSize"),20,200);String detail=filter.getOrDefault("detail","");if(!Set.of("","0","1").contains(detail))throw bad("detail无效");boolean detailed=detail.equals("1");
        var args=new ArrayList<Object>();var where=new ArrayList<String>();
        boolean viewer=!perms.hasPermi("materials:basic");
        if(viewer&&(!filter.getOrDefault("receiptId","").isEmpty()||!filter.getOrDefault("openingId","").isEmpty())){
            throw new com.ruoyi.common.exception.ServiceException("库存只读角色不能按来源单据查询",403);
        }
        applyViewerScope(where);
        stockSearch(filter,where,args);
        if(!filter.getOrDefault("stockId","").isEmpty()){where.add("s.id=?");args.add(id(filter.get("stockId")));}
        if(!filter.getOrDefault("specificationId","").isEmpty()){
            where.add("( "+SPECIFICATION_GROUP+" )=(SELECT lower(btrim(ref.name)),lower(btrim(ref.specification)),lower(btrim(ref.unit)),ref.tracking_mode FROM lab_material ref WHERE ref.id=?)");
            args.add(id(filter.get("specificationId")));
        }
        if(filter.containsKey("familyId")&&!filter.get("familyId").isEmpty()){where.add("EXISTS(SELECT 1 FROM lab_material_family_member fm WHERE fm.material_id=m.id AND fm.family_id=?)");args.add(id(filter.get("familyId")));}
        for(var x:Map.of("batch","s.batch","manufacturer","s.manufacturer").entrySet())if(filter.containsKey(x.getKey())){if(filter.get(x.getKey()).length()>300)throw bad("筛选值过长");where.add(x.getValue()+"=?");args.add(filter.get(x.getKey()));}
        if(filter.containsKey("expiryDate")){String d=filter.get("expiryDate");if(!d.isEmpty())try{if(!d.matches("\\d{4}-\\d{2}-\\d{2}"))throw new IllegalArgumentException();LocalDate.parse(d);}catch(RuntimeException e){throw bad("有效期无效");}where.add("coalesce(s.expiry_date::text,'')=?");args.add(d);}
        Long receiptId=filter.containsKey("receiptId")&&!filter.get("receiptId").isEmpty()?id(filter.get("receiptId")):null;
        if(receiptId!=null){where.add("EXISTS(SELECT 1 FROM lab_receipt re WHERE re.stock_id=s.id AND re.id=? AND re.type='acceptance' AND NOT EXISTS(SELECT 1 FROM lab_receipt undo WHERE undo.original_id=re.id))");args.add(receiptId);}
        if(filter.containsKey("openingId")&&!filter.get("openingId").isEmpty()){
            where.add("EXISTS(SELECT 1 FROM lab_opening_item i JOIN lab_movement mv ON mv.id=i.movement_id WHERE i.opening_id=? AND mv.stock_id=s.id)");
            args.add(id(filter.get("openingId")));
        }
        String from=STOCK_TABLES+" LEFT JOIN lab_material_threshold t ON t.material_id=m.id LEFT JOIN lab_stock_location pl ON pl.material_id=s.material_id AND pl.region_id IS NOT DISTINCT FROM s.region_id AND pl.warehouse=s.warehouse AND pl.batch=s.batch AND pl.expiry_date IS NOT DISTINCT FROM s.expiry_date"+(where.isEmpty()?"":" WHERE "+String.join(" AND ",where));
        String grouped=" GROUP BY m.id,c.name,g.name,s.region_id,s.warehouse,s.batch,s.expiry_date,t.min_stock_m,t.expiry_warning_days,pl.version,pl.conflicted"+(detailed?",s.manufacturer":"");
        String select="""
            SELECT min(s.id) AS id,m.id AS "catalogId",m.code,m.name,m.specification AS spec,m.unit,m.active,m.category_id AS "categoryId",coalesce(c.name,'') AS "categoryName",m.tracking_mode AS "trackingMode",m.remark AS "catalogRemark",
              s.region_id AS "regionId",coalesce(g.name,'') AS "regionName",s.warehouse,s.batch,coalesce(s.expiry_date::text,'') AS "expiryDate",
            """+(detailed?"s.manufacturer ":"''::text ")+"""
              AS manufacturer,bool_or("""+MaterialPendingImpact.stock("s.id")+"""
 ) AS "amountPending",bool_or(s.public_borrow_enabled) AS "publicBorrowEnabled",bool_or(s.public_scan_enabled) AS "publicScanEnabled",sum(s.qty_m) AS "qtyM",sum(s.amount_cents) AS "amountCents",
              sum(coalesce((SELECT sum(i.qty_m-coalesce((SELECT sum(a.qty_m) FROM lab_stock_adjustment a WHERE a.issue_id=i.id AND a.stock_id=s.id AND a.kind='return'),0)-coalesce((SELECT sum(CASE WHEN e.kind IN ('damage','loss') THEN e.qty_m WHEN e.kind IN ('repair','found') THEN -e.qty_m ELSE 0 END) FROM lab_borrow_event e WHERE e.issue_id=i.id),0))
                  FROM lab_issue i WHERE i.stock_id=s.id AND i.status='issued' AND coalesce(i.snapshot::jsonb->>'usage','')='borrow'),0)) AS "borrowedQtyM",
              sum(coalesce((SELECT sum(CASE WHEN e.kind='damage' THEN e.qty_m WHEN e.kind IN ('repair','writeoff') THEN -e.qty_m ELSE 0 END) FROM lab_borrow_event e JOIN lab_issue i ON i.id=e.issue_id WHERE i.stock_id=s.id),0)) AS "damagedQtyM",
              sum(coalesce((SELECT sum(CASE WHEN e.kind IN ('loss','writeoff') THEN e.qty_m WHEN e.kind='found' THEN -e.qty_m ELSE 0 END) FROM lab_borrow_event e JOIN lab_issue i ON i.id=e.issue_id WHERE i.stock_id=s.id),0)) AS "lostQtyM",
              CASE WHEN sum(s.qty_m)>0 AND min(s.opened_date)=max(s.opened_date) THEN min(s.opened_date)::text END AS "openedDate",
              max(s.version) AS version,coalesce(pl.version,max(s.location_version)) AS "locationVersion",coalesce(pl.conflicted,false) AS "locationConflict",
              CASE WHEN min(s.location)=max(s.location) THEN min(s.location) ELSE '' END AS location,
              CASE WHEN min(s.note)=max(s.note) THEN min(s.note) ELSE '' END AS note,
              min((SELECT min(x.created_at) FROM lab_movement x WHERE x.stock_id=s.id AND x.qty_m>0))::text AS "firstInboundAt",
              min((SELECT min(x.created_at) FROM lab_movement x WHERE x.stock_id=s.id))::text AS "firstMovementAt",
              max((SELECT max(x.created_at) FROM lab_movement x WHERE x.stock_id=s.id))::text AS "lastMovementAt",
              coalesce((SELECT sum(z.qty_m) FROM lab_stock z WHERE z.material_id=m.id),0) AS "stockQtyM",t.min_stock_m AS "minStockM",t.expiry_warning_days AS "expiryWarningDays",
              (t.min_stock_m IS NOT NULL AND coalesce((SELECT sum(z.qty_m) FROM lab_stock z WHERE z.material_id=m.id),0)<t.min_stock_m) AS "lowStock",
              (t.expiry_warning_days IS NOT NULL AND s.expiry_date IS NOT NULL AND s.expiry_date<=CURRENT_DATE+t.expiry_warning_days) AS "expiryWarning",
              (s.expiry_date IS NOT NULL AND s.expiry_date<CURRENT_DATE) AS expired
            """;
        long total=db.queryForObject("SELECT count(*) FROM (SELECT min(s.id)"+from+grouped+") stock_groups",Long.class,args.toArray());args.add(size);args.add((page-1L)*size);
        var rows=db.queryForList(select+from+grouped+" ORDER BY min(s.id) DESC LIMIT ? OFFSET ?",args.toArray());boolean amount=perms.hasPermi("materials:amount:read");
        var bottles=new HashMap<Long,List<Map<String,Object>>>();
        if(detailed&&!rows.isEmpty()){
            var ids=rows.stream().map(r->r.get("id")).toArray();
            var receiptArgs=new ArrayList<>(Arrays.asList(ids));
            if(receiptId!=null)receiptArgs.add(receiptId);
            var dates=db.queryForList("SELECT re.stock_id, min(re.event_date)::text AS date FROM lab_receipt re WHERE re.type='acceptance' AND NOT EXISTS(SELECT 1 FROM lab_receipt undo WHERE undo.original_id=re.id) AND re.stock_id IN ("+String.join(",",Collections.nCopies(ids.length,"?"))+")"+(receiptId==null?"":" AND re.id=?")+" GROUP BY re.stock_id HAVING min(re.event_date)=max(re.event_date)",receiptArgs.toArray());
            var dateByStock=new HashMap<Long,Object>();
            for(var date:dates)dateByStock.put(number(date.get("stock_id")),date.get("date"));
            for(var row:rows)row.put("arrivalDate",dateByStock.get(number(row.get("id"))));
            if(!viewer){
                for(var bottle:db.queryForList(MaterialPosting.OPEN_BOTTLES+" AND stock_id IN ("+String.join(",",Collections.nCopies(ids.length,"?"))+") ORDER BY id",ids))
                    bottles.computeIfAbsent(number(bottle.get("stockId")),k->new ArrayList<>()).add(bottle);
            }
        }
        if(viewer){
            var readable=Set.of("id","catalogId","code","name","spec","unit","active","categoryId","categoryName","trackingMode","catalogRemark","regionId","regionName","warehouse","batch","expiryDate","manufacturer","qtyM","openedDate","location","note","firstInboundAt","arrivalDate","expiryWarning","expired");
            for(var row:rows){row.keySet().retainAll(readable);row.put("qtyM",safe(row.get("qtyM")));}
            return Map.of("items",rows,"total",total,"page",page,"pageSize",size);
        }
        for(var r:rows){if(detailed)r.put("openedBottles",bottles.getOrDefault(number(r.get("id")),List.of()));for(String k:List.of("qtyM","stockQtyM","borrowedQtyM","damagedQtyM","lostQtyM"))r.put(k,safe(r.get(k)));long borrowed=(long)r.get("borrowedQtyM"),available=(long)r.get("qtyM"),damaged=(long)r.get("damagedQtyM"),lost=(long)r.get("lostQtyM");if(borrowed<0||available<0||damaged<0||lost<0||available>SAFE-borrowed||available+borrowed>SAFE-damaged)throw bad("库存或借用异常数量不一致，请核对流水");r.put("ownedQtyM",available+borrowed);r.put("trackedAssetsQtyM",available+borrowed+damaged);if(amount){if(Boolean.TRUE.equals(r.get("amountPending")))r.remove("amountCents");else r.put("amountCents",safe(r.get("amountCents")));}else{r.remove("amountCents");r.remove("amountPending");}
            if(r.get("regionId")!=null){var identity=new LinkedHashMap<String,Object>();for(String key:List.of("catalogId","regionId","warehouse","batch","expiryDate"))identity.put(key,r.get(key));identity.put("catalogCode",r.get("code"));r.put("qrPayload","LABOS-STOCK:1:"+com.alibaba.fastjson2.JSON.toJSONString(identity));}}

        return Map.of("items",rows,"total",total,"page",page,"pageSize",size);
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> movements(Map<String,String> f){
        int page=page(f.get("page"),1,1000000),size=page(f.get("pageSize"),20,200);var args=new ArrayList<Object>();var where=new ArrayList<String>();
        if(!f.getOrDefault("stockId","").isEmpty()){where.add("s.id=?");args.add(id(f.get("stockId")));}
        for(var x:Map.of("catalogId","s.material_id","regionId","s.region_id").entrySet())if(f.containsKey(x.getKey())&&!f.get(x.getKey()).isEmpty()){where.add(x.getValue()+"=?");args.add(id(f.get(x.getKey())));}
        for(var x:Map.of("warehouse","s.warehouse","batch","s.batch").entrySet())if(f.containsKey(x.getKey())){if(f.get(x.getKey()).length()>300)throw bad("筛选值过长");where.add(x.getValue()+"=?");args.add(f.get(x.getKey()));}
        if(f.containsKey("expiryDate")){String d=f.get("expiryDate");if(!d.isEmpty())try{LocalDate.parse(d);}catch(RuntimeException e){throw bad("有效期无效");}where.add("coalesce(s.expiry_date::text,'')=?");args.add(d);}
        String type=f.getOrDefault("type","");if(!type.isEmpty()){if(!Set.of("adjustment","receipt","issue","reversal","withdrawal","opening").contains(type))throw bad("流水类型无效");where.add("split_part(m.source,':',1)=?");args.add(type);}
        String q=f.getOrDefault("q","").strip();if(q.length()>200)throw bad("关键词过长");if(!q.isEmpty()){where.add("strpos(lower(concat_ws(' ',c.code,c.name,c.specification)),lower(?))>0");args.add(q);}
        if(f.containsKey("receiptId")&&!f.get("receiptId").isEmpty()){where.add("m.source=?");args.add("receipt:"+id(f.get("receiptId")));}
        if(f.containsKey("issueId")&&!f.get("issueId").isEmpty()){where.add("m.source=?");args.add("issue:"+id(f.get("issueId")));}
        String from=" FROM lab_movement m JOIN lab_stock s ON s.id=m.stock_id JOIN lab_material c ON c.id=s.material_id LEFT JOIN lab_material_region g ON g.id=s.region_id JOIN sys_user u ON u.user_id=m.actor_id LEFT JOIN lab_stock_adjustment a ON a.movement_id=m.id LEFT JOIN lab_receipt re ON m.source=concat('receipt:',re.id) LEFT JOIN lab_opening_item oi ON oi.movement_id=m.id LEFT JOIN lab_opening op ON op.id=oi.opening_id"+(where.isEmpty()?"":" WHERE "+String.join(" AND ",where));
        long total=db.queryForObject("SELECT count(*)"+from,Long.class,args.toArray());args.add(size);args.add((page-1L)*size);
        var rows=db.queryForList("""
            SELECT m.id,split_part(m.source,':',1) AS type,m.source,m.qty_m AS "qtyM",coalesce(a.return_opened_on,a.bottle_opened_on)::text AS "returnOpenedOn",m.amount_cents+coalesce((SELECT sum(corr.delta_cents) FROM lab_cost_correction corr WHERE corr.movement_id=m.id),0) AS "amountCents",$PENDING AS "amountPending",m.created_at::text AS "createdAt",coalesce(a.event_date,re.event_date,op.event_date,m.created_at::date)::text AS date,
            coalesce(a.reason,'') AS reason,coalesce(a.note,s.note,'') AS note,m.location_snapshot AS "locationAtMovement",a.kind AS "adjustKind",a.issue_id AS "issueId",u.nick_name AS "actorName",
            c.id AS "catalogId",c.code,c.name,c.specification AS spec,c.unit,s.region_id AS "regionId",coalesce(g.name,'') AS "regionName",s.warehouse,s.batch,coalesce(s.expiry_date::text,'') AS "expiryDate",s.manufacturer,s.location
            """.replace("$PENDING",movementAmountPending())+from+" ORDER BY m.id DESC LIMIT ? OFFSET ?",args.toArray());
        for(var r:rows){r.put("qtyM",safe(r.get("qtyM")));if(perms.hasPermi("materials:amount:read")){if(Boolean.TRUE.equals(r.get("amountPending")))r.remove("amountCents");else r.put("amountCents",safe(r.get("amountCents")));}else{r.remove("amountCents");r.remove("amountPending");}}
        return Map.of("items",rows,"total",total,"page",page,"pageSize",size);
    }
    private static String movementAmountPending(){
        return """
            CASE WHEN a.return_cost_mode='cumulative' THEN coalesce(($RETURN_PENDING WHERE x.stock_id=m.stock_id AND x.issue_id=a.issue_id),true)
            ELSE EXISTS(SELECT 1 FROM lab_receipt_price pending WHERE pending.stock_id=m.stock_id AND pending.state='pending') END
            """.replace("$RETURN_PENDING",MaterialPendingImpact.returnLine());
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> units(Map<String,String> f){
        int page=page(f.get("page"),1,1000000),size=page(f.get("pageSize"),20,200);var args=new ArrayList<Object>();var where=new ArrayList<String>();
        for(var x:Map.of("catalogId","s.material_id","regionId","s.region_id").entrySet())if(f.containsKey(x.getKey())&&!f.get(x.getKey()).isEmpty()){where.add(x.getValue()+"=?");args.add(id(f.get(x.getKey())));}
        for(var x:Map.of("warehouse","s.warehouse","batch","s.batch").entrySet())if(f.containsKey(x.getKey())){if(f.get(x.getKey()).length()>300)throw bad("筛选值过长");where.add(x.getValue()+"=?");args.add(f.get(x.getKey()));}
        if(f.containsKey("expiryDate")){String d=f.get("expiryDate");if(!d.isEmpty())try{LocalDate.parse(d);}catch(RuntimeException e){throw bad("有效期无效");}where.add("coalesce(s.expiry_date::text,'')=?");args.add(d);}
        if(f.containsKey("unitId")&&!f.get("unitId").isEmpty()){where.add("u.id=?");args.add(id(f.get("unitId")));}
        String unitStatus="CASE WHEN u.state='reversed' THEN 'void' WHEN u.state<>'issued' THEN u.state ELSE coalesce((SELECT CASE WHEN e.kind='damage' THEN 'damaged' WHEN e.kind IN ('loss','writeoff') THEN 'lost' ELSE 'issued' END FROM lab_borrow_event_unit x JOIN lab_borrow_event e ON e.id=x.event_id JOIN lab_issue_item i ON i.issue_id=e.issue_id AND i.movement_id=u.exit_movement_id WHERE x.unit_id=u.id ORDER BY e.sequence DESC LIMIT 1),'issued') END ";
        String status=f.getOrDefault("status","");if(!status.isEmpty()){if(!Set.of("in_stock","issued","void","damaged","lost").contains(status))throw bad("单件状态无效");where.add("("+unitStatus+")=?");args.add(status);}
        String q=f.getOrDefault("q","").strip();if(q.length()>200)throw bad("关键词过长");if(!q.isEmpty()){where.add("strpos(lower(concat_ws(' ',u.code,c.code,c.name,c.specification)),lower(?))>0");args.add(q);}
        if(f.containsKey("receiptId")&&!f.get("receiptId").isEmpty()){where.add("src.source=?");args.add("receipt:"+id(f.get("receiptId")));}
        if(f.containsKey("openingId")&&!f.get("openingId").isEmpty()){
            where.add("EXISTS(SELECT 1 FROM lab_opening_item i WHERE i.opening_id=? AND i.movement_id=u.source_movement_id)");
            args.add(id(f.get("openingId")));
        }
        if(f.containsKey("issueId")&&!f.get("issueId").isEmpty()){where.add("EXISTS(SELECT 1 FROM lab_stock_unit_event ev JOIN lab_issue_item ii ON ii.movement_id=ev.movement_id WHERE ev.unit_id=u.id AND ii.issue_id=?)");args.add(id(f.get("issueId")));}
        String from=" FROM lab_stock_unit u JOIN lab_stock s ON s.id=u.stock_id JOIN lab_material c ON c.id=s.material_id LEFT JOIN lab_material_region g ON g.id=s.region_id LEFT JOIN lab_movement src ON src.id=u.source_movement_id"+(where.isEmpty()?"":" WHERE "+String.join(" AND ",where));
        long total=db.queryForObject("SELECT count(*)"+from,Long.class,args.toArray());args.add(size);args.add((page-1L)*size);
        var rows=db.queryForList("""
            SELECT u.id,u.code,s.id AS "stockId",u.public_borrow_enabled AS "publicBorrowEnabled",u.public_scan_enabled AS "publicScanEnabled","""+unitStatus+"""
            AS status,u.version,u.source_movement_id AS "sourceMovementId",u.exit_movement_id AS "exitMovementId",u.opened_date::text AS "openedDate",u.opened_expiry AS "openedExpiry",
            (SELECT re.event_date::text FROM lab_receipt re WHERE src.source=concat('receipt:',re.id) AND re.stock_id=s.id AND re.type='acceptance') AS "arrivalDate",
            c.id AS "catalogId",c.code AS "catalogCode",c.name,c.specification AS spec,c.unit,c.tracking_mode AS "trackingMode",s.region_id AS "regionId",coalesce(g.name,'') AS "regionName",s.warehouse,s.batch,coalesce(s.expiry_date::text,'') AS "expiryDate",s.manufacturer,s.location,s.note
            """+from+" ORDER BY u.id DESC LIMIT ? OFFSET ?",args.toArray());
        return Map.of("items",rows,"total",total,"page",page,"pageSize",size);
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> unitTrace(long id){
        var units=db.queryForList("SELECT id,code,state,version FROM lab_stock_unit WHERE id=?",id);if(units.isEmpty())throw new com.ruoyi.common.exception.ServiceException("单件不存在",404);
        var rows=db.queryForList("""
            SELECT ev.id,ev.state,ev.movement_id AS "movementId",m.source,m.qty_m AS "qtyM",m.amount_cents+coalesce((SELECT sum(corr.delta_cents) FROM lab_cost_correction corr WHERE corr.movement_id=m.id),0) AS "amountCents",$PENDING AS "amountPending",m.location_snapshot AS "locationAtMovement",m.created_at::text AS "createdAt",u.nick_name AS "actorName"
            FROM lab_stock_unit_event ev JOIN lab_movement m ON m.id=ev.movement_id JOIN sys_user u ON u.user_id=m.actor_id
            LEFT JOIN lab_stock_adjustment a ON a.movement_id=m.id WHERE ev.unit_id=? ORDER BY m.id,ev.id
            """.replace("$PENDING",movementAmountPending()),id);
        for(var r:rows){if(!perms.hasPermi("materials:amount:read")){r.remove("amountCents");r.remove("amountPending");}else if(Boolean.TRUE.equals(r.get("amountPending")))r.remove("amountCents");else r.put("amountCents",safe(r.get("amountCents")));}
        @SuppressWarnings("unchecked") var projected=(List<Map<String,Object>>)this.units(Map.of("unitId",Long.toString(id))).get("items");if(projected.size()!=1)throw bad("单件状态无法确认");units.getFirst().put("status",projected.getFirst().get("status"));
        var incidentRows=db.queryForList("SELECT e.id,e.issue_id AS \"issueId\",e.sequence,e.kind,e.reason,e.created_at::text AS \"createdAt\",u.nick_name AS \"actorName\" FROM lab_borrow_event_unit x JOIN lab_borrow_event e ON e.id=x.event_id JOIN sys_user u ON u.user_id=e.actor_id WHERE x.unit_id=? ORDER BY e.issue_id,e.sequence",id);
        return Map.of("unit",units.getFirst(),"items",rows,"total",rows.size(),"incidents",incidentRows);
    }
}
