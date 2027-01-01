package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import com.ruoyi.common.utils.SecurityUtils;
import java.util.*;

/** Rechecks enabled material-manager grants, including before replaying an idempotent write. */
final class MaterialIncidentAccess {
    private static final Set<String> REQUIRED=Set.of("materials:read","materials:issue","materials:stock:adjust","materials:amount:read");
    static void check(MaterialPosting p,boolean lock){
        for(String permission:REQUIRED)require(p.perms.hasPermi(permission));require(p.perms.hasRole("MATERIAL"));long user=actor();
        require(p.db.queryForList("SELECT user_id FROM sys_user WHERE user_id=? AND status='0' AND del_flag='0'"+(lock?" FOR SHARE":""),Long.class,user).size()==1);
        if(SecurityUtils.isAdmin())return;
        var roles=p.db.queryForList("SELECT r.role_id,r.role_key FROM sys_user_role ur JOIN sys_role r ON r.role_id=ur.role_id WHERE ur.user_id=? AND r.status='0' AND r.del_flag='0'"+(lock?" FOR SHARE":""),user);
        require(roles.stream().anyMatch(row->Set.of("material","admin").contains(String.valueOf(row.get("role_key")).toLowerCase(Locale.ROOT))));
        var actual=new HashSet<String>();for(String value:p.db.queryForList("SELECT DISTINCT m.perms FROM sys_user_role ur JOIN sys_role r ON r.role_id=ur.role_id JOIN sys_role_menu rm ON rm.role_id=r.role_id JOIN sys_menu m ON m.menu_id=rm.menu_id WHERE ur.user_id=? AND r.status='0' AND r.del_flag='0' AND m.status='0' AND m.perms IS NOT NULL",String.class,user))for(String item:value.split(","))actual.add(item.trim());
        require(actual.contains("*:*:*")||actual.containsAll(REQUIRED));
    }
}
