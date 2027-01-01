package com.ruoyi.lab.service;
import static org.junit.jupiter.api.Assertions.*;
import java.util.*;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.EnabledIfEnvironmentVariable;
import com.alibaba.druid.pool.DruidDataSource;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.jdbc.datasource.DataSourceTransactionManager;
import org.springframework.transaction.TransactionDefinition;
import org.springframework.transaction.support.TransactionTemplate;

/** Exercises the dormant historical-return correction ledger only in an isolated rollback transaction. */
@EnabledIfEnvironmentVariable(named="LABOS_COST_REPLAY_ISOLATED",matches="1")
class FixedReturnHistoryIntegrationTest {
 @Test void explicitCorrectionAndEveryMovementAreReplayedAndTamperRejected() throws Exception {
  String url=System.getenv("LABOS_COST_REPLAY_JDBC"),password=System.getenv("LABOS_COST_REPLAY_PASSWORD"),s=System.getenv("LABOS_FIXED_RETURN_STOCK_ID"),r=System.getenv("LABOS_FIXED_RETURN_RECEIPT_ID"),a=System.getenv("LABOS_FIXED_RETURN_ADJUSTMENT_ID");assertNotNull(url);assertTrue(url.matches("jdbc:postgresql://127\\.0\\.0\\.1:[0-9]{4,5}/labos"));int port=Integer.parseInt(url.substring(url.lastIndexOf(':')+1,url.lastIndexOf('/')));assertFalse(Set.of(5432,55432,6379,56379,8088,18080).contains(port));assertNotNull(password);for(String id:new String[]{s,r,a})assertTrue(id!=null&&id.matches("[1-9][0-9]*"));long stock=Long.parseLong(s),receipt=Long.parseLong(r),adjustment=Long.parseLong(a);
  var user=new com.ruoyi.common.core.domain.entity.SysUser();user.setNickName("隔离管理员");var principal=new com.ruoyi.common.core.domain.model.LoginUser(1L,100L,user,Set.of("*:*:*"));org.springframework.security.core.context.SecurityContextHolder.getContext().setAuthentication(new org.springframework.security.authentication.UsernamePasswordAuthenticationToken(principal,null,List.of()));
  try(var ds=new DruidDataSource()){ds.setUrl(url);ds.setUsername("labos_app");ds.setPassword(password);ds.setFilters("wall");var db=new JdbcTemplate(ds);var tx=new TransactionTemplate(new DataSourceTransactionManager(ds));tx.setIsolationLevel(TransactionDefinition.ISOLATION_REPEATABLE_READ);
   tx.executeWithoutResult(status->{var history=new MaterialCostHistory(db);var before=history.inspect(stock);assertFalse(before.replay().complete());assertThrows(IllegalArgumentException.class,()->history.preview(stock,receipt,2000));
    long source=Objects.requireNonNull(db.queryForObject("SELECT id FROM lab_movement WHERE stock_id=? AND source=?",Long.class,stock,"receipt:"+receipt)),returnMove=Objects.requireNonNull(db.queryForObject("SELECT movement_id FROM lab_stock_adjustment WHERE id=?",Long.class,adjustment)),issue=Objects.requireNonNull(db.queryForObject("SELECT issue_id FROM lab_stock_adjustment WHERE id=?",Long.class,adjustment)),issueMove=Objects.requireNonNull(db.queryForObject("SELECT movement_id FROM lab_issue_item WHERE issue_id=? AND stock_id=?",Long.class,issue,stock)),cutoff=Objects.requireNonNull(db.queryForObject("SELECT max(id) FROM lab_movement WHERE stock_id=?",Long.class,stock));
    var preview=history.preview(stock,receipt,2000,Map.of(adjustment,1000L));assertEquals(1000,preview.returnOverrides().getFirst().correctedCents());
    long stockVersion=Objects.requireNonNull(db.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock));var writer=new MaterialPriceTransaction(db);String key=UUID.randomUUID().toString();
    var input=new MaterialPriceTransaction.Input(stock,receipt,stockVersion,1,2000,"隔离明确纠偏",Map.of(adjustment,1000L));
    @SuppressWarnings("unchecked") var posted=(Map<String,Object>)writer.confirm(key,input);long event=((Number)posted.get("eventId")).longValue();
    @SuppressWarnings("unchecked") var replayed=(Map<String,Object>)writer.confirm(key,input);assertEquals(event,((Number)replayed.get("eventId")).longValue());
    assertThrows(com.ruoyi.common.exception.ServiceException.class,()->writer.confirm(key,new MaterialPriceTransaction.Input(stock,receipt,stockVersion,1,2000,"不同原因",Map.of(adjustment,1000L))));
    assertEquals(1,db.queryForObject("SELECT count(*) FROM lab_cost_return_override WHERE repricing_id=? AND adjustment_id=? AND previous_cents=0 AND corrected_cents=1000",Integer.class,event,adjustment));
    assertEquals(1,db.queryForObject("SELECT count(*) FROM lab_audit_event WHERE action='REPRICE' AND detail LIKE ?",Integer.class,"%事件"+event+"%"));
    var after=history.inspect(stock);assertEquals(2000,after.replay().stockCents());assertEquals(1000,after.replay().returns().get(returnMove).cents());assertEquals(1000,after.fixedReturnOverrides().get(returnMove));assertThrows(IllegalArgumentException.class,()->history.preview(stock,receipt,3000));
    Object point=status.createSavepoint();try{db.update("UPDATE lab_cost_return_override SET corrected_cents=999 WHERE repricing_id=? AND adjustment_id=?",event,adjustment);assertThrows(IllegalArgumentException.class,()->history.inspect(stock));}finally{status.rollbackToSavepoint(point);status.releaseSavepoint(point);}
    point=status.createSavepoint();try{db.update("UPDATE lab_cost_correction SET delta_cents=delta_cents+1 WHERE repricing_id=? AND movement_id=?",event,source);db.update("UPDATE lab_cost_correction SET delta_cents=delta_cents-1 WHERE repricing_id=? AND movement_id=?",event,issueMove);assertThrows(IllegalArgumentException.class,()->history.inspect(stock));}finally{status.rollbackToSavepoint(point);status.releaseSavepoint(point);}
    status.setRollbackOnly();});
  }finally{org.springframework.security.core.context.SecurityContextHolder.clearContext();}
 }
}
