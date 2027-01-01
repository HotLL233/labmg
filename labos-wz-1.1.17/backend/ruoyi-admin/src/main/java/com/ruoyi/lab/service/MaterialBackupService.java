package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import com.ruoyi.common.exception.ServiceException;
import java.math.*;
import java.security.*;
import java.time.Instant;
import java.util.*;
import org.springframework.dao.DataIntegrityViolationException;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.*;
import tools.jackson.databind.JsonNode;
import tools.jackson.databind.node.*;

/** Native PostgreSQL material backup. Historical Node schema-8 has a different model and is never silently treated as this format. */
@Service
public class MaterialBackupService {
    private static final String CURRENT_FORMAT="ruoyi-pg-v24";
    private static final Set<String> DEPARTMENT_FORMATS=Set.of("ruoyi-pg-v10","ruoyi-pg-v11","ruoyi-pg-v12","ruoyi-pg-v13","ruoyi-pg-v14","ruoyi-pg-v15","ruoyi-pg-v16","ruoyi-pg-v17","ruoyi-pg-v18","ruoyi-pg-v19","ruoyi-pg-v20","ruoyi-pg-v21","ruoyi-pg-v22","ruoyi-pg-v23",CURRENT_FORMAT);
    private static final List<String> TABLES=List.of("lab_material_category","lab_material_region","lab_material_supplier","lab_storage_place","lab_storage_environment","lab_material","lab_material_family","lab_material_family_member","lab_material_threshold","lab_number_rule","lab_request","lab_request_line","lab_request_revision","lab_stock_location","lab_stock","lab_arrival","lab_receipt","lab_movement","lab_opening","lab_opening_item","lab_receipt_price","lab_cost_repricing","lab_cost_correction","lab_issue","lab_issue_item","lab_movement_use","lab_stock_adjustment","lab_stock_location_event","lab_stock_unit","lab_stock_unit_event","lab_opening_import","lab_arrival_document","lab_material_attachment","lab_material_barcode","lab_idempotency","lab_number_allocation","lab_opening_state","lab_legacy_material_archive","lab_legacy_material_user","lab_material_restore_run","lab_material_restore_user","lab_material_snapshot_origin","lab_legacy_request_carry","lab_legacy_issue_carry","lab_guest_borrow","lab_inventory_count","lab_inventory_count_line","lab_borrow_tracking","lab_borrow_event","lab_borrow_event_unit","lab_cost_return_override");
    private static final Set<String> USER_COLUMNS=Set.of("created_by","updated_by","submitted_by","cancelled_by","actor_id","author_id","operator_id","recipient_id","reviewer_id","processed_by","posted_by","closed_by","target_user_id","review_requested_by","review_returned_by","review_approved_by");
    private static final Set<String> POST_COLUMNS=Set.of("operator_post","recipient_post","reviewer_post");
    private static final int MAX_ROWS=100000,MAX_BYTES=25*1024*1024;
    private final MaterialPosting p;private final JdbcTemplate db;private final MaterialDictionaryService dictionary;
    public MaterialBackupService(MaterialPosting p,MaterialDictionaryService dictionary){this.p=p;this.db=p.db;this.dictionary=dictionary;}
    private void access(boolean restore){p.allow("materials:read");p.allow("materials:amount:read");p.allow(restore?"backup:restore":"backup:read");}
    private List<String> columns(String table){if(!TABLES.contains(table))throw bad("未知备份表");return db.queryForList("SELECT column_name FROM information_schema.columns WHERE table_schema=current_schema() AND table_name=? AND is_generated='NEVER' ORDER BY ordinal_position",String.class,table);}
    private static String quote(String s){return '"'+s.replace("\"","\"\"")+'"';}
    private static String names(List<String> columns){return String.join(",",columns.stream().map(MaterialBackupService::quote).toList());}
    private static long safe(JsonNode value,String key){if(value==null||!value.isIntegralNumber()||!value.canConvertToLong()||value.longValue()<0||value.longValue()>9007199254740991L)throw bad("备份整数无效："+key);return value.longValue();}
    private static String text(JsonNode value,String key){if(value==null||!value.isString()||value.stringValue().isBlank()||value.stringValue().length()>200)throw bad("备份文本无效："+key);return value.stringValue();}
    private static void fail(boolean condition,String message){if(condition)throw conflict(message);}
    private static String sha(byte[] bytes){try{return HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(bytes));}catch(NoSuchAlgorithmException e){throw new IllegalStateException(e);}}
    private void ledger(){
        fail(!db.queryForList("SELECT s.id FROM lab_stock s LEFT JOIN (SELECT stock_id,sum(qty_m) AS q,sum(amount_cents) AS a FROM lab_movement GROUP BY stock_id) m ON m.stock_id=s.id LEFT JOIN (SELECT stock_id,sum(delta_cents) AS a FROM lab_cost_correction GROUP BY stock_id) c ON c.stock_id=s.id WHERE s.qty_m<>coalesce(m.q,0) OR s.amount_cents<>coalesce(m.a,0)+coalesce(c.a,0) LIMIT 1").isEmpty(),"库存数量或金额与流水不一致，拒绝备份/恢复");
        fail(!db.queryForList("SELECT l.id FROM lab_request_line l LEFT JOIN (SELECT line_id,sum(qty_m) AS q FROM lab_receipt GROUP BY line_id) e ON e.line_id=l.id WHERE l.received_m<>coalesce(e.q,0) LIMIT 1").isEmpty(),"申报已验数量与验收事件不一致");
        fail(!db.queryForList("SELECT s.id FROM lab_stock s JOIN lab_material m ON m.id=s.material_id WHERE m.tracking_mode='unit' AND (mod(s.qty_m,1000)<>0 OR s.qty_m/1000<>(SELECT count(*) FROM lab_stock_unit u WHERE u.stock_id=s.id AND u.state='in_stock')) LIMIT 1").isEmpty(),"逐件数量与在库单件数不一致");
        fail(!db.queryForList("SELECT s.id FROM lab_stock s LEFT JOIN lab_stock_location l ON l.material_id=s.material_id AND l.region_id IS NOT DISTINCT FROM s.region_id AND l.warehouse=s.warehouse AND l.batch=s.batch AND l.expiry_date IS NOT DISTINCT FROM s.expiry_date WHERE l.id IS NULL OR (NOT l.conflicted AND (s.location<>l.location OR s.location_version<>l.version OR s.storage_place_id IS DISTINCT FROM l.place_id)) LIMIT 1").isEmpty(),"批次位置与版本不一致");
        fail(!db.queryForList("SELECT a.id FROM lab_arrival a WHERE a.document_version<>(SELECT count(*) FROM lab_arrival_document d WHERE d.arrival_id=a.id) OR a.document_version<>coalesce((SELECT max(d.version) FROM lab_arrival_document d WHERE d.arrival_id=a.id),0) LIMIT 1").isEmpty(),"到货资料版本不连续");
        fail(!db.queryForList("SELECT m.source_id FROM lab_legacy_material_user m JOIN sys_user u ON u.user_id=m.target_user_id WHERE lower(m.username)<>lower(u.user_name) LIMIT 1").isEmpty(),"历史物资归档用户映射不一致");
        fail(!db.queryForList("SELECT m.source_user_id FROM lab_material_restore_user m JOIN sys_user u ON u.user_id=m.target_user_id WHERE lower(m.username)<>lower(u.user_name) LIMIT 1").isEmpty(),"历史快照来源用户映射不一致");
        fail(!db.queryForList("SELECT i.id FROM lab_issue i WHERE i.status='issued' AND EXISTS(SELECT 1 FROM lab_issue_item x WHERE x.issue_id=i.id) AND i.qty_m<>(SELECT sum(x.qty_m) FROM lab_issue_item x WHERE x.issue_id=i.id) LIMIT 1").isEmpty(),"领用明细与申请量不一致");
        fail(!db.queryForList("SELECT g.id FROM lab_guest_borrow g JOIN lab_issue i ON i.id=g.issue_id WHERE g.status IN ('issued','returned') AND (i.stock_id<>g.stock_id OR i.qty_m<>g.quantity_m OR i.status<>'issued' OR coalesce(i.snapshot::jsonb->>'usage','')<>'borrow' OR (g.status='returned')<>(i.qty_m=coalesce((SELECT sum(a.qty_m) FROM lab_stock_adjustment a WHERE a.issue_id=i.id AND a.kind='return'),0))) LIMIT 1").isEmpty(),"游客借用与出入库流水不一致");
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public ObjectNode backup(){access(false);ledger();var out=RecordService.JSON.createObjectNode();out.put("type","labos-materials-backup");out.put("schemaVersion",8);out.put("platformFormat",CURRENT_FORMAT);out.put("generatedAt",Instant.now().toString());var data=out.putObject("data");var userIds=new TreeSet<Long>();var postIds=new TreeSet<Long>();var deptIds=new TreeSet<Long>();int total=0;
        for(String table:TABLES){var arr=data.putArray(table);var cols=columns(table);for(String raw:db.queryForList("SELECT row_to_json(t)::text FROM (SELECT "+names(cols)+" FROM "+quote(table)+") t",String.class)){
                ObjectNode row=(ObjectNode)RecordService.object(raw);for(String key:USER_COLUMNS)if(row.hasNonNull(key))userIds.add(safe(row.get(key),key));for(String key:POST_COLUMNS)if(row.hasNonNull(key))postIds.add(safe(row.get(key),key));if(table.equals("lab_request")&&row.hasNonNull("collaborative_department_id"))deptIds.add(safe(row.get("collaborative_department_id"),"共同申报部门"));arr.add(row);if(++total>MAX_ROWS)throw new ServiceException("在线物资备份行数超限",413);}}
        var users=out.putArray("users");for(long id:userIds){var row=p.one("SELECT user_name FROM sys_user WHERE user_id=?",id);var u=users.addObject();u.put("id",id);u.put("username",(String)row.get("user_name"));}
        var posts=out.putArray("posts");for(long id:postIds){var row=p.one("SELECT post_code FROM sys_post WHERE post_id=?",id);var u=posts.addObject();u.put("id",id);u.put("code",(String)row.get("post_code"));}
        var paths=departmentPaths();var departments=out.putArray("departments");for(long id:deptIds){var path=paths.get(id);if(path==null)throw conflict("共同申报部门无法定位，请先核对部门层级");var d=departments.addObject();d.put("id",id);var names=d.putArray("path");for(String name:path)names.add(name);}
        out.putArray("files");if(RecordService.JSON.writeValueAsBytes(out).length>MAX_BYTES)throw new ServiceException("在线物资备份超过25 MiB，请使用离线一致性备份",413);validate(out,false);return out;}
    private record Checked(Map<String,List<String>> columns,Map<Long,Long> users,Map<Long,Long> posts,Map<Long,Long> departments,int rows,int files){}
    /** Map using the complete department path, never raw IDs or an ambiguous name. */
    private Map<Long,List<String>> departmentPaths(){
        var nodes=new HashMap<Long,Map<String,Object>>();for(var row:db.queryForList("SELECT dept_id,parent_id,dept_name FROM sys_dept"))nodes.put(number(row.get("dept_id")),row);
        var paths=new HashMap<Long,List<String>>();for(var entry:nodes.entrySet()){
            var seen=new HashSet<Long>();var path=new ArrayList<String>();long id=entry.getKey();boolean valid=true;
            while(id!=0){var node=nodes.get(id);if(node==null||!seen.add(id)||seen.size()>100){valid=false;break;}String name=Objects.toString(node.get("dept_name"),"");if(name.isBlank()||name.length()>30){valid=false;break;}path.add(name);id=node.get("parent_id")==null?0:number(node.get("parent_id"));}
            if(valid){Collections.reverse(path);paths.put(entry.getKey(),List.copyOf(path));}
        }return paths;
    }
    private ObjectNode normalize(ObjectNode original){var b=original.deepCopy();var data=b.get("data");if(!(data instanceof ObjectNode d))throw bad("物资备份清单无效");String format=b.path("platformFormat").asString("");
        if("ruoyi-pg-v1".equals(format)){if(d.size()!=TABLES.size()-19||d.has("lab_legacy_material_archive")||d.has("lab_legacy_material_user"))throw bad("v1物资备份清单无效");d.putArray("lab_legacy_material_archive");d.putArray("lab_legacy_material_user");format="ruoyi-pg-v2";}
        if("ruoyi-pg-v2".equals(format)){if(d.size()!=TABLES.size()-17||d.has("lab_material_restore_run")||d.has("lab_material_restore_user")||d.has("lab_material_snapshot_origin"))throw bad("v2物资备份清单无效");d.putArray("lab_material_restore_run");d.putArray("lab_material_restore_user");d.putArray("lab_material_snapshot_origin");format="ruoyi-pg-v3";}
        if("ruoyi-pg-v3".equals(format)){if(d.size()!=TABLES.size()-14||d.has("lab_legacy_request_carry"))throw bad("v3物资备份清单无效");d.putArray("lab_legacy_request_carry");format="ruoyi-pg-v4";}
        if("ruoyi-pg-v4".equals(format)){if(d.size()!=TABLES.size()-13||d.has("lab_legacy_issue_carry"))throw bad("v4物资备份清单无效");d.putArray("lab_legacy_issue_carry");format="ruoyi-pg-v5";}
        if("ruoyi-pg-v5".equals(format)){
            var requests=d.get("lab_request");if(requests==null||!requests.isArray())throw bad("v5物资备份申报清单无效");
            for(var entry:requests){if(!(entry instanceof ObjectNode row))throw bad("v5申报记录无效");
                for(String field:List.of("review_requested_by","review_requested_at","review_returned_by","review_returned_at","review_return_reason"))if(row.has(field))throw bad("v5申报包含不支持的审核字段");
                row.putNull("review_requested_by");row.putNull("review_requested_at");row.putNull("review_returned_by");row.putNull("review_returned_at");row.put("review_return_reason","");
            }
            format="ruoyi-pg-v6";
        }
        if("ruoyi-pg-v6".equals(format)){
            var requests=d.get("lab_request");if(requests==null||!requests.isArray())throw bad("v6物资备份申报清单无效");
            for(var entry:requests){if(!(entry instanceof ObjectNode row)||row.has("collaborative_deadline"))throw bad("v6申报包含不支持的共同填报字段");row.putNull("collaborative_deadline");}
            format="ruoyi-pg-v7";
        }
        if("ruoyi-pg-v7".equals(format)){
            if(d.has("lab_guest_borrow"))throw bad("v7物资备份包含不支持的游客借用表");
            for(String table:List.of("lab_stock","lab_stock_unit")){
                var rows=d.get(table);if(rows==null||!rows.isArray())throw bad("v7物资备份缺少库存表："+table);
                for(var entry:rows){if(!(entry instanceof ObjectNode row)||row.has("public_borrow_id")||row.has("public_borrow_enabled")||row.has("public_scan_enabled"))throw bad("v7库存包含不支持的扫码字段");row.put("public_borrow_id",UUID.randomUUID().toString());row.put("public_borrow_enabled",false);row.put("public_scan_enabled",false);}
            }
            d.putArray("lab_guest_borrow");format="ruoyi-pg-v8";
        }
        if("ruoyi-pg-v8".equals(format)){
            if(d.has("lab_material_family")||d.has("lab_material_family_member"))throw bad("v8物资备份包含不支持的品种关联表");
            d.putArray("lab_material_family");d.putArray("lab_material_family_member");format="ruoyi-pg-v9";
        }
        if("ruoyi-pg-v9".equals(format)){
            if(b.has("departments"))throw bad("v9备份包含不支持的部门映射");
            var requests=d.get("lab_request");if(requests==null||!requests.isArray())throw bad("v9申报清单无效");
            for(var entry:requests){if(!(entry instanceof ObjectNode row)||row.has("collaborative_department_id"))throw bad("v9申报包含不支持的部门字段");row.putNull("collaborative_department_id");}
            b.putArray("departments");format="ruoyi-pg-v10";
        }
        if("ruoyi-pg-v10".equals(format)){
            for(String table:List.of("lab_receipt_price","lab_cost_repricing","lab_cost_correction")){
                if(d.has(table))throw bad("v10物资备份包含不支持的补价表");d.putArray(table);
            }format="ruoyi-pg-v11";
        }
        if("ruoyi-pg-v11".equals(format)){
            var adjustments=d.get("lab_stock_adjustment");if(adjustments==null||!adjustments.isArray())throw bad("v11库存调整清单无效");
            for(var entry:adjustments){if(!(entry instanceof ObjectNode row)||row.has("return_cost_mode"))throw bad("v11调整包含不支持的退库金额模式");row.put("return_cost_mode","fixed");}
            format="ruoyi-pg-v12";
        }
        if("ruoyi-pg-v12".equals(format)){
            var events=d.get("lab_cost_repricing");if(events==null||!events.isArray()||!events.isEmpty())throw bad("v12补价记录缺少可靠流水边界，不能恢复");
            format="ruoyi-pg-v13";
        }
        if("ruoyi-pg-v13".equals(format)){
            for(String table:List.of("lab_inventory_count","lab_inventory_count_line")){if(d.has(table))throw bad("v13备份包含不支持的盘点表");d.putArray(table);}
            format="ruoyi-pg-v14";
        }
        if("ruoyi-pg-v14".equals(format)){
            for(String table:List.of("lab_borrow_tracking","lab_borrow_event","lab_borrow_event_unit")){if(d.has(table))throw bad("v14备份包含不支持的借用异常表");d.putArray(table);}
            format="ruoyi-pg-v15";
        }
        if("ruoyi-pg-v15".equals(format)){if(d.has("lab_cost_return_override"))throw bad("v15备份包含不支持的固定退库纠偏表");d.putArray("lab_cost_return_override");format="ruoyi-pg-v16";}
        if("ruoyi-pg-v16".equals(format)){
            for(var n:d.path("lab_opening_item")){if(!(n instanceof ObjectNode row)||row.has("amount_pending"))throw bad("v16期初明细无效");row.put("amount_pending",false);}
            for(var n:d.path("lab_receipt_price")){if(!(n instanceof ObjectNode row)||row.has("opening_movement_id")||safe(row.get("receipt_id"),"验收编号")==0)throw bad("v16验收金额无效");row.putNull("opening_movement_id");}
            format="ruoyi-pg-v17";
        }
        if("ruoyi-pg-v17".equals(format)){
            for(var n:d.path("lab_stock_adjustment")){if(!(n instanceof ObjectNode row)||row.has("bottle_opened_on")||row.has("bottle_balance_m")||row.has("bottle_exit_movement_id"))throw bad("v17库存调整记录无效");row.putNull("bottle_opened_on");row.putNull("bottle_balance_m");row.putNull("bottle_exit_movement_id");}
            format="ruoyi-pg-v18";
        }
        if("ruoyi-pg-v18".equals(format)){
            for(var n:d.path("lab_stock_adjustment"))if(n instanceof ObjectNode row){for(String key:List.of("remainder_unit","package_capacity","measured_remainder")){if(row.has(key))throw bad("v18库存调整记录无效");row.putNull(key);}}
            format="ruoyi-pg-v19";
        }
        if("ruoyi-pg-v19".equals(format)){
            for(var n:d.path("lab_opening_item")){
                if(!(n instanceof ObjectNode row)||!row.hasNonNull("catalog_id")||!row.hasNonNull("region_id"))throw bad("v19期初明细缺少物资或区域");
                for(String key:List.of("draft_name","draft_spec","draft_unit","draft_tracking","draft_region")){
                    if(row.has(key))throw bad("v19期初明细包含不支持的草稿字段");
                    row.put(key,"");
                }
            }
            format="ruoyi-pg-v20";
        }
        if("ruoyi-pg-v20".equals(format)){
            for(var n:d.path("lab_request")){
                if(!(n instanceof ObjectNode row)||row.has("review_required")||row.has("review_approved_by")||row.has("review_approved_at"))throw bad("v20 申报审核字段无效");
                row.put("review_required",row.hasNonNull("review_requested_at")||row.hasNonNull("review_returned_at"));
                row.putNull("review_approved_by");
                row.putNull("review_approved_at");
            }
            format="ruoyi-pg-v21";
        }
        if("ruoyi-pg-v21".equals(format)){
            for(var n:d.path("lab_opening_item")){
                if(!(n instanceof ObjectNode row))throw bad("v21期初明细无效");
                for(String key:List.of("draft_category","draft_cas_number","draft_purity","draft_storage_conditions","draft_sds_url","draft_catalog_remark")){
                    if(row.has(key))throw bad("v21期初明细包含不支持的档案草稿字段");
                    row.put(key,"");
                }
            }
            format="ruoyi-pg-v22";
        }
        if(Set.of("ruoyi-pg-v22","ruoyi-pg-v23").contains(format)){
            for(var n:d.path("lab_request_line"))if(n instanceof ObjectNode row){for(String key:List.of("watch_key","reference_unit_price","reference_price_state")){if(row.has(key))throw bad("旧版备份包含不支持的申报参考价字段");row.putNull(key);}}
            for(var n:d.path("lab_stock_adjustment"))if(n instanceof ObjectNode row){if(row.has("return_opened_on"))throw bad("旧版备份包含不支持的开封日期字段");row.putNull("return_opened_on");}
            format=CURRENT_FORMAT;
        }
        b.put("platformFormat",format);return b;}
    private static List<Map<String,Object>> pricingRows(JsonNode data,String table){
        var list=new ArrayList<Map<String,Object>>();for(var row:data.path(table))list.add(com.alibaba.fastjson2.JSON.parseObject(RecordService.JSON.writeValueAsString(row)));return list;
    }
    private static long positiveField(Map<String,Object> row,String key){
        Object value=row.get(key);if(!(value instanceof Number))throw bad("补价数据缺少编号："+key);
        try{long n=new BigDecimal(value.toString()).longValueExact();if(n<1||n>9007199254740991L)throw new ArithmeticException();return n;}catch(ArithmeticException e){throw bad("补价数据编号无效："+key);}
    }
    private static Map<Long,List<Map<String,Object>>> groupedByStock(List<Map<String,Object>> rows,boolean nullable){
        var groups=new HashMap<Long,List<Map<String,Object>>>();for(var row:rows){if(nullable&&row.get("stock_id")==null)continue;long stock=positiveField(row,"stock_id");groups.computeIfAbsent(stock,k->new ArrayList<>()).add(row);}return groups;
    }
    /** Replays each price-tracked stock, validating every correction before backup/restore. */
    private void validatePricingLedger(JsonNode data,Map<Long,BigInteger[]> stockValues,Map<Long,BigInteger[]> movementValues){
        var prices=pricingRows(data,"lab_receipt_price");var priceEvents=pricingRows(data,"lab_cost_repricing");var corrections=pricingRows(data,"lab_cost_correction");var overrides=pricingRows(data,"lab_cost_return_override");
        var pendingOpeningStocks=new HashSet<Long>();
        for(var item:data.path("lab_opening_item"))if(item.path("amount_pending").asBoolean(false)&&item.hasNonNull("movement_id"))pendingOpeningStocks.add(safe(item.get("movement_id"),"期初流水"));
        if(prices.isEmpty()&&priceEvents.isEmpty()&&corrections.isEmpty()&&overrides.isEmpty()&&pendingOpeningStocks.isEmpty()&&data.path("lab_borrow_tracking").isEmpty())return;
        var stocks=new HashMap<Long,Map<String,Object>>();for(var row:pricingRows(data,"lab_stock"))stocks.put(positiveField(row,"id"),row);
        var movements=pricingRows(data,"lab_movement");var movementStocks=new HashMap<Long,Long>();
        for(var row:movements){long movement=positiveField(row,"id"),stock=positiveField(row,"stock_id");if(movementStocks.put(movement,stock)!=null)throw bad("补价涉及重复库存流水");}
        var movementGroups=groupedByStock(movements,false);var receiptGroups=groupedByStock(pricingRows(data,"lab_receipt"),true);
        var priceGroups=groupedByStock(prices,false);var eventGroups=groupedByStock(priceEvents,false);var correctionGroups=groupedByStock(corrections,false);var overrideGroups=groupedByStock(overrides,false);
        var adjustmentGroups=groupedByStock(pricingRows(data,"lab_stock_adjustment"),false);var itemGroups=groupedByStock(pricingRows(data,"lab_issue_item"),false);
        var openingGroups=new HashMap<Long,List<Map<String,Object>>>();for(var row:pricingRows(data,"lab_opening_item"))if(row.get("movement_id")!=null){Long stock=movementStocks.get(positiveField(row,"movement_id"));if(stock!=null)openingGroups.computeIfAbsent(stock,k->new ArrayList<>()).add(row);}
        var allIssues=new HashMap<Long,Map<String,Object>>();for(var row:pricingRows(data,"lab_issue"))if(allIssues.put(positiveField(row,"id"),row)!=null)throw bad("领用ID重复");
        var issueGroups=new HashMap<Long,Map<Long,Map<String,Object>>>();for(var row:allIssues.values()){long stock=positiveField(row,"stock_id");issueGroups.computeIfAbsent(stock,k->new LinkedHashMap<>()).put(positiveField(row,"id"),row);}
        for(var group:itemGroups.entrySet())for(var item:group.getValue()){long id=positiveField(item,"issue_id");var issue=allIssues.get(id);if(issue==null)throw bad("补价领用明细缺少原单");issueGroups.computeIfAbsent(group.getKey(),k->new LinkedHashMap<>()).put(id,issue);}
        var tracked=new TreeSet<Long>();for(long move:pendingOpeningStocks){Long stock=movementStocks.get(move);if(stock==null)throw bad("待补期初流水缺失");tracked.add(stock);}tracked.addAll(priceGroups.keySet());tracked.addAll(eventGroups.keySet());tracked.addAll(correctionGroups.keySet());tracked.addAll(overrideGroups.keySet());for(var row:pricingRows(data,"lab_borrow_tracking"))tracked.add(positiveField(row,"stock_id"));
        var eventIds=new HashSet<Long>();for(var event:priceEvents){long id=positiveField(event,"id");if(!eventIds.add(id))throw bad("补价事件ID重复");Object reason=event.get("reason");if(!(reason instanceof String text)||text.isBlank()||text.length()>1000||text.codePoints().anyMatch(Character::isISOControl))throw bad("补价原因无效");}
        var correctionIds=new HashSet<Long>();for(var row:corrections){long id=positiveField(row,"id"),stock=positiveField(row,"stock_id"),move=positiveField(row,"movement_id");if(!correctionIds.add(id)||!Objects.equals(movementStocks.get(move),stock))throw bad("补价更正库存或流水无效");
            Object value=row.get("delta_cents");if(!(value instanceof Number))throw bad("补价差额无效");long delta;try{delta=new BigDecimal(value.toString()).longValueExact();if(delta==0||delta< -9007199254740991L||delta>9007199254740991L)throw new ArithmeticException();}catch(ArithmeticException e){throw bad("补价差额无效");}
            var totals=movementValues.computeIfAbsent(stock,k->new BigInteger[]{BigInteger.ZERO,BigInteger.ZERO});totals[1]=totals[1].add(BigInteger.valueOf(delta));
        }
        for(long stock:tracked){var stockRow=stocks.get(stock);if(stockRow==null||!stockValues.containsKey(stock))throw bad("补价库存不存在");
            var moves=new ArrayList<>(movementGroups.getOrDefault(stock,List.of()));moves.sort(Comparator.comparingLong(r->positiveField(r,"id")));
            var events=new ArrayList<>(eventGroups.getOrDefault(stock,List.of()));events.sort(Comparator.comparingLong(r->positiveField(r,"id")));
            var rows=new MaterialCostHistory.Rows(stockRow,moves,receiptGroups.getOrDefault(stock,List.of()),priceGroups.getOrDefault(stock,List.of()),events,
                correctionGroups.getOrDefault(stock,List.of()),adjustmentGroups.getOrDefault(stock,List.of()),openingGroups.getOrDefault(stock,List.of()),
                new ArrayList<>(issueGroups.getOrDefault(stock,Map.of()).values()),itemGroups.getOrDefault(stock,List.of()),overrideGroups.getOrDefault(stock,List.of()));
            try{MaterialCostHistory.inspectRows(stock,rows);}catch(IllegalArgumentException|IllegalStateException e){throw bad("补价备份核验失败："+e.getMessage());}
        }
    }
    /** Internal monetary verification rehearsal for a locked incident snapshot. */
    void validateIncidentFinancialCandidate(JsonNode data){
        var stocks=new HashMap<Long,BigInteger[]>();for(JsonNode stock:data.path("lab_stock")){long id=safe(stock.get("id"),"库存ID");stocks.put(id,new BigInteger[]{BigInteger.ZERO,BigInteger.ZERO,BigInteger.ZERO});}
        validatePricingLedger(data,stocks,new HashMap<>());
    }
    /** Internal joint validation rehearsal for a locked incident snapshot. */
    Map<Long,BorrowIncidentJournal.Result> validateIncidentCandidate(JsonNode data){
        var result=BorrowIncidentBackupValidator.verify(data);BorrowIncidentBackupValidator.verifyGuestPhysical(data,result);validateIncidentFinancialCandidate(data);return result;
    }
    private void validateFamilies(JsonNode data){
        var families=new HashSet<Long>();var names=new HashSet<String>();var materials=new HashSet<Long>();var members=new HashSet<Long>();
        for(var material:data.get("lab_material"))if(!materials.add(safe(material.get("id"),"物资ID")))throw bad("物资ID重复");
        for(var family:data.get("lab_material_family")){long id=safe(family.get("id"),"品种ID");String name=text(family.get("name"),"品种名称").strip();
            if(id==0||name.length()>100||name.codePoints().anyMatch(Character::isISOControl)||!families.add(id)||!names.add(name.toLowerCase(Locale.ROOT))||safe(family.get("version"),"品种版本")==0)throw bad("品种编号、名称或版本无效");}
        for(var member:data.get("lab_material_family_member")){long material=safe(member.get("material_id"),"物资ID"),family=safe(member.get("family_id"),"品种ID");
            if(!materials.contains(material)||!families.contains(family)||!members.add(material))throw bad("品种关联的物资不存在或重复");}
    }
    private void validateGuestData(JsonNode data,Map<Long,BigInteger[]> stockValues){
        for(String table:List.of("lab_stock","lab_stock_unit")){
            var ids=new HashSet<String>();for(var row:data.get(table)){
                String id=text(row.get("public_borrow_id"),"扫码标签编号");try{if(!UUID.fromString(id).toString().equalsIgnoreCase(id))throw new IllegalArgumentException();}catch(IllegalArgumentException e){throw bad("扫码标签编号无效");}
                if(!ids.add(id.toLowerCase(Locale.ROOT))||!row.path("public_borrow_enabled").isBoolean()||!row.path("public_scan_enabled").isBoolean()||(row.path("public_borrow_enabled").asBoolean()&&!row.path("public_scan_enabled").asBoolean()))throw bad("扫码标签重复或状态无效");
            }
        }
        var units=new HashMap<Long,Long>();for(var unit:data.get("lab_stock_unit"))if(units.put(safe(unit.get("id"),"单件ID"),safe(unit.get("stock_id"),"单件库存"))!=null)throw bad("单件ID重复");
        var issues=new HashMap<Long,JsonNode>();for(var issue:data.get("lab_issue"))issues.put(safe(issue.get("id"),"领用ID"),issue);
        var returned=new HashMap<Long,BigInteger>();for(var adjustment:data.get("lab_stock_adjustment"))if(adjustment.hasNonNull("issue_id")&&"return".equals(adjustment.path("kind").asString("")))returned.merge(safe(adjustment.get("issue_id"),"归还原单"),BigInteger.valueOf(safe(adjustment.get("qty_m"),"归还数量")),BigInteger::add);
        var claims=new HashSet<String>();var linked=new HashSet<Long>();
        for(var guest:data.get("lab_guest_borrow")){
            String claim=guest.path("claim_hash").asString(""),payload=guest.path("payload_hash").asString(""),status=guest.path("status").asString("");
            if(!claim.matches("[a-f0-9]{64}")||!payload.matches("[a-f0-9]{64}")||!claims.add(claim)||!Set.of("pending","issued","returned","rejected").contains(status))throw bad("游客借用凭证或状态无效");
            String name=text(guest.get("borrower_name"),"借用人"),contact=text(guest.get("contact"),"联系方式"),purpose=guest.path("purpose").asString("");
            if(!guest.path("purpose").isString()||purpose.isBlank()||name.length()>30||contact.length()>100||purpose.length()>300||List.of(name,contact,purpose).stream().anyMatch(x->x.codePoints().anyMatch(Character::isISOControl)))throw bad("游客借用字段无效");
            if(guest.hasNonNull("expected_return_date"))try{java.time.LocalDate.parse(text(guest.get("expected_return_date"),"预计归还日期"));}catch(java.time.format.DateTimeParseException e){throw bad("预计归还日期无效");}
            long stock=safe(guest.get("stock_id"),"游客借用库存"),qty=safe(guest.get("quantity_m"),"游客借用数量");if(!stockValues.containsKey(stock)||qty==0)throw bad("游客借用库存或数量无效");
            if(guest.hasNonNull("unit_id")){long unit=safe(guest.get("unit_id"),"游客借用单件");if(!Objects.equals(units.get(unit),stock)||qty!=1000)throw bad("游客借用单件与库存不一致");}
            boolean hasIssue=guest.hasNonNull("issue_id"),hasProcessor=guest.hasNonNull("processed_by"),hasProcessedAt=guest.hasNonNull("processed_at"),hasReturn=guest.hasNonNull("return_requested_at"),hasReturnQty=guest.hasNonNull("return_requested_m");
            String reason=guest.path("rejection_reason").asString("");if(!guest.path("rejection_reason").isString()||reason.length()>300)throw bad("游客驳回原因无效");if(hasReturn!=hasReturnQty||(hasReturn&&!status.equals("issued")))throw bad("游客归还申请状态无效");
            if(status.equals("pending")){if(hasIssue||hasProcessor||hasProcessedAt||!reason.isEmpty())throw bad("游客待办状态无效");continue;}
            if(status.equals("rejected")){if(hasIssue||!hasProcessor||!hasProcessedAt||reason.isBlank())throw bad("游客驳回状态无效");continue;}
            if(!hasIssue||!hasProcessor||!hasProcessedAt||!reason.isEmpty())throw bad("游客发放状态无效");long issueId=safe(guest.get("issue_id"),"游客借用单");var issue=issues.get(issueId);
            if(issue==null||!linked.add(issueId)||safe(issue.get("stock_id"),"领用库存")!=stock||safe(issue.get("qty_m"),"领用数量")!=qty||!"issued".equals(issue.path("status").asString(""))||issue.hasNonNull("recipient_id")||!name.equals(issue.path("recipient_name").asString("")))throw bad("游客借用与领用单不一致");
            var snapshot=RecordService.object(issue.path("snapshot").asString(""));if(!"borrow".equals(snapshot.path("usage").asString("")))throw bad("游客领用不是借用类型");
            BigInteger left=BigInteger.valueOf(qty).subtract(returned.getOrDefault(issueId,BigInteger.ZERO));if(left.signum()<0||status.equals("returned")!=(left.signum()==0))throw bad("游客借用归还数量不一致");
            if(hasReturn){long request=safe(guest.get("return_requested_m"),"申请归还数量");if(request==0||BigInteger.valueOf(request).compareTo(left)>0)throw bad("申请归还数量超出尚未归还数量");}
        }
    }
    /** Count sheets are historical evidence, not a second stock ledger. */
    private void validateInventoryCounts(JsonNode data){
        if(data.path("lab_inventory_count").isEmpty()&&data.path("lab_inventory_count_line").isEmpty())return;
        var sheets=new HashMap<Long,JsonNode>();var stocks=new HashMap<Long,JsonNode>();var materials=new HashMap<Long,JsonNode>();var adjustments=new HashMap<Long,JsonNode>();var units=new HashMap<String,JsonNode>();
        for(var n:data.path("lab_inventory_count")){long id=safe(n.get("id"),"盘点单ID");if(sheets.put(id,n)!=null)throw bad("盘点单编号重复");String status=n.path("status").asString("");if(!Set.of("draft","completed","cancelled").contains(status)||n.path("title").asString("").isBlank()||safe(n.get("version"),"盘点版本")==0)throw bad("盘点单状态无效");boolean closed=!status.equals("draft");if(closed!=n.hasNonNull("closed_by")||closed!=n.hasNonNull("closed_at"))throw bad("盘点单关闭状态无效");}
        for(var n:data.path("lab_stock"))stocks.put(safe(n.get("id"),"库存ID"),n);
        for(var n:data.path("lab_material"))materials.put(safe(n.get("id"),"物资ID"),n);
        for(var n:data.path("lab_stock_adjustment"))adjustments.put(safe(n.get("id"),"调整ID"),n);
        for(var n:data.path("lab_stock_unit"))units.put(n.path("code").asString(""),n);
        var movementPrefixes=new HashMap<Long,TreeMap<Long,BigInteger>>();for(var n:data.path("lab_movement")){long stock=safe(n.get("stock_id"),"流水库存"),id=safe(n.get("id"),"流水ID");JsonNode q=n.get("qty_m");if(q==null||!q.isIntegralNumber())throw bad("盘点流水数量无效");var map=movementPrefixes.computeIfAbsent(stock,k->new TreeMap<>());if(map.put(id,new BigInteger(q.asString()))!=null)throw bad("盘点流水编号重复");}
        for(var map:movementPrefixes.values()){BigInteger total=BigInteger.ZERO;for(var entry:map.entrySet()){total=total.add(entry.getValue());entry.setValue(total);}}
        var unitEvents=new HashSet<String>();for(var n:data.path("lab_stock_unit_event"))if("reversed".equals(n.path("state").asString("")))unitEvents.add(safe(n.get("unit_id"),"单件ID")+":"+safe(n.get("movement_id"),"流水ID"));
        var pairs=new HashSet<String>();var lineIds=new HashSet<Long>();var counts=new HashMap<Long,Integer>();var used=new HashSet<Long>();
        for(var line:data.path("lab_inventory_count_line")){
            if(!lineIds.add(safe(line.get("id"),"盘点明细ID")))throw bad("盘点明细编号重复");
            long sheetId=safe(line.get("count_id"),"盘点单ID"),stockId=safe(line.get("stock_id"),"库存ID"),version=safe(line.get("stock_version"),"库存版本"),book=safe(line.get("book_qty_m"),"盘点账面数量");
            JsonNode sheet=sheets.get(sheetId),stock=stocks.get(stockId);if(sheet==null||stock==null||version==0||version>safe(stock.get("version"),"库存版本")||!pairs.add(sheetId+":"+stockId))throw bad("盘点明细库存或版本无效");
            if(!line.hasNonNull("snapshot_movement_id")){if(book!=0)throw bad("盘点快照缺少流水边界");}
            else{long cutoff=safe(line.get("snapshot_movement_id"),"盘点流水边界");var prefix=movementPrefixes.get(stockId);if(prefix==null||!BigInteger.valueOf(book).equals(prefix.get(cutoff)))throw bad("盘点快照数量与流水边界不一致");}
            counts.merge(sheetId,1,Integer::sum);var material=materials.get(safe(stock.get("material_id"),"物资ID"));if(material==null)throw bad("盘点物资不存在");boolean unit="unit".equals(material.path("tracking_mode").asString(""));
            String status=sheet.path("status").asString(),reason=line.path("reason").asString("");if(!line.path("reason").isString()||reason.length()>1000)throw bad("盘点原因无效");
            JsonNode codes=line.get("unit_codes");if(codes==null||!codes.isArray()||codes.size()>1000)throw bad("盘点单件码无效");var unique=new HashSet<String>();for(var code:codes)if(!code.isString()||code.asString().isBlank()||!unique.add(code.asString()))throw bad("盘点单件码重复或无效");
            if(!line.hasNonNull("counted_qty_m")){if(!status.equals("draft")&&!status.equals("cancelled")||line.hasNonNull("amount_cents")||line.hasNonNull("adjustment_id")||!unique.isEmpty()||!reason.isEmpty())throw bad("未盘点明细状态无效");continue;}
            long counted=safe(line.get("counted_qty_m"),"实盘数量"),diff=counted-book;if(unit&&(counted%1000!=0||book%1000!=0||diff>0))throw bad("逐件盘点数量无效");
            if(diff==0){if(line.hasNonNull("amount_cents")||line.hasNonNull("adjustment_id")||!unique.isEmpty())throw bad("无差异盘点不应产生调整");continue;}
            if(!line.hasNonNull("amount_cents")||reason.isBlank())throw bad("盘点差异缺少金额或原因");long amount=safe(line.get("amount_cents"),"盘点差异金额");
            if(unit?(diff>=0||unique.size()!=-diff/1000):!unique.isEmpty())throw bad("盘点单件码与数量不一致");
            for(String code:unique){JsonNode u=units.get(code);if(u==null||safe(u.get("stock_id"),"单件库存")!=stockId)throw bad("盘点单件不属于该批次");}
            if(!status.equals("completed")){if(line.hasNonNull("adjustment_id"))throw bad("未提交盘点不应有调整");continue;}
            if(!line.hasNonNull("adjustment_id"))throw bad("盘点差异缺少调整流水");long aid=safe(line.get("adjustment_id"),"调整ID");JsonNode a=adjustments.get(aid);
            if(a==null||!used.add(aid)||!"inventory".equals(a.path("kind").asString())||safe(a.get("stock_id"),"调整库存")!=stockId||safe(a.get("qty_m"),"调整数量")!=Math.abs(diff)||safe(a.get("amount_cents"),"调整金额")!=amount||!a.path("reason").asString().equals(reason)||!a.path("direction").asString().equals(diff<0?"decrease":"increase")||!a.hasNonNull("movement_id"))throw bad("盘点差异与调整流水不一致");
            String expectedNote="盘点账面="+BigDecimal.valueOf(book,3).stripTrailingZeros().toPlainString()+"，实盘="+BigDecimal.valueOf(counted,3).stripTrailingZeros().toPlainString()+"，库存版本="+version+"；盘点单 #"+sheetId+"，明细 #"+safe(line.get("id"),"盘点明细ID");
            if(!expectedNote.equals(a.path("note").asString("")))throw bad("盘点快照与调整记录不一致");
            long movement=safe(a.get("movement_id"),"盘点流水");for(String code:unique){JsonNode u=units.get(code);if(u==null||safe(u.get("stock_id"),"单件库存")!=stockId||!unitEvents.contains(safe(u.get("id"),"单件ID")+":"+movement))throw bad("盘点单件与流水不一致");}
        }
        for(long id:sheets.keySet())if(counts.getOrDefault(id,0)<1||counts.get(id)>200)throw bad("盘点单明细数量无效");
    }
    private Checked validate(ObjectNode b,boolean target){if(!"labos-materials-backup".equals(b.path("type").asString(""))||b.path("schemaVersion").asInt()!=8||!CURRENT_FORMAT.equals(b.path("platformFormat").asString("")))throw bad("备份不是受支持的本平台物资格式");
        if(RecordService.JSON.writeValueAsBytes(b).length>MAX_BYTES)throw new ServiceException("备份超过25 MiB",413);
        if(b.size()!=9||!b.has("generatedAt")||!b.has("files")||!b.get("files").isArray()||!b.get("files").isEmpty())throw bad("备份顶层字段或附件清单无效");
        try{Instant.parse(text(b.get("generatedAt"),"生成时间"));}catch(java.time.format.DateTimeParseException e){throw bad("备份生成时间无效");}
        JsonNode data=b.get("data"),users=b.get("users"),posts=b.get("posts");if(data==null||!data.isObject()||data.size()!=TABLES.size()||users==null||!users.isArray()||posts==null||!posts.isArray()||users.size()>10000||posts.size()>10000)throw bad("备份清单或映射格式无效");
        var userMap=new HashMap<Long,Long>();var targetUsers=new HashSet<Long>();for(var u:users){if(!u.isObject()||u.size()!=2||!u.has("username"))throw bad("备份用户映射字段无效");long old=safe(u.get("id"),"用户ID");if(old==0)throw bad("用户ID无效");String name=text(u.get("username"),"用户名");var matches=target?db.queryForList("SELECT user_id FROM sys_user WHERE lower(user_name)=lower(?) AND del_flag='0'",Long.class,name):List.of(old);if(matches.size()!=1||userMap.put(old,matches.getFirst())!=null||!targetUsers.add(matches.getFirst()))throw conflict("用户映射不存在或不唯一："+name);}
        var postMap=new HashMap<Long,Long>();var targetPosts=new HashSet<Long>();for(var post:posts){if(!post.isObject()||post.size()!=2||!post.has("code"))throw bad("备份岗位映射字段无效");long old=safe(post.get("id"),"岗位ID");if(old==0)throw bad("岗位ID无效");String name=text(post.get("code"),"岗位编码");var matches=target?db.queryForList("SELECT post_id FROM sys_post WHERE post_code=?",Long.class,name):List.of(old);if(matches.size()!=1||postMap.put(old,matches.getFirst())!=null||!targetPosts.add(matches.getFirst()))throw conflict("岗位映射不存在或不唯一："+name);}
        JsonNode departments=b.get("departments");if(departments==null||!departments.isArray()||departments.size()>10000)throw bad("部门映射格式无效");
        var deptMap=new HashMap<Long,Long>();var sourcePaths=new HashSet<List<String>>();var targetPaths=target?departmentPaths():Map.<Long,List<String>>of();
        for(var dept:departments){if(!dept.isObject()||dept.size()!=2||!dept.path("path").isArray()||dept.path("path").isEmpty()||dept.path("path").size()>100)throw bad("部门映射字段无效");long id=safe(dept.get("id"),"部门ID");if(id==0)throw bad("部门ID无效");var path=new ArrayList<String>();for(var n:dept.path("path")){String name=text(n,"部门名称");if(name.length()>30)throw bad("部门名称过长");path.add(name);}if(!sourcePaths.add(path))throw conflict("备份部门路径不唯一");
            var matches=target?targetPaths.entrySet().stream().filter(e->e.getValue().equals(path)).map(Map.Entry::getKey).toList():List.of(id);
            if(matches.size()!=1||deptMap.put(id,matches.getFirst())!=null)throw conflict("目标部门路径不存在或不唯一："+String.join(" / ",path));
        }
        var cols=new LinkedHashMap<String,List<String>>();int total=0,files=0;var barcodeCodes=new HashSet<String>();var unitCodes=new HashSet<String>();var stockValues=new HashMap<Long,BigInteger[]>();var movementValues=new HashMap<Long,BigInteger[]>();var unitCounts=new HashMap<Long,Long>();var bottleBalances=new HashMap<Long,BigInteger>();var tracking=new HashMap<Long,String>();
        for(String table:TABLES){var array=data.get(table);if(array==null||!array.isArray())throw bad("备份缺少表："+table);var columns=columns(table);if(columns.isEmpty())throw bad("目标缺少表："+table);cols.put(table,columns);if(array.size()>MAX_ROWS||(total+=array.size())>MAX_ROWS)throw bad("备份行数超限");
            for(var n:array){if(!n.isObject()||n.size()!=columns.size()||columns.stream().anyMatch(k->!n.has(k)))throw bad("备份表列与目标不匹配："+table);if(columns.contains("id")&&(!n.hasNonNull("id")||safe(n.get("id"),table+".id")==0))throw bad("备份ID无效："+table);
                for(String key:USER_COLUMNS)if(n.hasNonNull(key)&&!userMap.containsKey(safe(n.get(key),key)))throw bad("备份引用的用户缺少映射："+key);
                for(String key:POST_COLUMNS)if(n.hasNonNull(key)&&!postMap.containsKey(safe(n.get(key),key)))throw bad("备份引用的岗位缺少映射："+key);
                if(table.equals("lab_stock_adjustment")){String mode=n.path("return_cost_mode").asString("");if(!Set.of("fixed","proportional","cumulative").contains(mode)||(!"fixed".equals(mode)&&!"return".equals(n.path("kind").asString(""))))throw bad("退库金额模式无效");}
                if(table.equals("lab_stock_adjustment")&&(n.hasNonNull("remainder_unit")||n.hasNonNull("package_capacity")||n.hasNonNull("measured_remainder"))){
                    var input=RecordService.JSON.createObjectNode();input.set("measureUnit",n.get("remainder_unit"));
                    input.put("packageCapacity",n.path("package_capacity").asString(""));input.put("measuredRemainder",n.path("measured_remainder").asString(""));
                    if(!n.hasNonNull("bottle_opened_on")||MaterialRemainder.read(input).qtyM()!=safe(n.get("qty_m"),"退回余量"))throw bad("实测余量与库存数量不一致");
                }
                if(table.equals("lab_stock_adjustment")&&(n.hasNonNull("bottle_opened_on")||n.hasNonNull("bottle_balance_m")||n.hasNonNull("bottle_exit_movement_id"))){
                    MaterialPosting.date(n.get("bottle_opened_on"),false);
                    long balance=safe(n.get("bottle_balance_m"),"开封余量"),qty=safe(n.get("qty_m"),"退回余量");
                    if(qty<1||qty>1000||(balance!=qty&&balance!=0)||(balance==0)!=n.hasNonNull("bottle_exit_movement_id")||!n.hasNonNull("issue_id")||!n.hasNonNull("movement_id")||!"return".equals(n.path("kind").asString(""))||!"increase".equals(n.path("direction").asString("")))throw bad("开封余量退库记录无效");
                    bottleBalances.merge(safe(n.get("stock_id"),"开封余量库存"),BigInteger.valueOf(balance),BigInteger::add);
                }
                if(table.equals("lab_request")&&n.hasNonNull("collaborative_department_id")&&!deptMap.containsKey(safe(n.get("collaborative_department_id"),"共同申报部门")))throw bad("共同申报部门映射无效");
                if(table.equals("lab_material"))tracking.put(safe(n.get("id"),"物资ID"),text(n.get("tracking_mode"),"管理方式"));
                if(table.equals("lab_material_barcode"))barcodeCodes.add(text(n.get("code"),"包装码").toLowerCase(Locale.ROOT));
                if(table.equals("lab_stock_unit")){String code=text(n.get("code"),"单件码").toLowerCase(Locale.ROOT);if(!unitCodes.add(code))throw bad("单件码重复");if("in_stock".equals(n.path("state").asString("")))unitCounts.merge(safe(n.get("stock_id"),"单件库存"),1L,Long::sum);}
                if(table.equals("lab_stock")){long id=safe(n.get("id"),"库存ID"),q=safe(n.get("qty_m"),"库存数量"),a=safe(n.get("amount_cents"),"库存金额"),material=safe(n.get("material_id"),"物资ID");if(stockValues.put(id,new BigInteger[]{BigInteger.valueOf(q),BigInteger.valueOf(a),BigInteger.valueOf(material)})!=null)throw bad("库存ID重复");}
                if(table.equals("lab_movement")){long stock=safe(n.get("stock_id"),"流水库存");var v=movementValues.computeIfAbsent(stock,x->new BigInteger[]{BigInteger.ZERO,BigInteger.ZERO});for(int i=0;i<2;i++){JsonNode v0=n.get(i==0?"qty_m":"amount_cents");if(v0==null||!v0.isIntegralNumber()||!v0.canConvertToLong())throw bad("流水分量无效");v[i]=v[i].add(BigInteger.valueOf(v0.longValue()));}}
                if(table.equals("lab_legacy_material_archive")){String raw=n.path("payload").asString("");if(raw.isEmpty()||!sha(raw.getBytes(java.nio.charset.StandardCharsets.UTF_8)).equals(n.path("sha256").asString("").strip()))throw bad("历史物资归档摘要不一致");var archived=RecordService.object(raw);if(!"labos-materials-backup".equals(archived.path("type").asString(""))||archived.path("schemaVersion").asInt()!=8||archived.has("platformFormat"))throw bad("历史物资归档格式无效");}
                if(table.equals("lab_material_attachment")){files++;String hex=n.path("content").asString("");if(!hex.startsWith("\\x")||hex.length()>2+10*1024*1024)throw bad("备份附件无效或超限");byte[] bytes;try{bytes=HexFormat.of().parseHex(hex.substring(2));}catch(IllegalArgumentException e){throw bad("备份附件编码无效");}if(bytes.length==0||!sha(bytes).equals(n.path("sha256").asString("").strip()))throw bad("备份附件摘要不一致");}
            }}
        if(!Collections.disjoint(barcodeCodes,unitCodes))throw conflict("包装码与单件码冲突");
        for(var row:bottleBalances.entrySet()){var stock=stockValues.get(row.getKey());if(stock==null||row.getValue().compareTo(stock[0])>0)throw bad("开封余量超过批次库存");}
        validatePricingLedger(data,stockValues,movementValues);
        for(var e:stockValues.entrySet()){var m=movementValues.remove(e.getKey());var v=e.getValue();if(m==null)m=new BigInteger[]{BigInteger.ZERO,BigInteger.ZERO};if(!v[0].equals(m[0])||!v[1].equals(m[1]))throw conflict("备份库存与流水不一致");String mode=tracking.get(v[2].longValueExact());if(mode==null)throw bad("库存引用缺少物资");if(mode.equals("unit")&&(!v[0].mod(BigInteger.valueOf(1000)).equals(BigInteger.ZERO)||v[0].divide(BigInteger.valueOf(1000)).longValueExact()!=unitCounts.getOrDefault(e.getKey(),0L)))throw conflict("备份单件数量不一致");}if(!movementValues.isEmpty())throw bad("流水引用缺少库存");for(long stock:unitCounts.keySet())if(!stockValues.containsKey(stock))throw bad("单件引用缺少库存");
        var ruleNames=new HashMap<String,Long>();for(var n:data.get("lab_number_rule")){String kind=text(n.get("kind"),"编号种类");if(ruleNames.put(kind,safe(n.get("last_seq"),"编号计数"))!=null)throw bad("编号规则重复");}if(!ruleNames.keySet().equals(Set.of("catalog","request","opening","supplement","unit")))throw bad("编号规则不完整");
        for(var n:data.get("lab_number_allocation")){String kind=text(n.get("kind"),"编号种类");if(!ruleNames.containsKey(kind))throw bad("编号分配种类无效");if(n.hasNonNull("seq")){long seq=safe(n.get("seq"),"编号流水");if(seq==0||seq>ruleNames.get(kind))throw conflict("编号分配流水超过规则计数");}}if(data.get("lab_opening_state").size()!=1||data.get("lab_opening_state").get(0).path("id").asInt()!=1)throw bad("期初状态无效");
        var sourceRequests=new HashMap<Long,Set<Long>>();for(var a:data.get("lab_legacy_material_archive")){long id=safe(a.get("id"),"归档ID");var old=RecordService.object(a.path("payload").asString(""));var ids=new HashSet<Long>();for(var r:old.path("data").path("material_requests"))if(!ids.add(safe(r.get("id"),"历史申报ID")))throw bad("历史申报编号重复");if(sourceRequests.put(id,ids)!=null)throw bad("归档ID重复");}
        var requestIds=new HashSet<Long>();for(var r:data.get("lab_request"))if(!requestIds.add(safe(r.get("id"),"申报ID")))throw bad("申报ID重复");var carriedSources=new HashSet<String>();var carriedTargets=new HashSet<Long>();for(var row:data.get("lab_legacy_request_carry")){if(!row.path("mapping_sha256").asString("").matches("[a-f0-9]{64}"))throw bad("承接映射摘要无效");long archive=safe(row.get("archive_id"),"承接归档"),source=safe(row.get("source_request_id"),"承接旧申报");if(!sourceRequests.getOrDefault(archive,Set.of()).contains(source)||!carriedSources.add(archive+":"+source))throw conflict("承接来源缺失或重复");if(row.hasNonNull("target_request_id")){long id=safe(row.get("target_request_id"),"承接新申报");if(!requestIds.contains(id)||!carriedTargets.add(id))throw conflict("承接目标缺失或重复");}}
        var sourceIssues=new HashMap<Long,Set<Long>>();for(var a:data.get("lab_legacy_material_archive")){long id=safe(a.get("id"),"归档ID");var old=RecordService.object(a.path("payload").asString(""));var ids=new HashSet<Long>();for(var r:old.path("data").path("material_issues"))if(!ids.add(safe(r.get("id"),"历史领用ID")))throw bad("历史领用编号重复");sourceIssues.put(id,ids);}
        var issueIds=new HashSet<Long>();for(var r:data.get("lab_issue"))if(!issueIds.add(safe(r.get("id"),"领用ID")))throw bad("领用ID重复");var carriedIssues=new HashSet<String>();var issueTargets=new HashSet<Long>();for(var row:data.get("lab_legacy_issue_carry")){if(!row.path("mapping_sha256").asString("").matches("[a-f0-9]{64}"))throw bad("领用承接映射摘要无效");long id=safe(row.get("archive_id"),"承接归档"),source=safe(row.get("source_issue_id"),"旧领用");if(!sourceIssues.getOrDefault(id,Set.of()).contains(source)||!carriedIssues.add(id+":"+source))throw conflict("领用承接来源缺失或重复");if(row.hasNonNull("target_issue_id")){long targetId=safe(row.get("target_issue_id"),"新领用");if(!issueIds.contains(targetId)||!issueTargets.add(targetId))throw conflict("领用承接目标缺失或重复");}}
        var incidentStates=BorrowIncidentBackupValidator.verify(data);BorrowIncidentBackupValidator.verifyGuestPhysical(data,incidentStates);
        validateGuestData(data,stockValues);validateFamilies(data);validateInventoryCounts(data);
        if(target){var activeIds=new HashSet<Long>();for(var r:data.get("lab_request"))activeIds.add(safe(r.get("id"),"申报ID"));for(var a:data.get("lab_legacy_material_archive")){var old=RecordService.object(a.path("payload").asString(""));for(var r:old.path("data").path("material_requests"))if(activeIds.contains(safe(r.get("id"),"历史申报ID")))throw conflict("活跃申报与历史归档ID冲突，不能静默覆盖旧链接");for(var r:old.path("data").path("material_issues"))if(issueIds.contains(safe(r.get("id"),"历史领用ID")))throw conflict("活跃领用与历史归档ID冲突，不能静默覆盖旧链接");}empty();}return new Checked(cols,userMap,postMap,deptMap,total,files);
    }
    void empty(){for(String table:TABLES){if(Set.of("lab_number_rule","lab_opening_state").contains(table))continue;if(db.queryForObject("SELECT count(*) FROM "+quote(table),Long.class)!=0)throw conflict("物资恢复仅允许空业务库，现有数据未修改："+table);}if(Boolean.TRUE.equals(db.queryForObject("SELECT closed FROM lab_opening_state WHERE id=1",Boolean.class)))throw conflict("目标期初已关闭，不能覆盖其历史状态");}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> preview(ObjectNode original){access(true);var b=normalize(original);var c=validate(b,true);var warnings=new ArrayList<String>();warnings.add("预检检查格式、映射、库存与流水；恢复时仍会执行外键及约束验证");if(!DEPARTMENT_FORMATS.contains(original.path("platformFormat").asString("")))warnings.add("v9及更早备份没有固定部门，恢复时以目标创建人当前部门推定，无法推定时仅管理员可访问");return Map.of("totalRows",c.rows,"files",c.files,"warnings",warnings);}
    private ObjectNode remap(JsonNode row,Checked c){ObjectNode value=((ObjectNode)row).deepCopy();for(String key:USER_COLUMNS)if(value.hasNonNull(key))value.put(key,c.users.get(safe(value.get(key),key)));for(String key:POST_COLUMNS)if(value.hasNonNull(key))value.put(key,c.posts.get(safe(value.get(key),key)));if(value.hasNonNull("collaborative_department_id"))value.put("collaborative_department_id",c.departments.get(safe(value.get("collaborative_department_id"),"共同申报部门")));return value;}
    private void insert(String table,List<String> cols,ObjectNode row){String names=names(cols);db.update("INSERT INTO "+quote(table)+" ("+names+") SELECT "+names+" FROM jsonb_populate_record(NULL::"+quote(table)+",?::jsonb)",RecordService.JSON.writeValueAsString(row));}
    @Transactional public Map<String,Object> restore(ObjectNode input){access(true);var b=normalize(input);db.queryForList("SELECT pg_advisory_xact_lock(74207,1)");db.queryForList("SELECT lab_lock_material_restore()");var c=validate(b,true);var data=b.get("data");var unitRefs=new ArrayList<ObjectNode>();var placeRefs=new ArrayList<ObjectNode>();
        try{db.update("DELETE FROM lab_number_rule");for(var rule:data.get("lab_number_rule"))insert("lab_number_rule",c.columns.get("lab_number_rule"),remap(rule,c));db.queryForList("SELECT set_config('labos.restore_legacy_null_no','on',true)");for(String table:TABLES){if(Set.of("lab_number_rule","lab_number_allocation","lab_opening_state").contains(table))continue;
                var incoming=new ArrayList<JsonNode>();data.get(table).forEach(incoming::add);if(table.equals("lab_borrow_event"))incoming.sort(Comparator.comparingLong((JsonNode row)->safe(row.get("issue_id"),"借用ID")).thenComparingLong(row->safe(row.get("sequence"),"事件顺序")));
                for(var original:incoming){ObjectNode row=remap(original,c);if(table.equals("lab_request")&&!DEPARTMENT_FORMATS.contains(input.path("platformFormat").asString(""))&&row.hasNonNull("collaborative_deadline")){var deps=db.queryForList("SELECT dept_id FROM sys_user WHERE user_id=? AND dept_id IN (SELECT dept_id FROM sys_dept)",Long.class,row.path("created_by").longValue());if(!deps.isEmpty()&&deps.getFirst()!=null)row.put("collaborative_department_id",deps.getFirst());}if(table.equals("lab_stock_unit")){unitRefs.add(row.deepCopy());row.putNull("source_movement_id");row.putNull("exit_movement_id");}if(table.equals("lab_storage_place")){placeRefs.add(row.deepCopy());row.putNull("parent_id");}insert(table,c.columns.get(table),row);}}
            db.queryForList("SELECT set_config('labos.restore_legacy_null_no','off',true)");
            for(var row:placeRefs)if(row.hasNonNull("parent_id"))db.update("UPDATE lab_storage_place SET parent_id=? WHERE id=?",row.get("parent_id").longValue(),row.get("id").longValue());dictionary.places();
            for(var row:unitRefs)db.update("UPDATE lab_stock_unit SET source_movement_id=?,exit_movement_id=? WHERE id=?",row.hasNonNull("source_movement_id")?row.get("source_movement_id").longValue():null,row.hasNonNull("exit_movement_id")?row.get("exit_movement_id").longValue():null,row.get("id").longValue());
            for(var original:data.get("lab_number_allocation")){ObjectNode row=remap(original,c);String ns=row.path("namespace").asString(""),code=row.path("code").asString(""),kind=row.path("kind").asString("");var existing=db.queryForList("SELECT kind,seq FROM lab_number_allocation WHERE namespace=? AND lower(code)=lower(?)",ns,code);if(existing.isEmpty())insert("lab_number_allocation",c.columns.get("lab_number_allocation"),row);else {var e=existing.getFirst();if(!kind.equals(e.get("kind"))||e.get("seq")!=null)throw conflict("编号分配历史冲突");db.update("UPDATE lab_number_allocation SET seq=?,created_at=?::timestamptz WHERE namespace=? AND lower(code)=lower(?)",row.hasNonNull("seq")?row.get("seq").longValue():null,row.path("created_at").asString(),ns,code);}}
            var state=remap(data.get("lab_opening_state").get(0),c);db.update("UPDATE lab_opening_state SET closed=?,closed_by=?,closed_at=?::timestamptz,reason=? WHERE id=1",state.path("closed").asBoolean(),state.hasNonNull("closed_by")?state.get("closed_by").longValue():null,state.hasNonNull("closed_at")?state.get("closed_at").asString():null,state.hasNonNull("reason")?state.get("reason").asString():null);
            for(String table:TABLES)if(c.columns.get(table).contains("id")&&!table.equals("lab_opening_state"))db.queryForList("SELECT lab_advance_restore_sequence(?)",table);
            db.queryForList("SELECT lab_reserve_archived_request_ids()");db.queryForList("SELECT lab_reserve_archived_issue_ids()");
            var missing=db.queryForList("SELECT r.request_id,r.revision FROM lab_request_revision r LEFT JOIN lab_material_snapshot_origin o ON o.request_id=r.request_id AND o.revision=r.revision WHERE o.request_id IS NULL");
            if(!missing.isEmpty()){long origin=db.queryForObject("INSERT INTO lab_material_restore_run(source_format,source_generated_at,created_by) VALUES(?,?,?) RETURNING id",Long.class,input.path("platformFormat").asString(""),input.path("generatedAt").asString(""),actor());
                for(var u:b.get("users")){long source=safe(u.get("id"),"用户ID");db.update("INSERT INTO lab_material_restore_user(run_id,source_user_id,target_user_id,username) VALUES(?,?,?,?)",origin,source,c.users.get(source),u.get("username").asString());}
                for(var r:missing)db.update("INSERT INTO lab_material_snapshot_origin(request_id,revision,run_id) VALUES(?,?,?)",r.get("request_id"),r.get("revision"),origin);}
            ledger();db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) VALUES('RESTORE','material_backup','0',?,?,?)",actor(),com.ruoyi.common.utils.SecurityUtils.getLoginUser().getUser().getNickName(),"恢复本平台物资备份；固定快照中的历史账号ID保留来源值");
            return Map.of("restored",true,"totalRows",c.rows,"files",c.files);
        }catch(DataIntegrityViolationException e){throw conflict("备份引用或数据库约束不一致，整笔恢复已回滚");}
    }
}
