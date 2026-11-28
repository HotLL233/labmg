package com.ruoyi.lab.service;

import com.ruoyi.common.constant.CacheConstants;
import com.ruoyi.common.core.domain.entity.SysUser;
import com.ruoyi.common.core.domain.model.LoginUser;
import com.ruoyi.common.core.redis.RedisCache;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import com.ruoyi.system.service.ISysUserService;
import java.nio.charset.StandardCharsets;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.*;
import org.springframework.transaction.support.TransactionSynchronization;
import org.springframework.transaction.support.TransactionSynchronizationManager;
import tools.jackson.databind.JsonNode;
import tools.jackson.databind.node.ObjectNode;

@Service
public class LabAccountService {
    private static final Set<String> ASSIGNABLE_ROLES=Set.of("LAB_MANAGER","MATERIAL","COMMON");
    private final JdbcTemplate db;private final ISysUserService users;private final RedisCache redis;private final RecordService audit;
    public LabAccountService(JdbcTemplate db,ISysUserService users,RedisCache redis,RecordService audit){this.db=db;this.users=users;this.redis=redis;this.audit=audit;}
    public static class Validation extends RuntimeException {public final List<Map<String,Object>> errors;Validation(List<Map<String,Object>> e){super("人员账号导入未保存，请检查错误行");errors=List.copyOf(e);}}
    private static final class Field extends RuntimeException {final String key;Field(String k,String msg){super(msg);key=k;}}
    private static Field fail(String k,String msg){return new Field(k,msg);}
    private static String str(JsonNode row,String k,String def){if(!row.has(k))return def;var n=row.get(k);if(!n.isString())throw fail(k,"字段须为文本");return n.stringValue();}
    private List<Map<String,Object>> roles(long id){return db.queryForList("SELECT r.role_id,r.role_key FROM sys_user_role ur JOIN sys_role r ON r.role_id=ur.role_id WHERE ur.user_id=? AND r.del_flag='0' ORDER BY r.role_sort,r.role_id",id);}
    private void checkTarget(long id) {
        if(id==1||id==SecurityUtils.getUserId())throw new ServiceException("不允许在此修改系统管理员或当前账号",403);
    }
    private Map<String,Object> view(long id,String name,String nick,String status,List<String> rk) {return Map.of("id",id,"username",name,"display_name",nick,"role",String.join(",",rk),"roles",rk,"active",status.equals("0"),"status",status);}
    public List<Map<String,Object>> list(){var scoped=users.selectUserList(new SysUser());if(scoped.isEmpty())return List.of();var byId=new HashMap<Long,List<String>>();for(var u:scoped)byId.put(u.getUserId(),new ArrayList<>());
        for(var r:db.queryForList("SELECT ur.user_id,r.role_key FROM sys_user_role ur JOIN sys_role r ON r.role_id=ur.role_id WHERE r.del_flag='0' ORDER BY r.role_sort,r.role_id")){var keys=byId.get((Long)r.get("user_id"));if(keys!=null)keys.add((String)r.get("role_key"));}
        return scoped.stream().map(u->view(u.getUserId(),u.getUserName(),u.getNickName(),u.getStatus(),byId.get(u.getUserId()))).toList();}
    private List<String> splitRoles(JsonNode b){var input=b.get("roles");if(input!=null){if(!input.isArray())throw fail("role","角色须为列表");var out=new ArrayList<String>();for(var v:input){if(!v.isString())throw fail("role","角色代码无效");out.add(v.stringValue().strip());}return out;}
        return Arrays.stream(str(b,"role","").strip().split("[,，、;；\\s]+" )).filter(x->!x.isBlank()).toList();}
    private record Change(Long id,String name,String nick,String password,String status,Long roleId){}
    private Change prepare(Long id,ObjectNode b,boolean importing){
        String name=str(b,"username","").strip();if(name.length()<2||name.length()>30||name.codePoints().anyMatch(Character::isISOControl))throw fail("username","登录账号须为2至30字符");
        db.queryForList("SELECT pg_advisory_xact_lock(hashtextextended(lower(?),29))",name);
        var found=db.queryForList("SELECT user_id,user_name,nick_name,status FROM sys_user WHERE lower(user_name)=lower(?) AND del_flag='0' FOR UPDATE",name);
        if(importing&&!found.isEmpty())id=(long)found.getFirst().get("user_id");
        if(id!=null){checkTarget(id);if(found.size()!=1||!Objects.equals(found.getFirst().get("user_id"),id)||!name.equals(found.getFirst().get("user_name")))throw fail("username","账号不存在或不允许改名");}
        else if(!found.isEmpty())throw fail("username","登录账号已存在");
        String nick=str(b,"display_name",id==null?name:found.getFirst().get("nick_name").toString()).strip();if(nick.isEmpty()||nick.length()>30)throw fail("display_name","人员姓名须为1至30字符");
        String pw=str(b,"password","");if(id==null||!pw.isEmpty())if(pw.isBlank()||pw.length()<5||pw.length()>64||pw.getBytes(StandardCharsets.UTF_8).length>72)throw fail("password","密码须为5至64字符且UTF-8不超过72字节");
        String status=str(b,"status",id==null?"0":(String)found.getFirst().get("status"));if(b.has("active")){if(!b.get("active").isBoolean())throw fail("status","启用状态无效");status=b.get("active").booleanValue()?"0":"1";}if(!Set.of("0","1").contains(status))throw fail("status","启用状态无效");
        Long roleId=null;
        if(id==null||b.has("roles")||b.has("role")){
            var selected=b.has("roles")||b.has("role")?splitRoles(b):List.of("common");
            if(selected.size()!=1)throw fail("role","每个账号请选择一个角色");
            String key=selected.getFirst().toUpperCase(Locale.ROOT);
            if(!ASSIGNABLE_ROLES.contains(key))throw fail("role","请选择实验室主任、物资管理员或普通角色");
            var matches=db.queryForList("SELECT role_id FROM sys_role WHERE upper(role_key)=? AND del_flag='0' AND status='0' FOR SHARE",Long.class,key);
            if(matches.size()!=1)throw fail("role","角色不存在或已停用");
            roleId=matches.getFirst();
        }
        return new Change(id,name,nick,pw,status,roleId);
    }
    private Map<String,Object> apply(Change c,Set<Long> invalidate){long id;
        if(c.id==null){id=db.queryForObject("INSERT INTO sys_user(dept_id,user_name,nick_name,password,status,pwd_update_date,create_by,create_time) VALUES(?,?,?,?,?,now(),?,now()) RETURNING user_id",Long.class,SecurityUtils.getDeptId(),c.name,c.nick,SecurityUtils.encryptPassword(c.password),c.status,SecurityUtils.getUsername());}
        else {id=c.id;db.update("UPDATE sys_user SET nick_name=?,status=?,update_by=?,update_time=now() WHERE user_id=?",c.nick,c.status,SecurityUtils.getUsername(),id);
            if(!c.password.isEmpty())db.update("UPDATE sys_user SET password=?,pwd_update_date=now() WHERE user_id=?",SecurityUtils.encryptPassword(c.password),id);invalidate.add(id);}
        if(c.roleId!=null)db.update("INSERT INTO sys_user_role(user_id,role_id) VALUES(?,?) ON CONFLICT (user_id) DO UPDATE SET role_id=EXCLUDED.role_id",id,c.roleId);
        audit.event(c.id==null?"CREATE":"UPDATE","users",id,c.name+"；状态="+(c.status.equals("0")?"启用":"停用")+(c.roleId!=null?"；已设置角色":"")+(!c.password.isEmpty()?"；已设置密码":""));return view(id,c.name,c.nick,c.status,roles(id).stream().map(r->(String)r.get("role_key")).toList());}
    static void afterCommit(Runnable r){TransactionSynchronizationManager.registerSynchronization(new TransactionSynchronization(){@Override public void afterCommit(){r.run();}});}
    private void revokeNow(Set<Long> ids){var keys=redis.keys(CacheConstants.LOGIN_TOKEN_KEY+"*");if(keys==null)throw new ServiceException("无法核对账号会话，请稍后重试",503);for(var k:keys){LoginUser u=redis.getCacheObject(k);if(u!=null&&ids.contains(u.getUserId()))redis.deleteObject(k);}}
    private void revoke(Set<Long> ids){if(ids.isEmpty())return;
        // Revoke before commit so an unavailable cache aborts the account change; repeat after commit for concurrent logins.
        revokeNow(ids);afterCommit(()->revokeNow(ids));
    }
    @Transactional public Map<String,Object> save(Long id,ObjectNode b){try{if(id!=null&&!b.has("username")){checkTarget(id);var names=db.queryForList("SELECT user_name FROM sys_user WHERE user_id=? AND del_flag='0'",String.class,id);if(names.isEmpty())throw new ServiceException("账号不存在",404);b=b.deepCopy();b.put("username",names.getFirst());}
        var ids=new HashSet<Long>();var result=apply(prepare(id,b,false),ids);revoke(ids);return result;
        }catch(Field e){throw new ServiceException(e.getMessage(),400);}}
    @Transactional public Map<String,Object> delete(long id){
        checkTarget(id);
        var rows=db.queryForList("SELECT user_name FROM sys_user WHERE user_id=? AND del_flag='0' FOR UPDATE",String.class,id);
        if(rows.isEmpty())throw new ServiceException("账号不存在或已删除",404);
        db.update("UPDATE sys_user SET del_flag='2',status='1',update_by=?,update_time=now() WHERE user_id=?",SecurityUtils.getUsername(),id);
        audit.event("DELETE","users",id,rows.getFirst()+"；账号已删除，历史记录保留");
        revoke(Set.of(id));return Map.of("ok",true);
    }
    @Transactional public Map<String,Object> importRows(ObjectNode b){var rs=b.get("rows");if(rs==null||!rs.isArray()||rs.size()<1||rs.size()>200)throw new ServiceException("每批须为1至200行",400);
        var changes=new ArrayList<Change>();var errors=new ArrayList<Map<String,Object>>();var seen=new HashSet<String>();int i=1;
        for(var r:rs){i++;try{if(!r.isObject())throw fail("username","无效账号行");var c=prepare(null,(ObjectNode)r,true);if(!seen.add(c.name.toLowerCase(Locale.ROOT)))throw fail("username","本批账号重复");changes.add(c);}
            catch(Field|ServiceException ex){String key=ex instanceof Field f?f.key:"username";int row=r.path("sourceRow").asInt(i);String col=r.path("sourceColumns").path(key).asString(Map.of("username","A","display_name","B","role","C","password","D").getOrDefault(key,"A"));if(!col.matches("[A-Z]{1,3}"))col="A";
                errors.add(Map.of("row",row>0?row:i,"column",col,"field",Map.of("username","登录账号","display_name","人员姓名","role","角色","password","密码").getOrDefault(key,key),"message",ex.getMessage()));}}
        if(!errors.isEmpty())throw new Validation(errors);var invalid=new HashSet<Long>();int created=0;
        for(var c:changes){apply(c,invalid);if(c.id==null)created++;}revoke(invalid);return Map.of("created",created,"updated",changes.size()-created);}
    public byte[] export(){var out=new StringBuilder("\ufeff\"登录账号\",\"人员姓名\",\"角色\"\r\n");for(var row:list())out.append(csv(row.get("username"))).append(',').append(csv(row.get("display_name"))).append(',').append(csv(row.get("role"))).append("\r\n");return out.toString().getBytes(StandardCharsets.UTF_8);}
    private static String csv(Object v){String s=Objects.toString(v,"");if(s.matches("(?s)^[\\s\\p{Cntrl}]*[=+@\\-＝＋－＠].*")||!s.isEmpty()&&Character.isISOControl(s.charAt(0)))s="'"+s;return "\""+s.replace("\"","\"\"")+"\"";}
}
