package com.ruoyi.lab.controller;

import com.ruoyi.common.annotation.Anonymous;
import com.ruoyi.common.annotation.RateLimiter;
import com.ruoyi.common.core.domain.AjaxResult;
import com.ruoyi.lab.service.MaterialGuestBorrowService;
import jakarta.servlet.http.HttpServletResponse;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.node.ObjectNode;

/** Public, rate-limited endpoints expose no user lists or monetary values. */
@RestController @RequestMapping("/api/lab/public-borrow")
public class MaterialPublicBorrowController {
    private final MaterialGuestBorrowService guests;
    public MaterialPublicBorrowController(MaterialGuestBorrowService guests){this.guests=guests;}
    private void noStore(HttpServletResponse r){r.setHeader("Cache-Control","no-store");r.setHeader("X-Robots-Tag","noindex, nofollow");}
    @Anonymous @RateLimiter(key="public-borrow-item:",time=60,count=180)
    @GetMapping("/items/{kind}/{code}") public AjaxResult item(@PathVariable String kind,@PathVariable String code,HttpServletResponse response){noStore(response);return AjaxResult.success(guests.publicItem(kind,code));}
    @Anonymous @RateLimiter(key="public-borrow-apply:",time=60,count=30)
    @PostMapping("/items/{kind}/{code}/requests") public AjaxResult apply(@PathVariable String kind,@PathVariable String code,@RequestBody ObjectNode b,HttpServletResponse response){noStore(response);return AjaxResult.success(guests.apply(kind,code,b));}
    @Anonymous @RateLimiter(key="public-borrow-claim:",time=60,count=90)
    @PostMapping("/claim") public AjaxResult claim(@RequestBody ObjectNode b,HttpServletResponse response){noStore(response);return AjaxResult.success(guests.claimStatus(b));}
    @Anonymous @RateLimiter(key="public-borrow-return:",time=60,count=30)
    @PostMapping("/return") public AjaxResult returnRequest(@RequestBody ObjectNode b,HttpServletResponse response){noStore(response);return AjaxResult.success(guests.requestReturn(b));}
}
