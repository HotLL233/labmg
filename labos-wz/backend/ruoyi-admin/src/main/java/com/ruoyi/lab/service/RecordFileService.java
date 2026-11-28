package com.ruoyi.lab.service;

import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.SecurityUtils;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.node.ObjectNode;

@Service
public class RecordFileService {
    private static final int MAX=5*1024*1024;
    private final JdbcTemplate db;private final RecordService records;
    public RecordFileService(JdbcTemplate db,RecordService records){this.db=db;this.records=records;}
    private void check(long id,String action,boolean lock) {var r=records.row(id,false,lock);records.check(r,action);if(r.get("module").equals("materials"))RecordAccess.require("materials:amount:read");}
    public List<Map<String,Object>> list(long id){check(id,"read",false);return db.queryForList("SELECT id,original_name,mime_type,octet_length(content) AS size,created_at FROM lab_record_file WHERE record_id=? ORDER BY id",id);}
    private static String type(String name){int dot=name.lastIndexOf('.');if(dot<1)throw RecordService.bad("缺少附件扩展名");return switch(name.substring(dot+1).toLowerCase(Locale.ROOT)){case "jpg","jpeg"->"image/jpeg";case "png"->"image/png";case "pdf"->"application/pdf";default->throw RecordService.bad("附件仅支持JPEG、PNG或PDF");};}
    record Upload(String name,String mime,byte[] bytes) {}
    static Upload readUpload(ObjectNode b){
        String name=RecordService.text(b,"name","").strip();if(name.isEmpty()||name.length()>200||name.contains("/")||name.contains("\\")||name.codePoints().anyMatch(Character::isISOControl))throw RecordService.bad("附件文件名无效");
        String mime=type(name),declared=RecordService.text(b,"type","");if(!declared.isEmpty()&&!declared.equalsIgnoreCase(mime))throw RecordService.bad("附件类型与扩展名不匹配");
        String encoded=RecordService.text(b,"content","");if(encoded.startsWith("data:")){int i=encoded.indexOf(",");if(i<0||i>100||!encoded.substring(0,i).equalsIgnoreCase("data:"+mime+";base64"))throw RecordService.bad("附件编码类型不匹配");encoded=encoded.substring(i+1);}
        if(encoded.length()>4L*((MAX+2)/3))throw new ServiceException("单份附件最多5 MiB",413);byte[] bytes;
        try {bytes=Base64.getDecoder().decode(encoded);}catch(IllegalArgumentException e){throw RecordService.bad("无效附件编码");}
        if(bytes.length>MAX)throw new ServiceException("单份附件最多5 MiB",413);
        byte[] magic=switch(mime){case "image/jpeg"->new byte[]{(byte)255,(byte)216,(byte)255};case "image/png"->new byte[]{(byte)137,80,78,71,13,10,26,10};default->new byte[]{37,80,68,70,45};};
        if(bytes.length<=magic.length||!Arrays.equals(magic,0,magic.length,bytes,0,magic.length))throw RecordService.bad("附件内容与声明类型不符");
        return new Upload(name,mime,bytes);
    }
    static void checkQuota(Map<String,Object> count,Upload upload){
        if(((Number)count.get("n")).intValue()>=10||((Number)count.get("size")).longValue()+upload.bytes.length>3L*MAX)throw new ServiceException("每条记录最多10份附件、合计15 MiB",413);
    }
    @Transactional public Map<String,Object> add(ObjectNode b){
        var parent=b.get("record_id");if(parent==null||!parent.isIntegralNumber()||!parent.canConvertToLong()||parent.longValue()<1)throw RecordService.bad("记录编号无效");long id=parent.longValue();check(id,"write",true);
        var upload=readUpload(b);
        checkQuota(db.queryForMap("SELECT count(*) AS n,coalesce(sum(octet_length(content)),0) AS size FROM lab_record_file WHERE record_id=?",id),upload);
        long file=db.queryForObject("INSERT INTO lab_record_file(record_id,original_name,mime_type,content,created_by) VALUES(?,?,?,?,?) RETURNING id",Long.class,id,upload.name,upload.mime,upload.bytes,SecurityUtils.getUserId());records.event("UPLOAD","files",file,upload.name);return Map.of("id",file,"original_name",upload.name,"size",upload.bytes.length);
    }
    private long parent(long file){var ids=db.queryForList("SELECT record_id FROM lab_record_file WHERE id=?",Long.class,file);if(ids.isEmpty())throw new ServiceException("附件不存在",404);return ids.getFirst();}
    @Transactional(readOnly=true,isolation=org.springframework.transaction.annotation.Isolation.REPEATABLE_READ)
    public Map<String,Object> download(long file){check(parent(file),"read",false);return db.queryForMap("SELECT original_name,mime_type,content FROM lab_record_file WHERE id=?",file);}
    @Transactional public Map<String,Object> delete(long file){check(parent(file),"delete",true);if(db.update("DELETE FROM lab_record_file WHERE id=?",file)!=1)throw new ServiceException("附件不存在",404);records.event("DELETE","files",file,"");return Map.of("ok",true,"id",file);}
}
