package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import java.math.BigDecimal;
import java.time.*;
import java.time.format.DateTimeFormatter;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.JsonNode;
import tools.jackson.databind.node.ObjectNode;

/** One-time, fail-closed import from the legacy database. No material stock is read or written. */
@Service
public class LegacyMigrationService {
    private static final long SAFE=9007199254740991L;
    private static final Map<String,String> SPECIAL=Map.ofEntries(
      Map.entry("materials.acceptance.write","materials:receive"),Map.entry("materials.amount.read","materials:amount:read"),Map.entry("materials.catalog.write","materials:catalog"),
      Map.entry("materials.categories.write","materials:categories:write"),Map.entry("materials.regions.write","materials:regions:write"),Map.entry("materials.export","materials:export"),
      Map.entry("materials.issue.write","materials:issue"),Map.entry("materials.request.edit_submitted","materials:request:edit_submitted"),Map.entry("materials.request.submit","materials:request:submit"),
      Map.entry("materials.stock.adjust","materials:stock:adjust"),Map.entry("materials.stock.initialize","materials:stock:initialize"),Map.entry("materials.stock.location","materials:stock:location"),
      Map.entry("audit.read","audit:read"),Map.entry("audit.delete","audit:delete"),Map.entry("trash.read","trash:read"),Map.entry("trash.write","trash:write"),Map.entry("trash.delete","trash:delete"),
      Map.entry("permissions.read","permissions:read"),Map.entry("permissions.write","permissions:write"),Map.entry("backup.read","backup:read"),Map.entry("backup.restore","backup:restore"),Map.entry("dashboard.read","dashboard:read"),Map.entry("export.read","export:read"));
    private final JdbcTemplate db;
    public LegacyMigrationService(JdbcTemplate db){this.db=db;}
    private static String str(JsonNode n,String key,boolean required,int max){var v=n.get(key);if(v==null||v.isNull()){if(required)throw bad("缺少字段 "+key);return "";}if(!v.isString())throw bad("字段须为文本："+key);String value=v.stringValue();if((required&&value.isBlank())||value.length()>max||value.indexOf('\0')>=0)throw bad("字段无效："+key);return value;}
    private static JsonNode array(JsonNode b,String name,int limit){var n=b.get(name);if(n==null||!n.isArray()||n.size()>limit)throw bad(name+"须为数量不超过"+limit+"的数组");return n;}
    private static long quantity(JsonNode n,String key,int scale){var v=n.get(key);if(v==null||v.isNull())return 0;try{if(!v.isNumber()&&!v.isString())throw new NumberFormatException();long x=new BigDecimal(v.asString()).movePointRight(scale).longValueExact();if(x>SAFE||x< -SAFE)throw new ArithmeticException();return x;}catch(RuntimeException e){throw bad(key+"无法精确转换为整数分量");}}
    private static OffsetDateTime timestamp(String s){try{if(s.isBlank())return null;if(s.matches("\\d{4}-\\d{2}-\\d{2} \\d{2}:\\d{2}:\\d{2}(\\.\\d+)?"))return LocalDateTime.parse(s.replace(' ','T')).atOffset(ZoneOffset.UTC);return OffsetDateTime.parse(s.replace(' ','T'),DateTimeFormatter.ISO_OFFSET_DATE_TIME);}catch(RuntimeException e){throw bad("旧记录日期无效："+s);}}
    private static LocalDate date(String s){try{return s.isBlank()?null:LocalDate.parse(s);}catch(RuntimeException e){throw bad("旧记录到期日无效："+s);}}
    private static String role(String s){String r=s.strip().toUpperCase(Locale.ROOT);if(!r.matches("[A-Z0-9_]{2,30}"))throw bad("旧角色名无效："+s);return r;}
    private static Set<String> expandLegacy(){var all=new HashSet<>(SPECIAL.keySet());for(var e:RecordAccess.SECTIONS.entrySet())for(String action:List.of("read","write","delete")){all.add(e.getKey()+"."+action);for(String section:e.getValue())all.add(e.getKey()+"."+section+"."+action);}return all;}
    private static Set<String> permissions(JsonNode array,Set<String> skipped){if(!array.isArray())throw bad("旧角色权限不是数组");var legacy=new HashSet<String>();for(var n:array){if(!n.isString())throw bad("旧权限须为文本");if(n.stringValue().equals("*"))legacy.addAll(expandLegacy());else legacy.add(n.stringValue());}
        var mapped=new TreeSet<String>();for(String key:legacy){if(SPECIAL.containsKey(key)){mapped.add(SPECIAL.get(key));continue;}if(key.equals("audit.write")||key.equals("materials.write")||key.equals("materials.delete")){skipped.add(key+"（旧台账保持只读或无对应写入口）");continue;}
            String[] parts=key.split("\\.");if(parts.length>=2&&parts.length<=3&&RecordAccess.SECTIONS.containsKey(parts[0])&&Set.of("read","write","delete").contains(parts[parts.length-1])){
                String module=parts[0],action=parts[parts.length-1];if(module.equals("materials")&&!action.equals("read")){skipped.add(key+"（旧台账只读）");continue;}
                if(parts.length==3&&!RecordAccess.SECTIONS.get(module).contains(parts[1]))throw bad("未知旧分区权限："+key);
                mapped.add("records:"+action);mapped.add(parts.length==3?"records:"+module+":"+parts[1]+":"+action:module.equals("materials")?"materials:read":"records:"+module+":"+action);
                if(module.equals("materials")&&action.equals("read"))mapped.add("materials:apply");continue;}
            throw bad("未识别的旧权限："+key);
        }return mapped;}
    private void grants(long role,Set<String> keys){var catalog=new HashMap<Long,Map<String,Object>>();for(var m:db.queryForList("SELECT menu_id,parent_id,perms FROM sys_menu WHERE status='0'"))catalog.put(number(m.get("menu_id")),m);
        var ids=new TreeSet<Long>();for(String key:keys){var selected=catalog.values().stream().filter(m->key.equals(m.get("perms"))).toList();if(selected.size()!=1)throw bad("目标权限缺失或不唯一："+key);long id=number(selected.getFirst().get("menu_id"));var seen=new HashSet<Long>();while(id!=0){if(!seen.add(id)||!catalog.containsKey(id))throw bad("目标权限祖先缺失或循环："+key);ids.add(id);id=number(catalog.get(id).get("parent_id"));}}
        for(long id:ids)db.update("INSERT INTO sys_role_menu(role_id,menu_id) VALUES(?,?)",role,id);
    }
    @Transactional public Map<String,Object> migrate(ObjectNode b){if(!SecurityUtils.isAdmin())throw new ServiceException("仅系统超级管理员可迁移旧库",403);
        String source=str(b,"sourceName",true,120);if(!source.matches("[A-Za-z0-9._-]+"))throw bad("来源标识无效");var roles=array(b,"roles",200);var users=array(b,"users",10000);var records=array(b,"records",100000);var files=array(b,"files",100000);
        db.queryForList("SELECT pg_advisory_xact_lock(74231,1)");if(db.queryForObject("SELECT count(*) FROM lab_record",Long.class)!=0||db.queryForObject("SELECT count(*) FROM lab_legacy_import",Long.class)!=0||db.queryForObject("SELECT count(*) FROM sys_user WHERE user_id<>1 AND del_flag='0'",Long.class)!=0||db.queryForObject("SELECT count(*) FROM sys_role WHERE role_id>2 AND del_flag='0'",Long.class)!=0||db.queryForObject("SELECT count(*) FROM lab_stock WHERE qty_m<>0 OR amount_cents<>0",Long.class)!=0||db.queryForObject("SELECT count(*) FROM lab_movement",Long.class)!=0||db.queryForObject("SELECT count(*) FROM lab_request",Long.class)!=0||db.queryForObject("SELECT count(*) FROM lab_issue",Long.class)!=0||db.queryForObject("SELECT count(*) FROM lab_opening",Long.class)!=0)throw conflict("旧库搬迁只允许导入独立空目标，未修改任何数据");
        long run=db.queryForObject("INSERT INTO lab_legacy_import(source_name,actor_id) VALUES(?,?) RETURNING id",Long.class,source,actor());var roleIds=new HashMap<String,Long>();roleIds.put("ADMIN",1L);var skipped=new TreeSet<String>();
        for(var r:roles){String key=role(str(r,"role",true,30));if(key.equals("ADMIN"))continue;if(roleIds.containsKey(key))throw bad("旧角色重复："+key);String payload=str(r,"permissions",true,500000);JsonNode grants;try{grants=RecordService.JSON.readTree(payload);}catch(RuntimeException e){throw bad("旧角色权限不是有效JSON："+key);}var keys=permissions(grants,skipped);
            if(!db.queryForList("SELECT role_id FROM sys_role WHERE lower(role_key)=lower(?)",key).isEmpty())throw conflict("目标已有同名角色："+key);
            long id=db.queryForObject("INSERT INTO sys_role(role_name,role_key,role_sort,data_scope,menu_check_strictly,dept_check_strictly,status,del_flag,create_by,create_time) VALUES(?,?,1,'5',true,true,'0','0',?,now()) RETURNING role_id",Long.class,key,key,SecurityUtils.getUsername());grants(id,keys);roleIds.put(key,id);}
        var userIds=new HashSet<Long>();var userNames=new HashSet<String>();for(var u:users){long old=integer(u.get("id"),"旧用户ID");if(!userIds.add(old))throw bad("旧用户ID重复");String name=str(u,"username",true,30),display=str(u,"display_name",true,30);if(!name.matches("[A-Za-z0-9_.-]{2,30}")||!userNames.add(name.toLowerCase(Locale.ROOT)))throw bad("旧用户名无效或大小写冲突："+name);String[] userRoles=str(u,"role",true,500).split(",");var rolesFor=new TreeSet<Long>();for(String key:userRoles){String r=role(key);if(!roleIds.containsKey(r))throw bad("旧账号引用未提供的角色："+r);rolesFor.add(roleIds.get(r));}
            long id;if(name.equalsIgnoreCase("admin")){if(!rolesFor.contains(1L))throw conflict("旧 admin 不是管理员，不能合并到目标超级管理员");id=1;}else{if(!db.queryForList("SELECT user_id FROM sys_user WHERE lower(user_name)=lower(?)",name).isEmpty())throw conflict("目标已有同名用户："+name);id=db.queryForObject("INSERT INTO sys_user(dept_id,user_name,nick_name,password,status,del_flag,create_by,create_time,remark) VALUES(100,?,?,'!','1','0',?,now(),'旧库迁移：禁用，须由管理员设置新密码后启用') RETURNING user_id",Long.class,name,display,SecurityUtils.getUsername());for(long rid:rolesFor)db.update("INSERT INTO sys_user_role(user_id,role_id) VALUES(?,?)",id,rid);}
            db.update("INSERT INTO lab_legacy_user_map(import_id,source_id,target_id) VALUES(?,?,?)",run,old,id);}
        var ids=new HashMap<Long,Long>();var currents=new HashSet<String>();for(var r:records){long old=integer(r.get("id"),"旧记录ID");if(ids.containsKey(old))throw bad("旧记录ID重复");String module=str(r,"module",true,20),title=str(r,"title",true,2000),category=str(r,"category",false,2000),data=str(r,"data",true,10000000);JsonNode payload=RecordService.object(data);String section=RecordAccess.section(module,category,payload,"");
            String created=str(r,"created_at",true,100),updated=str(r,"updated_at",true,100),deleted=str(r,"deleted_at",false,100);var createdAt=timestamp(created);var updatedAt=timestamp(updated);var deletedAt=timestamp(deleted);
            if(module.equals("quality")&&deletedAt==null&&payload.path("is_current").asString("").equals("是")&&!currents.add(section+"\n"+title))throw conflict("旧体系文件有重复当前版，未导入以免修改历史数据");
            long version=r.hasNonNull("version")?integer(r.get("version"),"旧版本"):1;if(version>Integer.MAX_VALUE)throw bad("旧记录版本超限");
            long target=db.queryForObject("INSERT INTO lab_record(module,section,title,code,status,category,owner,due_date,amount_cents,quantity_m,data,version,created_by,created_at,updated_at,deleted_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING id",Long.class,module,section,title,str(r,"code",false,2000),str(r,"status",false,2000),category,str(r,"owner",false,2000),date(str(r,"due_date",false,100)),quantity(r,"amount",2),quantity(r,"quantity",3),data,version,actor(),createdAt,updatedAt,deletedAt);ids.put(old,target);db.update("INSERT INTO lab_legacy_record_map(import_id,source_id,target_id,source_created_at,source_updated_at) VALUES(?,?,?,?,?)",run,old,target,created,updated);}
        var fileIds=new HashSet<Long>();for(var f:files){long old=integer(f.get("id"),"旧附件ID"),parent=integer(f.get("record_id"),"旧附件记录ID");if(!fileIds.add(old)||!ids.containsKey(parent))throw bad("旧附件ID重复或记录缺失");String name=str(f,"original_name",true,200),mime=str(f,"mime_type",true,120),encoded=str(f,"content",true,7_000_000);if(name.contains("/")||name.contains("\\")||name.chars().anyMatch(Character::isISOControl)||!mime.matches("[A-Za-z0-9.+-]+/[A-Za-z0-9.+-]+"))throw bad("旧附件名称或类型无效");byte[] bytes;try{bytes=Base64.getDecoder().decode(encoded);}catch(IllegalArgumentException e){throw bad("旧附件编码无效");}if(bytes.length<1||bytes.length>5*1024*1024||!Base64.getEncoder().encodeToString(bytes).equals(encoded))throw bad("旧附件为空、超过5MiB或编码无效");if(f.hasNonNull("size")&&integer(f.get("size"),"旧附件大小")!=bytes.length)throw bad("旧附件实际大小不一致");
            long id=db.queryForObject("INSERT INTO lab_record_file(record_id,original_name,mime_type,content,created_by,created_at) VALUES(?,?,?,?,?,?) RETURNING id",Long.class,ids.get(parent),name,mime,bytes,actor(),timestamp(str(f,"created_at",true,100)));db.update("INSERT INTO lab_legacy_file_map(import_id,source_id,target_id) VALUES(?,?,?)",run,old,id);}
        db.update("INSERT INTO lab_audit_event(action,entity,entity_id,user_id,display_name,detail) VALUES('IMPORT','legacy',?,?,?,?)",run,actor(),SecurityUtils.getLoginUser().getUser().getNickName(),"来源 "+source+"；仅记录、附件和角色/禁用账号，不导入库存");
        return Map.of("importId",run,"roles",roleIds.size()-1,"users",userIds.size(),"records",ids.size(),"files",fileIds.size(),"skippedPermissions",skipped,"inventoryImported",false);
    }
}
