package com.ruoyi.web.config;

import static org.junit.jupiter.api.Assertions.*;
import org.junit.jupiter.api.Test;
import org.springframework.jdbc.core.JdbcTemplate;
import static org.mockito.Mockito.*;
import static org.mockito.ArgumentMatchers.*;

class AdminBootstrapTest
{
    @Test void rejectsMissingAndShortPasswords()
    {
        assertThrows(IllegalStateException.class, () -> AdminBootstrap.validateInitialPassword(null));
        assertThrows(IllegalStateException.class, () -> AdminBootstrap.validateInitialPassword("admin123"));
        assertThrows(IllegalStateException.class, () -> AdminBootstrap.validateInitialPassword("a".repeat(65)));
    }
    @Test void rejectsPasswordsBeyondBcryptByteLimit()
    {
        assertThrows(IllegalStateException.class, () -> AdminBootstrap.validateInitialPassword("密".repeat(25)));
    }
    @Test void generatedPasswordsAreAcceptedByLoginAndBcrypt()
    {
        String password = "generated-bootstrap-password-2026";
        assertTrue(password.length() <= com.ruoyi.common.constant.UserConstants.PASSWORD_MAX_LENGTH);
        assertTrue(com.ruoyi.common.utils.SecurityUtils.matchesPassword(password,
                com.ruoyi.common.utils.SecurityUtils.encryptPassword(password)));
    }
    @Test void acceptsGeneratedPassword()
    {
        assertDoesNotThrow(() -> AdminBootstrap.validateInitialPassword("a-generated-long-password-2026"));
    }
    @Test void neverResetsAnExistingPassword()
    {
        JdbcTemplate jdbc = mock(JdbcTemplate.class);
        when(jdbc.queryForObject(anyString(), eq(String.class))).thenReturn("existing-bcrypt-hash");
        AdminBootstrap bootstrap = new AdminBootstrap(jdbc, "", "s".repeat(32));
        assertDoesNotThrow(() -> bootstrap.run(null));
        verify(jdbc).queryForObject(contains("FOR UPDATE"), eq(String.class));
        verifyNoMoreInteractions(jdbc);
    }
    @Test void rejectsShortTokenSecretBeforeAnyDatabaseWrite()
    {
        JdbcTemplate jdbc = mock(JdbcTemplate.class);
        AdminBootstrap bootstrap = new AdminBootstrap(jdbc, "valid-bootstrap-password", "short");
        assertThrows(IllegalStateException.class, () -> bootstrap.run(null));
        verifyNoInteractions(jdbc);
    }

}
