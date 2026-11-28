package com.ruoyi.lab.service;
import static org.junit.jupiter.api.Assertions.*;
import org.junit.jupiter.api.Test;
class MaterialMobileBaseTest {
 @Test void onlyConfiguredSecureNonLoopbackOriginIsAdvertised(){
  assertEquals("https://lab.example.com:8443",MaterialDictionaryService.mobileBaseUrl("https://lab.example.com:8443/"));
  assertEquals("https://192.168.1.10:8443",MaterialDictionaryService.mobileBaseUrl("https://192.168.1.10:8443"));
  assertEquals("https://lab.example.com",MaterialDictionaryService.mobileBaseUrl("https://LAB.example.com:443"));
  assertEquals("https://lab.example.com",MaterialDictionaryService.mobileBaseUrl("https://lab.example.com"));
  assertEquals("https://lab.example.com:444",MaterialDictionaryService.mobileBaseUrl("https://lab.example.com:444"));
  for(String value:new String[]{"", "http://192.168.1.10:8443", "https://localhost:8443", "https://127.0.0.1:8443", "https://0.0.0.0:8443", "https://u:p@lab.example.com:8443", "https://lab.example.com:8443/path", "https://lab.example.com:8443?q=1", "https://lab.example.com:0", "https://lab.example.com:65536", "https://[::1]:8443"})assertEquals("",MaterialDictionaryService.mobileBaseUrl(value),value);
  assertEquals("",MaterialDictionaryService.mobileBaseUrl(null));
 }
}
