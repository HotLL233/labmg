package com.ruoyi.lab.service;

import static org.junit.jupiter.api.Assertions.*;
import static org.mockito.ArgumentMatchers.*;
import static org.mockito.Mockito.*;

import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.lab.controller.MaterialIntegrationController;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.HexFormat;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.EnabledIfEnvironmentVariable;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.jdbc.datasource.SingleConnectionDataSource;

class MaterialExpenseFeedTest {
    private static final String TOKEN = "A".repeat(43);
    private static final String JDBC = "LABOS_FEED_TEST_JDBC";

    private MaterialExpenseFeed feed(JdbcTemplate db) throws Exception {
        return feed(db, "");
    }

    private MaterialExpenseFeed feed(JdbcTemplate db, String firstMonth) throws Exception {
        String digest = HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(TOKEN.getBytes(StandardCharsets.UTF_8)));
        return new MaterialExpenseFeed(db, digest, firstMonth);
    }

    @Test void dedicatedCredentialIsRequiredWithoutTouchingDatabase() throws Exception {
        var db = mock(JdbcTemplate.class);
        when(db.queryForList(anyString(), eq(Boolean.class), anyString(), anyBoolean()))
            .thenAnswer(call -> Boolean.TRUE.equals(call.getArgument(3)) ? List.of(false) : List.of());
        var service = feed(db);
        var controller = new MaterialIntegrationController(null, service, new MaterialBusinessFeed(db, service), new MaterialLedgerFeed(db, service));
        assertEquals(401, controller.materialExpenses(null, "2024-04", "", 0, 20).getStatusCode().value());
        verifyNoInteractions(db);
        assertEquals(401, controller.materialExpenses("B".repeat(43), "2024-04", "", 0, 20).getStatusCode().value());
        assertEquals(401, new MaterialIntegrationController(null, new MaterialExpenseFeed(db, "", ""), null, null)
            .materialExpenses(TOKEN, "2024-04", "", 0, 20).getStatusCode().value());
        assertEquals(401, controller.materialOutbound(null, "", 0, 20).getStatusCode().value());
        assertEquals(401, controller.materialOutbound("B".repeat(43), "", 0, 20).getStatusCode().value());
        assertEquals(401, controller.materialLedger(null, "", "movements", 0, 20).getStatusCode().value());
        assertEquals(403, controller.materialLedger(TOKEN, "", "movements", 0, 20).getStatusCode().value());
        assertEquals(403, controller.materialLedger(TOKEN, "", "other", 0, 20).getStatusCode().value());
        assertEquals(401, controller.businessData("material-catalog", null, 0, 20).getStatusCode().value());
        assertEquals(403, controller.businessData("material-catalog", TOKEN, 0, 20).getStatusCode().value());
        var authorizedDb = mock(JdbcTemplate.class);
        when(authorizedDb.queryForList(anyString(), eq(Boolean.class), anyString(), anyBoolean())).thenReturn(List.of(true));
        var authorizedFeed = feed(authorizedDb);
        var authorized = new MaterialIntegrationController(null, authorizedFeed, null,
            new MaterialLedgerFeed(authorizedDb, authorizedFeed));
        assertEquals(400, authorized.materialLedger(TOKEN, "", "other", 0, 20).getStatusCode().value());
        assertEquals(400, controller.materialExpenses(TOKEN, "2024-13", "", 0, 20).getStatusCode().value());
        assertEquals(409, controller.materialExpenses(TOKEN, "2024-04", "unknown", 1, 20).getStatusCode().value());
        assertEquals(400, controller.materialOutbound(TOKEN, "", 1, 20).getStatusCode().value());
        assertEquals(400, controller.materialOutbound(TOKEN, "", 0, 0).getStatusCode().value());
        assertTrue(controller.manifest().toString().contains("materialExpensesPath"));
        assertTrue(controller.manifest().toString().contains("materialOutboundPath"));
        assertTrue(controller.manifest().toString().contains("datasets=[material-ledger, material-expenses, material-outbound]"));
    }

    @Test @EnabledIfEnvironmentVariable(named=JDBC, matches="jdbc:postgresql://127\\.0\\.0\\.1:56547/postgres")
    void postgresFiltersAndPinsAnImmutableSnapshot() throws Exception {
        try (var source = new SingleConnectionDataSource(System.getenv("LABOS_FEED_TEST_JDBC"), "postgres", "", true)) {
            var db = new JdbcTemplate(source);
            db.execute("""
                CREATE TEMP TABLE lab_material_expense_credential(singleton boolean PRIMARY KEY,sha256 text);
                CREATE TEMP TABLE lab_arrival(id bigint,request_id bigint,status text);
                CREATE TEMP TABLE lab_receipt(id bigint,arrival_id bigint,stock_id bigint,type text,
                    qty_m bigint,event_date date,original_id bigint,amount_cents bigint);
                CREATE TEMP TABLE lab_receipt_price(receipt_id bigint,state text);
                CREATE TEMP TABLE lab_movement(id bigint,stock_id bigint,source text);
                CREATE TEMP TABLE lab_cost_correction(movement_id bigint,delta_cents bigint);
                INSERT INTO lab_arrival VALUES (1,10,'approved'),(2,11,'pending');
                INSERT INTO lab_receipt VALUES
                  (1,1,20,'acceptance',1,'2024-04-01',null,100),
                  (2,1,20,'acceptance',1,'2024-04-02',null,0),
                  (3,1,20,'acceptance',1,'2024-04-03',null,0),
                  (4,1,20,'acceptance',1,'2024-04-04',null,200),
                  (5,1,20,'reversal',-1,'2024-05-01',4,-200),
                  (6,1,20,'acceptance',1,null,null,300),
                  (7,2,20,'acceptance',1,'2024-04-07',null,400),
                  (8,1,20,'rejection',0,'2024-04-08',null,0),
                  (9,null,20,'acceptance',1,'2024-04-09',null,600),
                  (10,1,20,'acceptance',1,'2024-05-01',null,700);
                INSERT INTO lab_receipt_price VALUES (3,'pending');
                INSERT INTO lab_movement VALUES (30,20,'receipt:1');
                INSERT INTO lab_cost_correction VALUES (30,25);
                """);
            migrateCredentials(db);
            var feed = feed(db);
            var first = feed.authorizedPage(TOKEN, "2024-04", "", 0, 1);
            assertEquals(2, first.get("totalCount"));
            assertEquals("125", first.get("totalAmountCents"));
            assertEquals("125", item(first).get("amountCents"));
            assertEquals("1", item(first).get("id"));
            String snapshot = (String) first.get("snapshot");
            db.update("DELETE FROM lab_receipt WHERE id=2");
            var second = feed.authorizedPage(TOKEN, "2024-04", snapshot, 1, 1);
            assertEquals("2", item(second).get("id"));
            assertEquals("0", item(second).get("amountCents"));
            assertEquals(false, second.get("hasMore"));
            assertThrows(ServiceException.class, () -> feed.authorizedPage(TOKEN, "2024-05", snapshot, 1, 1));
            assertEquals(1, feed.authorizedPage(TOKEN, "2024-04", "", 0, 2).get("totalCount"));
            assertEquals(0, feed.authorizedPage(TOKEN, "2024-06", "", 0, 2).get("totalCount"));
            var complete = feed.authorizedPage(TOKEN, "", "", 0, 1);
            assertEquals(2, complete.get("totalCount"));
            assertFalse(complete.containsKey("firstMonth"));
            assertTrue(complete.get("throughMonth").toString().matches("[0-9]{4}-[0-9]{2}"));
            String key = (String) complete.get("snapshot");
            db.update("DELETE FROM lab_receipt WHERE id=10");
            assertEquals("10", item(feed.authorizedPage(TOKEN, "", key, 1, 1)).get("id"));
            assertThrows(ServiceException.class, () -> feed.authorizedPage(TOKEN, "2024-04", key, 1, 1));
            var anchored = feed(db, "2024-05").authorizedPage(TOKEN, "", "", 0, 2);
            assertEquals("2024-05", anchored.get("firstMonth"));
            assertEquals(0, anchored.get("totalCount"));

            var adminInstance = feed(db);
            var created = adminInstance.createConnection("独立接入", true, false);
            String issued = (String) created.get("token");
            long id = Long.parseLong((String) ((Map<?, ?>) created.get("connection")).get("id"));
            assertTrue(issued.matches("[A-Za-z0-9_-]{43}"));
            assertEquals(2, feed.connections().size());
            assertFalse(feed.connections().getLast().containsKey("sha256"));
            assertNotEquals(issued, db.queryForObject("SELECT sha256 FROM lab_material_integration WHERE id=?", String.class, id));
            assertEquals("10", item(feed.authorizedPage(TOKEN, "", key, 1, 1)).get("id"));
            assertEquals(409, assertThrows(ServiceException.class, () -> feed.authorizedPage(issued, "", key, 1, 1)).getCode());
            assertEquals(1, feed.authorizedPage(issued, "", "", 0, 2).get("totalCount"));
            adminInstance.updateConnection(id, 1, "独立接入（改名）", false, null);
            assertEquals(409, assertThrows(ServiceException.class, () -> adminInstance.deleteConnection(id, 1)).getCode());
            assertEquals(401, assertThrows(ServiceException.class, () -> feed.authorizedPage(issued, "", "", 0, 2)).getCode());
            adminInstance.updateConnection(id, 2, null, true, null);
            assertEquals(1, feed.authorizedPage(issued, "", "", 0, 2).get("totalCount"));
            String rotated = (String) adminInstance.rotateConnection(id, 3).get("token");
            assertEquals(401, assertThrows(ServiceException.class, () -> feed.authorizedPage(issued, "", "", 0, 2)).getCode());
            assertEquals(1, feed.authorizedPage(rotated, "", "", 0, 2).get("totalCount"));
            adminInstance.deleteConnection(id, 4);
            assertEquals(401, assertThrows(ServiceException.class, () -> feed.authorizedPage(rotated, "", "", 0, 2)).getCode());
            assertEquals(1, feed.authorizedPage(TOKEN, "", "", 0, 2).get("totalCount"));
            adminInstance.deleteConnection(0, 1);
            assertEquals(401, assertThrows(ServiceException.class, () -> feed.authorizedPage(TOKEN, "", "", 0, 2)).getCode());
        }
    }

    @Test @EnabledIfEnvironmentVariable(named=JDBC, matches="jdbc:postgresql://127\\.0\\.0\\.1:56547/postgres")
    void migratesExistingManagedCredential() throws Exception {
        try (var source = new SingleConnectionDataSource(System.getenv(JDBC), "postgres", "", true)) {
            var db = new JdbcTemplate(source);
            String hash = HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(TOKEN.getBytes(StandardCharsets.UTF_8)));
            db.execute("CREATE TEMP TABLE lab_material_expense_credential(singleton boolean PRIMARY KEY,sha256 text)");
            db.update("INSERT INTO lab_material_expense_credential VALUES (true,?)", hash);
            migrateCredentials(db);
            var service = new MaterialExpenseFeed(db, "", "");
            assertEquals("0", service.connections().getFirst().get("id"));
            assertEquals(400, assertThrows(ServiceException.class, () -> service.authorizedOutboundPage(TOKEN, "", 0, 0)).getCode());
            service.updateConnection(0, 1, null, false, null);
            assertEquals(401, assertThrows(ServiceException.class, () -> service.authorizedOutboundPage(TOKEN, "", 0, 0)).getCode());
        }
    }

    private static void migrateCredentials(JdbcTemplate db) throws Exception {
        String migration = Files.readString(Path.of("../../sql/076-material-integration-connections.sql"));
        db.execute(migration.replace("CREATE TABLE lab_material_integration", "CREATE TEMP TABLE lab_material_integration"));
        db.execute(Files.readString(Path.of("../../sql/079-integration-business-data.sql")));
    }

    private Map<?, ?> item(Map<String, Object> page) {
        return (Map<?, ?>) ((List<?>) page.get("items")).getFirst();
    }
}
