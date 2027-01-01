package com.ruoyi.web.config;

import com.ruoyi.common.utils.SecurityUtils;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.boot.ApplicationArguments;
import org.springframework.boot.ApplicationRunner;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Component;
import org.springframework.transaction.annotation.Transactional;

/** Initializes only the disabled, passwordless bootstrap account; never resets existing accounts. */
@Component
public class AdminBootstrap implements ApplicationRunner
{
    private final JdbcTemplate jdbc;
    private final String initialPassword;
    private final String tokenSecret;

    public AdminBootstrap(JdbcTemplate jdbc,
            @Value("${LABOS_ADMIN_PASSWORD:}") String initialPassword,
            @Value("${token.secret}") String tokenSecret)
    {
        this.jdbc = jdbc;
        this.initialPassword = initialPassword;
        this.tokenSecret = tokenSecret;
    }

    @Override
    @Transactional
    public void run(ApplicationArguments args)
    {
        if (tokenSecret.length() < 32)
        {
            throw new IllegalStateException("LABOS_TOKEN_SECRET must contain at least 32 characters");
        }
        // Lock serializes a first startup even if more than one instance is accidentally launched.
        String password = jdbc.queryForObject(
                "SELECT password FROM sys_user WHERE user_id = 1 FOR UPDATE", String.class);
        if (password == null || password.isBlank())
        {
            validateInitialPassword(initialPassword);
            jdbc.update("UPDATE sys_user SET password = ?, status = '0', pwd_update_date = CURRENT_TIMESTAMP "
                    + "WHERE user_id = 1", SecurityUtils.encryptPassword(initialPassword));
        }
    }

    static void validateInitialPassword(String password)
    {
        if (password == null || password.length() < 12 || password.length() > 64 || password.getBytes(java.nio.charset.StandardCharsets.UTF_8).length > 72)
        {
            throw new IllegalStateException("First startup requires LABOS_ADMIN_PASSWORD (12-64 characters)");
        }
    }
}
