package com.ruoyi.lab.service;

import com.ruoyi.common.exception.ServiceException;
import java.io.*;
import java.util.*;
import java.util.zip.*;
import org.apache.poi.ss.usermodel.*;
import org.apache.poi.ss.util.CellRangeAddressList;
import org.apache.poi.ss.util.CellReference;
import org.apache.poi.xssf.usermodel.XSSFWorkbook;
import org.springframework.dao.DataIntegrityViolationException;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Isolation;
import org.springframework.transaction.annotation.Transactional;
import tools.jackson.databind.node.JsonNodeFactory;
import tools.jackson.databind.node.ObjectNode;

@Service
public class MaterialWorkbookService {
    private static final int LIMIT=5000, MAX_FILE=5*1024*1024;
    private static final List<String> HEAD=List.of("物资名称","规格","单位","物资分类","管理方式","物资备注","CAS号","纯度／浓度","储存条件","SDS链接","证书编号","标准值","标准值单位","不确定度","溯源信息");
    private static final List<String> KEYS=List.of("name","spec","unit","categoryName","trackingMode","remark","casNumber","purity","storageConditions","sdsUrl","certificateNo","standardValue","standardValueUnit","uncertainty","traceability");
    private static final List<String> OLD_CODE=List.of("物资编码","物资名称","规格","单位","物资分类","管理方式");
    private final JdbcTemplate db; private final MaterialCatalogService catalog;
    public MaterialWorkbookService(JdbcTemplate db,MaterialCatalogService catalog) { this.db=db;this.catalog=catalog; }
    private static ServiceException bad(String s) { return new ServiceException(s,400); }
    public static class RowErrors extends RuntimeException {
        public final List<Map<String,Object>> errors;
        RowErrors(List<Map<String,Object>> errors) { super("导入未保存，请修正错误行后重试");this.errors=List.copyOf(errors); }
    }
    private static Map<String,Object> issue(int row,int col,String field,String message) {
        return Map.of("sheet","物资信息","row",row,"column",CellReference.convertNumToColString(col),"field",field,"message",message);
    }
    static byte[] contents(ObjectNode input) {
        String name=input.path("name").asString("").toLowerCase(Locale.ROOT), data=input.path("content").asString("");
        if(!name.endsWith(".xlsx")||data.isEmpty()||data.length()>4L*((MAX_FILE+2)/3)) throw bad("请选择不超过5 MiB的.xlsx文件");
        byte[] bytes;try{bytes=Base64.getDecoder().decode(data);}catch(IllegalArgumentException e){throw bad("工作簿编码无效");}
        if(bytes.length>MAX_FILE) throw bad("工作簿超过5 MiB");
        // Bound the expanded package before an in-memory OOXML workbook is constructed.
        try(var zip=new ZipInputStream(new ByteArrayInputStream(bytes))) {
            var paths=new HashSet<String>();byte[] buf=new byte[8192];long total=0;int count=0;
            for(ZipEntry entry;(entry=zip.getNextEntry())!=null;) {
                String p=entry.getName(),lower=p.toLowerCase(Locale.ROOT);
                if(++count>2000||!paths.add(p)||p.startsWith("/")||p.contains("\\")||Arrays.asList(p.split("/")).contains("..")||lower.contains("vbaproject")||lower.startsWith("xl/externallinks/")) throw bad("工作簿含不支持的部件");
                for(int n;(n=zip.read(buf))!=-1;){total+=n;if(total>48L*1024*1024)throw bad("解压后的工作簿过大");}
            }
            if(!paths.contains("xl/workbook.xml")||!paths.contains("[Content_Types].xml")) throw bad("不是有效的.xlsx工作簿");
        }catch(IOException e){throw bad("工作簿压缩包无效");}
        return bytes;
    }
    private record Entry(int row,ObjectNode values,List<String> headers) {}
    private List<Entry> parse(ObjectNode input) {
        byte[] bytes=contents(input);var entries=new ArrayList<Entry>();var errors=new ArrayList<Map<String,Object>>();
        var categories=new HashMap<String,Long>();for(var c:db.queryForList("SELECT id,name FROM lab_material_category WHERE active")) categories.put((String)c.get("name"),(Long)c.get("id"));
        try(var wb=new XSSFWorkbook(new ByteArrayInputStream(bytes))) {
            if(wb.isMacroEnabled()||!wb.getExternalLinksTable().isEmpty())throw bad("不接受宏或外部工作簿链接");
            Sheet sheet=wb.getSheet("物资信息");if(sheet==null||sheet.getRow(0)==null||sheet.getLastRowNum()>LIMIT)throw bad("缺少物资信息工作表，或数据超过5000行");
            var fmt=new DataFormatter(Locale.ROOT);var head=new ArrayList<String>();Row header=sheet.getRow(0);
            if(header.getLastCellNum()>HEAD.size()||header.getLastCellNum()<5)throw bad("物资信息表头列数错误");
            for(int j=0;j<header.getLastCellNum();j++)head.add(fmt.formatCellValue(header.getCell(j)).strip());
            if(!(head.equals(HEAD)||head.equals(HEAD.subList(0,10))||head.equals(HEAD.subList(0,6))||head.equals(HEAD.subList(0,5))||head.equals(OLD_CODE)))throw bad("物资信息表头或列顺序不匹配");
            for(Sheet s:wb) for(Row r:s) for(Cell c:r) if(c.getCellType()==CellType.FORMULA) {
                if(s!=sheet)throw bad("工作簿不得包含单元格公式");
                int col=c.getColumnIndex();errors.add(issue(r.getRowNum()+1,col,col<head.size()?head.get(col):"表外列","不接受单元格公式"));
            }
            for(int i=1;i<=sheet.getLastRowNum();i++) {
                Row row=sheet.getRow(i);if(row==null)continue;
                boolean present=false;for(Cell c:row) if(!fmt.formatCellValue(c).isBlank()){present=true;break;}if(!present)continue;
                if(row.getLastCellNum()>head.size()){errors.add(issue(i+1,head.size(),"表外列","存在未声明的列"));continue;}
                ObjectNode obj=JsonNodeFactory.instance.objectNode();
                for(int j=0;j<head.size();j++) {
                    String label=head.get(j);String v=fmt.formatCellValue(row.getCell(j)).strip();
                    try {
                        if(label.equals("物资编码")){if(!v.matches("[A-Za-z0-9][A-Za-z0-9._/-]{0,63}"))throw bad("编码格式无效");obj.put("code",v);continue;}
                        String key=KEYS.get(HEAD.indexOf(label));
                        if(key.equals("categoryName")) {
                            if(v.isEmpty()) {
                                if(db.queryForList("SELECT id FROM lab_material WHERE name=? AND specification=? AND unit=? AND category_id IS NULL",obj.path("name").asString(""),obj.path("spec").asString(""),obj.path("unit").asString("")).isEmpty())throw bad("请选择已登记的物资分类");
                                obj.putNull("categoryId");
                            } else {Long id=categories.get(v);if(id==null)throw bad("物资分类不存在或已停用");obj.put("categoryId",id);}
                        } else if(key.equals("trackingMode")){if(!Set.of("数量","逐件").contains(v))throw bad("管理方式须为数量或逐件");obj.put(key,v.equals("数量")?"quantity":"unit");}
                        else {
                            obj.put(key,v);
                            // 002 allowed empty specifications. A round-trip may match such a row, never create one.
                            if(!(key.equals("spec") && v.isEmpty() && !db.queryForList("SELECT id FROM lab_material WHERE name=? AND specification='' AND unit=?",obj.path("name").asString(""),fmt.formatCellValue(row.getCell(head.indexOf("单位"))).strip()).isEmpty()))
                                MaterialCatalogService.validateImportText(key,obj.get(key));
                        }
                    }catch(ServiceException e){errors.add(issue(i+1,j,label,e.getMessage()));}
                }
                entries.add(new Entry(i+1,obj,head));
            }
            if(!errors.isEmpty())throw new RowErrors(errors);if(entries.isEmpty())throw bad("工作表没有数据行");
        }catch(RowErrors|ServiceException e){throw e;}catch(IOException|RuntimeException e){throw bad("无法读取.xlsx工作簿");}
        return entries;
    }
    @Transactional public Map<String,Object> importRows(ObjectNode input) {
        var entries=parse(input);int created=0;
        for(var e:entries) {
            try {if(Boolean.TRUE.equals(catalog.createRow(e.values,true).get("created")))created++;}
            catch(MaterialCatalogService.ImportConflict ex) {
                String label=ex.key.equals("code")?"物资编码":HEAD.get(KEYS.indexOf(ex.key));
                throw new RowErrors(List.of(issue(e.row,Math.max(0,e.headers.indexOf(label)),label,ex.getMessage())));
            }
            catch(ServiceException|DataIntegrityViolationException ex) {
                boolean code=e.values.hasNonNull("code");int col=0;
                throw new RowErrors(List.of(issue(e.row,col,code?"物资编码":"物资名称",ex instanceof ServiceException?ex.getMessage():"编码或主档资料与已有登记冲突")));
            }
        }
        return Map.of("created",created,"skipped",entries.size()-created);
    }
    private static void line(Sheet s,int index,List<?> values,CellStyle style) {
        Row r=s.createRow(index); for(int i=0;i<values.size();i++){Object v=values.get(i);if(v==null||v.toString().isEmpty())continue;var c=r.createCell(i,CellType.STRING);c.setCellValue(v.toString());if(style!=null)c.setCellStyle(style);}
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public byte[] workbook(boolean template,String q,Long categoryId,String active,String tracking) {
        try(var wb=new XSSFWorkbook();var out=new ByteArrayOutputStream()) {
            var s=wb.createSheet("物资信息");s.createFreezePane(1,1);s.setDisplayGridlines(false);
            var style=wb.createCellStyle();var font=wb.createFont();font.setBold(true);font.setColor(IndexedColors.WHITE.getIndex());style.setFont(font);style.setFillForegroundColor(IndexedColors.DARK_BLUE.getIndex());style.setFillPattern(FillPatternType.SOLID_FOREGROUND);style.setAlignment(HorizontalAlignment.CENTER);
            line(s,0,HEAD,style);for(int i=0;i<HEAD.size();i++)s.setColumnWidth(i,(i==0||i==8||i==9||i==14?36:20)*256);
            var ids=new ArrayList<Object>();int n=1;
            if(!template) for(int page=1;;page++) {
                var data=catalog.list(page,200,q,categoryId,active,tracking);int total=((Number)data.get("total")).intValue();
                if(total>LIMIT)throw new ServiceException("最多导出5000条，请缩小筛选",413);
                for(Object item:(List<?>)data.get("items")) {Map<?,?> m=(Map<?,?>)item;ids.add(m.get("id"));var values=new ArrayList<Object>();for(String k:KEYS)values.add(k.equals("trackingMode")?("unit".equals(m.get(k))?"逐件":"数量"):m.get(k));line(s,n++,values,null);}
                if(n-1>=total)break;
            }
            var cat=wb.createSheet("分类参考");line(cat,0,List.of("物资分类"),style);cat.setColumnWidth(0,32*256);
            var names=db.queryForList("SELECT name FROM lab_material_category WHERE active ORDER BY id LIMIT 5000",String.class);
            for(int i=0;i<names.size();i++)line(cat,i+1,List.of(names.get(i)),null);
            var helper=s.getDataValidationHelper();if(!names.isEmpty()){Name list=wb.createName();list.setNameName("CatalogCategories");list.setRefersToFormula("'分类参考'!$A$2:$A$"+(names.size()+1));s.addValidationData(helper.createValidation(helper.createFormulaListConstraint("CatalogCategories"),new CellRangeAddressList(1,LIMIT,3,3)));}
            s.addValidationData(helper.createValidation(helper.createExplicitListConstraint(new String[]{"数量","逐件"}),new CellRangeAddressList(1,LIMIT,4,4)));
            if(!template&&!ids.isEmpty()) {
                var opening=wb.createSheet("开封资料");line(opening,0,List.of("物资编码","批次或单件","批号或永久码","开封日期","开封后有效期（原文）"),style);for(int i=0;i<5;i++)opening.setColumnWidth(i,30*256);
                var dateStyle=wb.createCellStyle();dateStyle.setDataFormat(wb.createDataFormat().getFormat("yyyy-mm-dd"));
                String in=String.join(",",Collections.nCopies(ids.size(),"?"));int row=1;
                for(boolean units:List.of(false,true)){String t=units?"lab_stock_unit u JOIN lab_stock s ON s.id=u.stock_id":"lab_stock s";String alias=units?"u":"s";
                    var rows=db.queryForList("SELECT m.code,"+(units?"u.code":"s.batch")+" AS ident,"+alias+".opened_date::text AS d,"+alias+".opened_expiry AS e FROM "+t+" JOIN lab_material m ON m.id=s.material_id WHERE m.id IN ("+in+") AND ("+alias+".opened_date IS NOT NULL OR "+alias+".opened_expiry IS NOT NULL) ORDER BY "+alias+".id LIMIT 5001",ids.toArray());
                    if(row-1+rows.size()>LIMIT)throw new ServiceException("开封明细超过5000条，请缩小筛选",413);
                    for(var r:rows){line(opening,row,Arrays.asList(r.get("code"),units?"单件":"批次",r.get("ident"),null,r.get("e")),null);
                        if(r.get("d")!=null){var dateCell=opening.getRow(row).createCell(3);dateCell.setCellValue(java.time.LocalDate.parse(r.get("d").toString()));dateCell.setCellStyle(dateStyle);}row++;}
                }
            }
            wb.write(out);return out.toByteArray();
        }catch(IOException e){throw new IllegalStateException("导出失败",e);}
    }
}
