package com.ruoyi.lab.service;

import com.ruoyi.common.exception.ServiceException;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Isolation;
import org.springframework.transaction.annotation.Transactional;

@Service
public class MaterialBusinessFeed {
    private record Dataset(String label, String select) {}

    public static final String INVENTORY_SELECT = """
        SELECT m.id,m.code,m.name,m.specification AS spec,m.unit,coalesce(c.name,'') AS category,
               m.tracking_mode AS "trackingMode",
               ((SELECT coalesce(sum(s.qty_m),0) FROM lab_stock s WHERE s.material_id=m.id) * 0.001)::text AS "onHand"
        FROM lab_material m LEFT JOIN lab_material_category c ON c.id=m.category_id
        WHERE m.active
        """;

    private static final Map<String,Dataset> DATASETS=Map.ofEntries(
        Map.entry("material-catalog",new Dataset("物资档案", """
            SELECT id,code,name,specification AS spec,unit,category_id AS "categoryId",tracking_mode AS "trackingMode",active,created_at AS "createdAt" FROM lab_material
            """)),
        Map.entry("material-categories",new Dataset("物资分类","SELECT id,name,active FROM lab_material_category")),
        Map.entry("material-regions",new Dataset("物资区域","SELECT id,name,active FROM lab_material_region")),
        Map.entry("inventory",new Dataset("库存汇总",INVENTORY_SELECT)),
        Map.entry("inventory-batches",new Dataset("库存批次", """
            SELECT s.id,s.material_id AS "catalogId",s.region_id AS "regionId",s.warehouse,s.batch,s.expiry_date AS "expiryDate",s.manufacturer,s.location,
                   s.qty_m AS "qtyM",CASE WHEN $PENDING THEN NULL ELSE s.amount_cents END AS "amountCents",$PENDING AS "amountPending",
                   (SELECT min(m.created_at) FROM lab_movement m WHERE m.stock_id=s.id AND m.qty_m>0) AS "firstInboundAt"
            FROM lab_stock s
            """.replace("$PENDING",MaterialPendingImpact.stock("s.id")))),
        Map.entry("material-requests",new Dataset("物资申报", """
            SELECT id,no,title,status,revision,created_at AS "createdAt",submitted_at AS "submittedAt" FROM lab_request
            """)),
        Map.entry("material-request-lines",new Dataset("物资申报明细", """
            SELECT id,request_id AS "requestId",material_id AS "catalogId",qty_m AS "qtyM",received_m AS "receivedQtyM",closed_m AS "closedQtyM" FROM lab_request_line
            """)),
        Map.entry("material-arrivals",new Dataset("物资验收单", """
            SELECT id,request_id AS "requestId",request_revision AS "requestRevision",status,created_at AS "createdAt",reviewed_at AS "reviewedAt" FROM lab_arrival
            """)),
        Map.entry("material-receipts",new Dataset("物资验收明细", """
            SELECT r.id,r.arrival_id AS "arrivalId",r.line_id AS "requestLineId",r.stock_id AS "stockId",r.type,r.original_id AS "originalId",r.event_date AS date,r.qty_m AS "qtyM",
                   r.rejected_m AS "rejectedQtyM",r.closed_m AS "closedQtyM",CASE WHEN p.state='pending' THEN NULL ELSE coalesce(p.amount_cents,r.amount_cents) END AS "amountCents",p.state AS "priceState"
            FROM lab_receipt r LEFT JOIN lab_receipt_price p ON p.receipt_id=r.id AND p.stock_id=r.stock_id
            """)),
        Map.entry("material-openings",new Dataset("期初与补录单", """
            SELECT id,no,title,kind,status,event_date AS date,created_at AS "createdAt",posted_at AS "postedAt" FROM lab_opening
            """)),
        Map.entry("material-opening-lines",new Dataset("期初与补录明细", """
            SELECT l.id,l.opening_id AS "openingId",l.catalog_id AS "catalogId",l.region_id AS "regionId",l.warehouse,l.batch,l.location,
                   l.qty_m AS "qtyM",l.movement_id AS "movementId",CASE WHEN p.state='confirmed' THEN p.amount_cents END AS "amountCents",p.state AS "priceState"
            FROM lab_opening_item l LEFT JOIN lab_receipt_price p ON p.opening_movement_id=l.movement_id
            """)),
        Map.entry("material-issues",new Dataset("物资领用", """
            SELECT id,stock_id AS "stockId",qty_m AS "qtyM",status,created_at AS "createdAt",processed_at AS "processedAt" FROM lab_issue
            """)),
        Map.entry("material-issue-lines",new Dataset("物资领用明细", """
            SELECT id,issue_id AS "issueId",stock_id AS "stockId",qty_m AS "qtyM",movement_id AS "movementId" FROM lab_issue_item
            """)),
        Map.entry("material-movements",new Dataset("库存出入库流水", """
            SELECT m.id,m.stock_id AS "stockId",m.qty_m AS "qtyM",split_part(m.source,':',1) AS type,m.source,m.location_snapshot AS "locationAtMovement",
                   coalesce(a.event_date,r.event_date,o.event_date,m.created_at::date) AS date,m.created_at AS "createdAt"
            FROM lab_movement m LEFT JOIN lab_stock_adjustment a ON a.movement_id=m.id
            LEFT JOIN lab_receipt r ON m.source=concat('receipt:',r.id)
            LEFT JOIN lab_opening_item oi ON oi.movement_id=m.id LEFT JOIN lab_opening o ON o.id=oi.opening_id
            """)),
        Map.entry("material-adjustments",new Dataset("库存调整与归还", """
            SELECT id,stock_id AS "stockId",issue_id AS "issueId",movement_id AS "movementId",kind,direction,qty_m AS "qtyM",event_date AS date FROM lab_stock_adjustment
            """)),
        Map.entry("material-counts",new Dataset("盘点明细", """
            SELECT l.id,l.count_id AS "countId",l.stock_id AS "stockId",c.title,c.status,l.book_qty_m AS "bookQtyM",l.counted_qty_m AS "countedQtyM",c.created_at AS "createdAt",c.closed_at AS "closedAt"
            FROM lab_inventory_count_line l JOIN lab_inventory_count c ON c.id=l.count_id
            """)),
        Map.entry("equipment",new Dataset("设备台账", """
            SELECT id,code,title AS name,category,status,section,due_date AS "dueDate",created_at AS "createdAt",updated_at AS "updatedAt" FROM lab_record WHERE module='assets' AND deleted_at IS NULL
            """)),
        Map.entry("equipment-service",new Dataset("设备校准与维修", """
            SELECT e.id,e.asset_id AS "assetId",e.kind,e.occurred_on AS date,e.organization,e.outcome,e.reference_no AS "referenceNo",e.next_due_on AS "nextDueOn",e.is_current AS "isCurrent",e.ended_at AS "endedAt"
            FROM lab_asset_service_event e JOIN lab_record a ON a.id=e.asset_id AND a.deleted_at IS NULL
            """)));

    private final JdbcTemplate db;
    private final MaterialExpenseFeed access;

    public MaterialBusinessFeed(JdbcTemplate db, MaterialExpenseFeed access){this.db=db;this.access=access;}

    public Map<String,String> datasets(){
        var result=new LinkedHashMap<String,String>();
        DATASETS.keySet().stream().sorted().forEach(key->result.put(key,DATASETS.get(key).label()));
        return Collections.unmodifiableMap(result);
    }

    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> page(String token,String name,long afterId,int limit){
        return page(token,name,"",afterId,limit);
    }

    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Map<String,Object> page(String token,String name,String snapshot,long afterId,int limit){
        access.authorizeBusinessData(token);
        var dataset=DATASETS.get(name);
        if(dataset==null)throw new ServiceException("数据集不存在",404);
        if(afterId<0||limit<1||limit>200)throw new ServiceException("afterId 须为非负整数，limit 须为 1 至 200",400);
        String pin=snapshot==null?"":snapshot;
        long maxId;
        if(pin.isEmpty()){
            Long bound=db.queryForObject("SELECT coalesce(max(id),0) FROM ("+dataset.select()+") dataset",Long.class);
            maxId=bound==null?0L:bound;
            pin=name+":"+maxId;
        }else{
            int sep=pin.lastIndexOf(':');
            if(sep<=0||!pin.substring(0,sep).equals(name))throw new ServiceException("数据集快照已失效，请重新读取",409);
            try{maxId=Long.parseLong(pin.substring(sep+1));if(maxId<0)throw new NumberFormatException();}
            catch(NumberFormatException e){throw new ServiceException("数据集快照已失效，请重新读取",409);}
        }
        var rows=db.queryForList("SELECT * FROM ("+dataset.select()+") dataset WHERE id>? AND id<=? ORDER BY id LIMIT ?",afterId,maxId,limit+1);
        boolean hasMore=rows.size()>limit;
        if(hasMore)rows.removeLast();
        var result=new LinkedHashMap<String,Object>();
        result.put("snapshot",pin);
        result.put("items",rows);
        result.put("hasMore",hasMore);
        result.put("nextAfterId",rows.isEmpty()?afterId:rows.getLast().get("id"));
        return result;
    }
}
