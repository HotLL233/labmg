package com.ruoyi.lab.controller;

import jakarta.servlet.FilterChain;
import jakarta.servlet.ServletException;
import jakarta.servlet.http.HttpServletRequest;
import jakarta.servlet.http.HttpServletResponse;
import java.io.IOException;
import java.net.URI;
import java.util.Locale;
import org.springframework.core.Ordered;
import org.springframework.core.annotation.Order;
import org.springframework.stereotype.Component;
import org.springframework.web.filter.OncePerRequestFilter;

/** Reject cross-origin or oversized public writes before JSON parsing, even with global CORS enabled. */
@Component @Order(Ordered.HIGHEST_PRECEDENCE)
public class MaterialPublicBorrowFilter extends OncePerRequestFilter {
    private static int port(URI uri){return uri.getPort()>=0?uri.getPort():"https".equalsIgnoreCase(uri.getScheme())?443:80;}
    private static boolean sameOrigin(HttpServletRequest req){
        try{
            String origin=req.getHeader("Origin"),host=req.getHeader("Host"),scheme=req.getHeader("X-Forwarded-Proto");
            if(scheme==null||scheme.isBlank())scheme=req.getScheme();
            if(origin==null||origin.length()>512||host==null||host.length()>300||host.contains(",")||scheme.contains(","))return false;
            URI from=URI.create(origin),to=URI.create(scheme+"://"+host);
            return ("http".equalsIgnoreCase(from.getScheme())||"https".equalsIgnoreCase(from.getScheme())) && from.getHost()!=null && to.getHost()!=null &&
                from.getRawUserInfo()==null && to.getRawUserInfo()==null && from.getRawQuery()==null && from.getRawFragment()==null && to.getRawQuery()==null && to.getRawFragment()==null &&
                (from.getRawPath()==null||from.getRawPath().isEmpty()) && (to.getRawPath()==null||to.getRawPath().isEmpty()) &&
                from.getScheme().equalsIgnoreCase(to.getScheme()) && from.getHost().equalsIgnoreCase(to.getHost()) && port(from)==port(to);
        }catch(IllegalArgumentException e){return false;}
    }
    private static void reject(HttpServletResponse response,int status,String message) throws IOException {
        response.setStatus(status);response.setCharacterEncoding("UTF-8");response.setContentType("application/json");response.getWriter().write("{\"code\":"+status+",\"msg\":\""+message+"\"}");
    }
    @Override protected void doFilterInternal(HttpServletRequest request,HttpServletResponse response,FilterChain chain) throws ServletException,IOException {
        if(request.getRequestURI().startsWith("/api/lab/public-borrow/")){response.setHeader("Cache-Control","no-store");response.setHeader("X-Robots-Tag","noindex, nofollow");}
        if(request.getRequestURI().startsWith("/api/lab/public-borrow/") && "POST".equalsIgnoreCase(request.getMethod())){
            long size=request.getContentLengthLong();String type=request.getContentType();
            if(size<0||size>8192){reject(response,413,"请求大小无效");return;}
            if(type==null||!type.toLowerCase(Locale.ROOT).split(";",2)[0].trim().equals("application/json")){reject(response,415,"仅支持 JSON 请求");return;}
            if(!sameOrigin(request)){reject(response,403,"仅允许当前站点提交");return;}
        }
        chain.doFilter(request,response);
    }
}
