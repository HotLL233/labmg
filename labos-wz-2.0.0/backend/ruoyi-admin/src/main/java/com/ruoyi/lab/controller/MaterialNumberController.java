package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Log;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.common.enums.BusinessType;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import java.util.*;
import java.util.regex.Pattern;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.transaction.annotation.Transactional;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@RestController
@RequestMapping("/api/lab/materials")
@PreAuthorize("@ss.hasPermi('materials:read')")
public class MaterialNumberController {
    private final JdbcTemplate db;
    private static final List<String> KINDS=List.of("catalog","request","opening","supplement");
    private static final String WRITE="@ss.hasPermi('materials:read') and @ss.hasPermi('materials:catalog') and (@ss.hasRole('admin') or @ss.hasRole('MATERIAL'))";
    private static final Pattern TOKENS=Pattern.compile("\\{(?:YYYY|MM|DD|SEQ)\\}");
    public MaterialNumberController(JdbcTemplate db) { this.db=db; }
    private Map<String,Object> view(String kind) {
        var r=db.queryForMap("SELECT kind,label,template,padding,version,updated_by AS \"actorId\",updated_at AS \"updatedAt\",last_seq+1 AS \"nextSequence\" FROM lab_number_rule WHERE kind=?",kind);
        var result=new LinkedHashMap<String,Object>(); result.put("kind",r.remove("kind")); result.put("label",r.remove("label"));
        result.put("nextSequence",r.remove("nextSequence")); result.put("dateBasis","UTC"); result.put("rule",r); return result;
    }
    @GetMapping("/numbering-rules") public AjaxResult list() { return AjaxResult.success(Map.of("items",KINDS.stream().map(this::view).toList())); }
    @GetMapping("/unit-label-rule") public AjaxResult unit() { return AjaxResult.success(view("unit")); }
    @PutMapping({"/numbering-rules/{kind:catalog|request|opening|supplement}","/unit-label-rule"})
    @PreAuthorize(WRITE) @Transactional @Log(title="修改编号规则",businessType=BusinessType.UPDATE,isSaveRequestData=false,isSaveResponseData=false)
    public AjaxResult change(@PathVariable(required=false) String kind,@RequestBody ObjectNode b) {
        String k=kind==null?"unit":kind,t=b.path("template").asString(""), reason=b.path("reason").asString("").strip();
        var p=b.path("padding"); var ver=b.path("version");
        if(!p.isIntegralNumber()||!p.canConvertToInt()||p.intValue()<1||p.intValue()>12||!ver.isIntegralNumber()||!ver.canConvertToInt()||reason.isEmpty()||reason.length()>1000
           ||t.isEmpty()||t.length()>(k.equals("unit")?100:40)||t.indexOf("{SEQ}")<0||t.indexOf("{SEQ}")!=t.lastIndexOf("{SEQ}")
           ||!TOKENS.matcher(t).replaceAll("").matches("[A-Za-z0-9._/-]*")||!k.equals("unit")&&!TOKENS.matcher(t).replaceAll("1").matches("[A-Za-z0-9].*"))
            throw new ServiceException("模板须含一个{SEQ}、只用允许的字符和日期标记，补零1至12位，并提供版本与原因",400);
        if(db.update("UPDATE lab_number_rule SET template=?,padding=?,version=version+1,updated_by=?,updated_at=now(),reason=? WHERE kind=? AND version=?",t,p.intValue(),SecurityUtils.getUserId(),reason,k,ver.intValue())!=1)
            throw new ServiceException("编号规则版本已变化",409);
        return AjaxResult.success(view(k));
    }
}
