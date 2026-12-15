package com.ruoyi.lab.service;

import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import java.util.*;
import tools.jackson.databind.JsonNode;

/** Only the server-side record/module/section checks confer access. Navigation rows never do. */
public final class RecordAccess {
    private RecordAccess() {}
    public static final Map<String,List<String>> SECTIONS=Map.of(
        "archives",List.of("detection_records","sample_registration","method","quality","project","equipment","personnel"),
        "templates",List.of("equipment_use","sample_receipt","reagent_inout","calibration","maintenance"),
        "finance",List.of("income","expense","budget"),"assets",List.of("purchase","acceptance","filing","calibration","active","check","maintenance","abnormal","retired"),
        "materials",List.of("reagent","consumable","standard","inbound","outbound","inventory","supplier"),
        "quality",List.of("manual","procedure","instruction","form","standard"),"people",List.of("profile","training","authorization","certificate","evaluation"),
        "contracts",List.of("client","contract","project","settlement"));
    private static final Map<String,List<String>> LABELS=Map.of(
        "archives",List.of("检测记录档案","样品登记档案","检测方法档案","体系文件档案","项目资料档案","设备资料档案","人员能力档案"),
        "templates",List.of("设备使用记录","样品接收记录","试剂出入库","检定校准","维护保养"),"finance",List.of("收入","支出","预算"),
        "assets",List.of("申购","验收","建档","检定/校准","投入使用","期间核查","维护保养","异常处理","报废/处置"),
        "materials",List.of("试剂","耗材","标准品","入库管理","出库管理","库存盘点","供应商管理"),
        "quality",List.of("质量手册","程序文件","作业指导书","表单","法定标准"),"people",List.of("人员档案","培训记录","岗位授权","证书资质","能力评价"),
        "contracts",List.of("委托单位","合同","项目","结算"));
    public static boolean has(String key) {var p=SecurityUtils.getLoginUser().getPermissions();return p.contains("*:*:*")||p.contains(key);}
    public static void require(String key) {if(!has(key))throw denied();}
    public static ServiceException denied(){return new ServiceException("没有该操作或记录分区的权限",403);}
    public static boolean module(String m,String action) {
        if ("materials".equals(m)) return "read".equals(action) && has("records:read") && has("materials:read");
        if (!"assets".equals(m) && !"templates".equals(m)) return false;
        return has("records:"+action) && has("records:"+m+":"+action);
    }
    public static boolean allowed(String m,String section,JsonNode data,String action) {
        if(!module(m,action))return false;
        if(m.equals("archives")&&!SecurityUtils.getLoginUser().getUser().isAdmin()) {
            String acl=data.path("access_roles").asString("ADMIN");if(acl.isBlank())acl="ADMIN";
            var roles=new HashSet<String>();for(var r:SecurityUtils.getLoginUser().getUser().getRoles())roles.add(r.getRoleKey().toUpperCase(Locale.ROOT));
            if(Arrays.stream(acl.split(",")).map(String::strip).map(s->s.toUpperCase(Locale.ROOT)).noneMatch(s->s.equals("ALL")||roles.contains(s)))return false;
        }
        var ss=SECTIONS.get(m);String prefix="records:"+m+":";long n=ss.stream().filter(s->has(prefix+s+":"+action)).count();
        return (n==0||n==ss.size()||ss.contains(section)&&has(prefix+section+":"+action)) && (action.equals("read")||allowed(m,section,data,"read"));
    }
    public static String section(String m,String category,JsonNode data,String explicit) {
        if(!SECTIONS.containsKey(m))throw new ServiceException("无效模块",400);
        String field=switch(m){case "archives"->"archive_type";case "finance"->"direction";case "assets"->"asset_stage";case "quality"->"quality_section";default->"section";};
        String s=m.equals("contracts")?category:data.path(field).asString("");if(s.isBlank())s=data.path("section").asString("");
        if(m.equals("materials")){String flow=data.path("flow").asString("");if(!flow.isBlank()&&!flow.equals("库存台账"))s=flow.equals("退库")?"inbound":flow;else if(s.isEmpty())s=data.path("material_type").asString("");}
        int i=LABELS.get(m).indexOf(s);if(i>=0)s=SECTIONS.get(m).get(i);
        if(!explicit.isEmpty()){if(!s.isBlank()&&!explicit.equals(s))throw new ServiceException("记录分区与资料不一致",400);s=explicit;}
        if(!s.isEmpty()&&!SECTIONS.get(m).contains(s))throw new ServiceException("无效记录分区",400);return s;
    }
}
