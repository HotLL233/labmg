package com.ruoyi.lab.service;

import com.ruoyi.common.exception.ServiceException;
import java.io.*;
import java.math.BigDecimal;
import java.security.*;
import java.util.*;
import org.apache.poi.ss.usermodel.*;
import org.apache.poi.ss.util.CellReference;
import org.apache.poi.xssf.usermodel.XSSFWorkbook;
import tools.jackson.databind.node.JsonNodeFactory;
import tools.jackson.databind.node.ObjectNode;

final class MaterialOpeningWorkbook {
    private static final List<String> HEAD = List.of("物资名称","规格","单位","数量","厂家","区域","存放位置","仓库",
            "总金额（元）","零金额原因","批号","有效期","备注","管理方式");
    private static final Set<String> REQUIRED = Set.of("物资名称","单位","数量");
    private static final Map<String,String> ALIASES = Map.of("规格型号","规格","实盘数量","数量","生产厂家","厂家",
            "仓库编码","仓库","位置","存放位置","库位","存放位置");
    private static final String LEGACY_CODE = "物资编码";
    private MaterialOpeningWorkbook() {}

    private static ServiceException bad(String message){return new ServiceException(message,400);}

    private static String hash(byte[] bytes){
        try{return HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(bytes));}
        catch(NoSuchAlgorithmException e){throw new IllegalStateException(e);}
    }

    private static Map<String,Object> error(int row,int col,String field,String message){
        return Map.of("row",row,"column",CellReference.convertNumToColString(col),"field",field,"message",message);
    }

    private static Map<String,Integer> columns(Row header,DataFormatter format){
        if(header==null)throw bad("缺少期初清单表头");
        var columns=new LinkedHashMap<String,Integer>();
        for(Cell cell:header){
            String label=format.formatCellValue(cell).strip();
            if(label.isEmpty())continue;
            String name=ALIASES.getOrDefault(label,label);
            if(!HEAD.contains(name)&&!LEGACY_CODE.equals(name))throw bad("期初清单包含未知列「"+label+"」，请使用期初模板");
            if(columns.putIfAbsent(name,cell.getColumnIndex())!=null)throw bad("期初清单列重复「"+label+"」");
        }
        if(columns.containsKey(LEGACY_CODE)){
            if(!columns.containsKey("数量")||columns.containsKey("物资名称"))throw bad("旧版编码模板须有物资编码和数量；按名称导入请使用新模板");
        }else if(!columns.keySet().containsAll(REQUIRED))throw bad("期初清单须包含物资名称、单位和数量列");
        return columns;
    }

    private static String value(Cell cell,DataFormatter format){
        if(cell==null)return "";
        if(cell.getCellType()==CellType.NUMERIC){
            if(DateUtil.isCellDateFormatted(cell))return cell.getLocalDateTimeCellValue().toLocalDate().toString();
            return BigDecimal.valueOf(cell.getNumericCellValue()).stripTrailingZeros().toPlainString();
        }
        return format.formatCellValue(cell).strip();
    }

    private static ObjectNode draft(MaterialOpeningService service,Map<String,String> values){
        var out=JsonNodeFactory.instance.objectNode();
        if(values.containsKey(LEGACY_CODE)){
            var ids=service.db.queryForList("SELECT id FROM lab_material WHERE lower(code)=lower(?) AND active",Long.class,values.get(LEGACY_CODE));
            if(ids.size()!=1)throw bad("旧版清单中的物资编码不存在、已停用或不唯一，请改用名称清单或核对编码");
            out.put("catalogId",ids.getFirst());
        }else{
            if(values.get("物资名称").isEmpty()||values.get("单位").isEmpty())throw bad("物资名称和单位必填");
            out.put("name",values.get("物资名称"));
            out.put("spec",values.getOrDefault("规格",""));
            out.put("unit",values.get("单位"));
            String tracking=switch(values.getOrDefault("管理方式","")){
                case "" -> "";
                case "数量" -> "quantity";
                case "逐件" -> "unit";
                default -> throw bad("管理方式请填写数量或逐件，也可留空");
            };
            out.put("trackingMode",tracking);
        }
        String sourceWarehouse=values.getOrDefault("仓库","");
        String warehouse=sourceWarehouse.isEmpty()?"MAIN":MaterialDictionaryService.warehouseCodes().stream()
                .filter(code->code.equals(sourceWarehouse)||MaterialDictionaryService.warehouseName(code).equals(sourceWarehouse))
                .findFirst().orElseThrow(()->bad("仓库不存在，请填写系统仓库名称或留空"));
        out.put("warehouse",warehouse);
        out.put("regionName",values.getOrDefault("区域",""));
        out.put("quantity",values.get("数量"));
        String amount=values.getOrDefault("总金额（元）","");
        if(amount.isEmpty()||amount.equals("待补"))out.put("amountPending",true);
        else out.put("amount",amount);
        out.put("zeroAmountReason",values.getOrDefault("零金额原因",""));
        out.put("batch",values.getOrDefault("批号",""));
        out.put("expiryDate",values.getOrDefault("有效期",""));
        String location=values.getOrDefault("存放位置","");
        if(!location.isEmpty())out.put("location",location);
        out.put("manufacturer",values.getOrDefault("厂家",""));
        out.put("note",values.getOrDefault("备注",""));
        return out;
    }

    private record Entry(int row,ObjectNode body) {}

    static Map<String,Object> importRows(MaterialOpeningService service,long id,ObjectNode input){
        byte[] bytes=MaterialWorkbookService.contents(input);
        String digest=hash(bytes);
        if(!service.db.queryForList("SELECT opening_id FROM lab_opening_import WHERE opening_id=? AND sha256=?",id,digest).isEmpty())
            return Map.of("created",0,"skipped",true,"sha256",digest);
        var entries=new ArrayList<Entry>();
        var errors=new ArrayList<Map<String,Object>>();
        try(var book=new XSSFWorkbook(new ByteArrayInputStream(bytes))){
            if(book.getNumberOfSheets()==0)throw bad("工作簿为空");
            for(Sheet sheet:book)for(Row row:sheet)for(Cell cell:row)
                if(cell.getCellType()==CellType.FORMULA)throw bad("工作簿不得包含单元格公式");
            Sheet sheet=book.getSheetAt(0);
            if(sheet.getLastRowNum()>5000)throw bad("最多导入5000行");
            var format=new DataFormatter(Locale.ROOT);
            var columns=columns(sheet.getRow(0),format);
            var declared=new HashSet<>(columns.values());
            int materialColumn=columns.getOrDefault("物资名称",columns.getOrDefault(LEGACY_CODE,0));
            for(Row line:sheet){
                int row=line.getRowNum()+1;
                if(row==1)continue;
                boolean hasData=false;
                for(Cell cell:line){
                    if(format.formatCellValue(cell).isBlank())continue;
                    hasData=true;
                    if(!declared.contains(cell.getColumnIndex()))
                        errors.add(error(row,cell.getColumnIndex(),"表外列","本列表头为空，请清除该值或补全表头"));
                }
                if(!hasData)continue;
                var values=new LinkedHashMap<String,String>();
                columns.forEach((name,col)->values.put(name,value(line.getCell(col),format)));
                try{
                    MaterialRequestService.scaled(JsonNodeFactory.instance.stringNode(values.get("数量")),3,false);
                }catch(ServiceException e){
                    errors.add(error(row,columns.get("数量"),"数量",e.getMessage()));
                    continue;
                }
                try{entries.add(new Entry(row,draft(service,values)));}
                catch(ServiceException e){errors.add(error(row,materialColumn,"明细",e.getMessage()));}
            }
        }catch(ServiceException e){throw e;}
        catch(IOException|RuntimeException e){throw bad("无法读取.xlsx工作簿");}
        if(!errors.isEmpty())throw new MaterialWorkbookService.RowErrors(errors);
        if(entries.isEmpty())throw bad("工作簿没有明细");
        service.checkLineLimit(id,entries.size());
        for(var entry:entries){
            try{service.saveItem(id,null,entry.body());}
            catch(ServiceException e){throw new MaterialWorkbookService.RowErrors(List.of(error(entry.row(),0,"明细",e.getMessage())));}
        }
        service.db.update("INSERT INTO lab_opening_import(opening_id,sha256,created_by) VALUES(?,?,?)",id,digest,MaterialRequestService.actor());
        service.db.update("UPDATE lab_opening SET version=version+1 WHERE id=?",id);
        return Map.of("created",entries.size(),"skipped",false,"sha256",digest);
    }

    static byte[] workbook(Map<String,Object> opening){
        try(var book=new XSSFWorkbook();var out=new ByteArrayOutputStream()){
            var sheet=book.createSheet("期初补录明细");
            var font=book.createFont();font.setBold(true);font.setColor(IndexedColors.WHITE.getIndex());
            var style=book.createCellStyle();style.setFont(font);style.setFillForegroundColor(IndexedColors.DARK_BLUE.getIndex());style.setFillPattern(FillPatternType.SOLID_FOREGROUND);
            var header=sheet.createRow(0);
            // The blank template is the physical count list. Exports also preserve recorded batch details.
            int columnCount=opening==null?7:HEAD.size();
            for(int i=0;i<columnCount;i++){
                var cell=header.createCell(i,CellType.STRING);
                cell.setCellValue(i==3?"实盘数量":HEAD.get(i));cell.setCellStyle(style);
                sheet.setColumnWidth(i,(Set.of(0,1,4,6,12).contains(i)?28:17)*256);
            }
            sheet.createFreezePane(0,1);
            if(opening!=null){
                int n=1;
                for(Object value:(List<?>)opening.get("items")){
                    var row=(Map<?,?>)value;
                    var line=sheet.createRow(n++);
                    String amount=Boolean.TRUE.equals(row.get("amountPending"))?"待补":decimal(row.get("amountCents"),2);
                    String tracking=switch(Objects.toString(row.get("trackingMode"),"")){
                        case "quantity" -> "数量";
                        case "unit" -> "逐件";
                        default -> "";
                    };
                    Object[] cells={row.get("name"),row.get("spec"),row.get("unit"),decimal(row.get("qtyM"),3),row.get("manufacturer"),
                            row.get("regionName"),row.get("location"),MaterialDictionaryService.warehouseName((String)row.get("warehouse")),amount,row.get("zeroAmountReason"),
                            row.get("batch"),row.get("expiryDate"),row.get("note"),tracking};
                    for(int i=0;i<cells.length;i++)if(cells[i]!=null)line.createCell(i,CellType.STRING).setCellValue(cells[i].toString());
                }
            }
            var info=book.createSheet("填写说明");
            List<String> tips=List.of(
                    "必填物资名称、单位、实盘数量。规格和厂家可按实物填写或留空。",
                    "按名称、规格、单位匹配已有档案。整单入库时为新增物资自动建档。",
                    "区域留空时使用默认区域。不同厂家分别填写一行。",
                    "存放位置可填「试剂柜 A / 第二层」。入库时复用或创建库位。",
                    "同一区域内同种物资分放在不同位置时，可在明细中填写不同批号。",
                    "默认金额待补。已知金额或需要逐件标签时，可在入库前编辑明细。",
                    "Excel 导入保存为草稿，核对后点「整单入库」。同一单据重复上传同一文件时只导入一次。");
            for(int i=0;i<tips.size();i++)info.createRow(i).createCell(0).setCellValue(tips.get(i));
            info.setColumnWidth(0,105*256);
            book.write(out);
            return out.toByteArray();
        }catch(IOException e){throw new IllegalStateException("工作簿生成失败",e);}
    }

    private static String decimal(Object number,int scale){return BigDecimal.valueOf(((Number)number).longValue(),scale).toPlainString();}
}
