package com.ruoyi.lab.service;

import static org.junit.jupiter.api.Assertions.*;
import com.ruoyi.common.core.domain.entity.SysUser;
import com.ruoyi.common.core.domain.model.LoginUser;
import com.ruoyi.common.exception.ServiceException;
import java.util.List;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.*;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.EnabledIfEnvironmentVariable;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.jdbc.datasource.DataSourceTransactionManager;
import org.springframework.jdbc.datasource.DriverManagerDataSource;
import org.springframework.security.authentication.UsernamePasswordAuthenticationToken;
import org.springframework.security.core.context.SecurityContextHolder;
import org.springframework.transaction.support.TransactionTemplate;

/** Commits only against the explicit disposable fixture, then removes it in finally. */
@EnabledIfEnvironmentVariable(named="LABOS_COST_REPLAY_ISOLATED",matches="1")
class MaterialPriceRaceIntegrationTest {
    record Attempt(Object value,Throwable error) {}
    private static void login(){var user=new LoginUser(1L,100L,new SysUser(),Set.of("*:*:*"));SecurityContextHolder.getContext().setAuthentication(new UsernamePasswordAuthenticationToken(user,null,List.of()));}
    private static Attempt run(TransactionTemplate tx,MaterialPriceTransaction writer,String key,MaterialPriceTransaction.Input input,CyclicBarrier barrier){
        try {login();barrier.await(20,TimeUnit.SECONDS);return new Attempt(tx.execute(status->writer.confirm(key,input)),null);}
        catch(Throwable e){return new Attempt(null,e);}finally{SecurityContextHolder.clearContext();}
    }
    @Test void competingPricesAndSameKeyAreSerialized() throws Exception {
        String url=System.getenv("LABOS_COST_REPLAY_JDBC"),pw=System.getenv("LABOS_COST_REPLAY_OWNER_PASSWORD"),rawStock=System.getenv("LABOS_PRICE_RACE_STOCK_ID"),rawReceipt=System.getenv("LABOS_PRICE_RACE_RECEIPT_ID");
        assertNotNull(url);assertTrue(url.matches("jdbc:postgresql://127\\.0\\.0\\.1:[0-9]{4,5}/labos"));int port=Integer.parseInt(url.substring(url.lastIndexOf(':')+1,url.lastIndexOf('/')));
        assertFalse(Set.of(5432,55432,6379,56379,8088,18080).contains(port));assertNotNull(pw);
        assertTrue(rawStock!=null&&rawStock.matches("[1-9][0-9]*")&&rawReceipt!=null&&rawReceipt.matches("[1-9][0-9]*"));
        long stock=Long.parseLong(rawStock),receipt=Long.parseLong(rawReceipt);
        var ds=new DriverManagerDataSource(url,"labos_owner",pw);var jdbc=new JdbcTemplate(ds);
        var tx=new TransactionTemplate(new DataSourceTransactionManager(ds));var writer=new MaterialPriceTransaction(jdbc);
        long baseVersion=jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock);
        assertEquals(0,jdbc.queryForObject("SELECT amount_cents FROM lab_stock WHERE id=?",Long.class,stock));
        String k1=UUID.randomUUID().toString(),k2=UUID.randomUUID().toString(),same=UUID.randomUUID().toString();
        Runnable reset=()->tx.executeWithoutResult(status->{
            jdbc.update("DELETE FROM lab_cost_correction WHERE stock_id=?",stock);
            jdbc.update("DELETE FROM lab_cost_repricing WHERE receipt_id=?",receipt);
            jdbc.update("DELETE FROM lab_receipt_price WHERE receipt_id=?",receipt);
            jdbc.update("DELETE FROM lab_idempotency WHERE actor_id=1 AND key IN (?::uuid,?::uuid,?::uuid)",k1,k2,same);
            jdbc.update("DELETE FROM lab_audit_event WHERE user_id=1 AND action='REPRICE' AND entity='material_receipt' AND entity_id=?",Long.toString(receipt));
            jdbc.update("UPDATE lab_stock SET amount_cents=0,version=? WHERE id=?",baseVersion,stock);
        });
        ExecutorService pool=Executors.newFixedThreadPool(2);
        try {
            jdbc.update("INSERT INTO lab_receipt_price(receipt_id,stock_id,state) VALUES(?,?,'pending')",receipt,stock);
            String rollbackKey=UUID.randomUUID().toString();
            try {login();assertThrows(IllegalStateException.class,()->tx.execute(status->{
                writer.confirm(rollbackKey,new MaterialPriceTransaction.Input(stock,receipt,baseVersion,1,2000,"隔离回滚"));
                throw new IllegalStateException("模拟事务失败");
            }));} finally {SecurityContextHolder.clearContext();}
            assertEquals("pending",jdbc.queryForObject("SELECT state FROM lab_receipt_price WHERE receipt_id=?",String.class,receipt));
            assertEquals(0,jdbc.queryForObject("SELECT count(*) FROM lab_cost_repricing WHERE receipt_id=?",Long.class,receipt));
            assertEquals(0,jdbc.queryForObject("SELECT count(*) FROM lab_cost_correction WHERE stock_id=?",Long.class,stock));
            assertEquals(0,jdbc.queryForObject("SELECT count(*) FROM lab_idempotency WHERE actor_id=1 AND key=?::uuid",Long.class,rollbackKey));
            assertEquals(0,jdbc.queryForObject("SELECT count(*) FROM lab_audit_event WHERE action='REPRICE' AND entity_id=?",Long.class,Long.toString(receipt)));
            assertEquals(baseVersion,jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock));
            assertEquals(0,jdbc.queryForObject("SELECT amount_cents FROM lab_stock WHERE id=?",Long.class,stock));
            var gate=new CyclicBarrier(2);var f1=pool.submit(()->run(tx,writer,k1,new MaterialPriceTransaction.Input(stock,receipt,baseVersion,1,2000,"并发核对"),gate));
            var f2=pool.submit(()->run(tx,writer,k2,new MaterialPriceTransaction.Input(stock,receipt,baseVersion,1,3000,"并发核对"),gate));
            var a=f1.get(60,TimeUnit.SECONDS);var b=f2.get(60,TimeUnit.SECONDS);
            assertEquals(1,java.util.stream.Stream.of(a,b).filter(x->x.error()==null).count());
            var failure=a.error()!=null?a.error():b.error();assertInstanceOf(ServiceException.class,failure);assertEquals(409,((ServiceException)failure).getCode());
            assertEquals(1,jdbc.queryForObject("SELECT count(*) FROM lab_cost_repricing WHERE receipt_id=?",Long.class,receipt));
            assertEquals(baseVersion+1,jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock));
            assertEquals(1,jdbc.queryForObject("SELECT count(*) FROM lab_audit_event WHERE action='REPRICE' AND entity_id=?",Long.class,Long.toString(receipt)));
            tx.executeWithoutResult(status->new MaterialCostHistory(jdbc).inspect(stock));
            reset.run();jdbc.update("INSERT INTO lab_receipt_price(receipt_id,stock_id,state) VALUES(?,?,'pending')",receipt,stock);
            var body=new MaterialPriceTransaction.Input(stock,receipt,baseVersion,1,2000,"相同请求");var gate2=new CyclicBarrier(2);
            var g1=pool.submit(()->run(tx,writer,same,body,gate2));var g2=pool.submit(()->run(tx,writer,same,body,gate2));
            var x=g1.get(60,TimeUnit.SECONDS);var y=g2.get(60,TimeUnit.SECONDS);assertNull(x.error());assertNull(y.error());
            assertEquals(com.alibaba.fastjson2.JSON.parseObject(com.alibaba.fastjson2.JSON.toJSONString(x.value())),com.alibaba.fastjson2.JSON.parseObject(com.alibaba.fastjson2.JSON.toJSONString(y.value())));
            assertEquals(1,jdbc.queryForObject("SELECT count(*) FROM lab_cost_repricing WHERE receipt_id=?",Long.class,receipt));
            assertEquals(1,jdbc.queryForObject("SELECT count(*) FROM lab_idempotency WHERE actor_id=1 AND key=?::uuid",Long.class,same));
            assertEquals(1,jdbc.queryForObject("SELECT count(*) FROM lab_audit_event WHERE action='REPRICE' AND entity_id=?",Long.class,Long.toString(receipt)));
            try {login();var changed=new MaterialPriceTransaction.Input(stock,receipt,baseVersion,1,2001,"相同请求");
                var error=assertThrows(ServiceException.class,()->tx.execute(status->writer.confirm(same,changed)));assertEquals(409,error.getCode());
            } finally {SecurityContextHolder.clearContext();}
            assertEquals(1,jdbc.queryForObject("SELECT count(*) FROM lab_cost_repricing WHERE receipt_id=?",Long.class,receipt));
        } finally {pool.shutdownNow();pool.awaitTermination(20,TimeUnit.SECONDS);reset.run();}
        assertEquals(0,jdbc.queryForObject("SELECT count(*) FROM lab_receipt_price WHERE receipt_id=?",Long.class,receipt));
        assertEquals(0,jdbc.queryForObject("SELECT amount_cents FROM lab_stock WHERE id=?",Long.class,stock));
    }
}
