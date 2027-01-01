package com.ruoyi.lab.service;

import com.alibaba.fastjson2.JSONObject;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.math.BigDecimal;
import java.net.URI;
import java.util.*;
import org.apache.poi.ss.usermodel.*;
import org.apache.poi.ss.util.CellRangeAddress;
import org.apache.poi.xssf.usermodel.XSSFWorkbook;

/** The ten-column Art paper and the archival detail sheet are two views of the same fixed revision. */
public final class MaterialRequestPaper {
    private MaterialRequestPaper() {}
    private static final String[] COLUMNS={"序号","物资名称／规格","单位","申报量","申报厂家","区域／仓库","用途","核对","本次实到","备注"};
    private static void row(Sheet sheet,int index,CellStyle style,Object... values) {
        var r=sheet.createRow(index);
        for(int i=0;i<values.length;i++){
            var cell=r.createCell(i); Object value=values[i];if(style!=null)cell.setCellStyle(style);
            if(value instanceof BigDecimal v && v.stripTrailingZeros().precision()<=15)cell.setCellValue(v.doubleValue());
            else if(value instanceof BigDecimal v)cell.setCellValue(v.toPlainString());
            else if(value!=null&&!value.toString().isEmpty())cell.setCellValue(value.toString()); // Deliberately string, never formula.
        }
    }
    private static String join(Object a,Object b){return String.join("\n",Objects.toString(a,""),Objects.toString(b,"")).strip();}
    private static String checkLink(String value,long id,int revision){
        if(value.isEmpty())return "";
        try {var u=URI.create(value);String h=Objects.toString(u.getHost(),"").toLowerCase(Locale.ROOT);
            if(value.length()<=2048 && Set.of("https","http").contains(u.getScheme()) && u.getRawUserInfo()==null && u.getRawQuery()==null && "/".equals(u.getRawPath())
                && h.contains(".")&&!h.endsWith(".")&&!h.equals("0.0.0.0")&&!h.startsWith("127.")&&!h.startsWith("[")&&!h.endsWith(".localhost")&&!h.endsWith(".internal")&&!h.endsWith(".invalid")
                && ("material-original="+id+"&revision="+revision).equals(u.getRawFragment()))return value;
        }catch(IllegalArgumentException ignored){}
        throw MaterialRequestService.bad("原单链接须对应本单的固定修订与可访问的站点根地址");
    }
    /** Summarise only the same linked catalog and matching requirements; keep unlinked items separate. */
    public static byte[] departmentSummary(Map<String,Object> request) throws IOException {
        Object raw=request.get("items");if(!(raw instanceof List<?> lines)||lines.size()>5000)throw MaterialRequestService.bad("申报明细超过导出上限或格式无效");
        var groups=new LinkedHashMap<List<String>,BigDecimal>();
        for(Object entry:lines){if(!(entry instanceof Map<?,?> line))throw MaterialRequestService.bad("申报明细无效");
            String identity=line.get("catalogId")==null?"unlinked:"+line.get("id"):"catalog:"+line.get("catalogId");
            var key=List.of(identity,Objects.toString(line.get("name"),""),Objects.toString(line.get("spec"),""),Objects.toString(line.get("unit"),""),Objects.toString(line.get("manufacturer"),""),Objects.toString(line.get("regionName"),""),Objects.toString(line.get("warehouse"),""),Objects.toString(line.get("purchaseCode"),""));
            var qty=BigDecimal.valueOf(((Number)line.get("qtyM")).longValue(),3);groups.merge(key,qty,BigDecimal::add);
        }
        try(var book=new XSSFWorkbook();var out=new ByteArrayOutputStream()){
            var summary=book.createSheet("汇总报送");var detail=book.createSheet("原始填报明细");
            var style=book.createCellStyle();var font=book.createFont();font.setBold(true);style.setFont(font);
            row(summary,0,style,"物资名称","规格","单位","汇总数量","厂家要求","区域","仓库","物资身份","公司存货编码");
            int i=1;for(var group:groups.entrySet()){var k=group.getKey();row(summary,i++,null,k.get(1),k.get(2),k.get(3),group.getValue(),k.get(4),k.get(5),k.get(6),k.get(0).startsWith("unlinked:")?"未关联，单独列出":k.get(0),k.getLast());}
            row(detail,0,style,"填报人","物资名称","规格","单位","数量","厂家要求","区域","仓库","用途","公司存货编码");
            i=1;for(Object entry:lines){var line=(Map<?,?>)entry;row(detail,i++,null,line.get("authorName"),line.get("name"),line.get("spec"),line.get("unit"),BigDecimal.valueOf(((Number)line.get("qtyM")).longValue(),3),line.get("manufacturer"),line.get("regionName"),line.get("warehouse"),line.get("purpose"),line.get("purchaseCode"));}
            for(var sheet:List.of(summary,detail)){sheet.createFreezePane(0,1);for(int c=0;c<10;c++)sheet.setColumnWidth(c,20*256);}
            book.write(out);return out.toByteArray();
        }
    }
    public static byte[] workbook(JSONObject snapshot,String viewUrl) throws IOException {
        int revision=snapshot.getIntValue("revision");var link=checkLink(viewUrl,snapshot.getLongValue("id"),revision);
        try(var book=new XSSFWorkbook();var out=new ByteArrayOutputStream()){
            var sheet=book.createSheet("十列核对单");var info=book.createSheet("申报单信息");var details=book.createSheet("申报明细");var instructions=book.createSheet("填写说明");
            var cell=book.createCellStyle();cell.setWrapText(true);cell.setVerticalAlignment(VerticalAlignment.CENTER);
            cell.setBorderBottom(BorderStyle.THIN);cell.setBorderTop(BorderStyle.THIN);cell.setBorderLeft(BorderStyle.THIN);cell.setBorderRight(BorderStyle.THIN);
            var head=book.createCellStyle();head.cloneStyleFrom(cell);head.setFillForegroundColor(IndexedColors.GREY_25_PERCENT.getIndex());head.setFillPattern(FillPatternType.SOLID_FOREGROUND);
            var font=book.createFont();font.setBold(true);head.setFont(font);head.setAlignment(HorizontalAlignment.CENTER);
            var title=book.createCellStyle();var big=book.createFont();big.setBold(true);big.setFontHeightInPoints((short)15);title.setFont(big);title.setAlignment(HorizontalAlignment.CENTER);
            row(sheet,0,title,"物资申报核对单 · "+snapshot.getString("no")+" · r"+revision);row(sheet,1,null,snapshot.getString("title"));
            row(sheet,2,null,"申报人："+snapshot.getString("creatorName")+"　提交日期："+snapshot.getString("submittedAt").substring(0,10));
            row(sheet,3,null,"第______次到货　到货日期：____________　验收人：____________");for(int r=0;r<4;r++)sheet.addMergedRegion(new CellRangeAddress(r,r,0,9));
            row(sheet,4,head,(Object[])COLUMNS);sheet.getRow(0).setHeightInPoints(25);
            row(info,0,head,"单号","主题","说明","修订版","创建人","提交时间","原单查看链接");row(info,1,null,snapshot.get("no"),snapshot.get("title"),snapshot.get("description"),revision,snapshot.get("creatorName"),snapshot.get("submittedAt"),link);
            row(details,0,head,"核对√","本次实到","备注","物资名称","规格","单位","申报数量","厂家","分类","归属区域","仓库","用途","填报人","物资编码","公司存货编码");
            int n=0;for(var l:snapshot.getJSONArray("items").toJavaList(JSONObject.class)){
                n++;var qty=BigDecimal.valueOf(l.getLongValue("qtyM"),3).stripTrailingZeros();var wh=l.getString("warehouseName");
                row(sheet,n+4,cell,n,join(l.get("name"),l.get("spec")),l.get("unit"),qty,l.getString("manufacturer").isEmpty()?"未指定":l.get("manufacturer"),join(l.get("regionName"),wh),l.getString("purpose").isEmpty()?"—":l.get("purpose"),"□",null,null);
                sheet.getRow(n+4).setHeightInPoints(38);row(details,n,null,null,null,null,l.get("name"),l.get("spec"),l.get("unit"),qty,l.get("manufacturer"),l.get("categoryName"),l.get("regionName"),wh,l.get("purpose"),l.get("authorName"),l.get("code"),l.get("purchaseCode"));
            }
            row(instructions,0,head,"说明");row(instructions,1,null,"这是固定申报版本，不含当前验收进度或金额。纸面勾选与填写不会自动入库。");
            int[] widths={6,25,7,10,16,17,16,7,12,18};for(int i=0;i<10;i++)sheet.setColumnWidth(i,widths[i]*256);
            sheet.setDisplayGridlines(false);sheet.createFreezePane(0,5);sheet.setRepeatingRows(new CellRangeAddress(4,4,-1,-1));
            sheet.getPrintSetup().setPaperSize(PrintSetup.A4_PAPERSIZE);sheet.getPrintSetup().setLandscape(true);sheet.setFitToPage(true);sheet.getPrintSetup().setFitWidth((short)1);sheet.getPrintSetup().setFitHeight((short)0);
            book.setPrintArea(0,0,9,0,4+n);book.write(out);return out.toByteArray();
        }
    }
}
