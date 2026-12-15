package com.ruoyi.web.config;

import com.ruoyi.framework.web.exception.GlobalExceptionHandler;
import org.junit.jupiter.api.Test;
import org.springframework.mock.web.MockHttpServletRequest;
import static org.junit.jupiter.api.Assertions.*;

class PlatformErrorHandlingTest
{
    @Test void unexpectedErrorsNeverExposeDatabaseOrFilesystemDetails()
    {
        GlobalExceptionHandler handler = new GlobalExceptionHandler();
        MockHttpServletRequest request = new MockHttpServletRequest();
        String privateDetails = "SQL: SELECT password FROM sys_user; /private/runtime/file";
        Object message = handler.handleRuntimeException(new RuntimeException(privateDetails), request).get("msg");
        assertFalse(message.toString().contains(privateDetails));
        assertTrue(message.toString().contains("联系管理员"));
    }
    @Test void checkedErrorsAreAlsoRedacted()
    {
        Object message = new GlobalExceptionHandler().handleException(
                new Exception("private filesystem path"), new MockHttpServletRequest()).get("msg");
        assertFalse(message.toString().contains("private filesystem path"));
    }
}
