package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.*;
import com.ruoyi.common.exception.ServiceException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.*;
import java.util.*;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.*;
import tools.jackson.databind.node.ObjectNode;

@Service
public class MaterialAttachmentService {
    static final int MAX=5*1024*1024;
    private final MaterialPosting p;private final JdbcTemplate db;private final MaterialRequestService requests;
    public MaterialAttachmentService(MaterialPosting p,MaterialRequestService requests){this.p=p;this.db=p.db;this.requests=requests;}
    record File(String name,String mime,byte[] bytes,String hash){}
    private static final String META="id,name,mime_type AS \"mimeType\",sha256,octet_length(content) AS size,created_at::text AS \"createdAt\",actor_id AS \"actorId\"";
    static List<Map<String,Object>> requestFiles(JdbcTemplate db,long id){return db.queryForList("SELECT "+META+" FROM lab_material_attachment WHERE request_id=? AND active ORDER BY id",id);}
    private static void limit(String msg){throw new ServiceException(msg,413);}
    private static boolean signature(String mime,byte[] v){int n=v.length;if(mime.equals("application/pdf"))return n>=13 && new String(v,0,8,StandardCharsets.US_ASCII).matches("%PDF-(1\\.[0-9]|2\\.0)")&&new String(v,Math.max(0,n-1024),Math.min(n,1024),StandardCharsets.US_ASCII).stripTrailing().endsWith("%%EOF");
        var data=ByteBuffer.wrap(v);if(mime.equals("image/png")){if(n<45||data.getLong(0)!=0x89504E470D0A1A0AL||data.getInt(8)!=13||data.getInt(12)!=0x49484452||data.getInt(16)<=0||data.getInt(20)<=0)return false;boolean image=false;
            for(int at=8;at<=n-12;){int len=data.getInt(at),kind=data.getInt(at+4);if(len<0||len>n-at-12)return false;at+=12+len;if(kind==0x49444154&&len>0)image=true;if(kind==0x49454e44)return image&&len==0&&at==n;}return false;}
        if(n<12||data.getShort(0)!=(short)0xffd8||data.getShort(n-2)!=(short)0xffd9)return false;boolean dims=false;
        for(int at=2;at<n-4;){if((v[at++]&255)!=255)return false;while(at<n-2&&(v[at]&255)==255)at++;int k=v[at++]&255;if(at>n-2)return false;int len=Short.toUnsignedInt(data.getShort(at));if(len<2||len>n-at)return false;if(k>=0xc0&&k<=0xcf&&k!=0xc4&&k!=0xc8&&k!=0xcc&&len>=8)dims=data.getShort(at+3)!=0&&data.getShort(at+5)!=0;if(k==0xda)return dims;at+=len;}return false;
    }
    static File file(ObjectNode b){String name=text(b,"name",200,false),mime=text(b,"mimeType",80,false);if(name.contains("/")||name.contains("\\")||name.chars().anyMatch(Character::isISOControl))throw bad("附件文件名无效");
        String ext=name.substring(name.lastIndexOf('.')+1).toLowerCase(Locale.ROOT);if(name.lastIndexOf('.')<1||!mime.equals(Map.of("png","image/png","jpg","image/jpeg","jpeg","image/jpeg","pdf","application/pdf").get(ext)))throw bad("附件仅支持类型、扩展名一致的 JPEG、PNG、PDF");
        var encoded=b.get("content");if(encoded==null||!encoded.isString())throw bad("需要附件内容");String str=encoded.stringValue();if(str.length()>4*((MAX+2)/3))limit("单份最多5 MiB");byte[] bytes;
        try{bytes=Base64.getDecoder().decode(str);}catch(IllegalArgumentException e){throw bad("无效的附件编码");}if(bytes.length>MAX)limit("单份最多5 MiB");if(!signature(mime,bytes)||!Base64.getEncoder().encodeToString(bytes).equals(str))throw bad("文件内容不符合声明类型或编码无效");
        try{return new File(name,mime,bytes,HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(bytes)));}catch(NoSuchAlgorithmException e){throw new IllegalStateException(e);}}
    private long insert(File f,Long doc,Long request,Long receipt){return db.queryForObject("INSERT INTO lab_material_attachment(document_id,request_id,receipt_id,name,mime_type,content,sha256,actor_id) VALUES(?,?,?,?,?,?,?,?) RETURNING id",Long.class,doc,request,receipt,f.name,f.mime,f.bytes,f.hash,actor());}
    private long receiptOrder(long event){return number(p.one("SELECT l.request_id FROM lab_receipt e JOIN lab_request_line l ON l.id=e.line_id WHERE e.id=?",event).get("request_id"));}
    private Map<String,Object> arrival(long id,boolean lock){p.allow("materials:amount:read");var a=p.one("SELECT id,request_id AS \"requestId\",request_revision AS \"requestRevision\",status,document_version AS \"documentVersion\",operator_name AS \"actorName\",created_at::text AS \"createdAt\" FROM lab_arrival WHERE id=?"+(lock?" FOR UPDATE":""),id);requests.detail(number(a.get("requestId")));if(!"approved".equals(a.get("status")))throw conflict("到货通过复核后才可办理资料");return a;}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> documents(long id){var a=arrival(id,false);var versions=db.queryForList("SELECT d.id,d.version,d.reason,d.created_at::text AS \"createdAt\",u.nick_name AS \"actorName\" FROM lab_arrival_document d JOIN sys_user u ON u.user_id=d.actor_id WHERE d.arrival_id=? ORDER BY d.version DESC",id);
        for(var v:versions)v.put("files",db.queryForList("SELECT "+META+" FROM lab_material_attachment WHERE document_id=? ORDER BY id",v.get("id")));return Map.of("arrival",a,"version",a.get("documentVersion"),"versions",versions);}
    @Transactional public Object save(long id,ObjectNode b){p.allow("materials:receive");p.allow("materials:amount:read");var a=arrival(id,true);var version=b.get("version");if(version==null||!version.isIntegralNumber()||!version.canConvertToInt()||version.intValue()<0)throw bad("须提供资料版本");int v=version.intValue();String reason=text(b,"reason",1000,v==0);var items=b.get("files");if(items==null||!items.isArray()||items.isEmpty()||items.size()>10)throw bad("每版清单须有1至10份");
        int total=0;var files=new ArrayList<File>();var digests=new ArrayList<List<String>>();for(var it:items){if(!(it instanceof ObjectNode obj))throw bad("附件格式无效");var f=file(obj);total+=f.bytes.length;if(total>3*MAX)limit("整版附件总计最多15 MiB");files.add(f);digests.add(List.of(f.name,f.mime,f.hash));}
        return p.mutations.once(text(b,"requestIdempotencyKey",36,false),"docs/"+id,List.of(v,reason,digests),()->{if(v!=number(a.get("documentVersion")))throw conflict("到货资料版本已变化");long doc=db.queryForObject("INSERT INTO lab_arrival_document(arrival_id,version,reason,actor_id) VALUES(?,?,?,?) RETURNING id",Long.class,id,v+1,reason,actor());for(var f:files)insert(f,doc,null,null);db.update("UPDATE lab_arrival SET document_version=? WHERE id=?",v+1,id);return documents(id);});}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> attachments(String kind,long id){if(kind.equals("requests")){requests.detail(id);return Map.of("items",requestFiles(db,id));}p.allow("materials:amount:read");requests.detail(receiptOrder(id));return Map.of("items",db.queryForList("SELECT "+META+" FROM lab_material_attachment WHERE receipt_id=? AND active ORDER BY id",id));}
    @Transactional public Object attach(String kind,long id,ObjectNode b){boolean ord=kind.equals("requests");String reason=null;
        if(ord)reason=requests.attachmentEdit(id,b);else{p.allow("materials:receive");p.allow("materials:amount:read");requests.detail(receiptOrder(id));p.one("SELECT id FROM lab_receipt WHERE id=? FOR UPDATE",id);text(b,"reason",1000,false);}var f=file(b);String column=ord?"request_id":"receipt_id";var usage=p.one("SELECT count(*) AS n,coalesce(sum(octet_length(content)),0) AS used FROM lab_material_attachment WHERE "+column+"=? AND active",id);if(number(usage.get("n"))>=10||number(usage.get("used"))+f.bytes.length>3L*MAX)limit("附件数或总大小超限");
        long fid=insert(f,null,ord?id:null,ord?null:id);if(ord)requests.changed(id,reason);return Map.of("attachment",Map.of("id",fid,"name",f.name));}
    @Transactional public Object remove(long fid,ObjectNode b){var f=p.one("SELECT request_id,active FROM lab_material_attachment WHERE id=?",fid);if(f.get("request_id")==null)throw new ServiceException("记账附件及历史资料不能移除",403);long id=number(f.get("request_id"));String reason=requests.attachmentEdit(id,b);if(db.update("UPDATE lab_material_attachment SET active=false WHERE id=? AND active",fid)==1)requests.changed(id,reason);return Map.of("id",fid);}
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ) public Map<String,Object> download(long fid){var f=p.one("SELECT request_id,receipt_id,document_id,active FROM lab_material_attachment WHERE id=?",fid);if(!Boolean.TRUE.equals(f.get("active")))throw new ServiceException("附件已移除",404);
        if(f.get("request_id")!=null)requests.detail(number(f.get("request_id")));else if(f.get("receipt_id")!=null){p.allow("materials:amount:read");requests.detail(receiptOrder(number(f.get("receipt_id"))));}
        else arrival(number(p.one("SELECT arrival_id FROM lab_arrival_document WHERE id=?",f.get("document_id")).get("arrival_id")),false);return p.one("SELECT name,mime_type,content FROM lab_material_attachment WHERE id=?",fid);}
}
