package com.ruoyi.web.config;

import com.ruoyi.common.core.domain.model.LoginBody;
import com.ruoyi.common.exception.user.CaptchaException;
import com.ruoyi.common.exception.user.CaptchaExpireException;
import com.ruoyi.common.exception.user.UserPasswordNotMatchException;
import com.ruoyi.framework.web.service.SysLoginService;
import com.ruoyi.web.controller.system.SysLoginController;
import org.junit.jupiter.api.Test;
import org.springframework.test.util.ReflectionTestUtils;
import static org.junit.jupiter.api.Assertions.*;
import static org.mockito.ArgumentMatchers.*;
import static org.mockito.Mockito.*;

class CaptchaLoginTest {
    @Test void knownLoginFailuresAreDefiniteAndRedacted() {
        var login=mock(SysLoginService.class);var controller=new SysLoginController();ReflectionTestUtils.setField(controller,"loginService",login);
        var config=mock(com.ruoyi.system.service.ISysConfigService.class);when(config.selectCaptchaEnabled()).thenReturn(true);ReflectionTestUtils.setField(controller,"configService",config);
        var body=new LoginBody();body.setUsername("admin");body.setPassword("not-a-real-secret");body.setCode("x");body.setUuid("id");
        when(login.login(anyString(),anyString(),anyString(),anyString(),anyBoolean())).thenThrow(new CaptchaExpireException(),new CaptchaException(),new UserPasswordNotMatchException());
        for(int i=0;i<3;i++){var result=controller.login(body);assertEquals(400,result.get("code"));assertEquals(true,result.get("captchaRequired"));assertTrue(result.get("msg").toString().contains("图片中的数字"));assertFalse(result.toString().contains("not-a-real-secret"));}
    }
    @Test void unexpectedErrorsAreNotPresentedAsKnownCredentialFailures() {
        var login=mock(SysLoginService.class);var controller=new SysLoginController();ReflectionTestUtils.setField(controller,"loginService",login);
        var body=new LoginBody();body.setUsername("admin");body.setPassword("test");body.setCode("x");body.setUuid("id");
        when(login.login(anyString(),anyString(),anyString(),anyString(),anyBoolean())).thenThrow(new IllegalStateException("internal"));assertThrows(IllegalStateException.class,()->controller.login(body));
    }
}
