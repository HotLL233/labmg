package com.ruoyi.lab.service;

import com.alibaba.fastjson2.JSON;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import com.ruoyi.lab.domain.MaterialInput;
import java.math.*;
import java.nio.charset.StandardCharsets;
import java.security.*;
import java.util.*;
import java.util.function.Supplier;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

@Service
public class MaterialService {
    private final JdbcTemplate db;
    public MaterialService(JdbcTemplate db) { this.db = db; }
    private static ServiceException conflict(String message) { return new ServiceException(message, 409); }
    private static long actor() { return SecurityUtils.getUserId(); }
    public boolean manager() {
        var p=SecurityUtils.getLoginUser().getPermissions();
        return p.contains("*:*:*") || p.contains("materials:receive") || p.contains("materials:issue") || p.contains("materials:receipt:review") || p.contains("materials:receipt:close") || p.contains("materials:receipt:reverse") || p.contains("materials:receipt:withdraw");
    }
    Object once(String key,String route,Object input,Supplier<Object> work) {
        UUID uuid;
        try { uuid=UUID.fromString(key); } catch(Exception e) { throw new ServiceException("请提供 UUID 幂等请求号",400); }
        // Serialize only the same actor/key; receipt/stock locks below serialize conflicting quantities.
        db.queryForList("SELECT pg_advisory_xact_lock(hashtextextended(?,0))",actor()+":"+uuid);
        String digest;
        try { digest=HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest((route+"\n"+JSON.toJSONString(input)).getBytes(StandardCharsets.UTF_8))); }
        catch(NoSuchAlgorithmException e) { throw new IllegalStateException(e); }
        var prior=db.queryForList("SELECT digest,response::text AS response FROM lab_idempotency WHERE actor_id=? AND key=?",actor(),uuid);
        if(!prior.isEmpty()) {
            if(!digest.equals(prior.getFirst().get("digest"))) throw conflict("相同请求号不能用于不同操作或内容");
            return JSON.parse((String)prior.getFirst().get("response"));
        }
        Object result=work.get();
        db.update("INSERT INTO lab_idempotency(actor_id,key,digest,response) VALUES(?,?,?,?::jsonb)",actor(),uuid,digest,JSON.toJSONString(result,com.alibaba.fastjson2.JSONWriter.Feature.WriteNulls));
        return result;
    }
}
