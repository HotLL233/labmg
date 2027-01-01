package com.ruoyi.framework.web.service;

import com.alibaba.fastjson2.JSON;
import com.alibaba.fastjson2.JSONObject;
import com.ruoyi.common.constant.CacheConstants;
import com.ruoyi.common.constant.Constants;
import com.ruoyi.common.core.domain.entity.SysUser;
import com.ruoyi.common.core.domain.model.LoginUser;
import com.ruoyi.common.core.redis.RedisCache;
import com.ruoyi.common.exception.ServiceException;
import com.ruoyi.common.utils.DateUtils;
import com.ruoyi.common.utils.MessageUtils;
import com.ruoyi.common.utils.SecurityUtils;
import com.ruoyi.common.utils.ip.IpUtils;
import com.ruoyi.framework.manager.AsyncManager;
import com.ruoyi.framework.manager.factory.AsyncFactory;
import com.ruoyi.system.service.ISysUserService;
import java.io.IOException;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.time.Duration;
import java.time.Instant;
import java.util.Base64;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.UUID;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

/**
 * LabFlow 同域 SSO 票据校验与共用账号密码登录适配服务。
 */
@Service
public class LabFlowSsoService
{
    private static final Logger log = LoggerFactory.getLogger(LabFlowSsoService.class);
    private static final String JTI_PREFIX = "labflow_sso_jti:";
    private static final String READONLY_ROLE_KEY = "INVENTORY_VIEWER";

    private final JdbcTemplate db;
    private final RedisCache redisCache;
    private final TokenService tokenService;
    private final ISysUserService userService;
    private final SysPermissionService permissionService;
    private final String ssoSecret;
    private final String labFlowBaseUrl;
    private final HttpClient httpClient = HttpClient.newBuilder()
        .version(HttpClient.Version.HTTP_1_1)
        .connectTimeout(Duration.ofSeconds(5))
        .followRedirects(HttpClient.Redirect.NEVER)
        .build();

    @Autowired
    public LabFlowSsoService(
            JdbcTemplate db,
            RedisCache redisCache,
            TokenService tokenService,
            ISysUserService userService,
            SysPermissionService permissionService,
            @Value("${labflow.sso.secret:}") String ssoSecret,
            @Value("${labflow.sso.base-url:http://127.0.0.1:8000}") String labFlowBaseUrl)
    {
        this.db = db;
        this.redisCache = redisCache;
        this.tokenService = tokenService;
        this.userService = userService;
        this.permissionService = permissionService;
        this.ssoSecret = ssoSecret == null ? "" : ssoSecret.strip();
        this.labFlowBaseUrl = (labFlowBaseUrl == null || labFlowBaseUrl.isBlank()
            ? "http://127.0.0.1:8000" : labFlowBaseUrl.strip()).replaceAll("/+$", "");
    }

    public boolean isEnabled()
    {
        return ssoSecret.length() >= 16;
    }

    /**
     * 校验 LabFlow 签发的一次性跳转票据，并绑定/创建只读账号后签发本系统会话。
     */
    @Transactional
    public String ssoLogin(String ticket, boolean rememberSession)
    {
        if (!isEnabled())
        {
            throw new ServiceException("未配置 LabFlow SSO 共享密钥", 503);
        }
        if (ticket == null || ticket.isBlank() || ticket.length() > 4096)
        {
            throw new ServiceException("SSO 票据缺失或格式无效", 400);
        }
        String[] parts = ticket.strip().split("\\.", -1);
        if (parts.length != 2 || parts[0].isEmpty() || parts[1].isEmpty())
        {
            throw new ServiceException("SSO 票据格式无效", 401);
        }
        String payloadB64 = parts[0];
        String sigB64 = parts[1];
        verifySignature(payloadB64, sigB64);

        JSONObject payload;
        try
        {
            byte[] decoded = Base64.getUrlDecoder().decode(payloadB64);
            payload = JSON.parseObject(new String(decoded, StandardCharsets.UTF_8));
        }
        catch (RuntimeException e)
        {
            throw new ServiceException("SSO 票据载荷无效", 401);
        }
        if (payload == null)
        {
            throw new ServiceException("SSO 票据载荷为空", 401);
        }

        if (!"labflow".equals(payload.getString("iss")) || !"labos-wz".equals(payload.getString("aud")))
        {
            throw new ServiceException("SSO 票据签发方或受众不匹配", 401);
        }
        long uid = payload.getLongValue("uid", -1L);
        String username = Objects.toString(payload.getString("username"), "").strip();
        String employeeNo = Objects.toString(payload.getString("employee_no"), "").strip();
        long exp = payload.getLongValue("exp", -1L);
        String jti = Objects.toString(payload.getString("jti"), "").strip();
        if (uid < 1 || username.isEmpty() || jti.isEmpty() || jti.length() > 128)
        {
            throw new ServiceException("SSO 票据身份字段无效", 401);
        }
        long now = Instant.now().getEpochSecond();
        if (exp < now)
        {
            throw new ServiceException("SSO 票据已过期，请从 LabFlow 重新进入", 401);
        }

        long ttlSeconds = Math.max(5L, Math.min(exp - now + 5L, 3600L));
        if (!redisCache.reserve(JTI_PREFIX + jti, Duration.ofSeconds(ttlSeconds)))
        {
            throw new ServiceException("SSO 票据已使用或已失效，请从 LabFlow 重新进入", 401);
        }

        return bindOrCreateAndIssueToken(uid, username, employeeNo, rememberSession, "SSO");
    }

    /**
     * 调用 LabFlow 内部认证接口校验账号密码，通过后绑定本地用户并签发会话。
     */
    @Transactional
    public String verifyAndLogin(String username, String password, boolean rememberSession)
    {
        if (!isEnabled() || username == null || username.isBlank() || password == null || password.isEmpty())
        {
            return null;
        }
        JSONObject data;
        try
        {
            String body = JSON.toJSONString(Map.of("username", username.strip(), "password", password));
            HttpRequest request = HttpRequest.newBuilder(URI.create(labFlowBaseUrl + "/api/internal/auth/verify"))
                .timeout(Duration.ofSeconds(5))
                .header("Content-Type", "application/json")
                .header("X-LabFlow-Internal-Auth", ssoSecret)
                .POST(HttpRequest.BodyPublishers.ofString(body, StandardCharsets.UTF_8))
                .build();
            HttpResponse<String> response = httpClient.send(request, HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8));
            int status = response.statusCode();
            if (status == 403)
            {
                AsyncManager.me().execute(AsyncFactory.recordLogininfor(username, Constants.LOGIN_FAIL, "LabFlow 账号无物资管理访问权限"));
                throw new ServiceException("该 LabFlow 账号未开通物资管理访问权限或为公共账号", 403);
            }
            if (status != 200)
            {
                return null;
            }
            JSONObject json = JSON.parseObject(response.body());
            if (json == null || json.getIntValue("code", -1) != 0)
            {
                return null;
            }
            data = json.getJSONObject("data");
        }
        catch (InterruptedException e)
        {
            Thread.currentThread().interrupt();
            return null;
        }
        catch (IOException | RuntimeException e)
        {
            if (e instanceof ServiceException se)
            {
                throw se;
            }
            log.warn("LabFlow /api/internal/auth/verify failed for {}: {}", username, e.toString());
            return null;
        }
        if (data == null)
        {
            return null;
        }
        long uid = data.getLongValue("uid", -1L);
        String verifiedUsername = Objects.toString(data.getString("username"), "").strip();
        String employeeNo = Objects.toString(data.getString("employee_no"), "").strip();
        if (uid < 1 || verifiedUsername.isEmpty())
        {
            return null;
        }
        return bindOrCreateAndIssueToken(uid, verifiedUsername, employeeNo, rememberSession, "PASSWORD");
    }

    @Transactional
    public String bindOrCreateAndIssueToken(long uid, String username, String employeeNo, boolean rememberSession, String source)
    {
        if (username.length() < 2 || username.length() > 30 || username.codePoints().anyMatch(Character::isISOControl))
        {
            throw new ServiceException("LabFlow 用户名长度须为 2 至 30 个字符", 400);
        }
        String safeEmpNo = employeeNo.length() > 64 ? employeeNo.substring(0, 64) : employeeNo;

        db.queryForList("SELECT pg_advisory_xact_lock(hashtextextended(?, 74209))", Long.toString(uid));
        db.queryForList("SELECT pg_advisory_xact_lock(hashtextextended(lower(?), 37))", username);

        List<Map<String, Object>> byUid = db.queryForList(
            "SELECT user_id, user_name, status, labflow_user_id, employee_no FROM sys_user WHERE labflow_user_id=? AND del_flag='0' FOR UPDATE",
            uid);
        Map<String, Object> existing = byUid.isEmpty() ? null : byUid.getFirst();
        if (existing == null)
        {
            List<Map<String, Object>> byName = db.queryForList(
                "SELECT user_id, user_name, status, labflow_user_id, employee_no FROM sys_user WHERE lower(user_name)=lower(?) AND del_flag='0' FOR UPDATE",
                username);
            if (!byName.isEmpty())
            {
                existing = byName.getFirst();
                Object boundUid = existing.get("labflow_user_id");
                if (boundUid != null && ((Number) boundUid).longValue() != uid)
                {
                    throw new ServiceException("本地账号已绑定其他 LabFlow 身份，请联系物资管理员核对", 409);
                }
            }
        }

        long userId;
        String effectiveUsername;
        if (existing != null)
        {
            userId = ((Number) existing.get("user_id")).longValue();
            effectiveUsername = (String) existing.get("user_name");
            if (!"0".equals(existing.get("status")))
            {
                AsyncManager.me().execute(AsyncFactory.recordLogininfor(effectiveUsername, Constants.LOGIN_FAIL, "账号已被停用"));
                throw new ServiceException("账号已被停用，请联系物资管理员", 403);
            }
            if (existing.get("labflow_user_id") == null || (!safeEmpNo.isEmpty() && !safeEmpNo.equals(existing.get("employee_no"))))
            {
                db.update(
                    "UPDATE sys_user SET labflow_user_id=?, employee_no=coalesce(nullif(?,''), employee_no), update_by=?, update_time=now() WHERE user_id=?",
                    uid, safeEmpNo, "labflow-sso", userId);
            }
        }
        else
        {
            List<Long> depts = db.queryForList("SELECT dept_id FROM sys_dept WHERE del_flag='0' AND status='0' ORDER BY dept_id LIMIT 1", Long.class);
            long deptId = depts.isEmpty() ? 100L : depts.getFirst();
            List<Long> roleIds = db.queryForList("SELECT role_id FROM sys_role WHERE role_key=? AND del_flag='0' AND status='0' LIMIT 1", Long.class, READONLY_ROLE_KEY);
            if (roleIds.size() != 1)
            {
                throw new ServiceException("系统缺少默认只读角色 INVENTORY_VIEWER", 500);
            }
            String randomHash = SecurityUtils.encryptPassword(UUID.randomUUID().toString() + "!Aa1");
            userId = db.queryForObject(
                "INSERT INTO sys_user(dept_id, user_name, nick_name, password, status, pwd_update_date, labflow_user_id, employee_no, create_by, create_time) "
                    + "VALUES (?, ?, ?, ?, '0', now(), ?, ?, 'labflow-sso', now()) RETURNING user_id",
                Long.class, deptId, username, username, randomHash, uid, safeEmpNo.isEmpty() ? null : safeEmpNo);
            db.update("INSERT INTO sys_user_role(user_id, role_id) VALUES (?, ?)", userId, roleIds.getFirst());
            db.update(
                "INSERT INTO lab_audit_event(action, entity, entity_id, user_id, display_name, detail) VALUES ('CREATE', 'users', ?, ?, ?, ?)",
                Long.toString(userId), userId, username,
                "LabFlow " + source + " 首次登录自动建档（uid=" + uid + "，默认角色=" + READONLY_ROLE_KEY + "）");
            effectiveUsername = username;
        }

        SysUser user = userService.selectUserById(userId);
        LoginUser loginUser = new LoginUser(user.getUserId(), user.getDeptId(), user, permissionService.getMenuPermission(user));
        if (rememberSession)
        {
            loginUser.setRememberUntil(System.currentTimeMillis() + Duration.ofDays(7).toMillis());
        }
        String token = tokenService.createToken(loginUser);
        redisCache.deleteObject(CacheConstants.PWD_ERR_CNT_KEY + username);
        if (!effectiveUsername.equals(username))
        {
            redisCache.deleteObject(CacheConstants.PWD_ERR_CNT_KEY + effectiveUsername);
        }
        userService.updateLoginInfo(userId, IpUtils.getIpAddr(), DateUtils.getNowDate());
        AsyncManager.me().execute(AsyncFactory.recordLogininfor(effectiveUsername, Constants.LOGIN_SUCCESS,
            MessageUtils.message("user.login.success") + " (LabFlow " + source + ")"));
        return token;
    }

    private void verifySignature(String payloadB64, String sigB64)
    {
        try
        {
            Mac mac = Mac.getInstance("HmacSHA256");
            mac.init(new SecretKeySpec(ssoSecret.getBytes(StandardCharsets.UTF_8), "HmacSHA256"));
            byte[] digest = mac.doFinal(payloadB64.getBytes(StandardCharsets.US_ASCII));
            String expected = Base64.getUrlEncoder().withoutPadding().encodeToString(digest);
            if (!MessageDigest.isEqual(expected.getBytes(StandardCharsets.US_ASCII), sigB64.getBytes(StandardCharsets.US_ASCII)))
            {
                throw new ServiceException("SSO 票据签名无效", 401);
            }
        }
        catch (GeneralSecurityException e)
        {
            throw new IllegalStateException("HMAC-SHA256 初始化失败", e);
        }
    }
}
