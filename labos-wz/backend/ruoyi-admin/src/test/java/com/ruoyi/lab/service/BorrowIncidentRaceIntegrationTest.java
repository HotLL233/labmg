package com.ruoyi.lab.service;
import static org.junit.jupiter.api.Assertions.*;
import java.util.*;
import java.util.concurrent.*;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.EnabledIfEnvironmentVariable;
import com.alibaba.druid.pool.DruidDataSource;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.jdbc.datasource.DataSourceTransactionManager;
import org.springframework.transaction.support.TransactionTemplate;

/** Deliberately commits one race in the disposable smoke database, then removes test-only incident rows. */
@EnabledIfEnvironmentVariable(named="LABOS_COST_REPLAY_ISOLATED",matches="1")
class BorrowIncidentRaceIntegrationTest {
 record Result(boolean success,Integer code,Throwable error) {}
 private static void login(){var u=new com.ruoyi.common.core.domain.entity.SysUser();u.setNickName("隔离管理员");var p=new com.ruoyi.common.core.domain.model.LoginUser(1L,100L,u,Set.of("*:*:*"));org.springframework.security.core.context.SecurityContextHolder.getContext().setAuthentication(new org.springframework.security.authentication.UsernamePasswordAuthenticationToken(p,null,List.of()));}
 @Test void concurrentReturnAndLossCannotBothConsumeTheSameItem() throws Exception {
  String url=System.getenv("LABOS_COST_REPLAY_JDBC"),password=System.getenv("LABOS_COST_REPLAY_PASSWORD"),raw=System.getenv("LABOS_INCIDENT_RACE_ISSUE");assertNotNull(url);assertTrue(url.matches("jdbc:postgresql://127\\.0\\.0\\.1:[0-9]{4,5}/labos"));int port=Integer.parseInt(url.substring(url.lastIndexOf(':')+1,url.lastIndexOf('/')));assertFalse(Set.of(5432,55432,6379,56379,8088,18080).contains(port));assertNotNull(password);assertTrue(raw!=null&&raw.matches("[1-9][0-9]*"));long issue=Long.parseLong(raw);
  try(var ds=new DruidDataSource()){ds.setUrl(url);ds.setUsername("labos_app");ds.setPassword(password);ds.setFilters("wall");var db=new JdbcTemplate(ds);var tx=new TransactionTemplate(new DataSourceTransactionManager(ds));var permissions=org.mockito.Mockito.mock(com.ruoyi.framework.web.service.PermissionService.class);org.mockito.Mockito.when(permissions.hasPermi(org.mockito.ArgumentMatchers.anyString())).thenReturn(true);org.mockito.Mockito.when(permissions.hasRole("MATERIAL")).thenReturn(true);var p=new MaterialPosting(db,permissions,new MaterialService(db));var adjustments=new MaterialAdjustmentService(p);var incident=new BorrowIncidentTransaction(p,new BorrowIncidentBaselineStore(p),new BorrowIncidentJournalStore(p),adjustments);var issues=new MaterialIssueService(p,adjustments,incident);
   long version=Objects.requireNonNull(db.queryForObject("SELECT version FROM lab_issue WHERE id=?",Long.class,issue));String reportKey=UUID.randomUUID().toString();var barrier=new CyclicBarrier(2);var pool=Executors.newFixedThreadPool(2);
   try{
    var futures=new ArrayList<Future<Result>>();for(boolean report:new boolean[]{true,false})futures.add(pool.submit(()->{try{login();barrier.await(15,TimeUnit.SECONDS);tx.executeWithoutResult(status->{var b=RecordService.JSON.createObjectNode();b.put("version",version);b.put("quantity","1");b.put("requestIdempotencyKey",report?reportKey:UUID.randomUUID().toString());if(report){b.put("kind","loss");b.put("reason","并发隔离验证");b.putArray("unitCodes");incident.report(issue,b);}else issues.returnBorrow(issue,b);});return new Result(true,null,null);}catch(com.ruoyi.common.exception.ServiceException e){return new Result(false,e.getCode(),null);}catch(Throwable e){return new Result(false,null,e);}finally{org.springframework.security.core.context.SecurityContextHolder.clearContext();}}));
    var a=futures.get(0).get(60,TimeUnit.SECONDS);var b=futures.get(1).get(60,TimeUnit.SECONDS);assertNull(a.error(),String.valueOf(a.error()));assertNull(b.error(),String.valueOf(b.error()));assertEquals(1,(a.success()?1:0)+(b.success()?1:0));assertEquals(Integer.valueOf(409),a.success()?b.code():a.code());
    long returned=Objects.requireNonNull(db.queryForObject("SELECT coalesce(sum(qty_m),0) FROM lab_stock_adjustment WHERE issue_id=? AND kind='return'",Long.class,issue)),lost=Objects.requireNonNull(db.queryForObject("SELECT coalesce(sum(qty_m),0) FROM lab_borrow_event WHERE issue_id=? AND kind='loss'",Long.class,issue));assertEquals(1000L,returned+lost);assertEquals(version+1,Objects.requireNonNull(db.queryForObject("SELECT version FROM lab_issue WHERE id=?",Long.class,issue)));
   }finally{pool.shutdownNow();if(!pool.awaitTermination(60,TimeUnit.SECONDS))throw new IllegalStateException("隔离并发任务未停止，不执行清理");tx.executeWithoutResult(status->{var ids=db.queryForList("SELECT id FROM lab_borrow_event WHERE issue_id=?",Long.class,issue);for(long id:ids){db.update("DELETE FROM lab_borrow_event_unit WHERE event_id=?",id);db.update("DELETE FROM lab_audit_event WHERE entity='borrow_incident' AND entity_id=?",Long.toString(id));}db.update("DELETE FROM lab_borrow_event WHERE issue_id=?",issue);db.update("DELETE FROM lab_borrow_tracking WHERE issue_id=?",issue);db.update("DELETE FROM lab_idempotency WHERE actor_id=1 AND key=?::uuid",reportKey);});}
  }
 }
}
