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
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.EnabledIfEnvironmentVariable;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.jdbc.datasource.DataSourceTransactionManager;
import org.springframework.jdbc.datasource.DriverManagerDataSource;
import org.springframework.security.authentication.UsernamePasswordAuthenticationToken;
import org.springframework.security.core.context.SecurityContextHolder;
import org.springframework.transaction.support.TransactionTemplate;

/** Deterministically checks the dispatch-first ordering against a disposable app and DB. */
@EnabledIfEnvironmentVariable(named="LABOS_COST_REPLAY_ISOLATED",matches="1")
class MaterialPriceIssueFirstIntegrationTest {
    @Test void priorDispatchInvalidatesStalePriceProposal() throws Exception {
        String url=System.getenv("LABOS_COST_REPLAY_JDBC"),pw=System.getenv("LABOS_COST_REPLAY_OWNER_PASSWORD"),base=System.getenv("LABOS_PRICE_FLOW_BASE"),token=System.getenv("LABOS_PRICE_FLOW_TOKEN");
        String rs=System.getenv("LABOS_PRICE_FIRST_STOCK_ID"),rr=System.getenv("LABOS_PRICE_FIRST_RECEIPT_ID"),ri=System.getenv("LABOS_PRICE_FIRST_ISSUE_ID");
        assertTrue(url!=null&&url.matches("jdbc:postgresql://127\\.0\\.0\\.1:[0-9]{4,5}/labos"));assertTrue(base!=null&&base.matches("http://127\\.0\\.0\\.1:[0-9]{4,5}"));
        int dbPort=Integer.parseInt(url.substring(url.lastIndexOf(':')+1,url.lastIndexOf('/'))),webPort=Integer.parseInt(base.substring(base.lastIndexOf(':')+1));
        assertFalse(Set.of(5432,55432,6379,56379,8088,18080).contains(dbPort));assertFalse(Set.of(5432,55432,6379,56379,8088,18080).contains(webPort));
        assertNotNull(pw);assertNotNull(token);for(String id:new String[]{rs,rr,ri})assertTrue(id!=null&&id.matches("[1-9][0-9]*"));
        long stock=Long.parseLong(rs),receipt=Long.parseLong(rr),issue=Long.parseLong(ri);var ds=new DriverManagerDataSource(url,"labos_owner",pw);var jdbc=new JdbcTemplate(ds);var tx=new TransactionTemplate(new DataSourceTransactionManager(ds));
        long version=jdbc.queryForObject("SELECT version FROM lab_stock WHERE id=?",Long.class,stock),qty=jdbc.queryForObject("SELECT qty_m FROM lab_stock WHERE id=?",Long.class,stock);
        assertEquals(2000,qty);assertEquals(0,jdbc.queryForObject("SELECT amount_cents FROM lab_stock WHERE id=?",Long.class,stock));
        String priceKey=UUID.randomUUID().toString(),issueKey=UUID.randomUUID().toString();
        try {
            jdbc.update("INSERT INTO lab_receipt_price(receipt_id,stock_id,state) VALUES(?,?,'pending')",receipt,stock);
            String body="{\"version\":1,\"requestIdempotencyKey\":\""+issueKey+"\"}";
            var request=HttpRequest.newBuilder(URI.create(base+"/api/lab/materials/issues/"+issue+"/dispatch")).timeout(Duration.ofSeconds(45)).header("Authorization","Bearer "+token).header("Content-Type","application/json").POST(HttpRequest.BodyPublishers.ofString(body)).build();
            var response=HttpClient.newBuilder().connectTimeout(Duration.ofSeconds(5)).build().send(request,HttpResponse.BodyHandlers.ofString());
            assertEquals(200,response.statusCode());assertEquals(200,com.alibaba.fastjson2.JSON.parseObject(response.body()).getIntValue("code"));
            try {var user=new LoginUser(1L,100L,new SysUser(),Set.of("*:*:*"));SecurityContextHolder.getContext().setAuthentication(new UsernamePasswordAuthenticationToken(user,null,List.of()));
                var writer=new MaterialPriceTransaction(jdbc);var error=assertThrows(ServiceException.class,()->tx.execute(status->writer.confirm(priceKey,new MaterialPriceTransaction.Input(stock,receipt,version,1,2000,"先发放后补价"))));assertEquals(409,error.getCode());
            } finally {SecurityContextHolder.clearContext();}
            assertEquals(0,jdbc.queryForObject("SELECT count(*) FROM lab_cost_repricing WHERE receipt_id=?",Long.class,receipt));
            assertEquals("pending",jdbc.queryForObject("SELECT state FROM lab_receipt_price WHERE receipt_id=?",String.class,receipt));
            tx.executeWithoutResult(status->assertFalse(new MaterialCostHistory(jdbc).inspect(stock).replay().complete()));
            System.out.println("PRICE_FLOW:dispatch-first-deterministic");
        } finally {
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
    }
}
