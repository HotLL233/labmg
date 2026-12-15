package com.ruoyi.lab.service;

import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Isolation;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.node.ObjectNode;

@Service
public class LabPermissionService {
    public record Grant(String key, String label, String role, List<String> requires) {}
    public record Group(String label, List<Grant> grants) {}

    private static final String KEEPER = "MATERIAL", DIRECTOR = "LAB_MANAGER", ANY = "";
    private static final String READ = "materials.read", AMOUNT = "materials.amount.read";
    private static final String DEVICES = "records.assets.read", EDIT_DEVICES = "records.assets.write";
    private static final Set<String> BUSINESS_ROLES = Set.of(KEEPER, DIRECTOR, "common");
    private static final String STOCK_VIEWER = "INVENTORY_VIEWER";
    private static final List<Group> GROUPS = List.of(
        new Group("物资查询与报表", List.of(
            grant(READ, "查看完整物资台账", ANY),
            grant(AMOUNT, "查看物资金额", ANY, READ),
            grant("materials.export", "导出物资报表", ANY, READ),
            grant("materials.apply", "承接本人旧申报与领用记录", ANY, READ))),
        new Group("物资申报与验收", List.of(
            grant("materials.request.review", "审核及退回申报", DIRECTOR, READ),
            grant("materials.request.submit", "汇总及正式提交申报", KEEPER, READ),
            grant("materials.request.edit_submitted", "修订及作废已提交申报", KEEPER, READ),
            grant("materials.receive", "登记到货及验收", KEEPER, READ),
            grant("materials.receipt.review", "复核到货及确认入库", KEEPER, "materials.receive"),
            grant("materials.receipt.reject", "登记验收拒收", KEEPER, "materials.receive"),
            grant("materials.receipt.close", "采购差缺结案", KEEPER, READ),
            grant("materials.receipt.withdraw", "撤销本次验收", KEEPER, READ),
            grant("materials.receipt.reverse", "冲正已入库验收", KEEPER, READ))),
        new Group("库存与物资维护", List.of(
            grant("materials.issue", "领用发放及归还办理", KEEPER, READ),
            grant("materials.issue.review", "复核领用发放", KEEPER, "materials.issue"),
            grant("materials.stock.initialize", "期初登记及入库", KEEPER, AMOUNT),
            grant("materials.stock.adjust", "库存盘点及调整", KEEPER, AMOUNT),
            grant("materials.stock.location", "维护库位和存放位置", KEEPER, READ),
            grant("materials.opening.write", "登记试剂开封资料", KEEPER, READ),
            grant("materials.catalog", "维护物资档案、编号与标签", KEEPER, READ),
            grant("materials.categories.write", "维护物资分类", KEEPER, READ),
            grant("materials.regions.write", "维护库存区域", KEEPER, READ),
            grant("materials.suppliers.write", "维护供应商", KEEPER, READ),
            grant("materials.environment.write", "维护仓储环境限值", KEEPER, READ),
            grant("materials.thresholds.write", "维护库存预警阈值", KEEPER, READ))),
        new Group("设备管理", List.of(
            grant(DEVICES, "查看设备台账和附件", ANY),
            grant(EDIT_DEVICES, "新建、编辑设备及上传附件", ANY, DEVICES),
            grant("records.templates.read", "查看电子模板及引用建档", ANY, DEVICES),
            grant("records.assets.delete", "将设备记录移入回收站", ANY, DEVICES),
            grant("trash.read", "查看回收站", ANY, DEVICES),
            grant("trash.write", "恢复设备记录", ANY, EDIT_DEVICES, "trash.read"))),
        new Group("审计与备份", List.of(
            grant("audit.read", "查看业务、操作与登录日志", ANY),
            grant("export.read", "导出可见的设备清单及审计日志", ANY),
            grant("backup.read", "下载物资完整备份", ANY, AMOUNT)))
    );
    private static final List<Grant> GRANTS = GROUPS.stream().flatMap(group -> group.grants.stream()).toList();

    private final JdbcTemplate db;
    private final RecordService audit;

    public LabPermissionService(JdbcTemplate db, RecordService audit) {
        this.db = db;
        this.audit = audit;
    }

    private static Grant grant(String key, String label, String role, String... requires) {
        return new Grant(key, label, role, List.of(requires));
    }

    private List<String> assigned(long id) {
        return db.queryForList("""
            SELECT DISTINCT replace(m.perms, ':', '.') FROM sys_role_menu rm JOIN sys_menu m USING (menu_id)
            WHERE rm.role_id=? AND m.status='0' AND m.perms<>'' ORDER BY 1
            """, String.class, id);
    }

    private Map<String, Object> roleView(Map<String, Object> role) {
        String key = (String) role.get("role_key");
        boolean editable = BUSINESS_ROLES.contains(key);
        if (STOCK_VIEWER.equals(key)) return Map.of("role",key,"permissions",List.of("materials.stock.view"),
            "assignable",true,"version",role.get("wz_permission_version"),"inventoryScope",RecordService.object(role.get("inventory_scope").toString()));
        return Map.of("role", key, "permissions", editable ? assigned((long) role.get("role_id")) : List.of("*"),
            "assignable", editable, "version", role.get("wz_permission_version"));
    }

    @Transactional(readOnly=true, isolation=Isolation.REPEATABLE_READ)
    public Map<String, Object> index() {
        var roleNames = new LinkedHashMap<String, String>();
        var roles = new ArrayList<Map<String, Object>>();
        for (var role : db.queryForList("""
            SELECT role_id,role_key,role_name,wz_permission_version,wz_inventory_scope::text AS inventory_scope FROM sys_role
            WHERE del_flag='0' AND status='0' AND role_key IN ('admin','LAB_MANAGER','MATERIAL','common','INVENTORY_VIEWER')
            ORDER BY role_sort,role_id
            """)) {
            roleNames.put((String) role.get("role_key"), (String) role.get("role_name"));
            roles.add(roleView(role));
        }
        return Map.of("roles", roles, "roleNames", roleNames, "groups", GROUPS,
            "inventoryRegions",db.queryForList("SELECT id,name FROM lab_material_region WHERE active ORDER BY name,id"),
            "inventoryWarehouses",MaterialDictionaryService.warehouseCodes().stream().map(code->Map.of("code",code,"name",MaterialDictionaryService.warehouseName(code))).toList());
    }

    @Transactional
    public Map<String, Object> save(String key, ObjectNode body) {
        if (!SecurityUtils.isAdmin() || "admin".equalsIgnoreCase(key)) {
            throw new ServiceException("只有系统管理员可配置业务角色，系统管理员权限固定", 403);
        }
        if (!BUSINESS_ROLES.contains(key) && !STOCK_VIEWER.equals(key)) throw new ServiceException("业务角色不存在", 404);
        var roles = db.queryForList("""
            SELECT role_id,role_key,role_name,wz_permission_version FROM sys_role
            WHERE role_key=? AND status='0' AND del_flag='0' FOR UPDATE
            """, key);
        if (roles.size() != 1) throw new ServiceException("业务角色不存在或已停用", 404);
        var role = roles.getFirst();
        long id = (long) role.get("role_id");
        int version = (int) role.get("wz_permission_version");
        var incomingVersion = body.get("version");
        if (incomingVersion == null || !incomingVersion.isIntegralNumber() || !incomingVersion.canConvertToInt()) {
            throw RecordService.bad("请提供角色权限版本");
        }
        if (version != incomingVersion.intValue()) throw new ServiceException("角色权限已被修改，请刷新后重试", 409);
        if (STOCK_VIEWER.equals(key)) return saveInventoryScope(body,role,id,version);
        var selections = body.get("permissions");
        if (selections == null || !selections.isArray() || selections.size() > GRANTS.size()) {
            throw RecordService.bad("请选择有效的业务权限");
        }
        var catalog = new LinkedHashMap<String, Grant>();
        GRANTS.forEach(grant -> catalog.put(grant.key, grant));
        var wanted = new HashSet<String>();
        for (var entry : selections) {
            Grant grant = entry.isString() ? catalog.get(entry.stringValue()) : null;
            if (grant == null) throw RecordService.bad("请求包含未知或不可配置的权限");
            if (!grant.role.isEmpty() && !grant.role.equals(key)) {
                throw new ServiceException("当前角色不能取得“" + grant.label + "”权限", 403);
            }
            wanted.add(grant.key);
        }
        for (String permission : wanted) {
            for (String required : catalog.get(permission).requires) {
                if (!wanted.contains(required)) {
                    throw RecordService.bad("“" + catalog.get(permission).label + "”需要“" + catalog.get(required).label + "”");
                }
            }
        }

        var previous = assigned(id);
        var managed = new ArrayList<>(catalog.keySet());
        var effective = new HashSet<>(wanted);
        // Record handlers use both the API-level gate and the asset-specific grant.
        for (String action : List.of("read", "write", "delete")) {
            managed.add("records." + action);
            if (wanted.contains("records.assets." + action)) effective.add("records." + action);
        }
        var args = new ArrayList<Object>();
        args.add(id);
        managed.forEach(permission -> args.add(permission.replace('.', ':')));
        db.update("""
            DELETE FROM sys_role_menu rm USING sys_menu m
            WHERE rm.menu_id=m.menu_id AND rm.role_id=? AND m.perms IN (%s)
            """.formatted(marks(managed.size())), args.toArray());
        for (String permission : effective) {
            if (db.update("""
                INSERT INTO sys_role_menu(role_id,menu_id) SELECT ?,menu_id FROM sys_menu WHERE perms=? AND status='0'
                """, id, permission.replace('.', ':')) == 0) {
                throw new ServiceException("权限项已停用，请刷新后重试", 409);
            }
        }
        db.update("UPDATE sys_role SET wz_permission_version=wz_permission_version+1 WHERE role_id=?", id);
        role.put("wz_permission_version", version + 1);
        String added = String.join("、", GRANTS.stream().filter(grant -> wanted.contains(grant.key) && !previous.contains(grant.key)).map(Grant::label).toList());
        String removed = String.join("、", GRANTS.stream().filter(grant -> !wanted.contains(grant.key) && previous.contains(grant.key)).map(Grant::label).toList());
        audit.event("UPDATE", "role_permissions", id, role.get("role_name") + "；新增：" + (added.isEmpty() ? "无" : added)
            + "；撤销：" + (removed.isEmpty() ? "无" : removed));
        return roleView(role);
    }

    private Map<String,Object> saveInventoryScope(ObjectNode body,Map<String,Object> role,long id,int version){
        var scope=body.path("inventoryScope");
        String mode=scope.path("mode").asString("");
        var regionInput=scope.path("regionIds");
        var warehouseInput=scope.path("warehouses");
        if(!Set.of("none","all","selected").contains(mode)||!regionInput.isArray()||!warehouseInput.isArray()
            ||regionInput.size()>500||warehouseInput.size()>MaterialDictionaryService.warehouseCodes().size())throw RecordService.bad("库存查看范围无效");
        var regions=new TreeSet<Long>();
        var warehouses=new TreeSet<String>();
        if(mode.equals("selected")){
            for(var region:regionInput){
                if(!region.isIntegralNumber()||!region.canConvertToLong()||region.longValue()<1)throw RecordService.bad("库存区域无效");
                regions.add(region.longValue());
            }
            if(!regions.isEmpty()&&db.queryForObject("SELECT count(*) FROM lab_material_region WHERE active AND id IN ("+marks(regions.size())+")",Long.class,regions.toArray())!=regions.size())throw RecordService.bad("库存区域不存在或已停用");
            for(var warehouse:warehouseInput){
                if(!warehouse.isString()||!MaterialDictionaryService.warehouseCodes().contains(warehouse.stringValue()))throw RecordService.bad("仓库无效");
                warehouses.add(warehouse.stringValue());
            }
            if(regions.isEmpty()&&warehouses.isEmpty())throw RecordService.bad("请至少选择一个库存区域或仓库");
        }
        String json=com.alibaba.fastjson2.JSON.toJSONString(Map.of("mode",mode,"regionIds",regions,"warehouses",warehouses));
        db.update("UPDATE sys_role SET wz_inventory_scope=?::jsonb,wz_permission_version=wz_permission_version+1 WHERE role_id=?",json,id);
        role.put("wz_permission_version",version+1);
        role.put("inventory_scope",json);
        audit.event("UPDATE","role_permissions",id,"库存只读查看范围 "+json);
        return roleView(role);
    }

    private static String marks(int size) {
        return String.join(",", Collections.nCopies(size, "?"));
    }
}
