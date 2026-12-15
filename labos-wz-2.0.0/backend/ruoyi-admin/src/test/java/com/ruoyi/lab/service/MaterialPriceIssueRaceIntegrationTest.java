package com.ruoyi.lab.service;

import static org.junit.jupiter.api.Assertions.*;
import com.ruoyi.common.core.domain.entity.SysUser;
import com.ruoyi.common.core.domain.model.LoginUser;
import com.ruoyi.common.exception.ServiceException;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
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

/** Races a real HTTP issue against a dormant internal price transaction in a disposable DB. */
@EnabledIfEnvironmentVariable(named="LABOS_COST_REPLAY_ISOLATED",matches="1")
class MaterialPriceIssueRaceIntegrationTest {
    record Attempt(Object result,Throwable error) {}
    @Test void dispatchAndRepricingSerializeOnStock() throws Exception {
        String jdbcUrl=System.getenv("LABOS_COST_REPLAY_JDBC"),password=System.getenv("LABOS_COST_REPLAY_OWNER_PASSWORD"),base=System.getenv("LABOS_PRICE_FLOW_BASE"),token=System.getenv("LABOS_PRICE_FLOW_TOKEN");
        String rawStock=System.getenv("LABOS_PRICE_FLOW_STOCK_ID"),rawReceipt=System.getenv("LABOS_PRICE_FLOW_RECEIPT_ID"),rawIssue=System.getenv("LABOS_PRICE_FLOW_ISSUE_ID");
        assertTrue(jdbcUrl!=null&&jdbcUrl.matches("jdbc:postgresql://127\\.0\\.0\\.1:[0-9]{4,5}/labos"));
        assertTrue(base!=null&&base.matches("http://127\\.0\\.0\\.1:[0-9]{4,5}"));assertNotNull(password);assertNotNull(token);
        int dbPort=Integer.parseInt(jdbcUrl.substring(jdbcUrl.lastIndexOf(':')+1,jdbcUrl.lastIndexOf('/')));
        int webPort=Integer.parseInt(base.substring(base.lastIndexOf(':')+1));
        assertFalse(Set.of(5432,55432,6379,56379,8088,18080).contains(dbPort));assertFalse(Set.of(5432,55432,6379,56379,8088,18080).contains(webPort));
        for(String id:new String[]{rawStock,rawReceipt,rawIssue})assertTrue(id!=null&&id.matches("[1-9][0-9]*"));
        long stock=Long.parseLong(rawStock),receipt=Long.parseLong(rawReceipt),issue=Long.parseLong(rawIssue);
        var ds=new DriverManagerDataSource(jdbcUrl,"labos_owner",password);var jdbc=new JdbcTemplate(ds);var tx=new TransactionTemplate(new DataSourceTransactionManager(ds));
        long version=jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock),qty=jdbc.queryForObject("SELECT qty_m FROM lab_stock WHERE id=?",Long.class,stock);
        assertEquals(2000,qty);assertEquals(0,jdbc.queryForObject("SELECT amount_cents FROM lab_stock WHERE id=?",Long.class,stock));
        String priceKey=UUID.randomUUID().toString(),issueKey=UUID.randomUUID().toString();var writer=new MaterialPriceTransaction(jdbc);var barrier=new CyclicBarrier(2);var pool=Executors.newFixedThreadPool(2);
        try {
            jdbc.update("INSERT INTO lab_receipt_price(receipt_id,stock_id,state) VALUES(?,?,'pending')",receipt,stock);
            var price=pool.submit(()->{
                try {var login=new LoginUser(1L,100L,new SysUser(),Set.of("*:*:*"));SecurityContextHolder.getContext().setAuthentication(new UsernamePasswordAuthenticationToken(login,null,List.of()));
                    barrier.await(20,TimeUnit.SECONDS);return new Attempt(tx.execute(status->writer.confirm(priceKey,new MaterialPriceTransaction.Input(stock,receipt,version,1,2000,"并发发放核对"))),null);
                } catch(Throwable e){return new Attempt(null,e);} finally {SecurityContextHolder.clearContext();}
            });
            var dispatch=pool.submit(()->{
                try {barrier.await(20,TimeUnit.SECONDS);String body="{\"version\":1,\"requestIdempotencyKey\":\""+issueKey+"\"}";
                    var request=HttpRequest.newBuilder(URI.create(base+"/api/lab/materials/issues/"+issue+"/dispatch")).timeout(Duration.ofSeconds(45)).header("Authorization","Bearer "+token).header("Content-Type","application/json").POST(HttpRequest.BodyPublishers.ofString(body)).build();
                    var response=HttpClient.newBuilder().connectTimeout(Duration.ofSeconds(5)).build().send(request,HttpResponse.BodyHandlers.ofString());
                    var json=com.alibaba.fastjson2.JSON.parseObject(response.body());if(response.statusCode()!=200||json.getIntValue("code")!=200)throw new IllegalStateException("发放失败："+response.statusCode()+" "+json.getString("msg"));
                    return new Attempt(json,null);
                } catch(Throwable e){return new Attempt(null,e);}
            });
            var priced=price.get(90,TimeUnit.SECONDS);var issued=dispatch.get(90,TimeUnit.SECONDS);assertNull(issued.error());
            if(priced.error()!=null){assertInstanceOf(ServiceException.class,priced.error());assertEquals(409,((ServiceException)priced.error()).getCode());
                assertEquals("pending",jdbc.queryForObject("SELECT state FROM lab_receipt_price WHERE receipt_id=?",String.class,receipt));
                assertEquals(0,jdbc.queryForObject("SELECT amount_cents FROM lab_stock WHERE id=?",Long.class,stock));System.out.println("PRICE_FLOW:dispatch-first");
            } else {assertEquals("confirmed",jdbc.queryForObject("SELECT state FROM lab_receipt_price WHERE receipt_id=?",String.class,receipt));
                assertEquals(1000,jdbc.queryForObject("SELECT amount_cents FROM lab_stock WHERE id=?",Long.class,stock));System.out.println("PRICE_FLOW:price-first");
            }
            assertEquals(1000,jdbc.queryForObject("SELECT qty_m FROM lab_stock WHERE id=?",Long.class,stock));
            tx.executeWithoutResult(status->{var trace=new MaterialCostHistory(jdbc).inspect(stock);assertEquals(priced.error()==null,trace.replay().complete());});
        } finally {
            pool.shutdownNow();pool.awaitTermination(30,TimeUnit.SECONDS);
            // All IDs came from this test's newly created temporary fixture; never used on a real instance.
            tx.executeWithoutResult(status->{
                jdbc.update("DELETE FROM lab_cost_correction WHERE stock_id=?",stock);jdbc.update("DELETE FROM lab_cost_repricing WHERE receipt_id=?",receipt);jdbc.update("DELETE FROM lab_receipt_price WHERE receipt_id=?",receipt);
                var moves=jdbc.queryForList("SELECT movement_id FROM lab_issue_item WHERE issue_id=? AND stock_id=?",Long.class,issue,stock);
                for(long move:moves){jdbc.update("DELETE FROM lab_movement_use WHERE outbound_id=?",move);jdbc.update("DELETE FROM lab_issue_item WHERE movement_id=?",move);jdbc.update("DELETE FROM lab_movement WHERE id=?",move);}
                jdbc.update("UPDATE lab_issue SET status='cancelled',version=version+1 WHERE id=?",issue);
                jdbc.update("DELETE FROM lab_idempotency WHERE actor_id=1 AND key IN (?::uuid,?::uuid)",priceKey,issueKey);
                jdbc.update("DELETE FROM lab_audit_event WHERE user_id=1 AND action='REPRICE' AND entity='material_receipt' AND entity_id=?",Long.toString(receipt));
                jdbc.update("UPDATE lab_stock SET qty_m=?,amount_cents=0,version=? WHERE id=?",qty,version,stock);
            });
        }
        assertEquals(qty,jdbc.queryForObject("SELECT qty_m FROM lab_stock WHERE id=?",Long.class,stock));
        assertEquals(0,jdbc.queryForObject("SELECT amount_cents FROM lab_stock WHERE id=?",Long.class,stock));
    }
}
