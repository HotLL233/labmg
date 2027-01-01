package com.ruoyi.lab.service;

import static com.ruoyi.lab.service.MaterialRequestService.number;

import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.framework.web.service.PermissionService;
import java.io.*;
import java.math.BigDecimal;
import java.util.*;
import java.util.function.Function;
import org.apache.poi.ss.usermodel.*;
import org.apache.poi.ss.util.CellRangeAddress;
import org.apache.poi.xssf.usermodel.XSSFWorkbook;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.*;

@Service
public class MaterialReportService {
    private final MaterialRequestService requests;private final MaterialReceiptService receipts;private final MaterialIssueService issues;private final MaterialStockService stock;private final PermissionService perms;
    public MaterialReportService(MaterialRequestService requests,MaterialReceiptService receipts,MaterialIssueService issues,MaterialStockService stock,PermissionService perms){this.requests=requests;this.receipts=receipts;this.issues=issues;this.stock=stock;this.perms=perms;}
    private static ServiceException bad(String s){return new ServiceException(s,400);}
    private static void limit(boolean b){if(b)throw new ServiceException("导出记录过多，请缩小筛选范围",413);}
    @SuppressWarnings("unchecked") private static List<Map<String,Object>> collect(Function<Map<String,String>,Map<String,Object>> query,Map<String,String> f,int max){
        var filter=new HashMap<>(f);filter.put("pageSize","200");var all=new ArrayList<Map<String,Object>>();long total;
        for(int page=1;;page++){filter.put("page",Integer.toString(page));var r=query.apply(filter);total=((Number)r.get("total")).longValue();limit(total>max);var items=(List<Map<String,Object>>)r.get("items");all.addAll(items);if(all.size()>=total)break;if(items.isEmpty())throw new ServiceException("导出期间数据发生变化，请重新查询",409);}
        return all;
    }
    private static Object v(Map<?,?> row,String key){return row.get(key);}
    private static String requestState(Map<?,?> row){String value=Objects.toString(row.get("reviewState"),Objects.toString(row.get("status"),""));return switch(value){case "draft"->"草稿";case "pending_review"->"待复核";case "review_approved"->"审核通过 · 待提交";case "returned"->"已退回";case "submitted"->"已提交";case "cancelled"->"已取消";default->value;};}
    private static String name(String code){return MaterialDictionaryService.warehouseName(Objects.toString(code,""));}
    private static BigDecimal scaled(Object value,int places){return value==null?null:BigDecimal.valueOf(((Number)value).longValue(),places);}
    private static Object money(Map<?,?> row){return Boolean.TRUE.equals(row.get("amountPending"))?"待补":scaled(row.get("amountCents"),2);}
    private static void line(Sheet sheet,int index,CellStyle style,Object... values){Row row=sheet.createRow(index);for(int i=0;i<values.length;i++){Object value=values[i];if(value==null)continue;Cell cell=row.createCell(i);if(style!=null)cell.setCellStyle(style);
        if(value instanceof BigDecimal n&&n.stripTrailingZeros().precision()<=15)cell.setCellValue(n.doubleValue());else if(value instanceof Number n&&n.toString().replace("-","").length()<=15)cell.setCellValue(n.doubleValue());
        else {String text=value.toString();if(text.length()>32767)throw new ServiceException("单元格内容超出Excel上限，请缩小数据后导出",413);cell.setCellValue(text);}}
    }
    private static Sheet sheet(Workbook book,String name,CellStyle style,List<String> headers){var s=book.createSheet(name);line(s,0,style,headers.toArray());s.createFreezePane(0,1);for(int i=0;i<headers.size();i++)s.setColumnWidth(i,(i==0?20:22)*256);return s;}
    public record PaperOption(String key,String label){}
    public record Paper(String title,String no,int revision,String source,List<PaperOption> options,List<String> facts,
                        List<String> columns,List<Integer> widths,List<List<Object>> rows,List<String> signatures,boolean landscape){}

    private static String value(Map<?,?> row,String key,String fallback){String text=Objects.toString(row.get(key),"");return text.isBlank()?fallback:text;}
    private static String description(Map<?,?> row){return (value(row,"name","")+"\n"+value(row,"spec","")).strip();}
    private static String businessDate(Object raw){String date=Objects.toString(raw,"");return date.length()<10?date:date.substring(0,10);}
    private static String purchaseNote(Map<?,?> item){String maker=value(item,"manufacturer","");return ((maker.isEmpty()?"":"厂家要求："+maker+"\n")+value(item,"purpose","")).strip();}
    private static String receiptNote(Map<String,Object> event){
        String note=value(event,"rejectedReason",value(event,"note",""));
        return Boolean.TRUE.equals(event.get("reversed"))?("已撤销／冲正\n"+note).strip():note;
    }
    private static String receiptLineKey(Map<String,Object> event){
        return event.get("arrivalId")==null?"receipt:"+event.get("id"):"arrival:"+event.get("arrivalId")+":"+event.get("itemId");
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public Paper paper(long id,int revision,String kind,String source){
        if(!Set.of("request","acceptance","purchase").contains(kind)||revision<1)throw bad("单据类型或固定修订无效");
        var current=requests.detail(id);
        if(revision>((Number)current.get("revision")).intValue())throw bad("申报修订不存在");
        var sources=kind.equals("acceptance")?receipts.paperSources(id):List.<Map<String,Object>>of();
        if(source.equals("latest"))source=sources.isEmpty()?"blank":String.valueOf(sources.getFirst().get("key"));
        final String selection=source;
        boolean summary=kind.equals("acceptance")&&selection.equals("summary");
        var selected=sources.stream().filter(row->selection.equals(row.get("key"))).findFirst().orElse(null);
        if(!selection.equals("blank")&&selected==null&&!summary)throw bad("该验收记录不属于本申报单，或尚未完成复核");
        int fixed=summary?((Number)current.get("revision")).intValue():selected==null?revision:((Number)selected.get("revision")).intValue();
        var snapshot=requests.fixedPaper(id,fixed);var items=snapshot.getJSONArray("items").toJavaList(com.alibaba.fastjson2.JSONObject.class);
        limit(items.size()>5000);
        String no=snapshot.getString("no"), applicant=value(snapshot,"creatorName","未记录");
        var facts=new ArrayList<>(List.of("申报单号："+no+"　·　r"+fixed));
        var rows=new ArrayList<List<Object>>();
        if(kind.equals("purchase")){
            facts.add("申报日期："+businessDate(snapshot.get("submittedAt")));
            for(var item:items)rows.add(List.of(value(item,"purchaseCode","未匹配"),value(item,"name",""),value(item,"spec",""),scaled(item.get("qtyM"),3),value(item,"unit",""),purchaseNote(item)));
            return new Paper("物资采购单",no,fixed,selection,List.of(),facts,List.of("公司存货编码","物资名称","规格","需求数量","单位","采购说明"),List.of(20,24,20,12,8,37),rows,List.of(),false);
        }
        facts.add("申报主题："+value(snapshot,"title",""));
        facts.add("申报人："+applicant+"　　申报日期："+businessDate(snapshot.get("submittedAt")));
        if(kind.equals("request")){
            String reviewer=value(snapshot,"reviewApprovedName",value(current,"reviewApprovedName",""));
            Object approved=snapshot.containsKey("reviewApprovedAt")?snapshot.get("reviewApprovedAt"):current.get("reviewApprovedAt");
            if(approved!=null)facts.add("审核人："+(reviewer.isBlank()?"未记录":reviewer)+"　　审核日期："+businessDate(approved));
            if(!value(snapshot,"description","").isEmpty())facts.add("申报说明："+snapshot.getString("description"));
            for(var item:items)rows.add(List.of(rows.size()+1,description(item),value(item,"unit",""),scaled(item.get("qtyM"),3),value(item,"purpose","")));
            return new Paper("物资申报单",no,fixed,selection,List.of(),facts,List.of("序号","物资名称／规格","单位","申报数量","用途"),List.of(7,38,9,14,46),rows,List.of("申报人签字：________________　日期：____________","审核人签字：________________　日期：____________"),false);
        }
        if(selected==null&&(!summary||sources.isEmpty())){
            facts.add("待填版 · 未登记实际验收");
            facts.add("验收填写人：________________　　复核人：________________");
            for(var item:items)rows.add(List.of(description(item),value(item,"unit",""),"","","","","","","",""));
        }else{
            if(summary){
                facts.add("按申报单汇总已复核到货及历史验收；冲正行不计入合格数量。");
                facts.add("验收填写人："+receiptPeople(sources,"operator")+"　　复核人："+receiptPeople(sources,"reviewer"));
            }else{
                facts.add(String.valueOf(selected.get("label")));
                facts.add("验收填写人："+value(selected,"operator","未记录")+"　　复核人："+value(selected,"reviewer","未记录"));
            }
            var byItem=new LinkedHashMap<String,Map<String,Object>>();var rejects=new HashMap<String,Map<String,Object>>();
            for(var event:receipts.paperEvents(id,selection)){
                String item=receiptLineKey(event);
                if(event.get("type").equals("rejection")){rejects.put(item,event);byItem.putIfAbsent(item,event);}
                else byItem.put(item,event);
            }
            for(var entry:byItem.entrySet()){
                var event=entry.getValue();var snap=(Map<?,?>)event.get("snapshot");var rejection=rejects.get(entry.getKey());
                long accepted=((Number)event.get("qtyM")).longValue(),rejected=rejection==null?0:((Number)rejection.get("rejectedQtyM")).longValue();
                String wh=name((String)snap.get("warehouse"));
                String notes=receiptNote(event);
                if(rejection!=null&&rejection!=event)notes=(notes+"\n"+receiptNote(rejection)).strip();
                long qualified=summary&&Boolean.TRUE.equals(event.get("reversed"))?0:accepted;
                rows.add(List.of(description(snap),value(snap,"unit",""),value(event,"date",""),scaled(accepted+rejected,3),scaled(qualified,3),scaled(rejected,3),value(event,"batch",""),accepted==0?"未入库":wh.isBlank()?"未记录":wh,accepted==0?"—":value(event,"location","未记录"),notes));
            }
        }
        var options=sources.stream().map(row->new PaperOption(String.valueOf(row.get("key")),String.valueOf(row.get("label")))).toList();
        return new Paper("物资验收单",no,fixed,selection,options,facts,List.of("物资名称／规格","单位","验收日期","实到","合格","拒收","批号","实际仓库","存放位置","备注"),List.of(27,7,15,8,8,8,15,13,24,23),rows,List.of(),true);
    }
    private static String receiptPeople(List<Map<String,Object>> sources,String key){
        var names=sources.stream().map(row->value(row,key,"")).filter(person->!person.isBlank()).distinct().toList();
        return names.isEmpty()?"未记录":String.join("、",names);
    }

    public static byte[] paperWorkbook(Paper paper){
        try(var book=new XSSFWorkbook();var out=new ByteArrayOutputStream()){
            var sheet=book.createSheet(paper.title());int last=paper.columns().size()-1,index=0;
            var body=book.createCellStyle();body.setWrapText(true);body.setVerticalAlignment(VerticalAlignment.TOP);
            body.setBorderTop(BorderStyle.THIN);body.setBorderRight(BorderStyle.THIN);body.setBorderBottom(BorderStyle.THIN);body.setBorderLeft(BorderStyle.THIN);
            var head=book.createCellStyle();head.cloneStyleFrom(body);var bold=book.createFont();bold.setBold(true);head.setFont(bold);
            head.setFillForegroundColor(IndexedColors.GREY_25_PERCENT.getIndex());head.setFillPattern(FillPatternType.SOLID_FOREGROUND);
            var title=book.createCellStyle();var large=book.createFont();large.setBold(true);large.setFontHeightInPoints((short)16);title.setFont(large);
            var text=book.createCellStyle();text.setWrapText(true);
            line(sheet,index,title,paper.title());sheet.addMergedRegion(new CellRangeAddress(index,index,0,last));sheet.getRow(index++).setHeightInPoints(25);
            for(String fact:paper.facts()){
                line(sheet,index,text,fact);sheet.addMergedRegion(new CellRangeAddress(index,index,0,last));
                sheet.getRow(index++).setHeightInPoints(Math.min(250,18*(1+fact.length()/65+fact.chars().filter(c->c=='\n').count())));
            }
            int header=index;
            line(sheet,index++,head,paper.columns().toArray());
            for(var row:paper.rows()){
                line(sheet,index,body,row.toArray());int lines=2;
                for(int column=0;column<row.size();column++){
                    int wrapped=0;
                    for(String part:row.get(column).toString().split("\n"))wrapped+=1+part.length()*2/Math.max(1,paper.widths().get(column));
                    lines=Math.max(lines,wrapped);
                }
                sheet.getRow(index++).setHeightInPoints(Math.min(250,14*(lines+1)));
            }
            for(String signature:paper.signatures()){line(sheet,index,text,signature);sheet.addMergedRegion(new CellRangeAddress(index,index,0,last));sheet.getRow(index++).setHeightInPoints(28);}
            for(int column=0;column<=last;column++)sheet.setColumnWidth(column,paper.widths().get(column)*256);
            sheet.setDisplayGridlines(false);sheet.createFreezePane(0,header+1);sheet.setRepeatingRows(new CellRangeAddress(header,header,-1,-1));
            sheet.getPrintSetup().setPaperSize(PrintSetup.A4_PAPERSIZE);sheet.getPrintSetup().setLandscape(paper.landscape());sheet.setFitToPage(true);sheet.getPrintSetup().setFitWidth((short)1);sheet.getPrintSetup().setFitHeight((short)0);
            book.setPrintArea(0,0,last,0,index-1);book.write(out);return out.toByteArray();
        }catch(IOException e){throw new IllegalStateException("无法生成打印单据",e);}
    }
    @Transactional(readOnly=true,isolation=Isolation.REPEATABLE_READ)
    public byte[] workbook(Map<String,String> input){if(!perms.hasPermi("materials:read")||!perms.hasPermi("materials:export"))throw new ServiceException("没有物资导出权限",403);
        String type=input.getOrDefault("type","");if(!Set.of("requests","issues","stock").contains(type))throw bad("报表类型无效");String version=input.getOrDefault("version","current");if(!Set.of("current","original").contains(version)||!type.equals("requests")&&!version.equals("current"))throw bad("报表版本无效");if(!type.equals("requests")&&input.containsKey("requestId"))throw bad("此报表不接受申报单筛选");
        if(!input.getOrDefault("from","").isEmpty()&&!input.getOrDefault("to","").isEmpty()&&input.get("from").compareTo(input.get("to"))>0)throw bad("开始日期不得晚于结束日期");boolean amount=perms.hasPermi("materials:amount:read");
        try(var book=new XSSFWorkbook();var out=new ByteArrayOutputStream()){
            var style=book.createCellStyle();var font=book.createFont();font.setBold(true);style.setFont(font);style.setFillForegroundColor(IndexedColors.GREY_25_PERCENT.getIndex());style.setFillPattern(FillPatternType.SOLID_FOREGROUND);
            if(type.equals("requests"))writeRequests(book,style,input,version,amount);else if(type.equals("issues"))writeIssues(book,style,input,amount);else writeStock(book,style,input,amount);
            var notes=sheet(book,"填写说明",style,List.of("说明"));line(notes,1,null,"此文件为查询报表。数值和库存以系统记录为准；原单按固定版本生成，不会自动入库。");line(notes,2,null,"金额待补的库存批次不包含在库存导入明细中，补价后需重新导出。");book.write(out);return out.toByteArray();
        }catch(IOException e){throw new IllegalStateException("无法生成报表",e);}
    }
    @SuppressWarnings("unchecked") private void writeRequests(Workbook book,CellStyle style,Map<String,String> f,String version,boolean amount){
        var orders=collect(requests::list,f,1000);var header=sheet(book,"申报单信息",style,List.of("单号","主题","说明","状态","修订版","创建人","提交时间"));var lines=sheet(book,"申报明细",style,List.of("单号","物资编码","名称","分类","规格","单位","归属区域","仓库","申报数量","用途","填报人","厂家","物资信息状态"));
        var eventHeads=new ArrayList<>(List.of("事件ID","类型","申报修订版","物资编码","名称","分类","区域","仓库","合格数量","拒收数量","结案数量"));if(amount)eventHeads.add("合格总金额（元）");eventHeads.addAll(List.of("原因","日期","规格","单位","厂家","备注","批号","有效期","验收人","验收时间","到货登记ID"));var events=sheet(book,"验收流水",style,eventHeads);var revisions=sheet(book,"修订记录",style,List.of("申报单ID","修订版","修改原因","操作人","时间","修改前快照","修改后快照"));int h=1,l=1,e=1,z=1;
        for(var order:orders){long id=((Number)order.get("id")).longValue();var current=requests.detail(id);Map<?,?> paper=current;if(version.equals("original")&&((Number)current.get("revision")).intValue()>0)paper=(Map<?,?>)requests.snapshot(id,1).get("snapshot");
            line(header,h++,null,v(paper,"no"),v(paper,"title"),v(paper,"description"),requestState(paper),v(paper,"revision"),v(paper,"creatorName"),v(paper,"submittedAt"));
            for(var obj:(List<?>)paper.get("items")){var item=(Map<?,?>)obj;limit(l>5000);line(lines,l++,null,v(paper,"no"),v(item,"code"),v(item,"name"),v(item,"categoryName"),v(item,"spec"),v(item,"unit"),v(item,"regionName"),name((String)v(item,"warehouse")),scaled(v(item,"qtyM"),3),v(item,"purpose"),v(item,"authorName"),v(item,"manufacturer"),v(item,"catalogId")==null?"待关联":"已关联");}
            for(int page=1;;page++){var data=receipts.events(id,null,page,200);var rows=(List<Map<String,Object>>)data.get("items");for(var ev:rows){limit(e>5000);var snap=(Map<?,?>)ev.get("snapshot");var values=new ArrayList<>(Arrays.asList(v(ev,"id"),v(ev,"type"),v(ev,"requestRevision"),v(snap,"code"),v(snap,"name"),v(snap,"categoryName"),v(snap,"regionName"),name((String)v(snap,"warehouse")),scaled(v(ev,"qtyM"),3),scaled(v(ev,"rejectedQtyM"),3),scaled(v(ev,"closedQtyM"),3)));if(amount)values.add(money(ev));values.addAll(Arrays.asList(v(ev,"reason"),v(ev,"date"),v(snap,"spec"),v(snap,"unit"),v(ev,"manufacturer"),v(ev,"note"),v(ev,"batch"),v(ev,"expiryDate"),v(ev,"actorName"),v(ev,"createdAt"),v(ev,"arrivalId")));line(events,e++,null,values.toArray());}if((long)page*200>=((Number)data.get("total")).longValue())break;if(rows.isEmpty())throw new ServiceException("事件分页不一致",409);}
            var history=(List<Map<String,Object>>)requests.history(id).get("revisions");for(var rev:history){limit(z>5000);line(revisions,z++,null,id,v(rev,"revision"),v(rev,"reason"),v(rev,"actorName"),v(rev,"createdAt"),com.alibaba.fastjson2.JSON.toJSONString(v(rev,"before")),com.alibaba.fastjson2.JSON.toJSONString(v(rev,"after")));}
        }
    }
    private void writeIssues(Workbook book,CellStyle style,Map<String,String> filters,boolean amount){
        var rows=collect(issues::list,filters,5000);
        var headers=new ArrayList<>(List.of("领用ID","状态","物资编码","名称","规格","单位","区域","仓库","批号","有效期","申请数量","损坏待处理","丢失／报废"));
        if(amount)headers.add("发放金额（元）");
        headers.addAll(List.of("用途","申请人","办理人","实际收领人","复核人","处理原因","申请时间","处理时间"));
        var report=sheet(book,"领用记录",style,headers);
        int rowIndex=1;
        for(var row:rows){
            var snapshot=(Map<?,?>)row.get("snapshot");
            String status=Objects.toString(row.get("status"),"");
            String label=switch(status){
                case "pending"->"待发放";
                case "pending_review"->"待复核";
                case "issued"->{
                    if(Boolean.TRUE.equals(row.get("borrow"))&&number(row.get("borrowedQtyM"))==0){
                        if(number(row.get("damagedQtyM"))>0)yield "损坏处理中";
                        if(number(row.get("lostQtyM"))>0)yield "异常已登记";
                        yield "已归还";
                    }
                    yield "已发放";
                }
                case "rejected"->"已驳回";
                case "cancelled"->"已取消";
                default->status;
            };
            var values=new ArrayList<>(Arrays.asList(v(row,"id"),label,v(snapshot,"code"),v(snapshot,"name"),v(snapshot,"spec"),v(snapshot,"unit"),v(snapshot,"regionName"),name((String)v(row,"warehouse")),v(row,"batch"),v(row,"expiryDate"),scaled(v(row,"qtyM"),3),scaled(v(row,"damagedQtyM"),3),scaled(v(row,"lostQtyM"),3)));
            if(amount)values.add("issued".equals(status)?money(row):null);
            values.addAll(Arrays.asList(v(row,"purpose"),v(row,"creatorName"),v(row,"operatorName"),v(row,"recipientName"),v(row,"reviewerName"),v(row,"reason"),v(row,"createdAt"),v(row,"processedAt")));
            line(report,rowIndex++,null,values.toArray());
        }
    }
    private void writeStock(Workbook book,CellStyle style,Map<String,String> f,boolean amount){var filter=new HashMap<>(f);filter.put("detail","1");var rows=collect(stock::batches,filter,5000);var h=new ArrayList<>(List.of("入库时间","物资名称","数量","规格","单位","厂家","备注","仓库","区域","批号","有效期","存放位置","物资备注","损坏待处理","丢失／报废"));if(amount)h.add("批次金额（元）");var s=sheet(book,"批次库存",style,h);int n=1;
        Sheet importSheet=amount?sheet(book,"库存导入明细",style,List.of("物资名称","规格","单位","区域","仓库","数量","总金额（元）","批号","有效期","存放位置","零金额原因","厂家","备注")):null;int k=1;
        var summaryHeaders=new ArrayList<>(List.of("物资编码","名称","规格","单位","仓库","归属区域","数量","损坏待处理","丢失／报废"));if(amount)summaryHeaders.add("库存总金额（元）");var summary=sheet(book,"库存",style,summaryHeaders);
        var groups=new LinkedHashMap<List<Object>,Map<String,Object>>();
        var quantityFields=List.of("qtyM","damagedQtyM","lostQtyM");
        for(var row:rows){
            var key=Arrays.asList(row.get("catalogId"),row.get("regionId"),row.get("warehouse"));
            var group=groups.computeIfAbsent(key,ignored->{
                var copy=new HashMap<String,Object>(row);
                for(String field:quantityFields)copy.put(field,0L);
                copy.put("amountCents",0L);
                copy.put("amountPending",false);
                return copy;
            });
            try{
                for(String field:quantityFields){
                    long total=Math.addExact(number(group.get(field)),number(row.get(field)));
                    if(total>9007199254740991L)throw new ArithmeticException();
                    group.put(field,total);
                }
                if(amount){
                    if(Boolean.TRUE.equals(row.get("amountPending")))group.put("amountPending",true);
                    else{
                        long cents=Math.addExact(number(group.get("amountCents")),number(row.get("amountCents")));
                        if(cents>9007199254740991L)throw new ArithmeticException();
                        group.put("amountCents",cents);
                    }
                }
            }catch(ArithmeticException ex){throw bad("库存汇总数值超出安全范围");}
        }
        int summaryRow=1;for(var r:groups.values()){var values=new ArrayList<>(Arrays.asList(v(r,"code"),v(r,"name"),v(r,"spec"),v(r,"unit"),name((String)v(r,"warehouse")),v(r,"regionName"),scaled(v(r,"qtyM"),3),scaled(v(r,"damagedQtyM"),3),scaled(v(r,"lostQtyM"),3)));if(amount)values.add(money(r));line(summary,summaryRow++,null,values.toArray());}
        for(var r:rows){var x=new ArrayList<>(Arrays.asList(v(r,"firstMovementAt"),v(r,"name"),scaled(v(r,"qtyM"),3),v(r,"spec"),v(r,"unit"),v(r,"manufacturer"),v(r,"note"),name((String)v(r,"warehouse")),v(r,"regionName"),v(r,"batch"),v(r,"expiryDate"),v(r,"location"),v(r,"catalogRemark"),scaled(v(r,"damagedQtyM"),3),scaled(v(r,"lostQtyM"),3)));if(amount)x.add(money(r));line(s,n++,null,x.toArray());if(amount&&!Boolean.TRUE.equals(r.get("amountPending"))&&((Number)r.get("qtyM")).longValue()>0)line(importSheet,k++,null,v(r,"name"),v(r,"spec"),v(r,"unit"),v(r,"regionName"),name((String)v(r,"warehouse")),scaled(v(r,"qtyM"),3),scaled(v(r,"amountCents"),2),v(r,"batch"),v(r,"expiryDate"),v(r,"location"),((Number)r.get("amountCents")).longValue()==0?"导出时库存金额为零，请核对":"",v(r,"manufacturer"),v(r,"note"));}
    }
}

