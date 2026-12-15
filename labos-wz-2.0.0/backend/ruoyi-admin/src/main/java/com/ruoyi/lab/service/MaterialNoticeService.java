package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;

import com.alibaba.fastjson2.JSON;
import java.net.URI;
import java.net.URLEncoder;
import java.net.http.*;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.*;
import java.time.*;
import java.util.*;
import javax.crypto.Cipher;
import javax.crypto.Mac;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.SecretKeySpec;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Service;
import tools.jackson.databind.node.ObjectNode;

@Service
public class MaterialNoticeService {
    private static final int DIGEST_LIMIT=200;
    private static final String HOOK="https://oapi.dingtalk.com/robot/send?access_token=";
    private final JdbcTemplate db;
    private final MaterialWatchService watch;
    private final SecretKeySpec encryptionKey;
    private final SecureRandom random=new SecureRandom();
    private final HttpClient client=HttpClient.newBuilder().connectTimeout(Duration.ofSeconds(5)).followRedirects(HttpClient.Redirect.NEVER).build();

    public MaterialNoticeService(JdbcTemplate db,MaterialWatchService watch,@Value("${token.secret}") String deploymentSecret) throws NoSuchAlgorithmException {
        this.db=db;this.watch=watch;
        encryptionKey=new SecretKeySpec(MessageDigest.getInstance("SHA-256").digest(("labos/dingtalk/"+deploymentSecret).getBytes(StandardCharsets.UTF_8)),"AES");
    }

    public List<Map<String,Object>> inbox(){
        return db.queryForList("""
            SELECT to_char(n.month,'YYYY-MM') AS month,n.created_at::text AS "createdAt",n.item_count AS total,n.items::text AS items,
                   (r.user_id IS NOT NULL) AS read,n.robot_state AS "robotState"
            FROM lab_material_watch_notice n LEFT JOIN lab_material_watch_read r ON r.month=n.month AND r.user_id=?
            ORDER BY n.month DESC LIMIT 24
            """,actor()).stream().peek(row->{
                var items=JSON.parseArray(row.get("items").toString());
                int total=((Number)row.get("total")).intValue();
                row.put("items",items);
                row.put("storedCount",items.size());
                row.put("hasMore",total>items.size());
            }).toList();
    }

    public void markRead(String month){
        final LocalDate date;
        try{date=YearMonth.parse(month).atDay(1);}catch(java.time.DateTimeException failure){throw bad("通知月份无效");}
        db.update("INSERT INTO lab_material_watch_read(month,user_id) SELECT month,? FROM lab_material_watch_notice WHERE month=? ON CONFLICT DO NOTHING",actor(),date);
    }

    public Map<String,Object> robot(ObjectNode body){
        if(!body.path("enabled").isBoolean()||(body.has("clear")&&!body.path("clear").isBoolean()))throw bad("通知渠道开关无效");
        boolean enabled=body.get("enabled").booleanValue(),clear=body.path("clear").asBoolean(false);
        String webhook=text(body,"webhook",200,true),secret=text(body,"secret",180,true);
        if(clear&&(enabled||!webhook.isEmpty()||!secret.isEmpty()))throw bad("请停用渠道后清除凭证");
        String token=webhook.isEmpty()?null:hookToken(webhook);
        if(!secret.isEmpty()&&!secret.matches("SEC[A-Za-z0-9_-]{8,177}"))throw bad("钉钉机器人加签密钥格式无效");
        var saved=db.queryForMap("SELECT robot_token,robot_secret FROM lab_material_watch_settings WHERE id=1");
        String encryptedToken=clear?null:token==null?(String)saved.get("robot_token"):encrypt(token);
        String encryptedSecret=clear?null:secret.isEmpty()?(String)saved.get("robot_secret"):encrypt(secret);
        if(enabled&&(encryptedToken==null||encryptedSecret==null))throw bad("启用前请填写钉钉 Webhook 和加签密钥");
        if(db.update("UPDATE lab_material_watch_settings SET robot_enabled=?,robot_token=?,robot_secret=?,version=version+1 WHERE id=1 AND version=?",
            enabled,encryptedToken,encryptedSecret,integer(body.get("version"),"配置版本"))!=1)throw conflict("配置已修改，请刷新");
        return watch.settings();
    }

    static String hookToken(String webhook){
        if(!webhook.startsWith(HOOK)||!webhook.substring(HOOK.length()).matches("[A-Za-z0-9_-]{16,128}"))throw bad("仅接受钉钉自定义机器人的官方 HTTPS Webhook");
        return webhook.substring(HOOK.length());
    }

    static String signature(long timestamp,String secret) throws GeneralSecurityException {
        Mac mac=Mac.getInstance("HmacSHA256");
        mac.init(new SecretKeySpec(secret.getBytes(StandardCharsets.UTF_8),"HmacSHA256"));
        return URLEncoder.encode(Base64.getEncoder().encodeToString(mac.doFinal((timestamp+"\n"+secret).getBytes(StandardCharsets.UTF_8))),StandardCharsets.UTF_8);
    }

    private String encrypt(String value){
        try{
            byte[] iv=new byte[12];random.nextBytes(iv);
            var cipher=Cipher.getInstance("AES/GCM/NoPadding");cipher.init(Cipher.ENCRYPT_MODE,encryptionKey,new GCMParameterSpec(128,iv));
            byte[] data=cipher.doFinal(value.getBytes(StandardCharsets.UTF_8));
            return Base64.getEncoder().encodeToString(ByteBuffer.allocate(iv.length+data.length).put(iv).put(data).array());
        }catch(GeneralSecurityException failure){throw new IllegalStateException("通知渠道加密失败");}
    }

    private String decrypt(String value) throws GeneralSecurityException {
        byte[] bytes=Base64.getDecoder().decode(value);
        var cipher=Cipher.getInstance("AES/GCM/NoPadding");cipher.init(Cipher.DECRYPT_MODE,encryptionKey,new GCMParameterSpec(128,bytes,0,12));
        return new String(cipher.doFinal(bytes,12,bytes.length-12),StandardCharsets.UTF_8);
    }

    public void testRobot(){
        if(!deliver("LabOS 通知中心：钉钉机器人连接测试"))throw bad("钉钉未确认接收，请检查渠道密钥、机器人状态和服务网络");
    }

    private boolean deliver(String message){
        var config=db.queryForMap("SELECT robot_token,robot_secret FROM lab_material_watch_settings WHERE id=1");
        if(config.get("robot_token")==null||config.get("robot_secret")==null)return false;
        try{
            String token=decrypt((String)config.get("robot_token")),secret=decrypt((String)config.get("robot_secret"));
            long timestamp=System.currentTimeMillis();
            var url=URI.create(HOOK+token+"&timestamp="+timestamp+"&sign="+signature(timestamp,secret));
            String body=JSON.toJSONString(Map.of("msgtype","text","text",Map.of("content",message)));
            var request=HttpRequest.newBuilder(url).timeout(Duration.ofSeconds(8)).header("Content-Type","application/json")
                .POST(HttpRequest.BodyPublishers.ofString(body)).build();
            var result=client.send(request,HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8));
            return result.statusCode()==200&&result.body().length()<16384&&Objects.equals(JSON.parseObject(result.body()).getInteger("errcode"),0);
        }catch(InterruptedException failure){Thread.currentThread().interrupt();return false;}
        catch(java.io.IOException|GeneralSecurityException|RuntimeException failure){return false;}
    }

    @Scheduled(fixedDelay=60000,initialDelay=15000)
    public void dispatch(){dispatchAt(ZonedDateTime.now(MaterialWatchService.ZONE));}

    void dispatchAt(ZonedDateTime now){
        var cfg=db.queryForMap("SELECT push_enabled,push_day,push_time,near_days,robot_enabled FROM lab_material_watch_settings WHERE id=1");
        if(!Boolean.TRUE.equals(cfg.get("push_enabled")))return;
        LocalDate today=now.toLocalDate();YearMonth month=YearMonth.from(today);
        var planned=month.atDay(Math.min((Integer)cfg.get("push_day"),month.lengthOfMonth())).atTime(((java.sql.Time)cfg.get("push_time")).toLocalTime());
        if(now.toLocalDateTime().isBefore(planned)||db.queryForObject("SELECT count(*) FROM lab_material_watch_notice WHERE month=?",Long.class,month.atDay(1))!=0)return;
        var result=watch.warnings(today,month.atEndOfMonth().plusDays((Integer)cfg.get("near_days")),1,DIGEST_LIMIT,false,true);
        int total=Math.toIntExact((Long)result.get("total"));
        boolean robot=total>0&&Boolean.TRUE.equals(cfg.get("robot_enabled"));
        int inserted=db.update("INSERT INTO lab_material_watch_notice(month,item_count,items,robot_state) VALUES(?,?,?::jsonb,?) ON CONFLICT DO NOTHING",
            month.atDay(1),total,JSON.toJSONString(result.get("items")),robot?"sending":"off");
        if(inserted==1&&robot){
            var content=new StringBuilder("LabOS 库存预警 · ").append(month).append("\n共 ").append(total).append(" 项，请在 LabOS 通知中心处理。");
            var items=(List<?>)result.get("items");
            boolean truncated=total>items.size();
            for(Object value:items){
                var row=(Map<?,?>)value;
                String line="\n"+(Boolean.TRUE.equals(row.get("expired"))?"[已到期] ":"")+row.get("name")+" "+row.get("spec")+" · "+Objects.toString(row.get("location"),"")+" · "+Objects.toString(row.get("reminderOn"),Objects.toString(row.get("dueOn"),"待核对"));
                if(content.length()+line.length()>620){truncated=true;break;}
                content.append(line);
            }
            if(truncated)content.append("\n……其余预警请登录 LabOS 通知中心查看");
            db.update("UPDATE lab_material_watch_notice SET robot_state=? WHERE month=?",deliver(content.toString())?"sent":"failed",month.atDay(1));
        }
    }
}
