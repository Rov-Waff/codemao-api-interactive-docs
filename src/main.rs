use actix_web::{web, App, HttpServer, HttpRequest, HttpResponse};
use actix_cors::Cors;
use std::collections::HashMap;

/// 应用共享状态
struct AppState {
    /// 重写过 server URL 的 openapi spec (JSON 字符串)
    openapi_spec: String,
    /// HTTP 客户端（连接池复用）
    client: reqwest::Client,
    /// 后端名称 → 上游 URL 映射
    upstreams: HashMap<&'static str, &'static str>,
}

/// 内嵌 Swagger UI HTML 页面（含 Cookie 注入条）
const SWAGGER_UI_HTML: &str = r##"<!DOCTYPE html>
<html lang="zh-CN">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>编程猫社区 API 文档</title>
    <link rel="stylesheet" href="https://unpkg.com/swagger-ui-dist@5.18.3/swagger-ui.css">
    <style>
        html { box-sizing: border-box; overflow-y: scroll; }
        *, *:before, *:after { box-sizing: inherit; }
        body { margin: 0; background: #fafafa; }
        .topbar { display: none; }
        .swagger-ui .info .title { font-size: 28px; }
        #cookie-bar {
            position: sticky; top: 0; z-index: 9999;
            display: flex; align-items: center; gap: 8px;
            padding: 8px 16px;
            background: #1b1b1b; color: #f0f0f0;
            font-size: 13px;
            box-shadow: 0 1px 4px rgba(0,0,0,.3);
        }
        #cookie-bar label { white-space: nowrap; }
        #cookie-bar input {
            flex: 1; padding: 6px 10px; border: 1px solid #555;
            border-radius: 4px; background: #2a2a2a; color: #f0f0f0;
            font-family: monospace; font-size: 12px;
        }
        #cookie-bar button {
            padding: 6px 16px; border: none; border-radius: 4px;
            background: #49cc90; color: #fff; font-weight: 600; cursor: pointer;
            white-space: nowrap;
        }
        #cookie-bar button:hover { background: #3ab57a; }
        #cookie-bar .status { font-size: 12px; opacity: .7; white-space: nowrap; }
    </style>
</head>
<body>
    <div id="cookie-bar">
        <label>🍪 cookies=</label>
        <input id="cookie-value" type="text" placeholder="在此粘贴 JWT token，点击保存后 Try it out 即可自动带上认证 Cookie…" />
        <button onclick="setCookie()">保存</button>
        <button onclick="clearCookie()" style="background:#f44336">清除</button>
        <span class="status" id="cookie-status"></span>
    </div>
    <div id="swagger-ui"></div>
    <script src="https://unpkg.com/swagger-ui-dist@5.18.3/swagger-ui-bundle.js" crossorigin></script>
    <script src="https://unpkg.com/swagger-ui-dist@5.18.3/swagger-ui-standalone-preset.js" crossorigin></script>
    <script>
        const COOKIE_NAME = "authorization";
        function getCookie(name) {
            var m = document.cookie.match(new RegExp("(?:^|; )" + name.replace(/([.$?*|{}()\[\]\\\/+^])/g, "\\$1") + "=([^;]*)"));
            return m ? decodeURIComponent(m[1]) : "";
        }
        function setCookie() {
            var val = document.getElementById("cookie-value").value.trim();
            if (!val) { document.getElementById("cookie-status").textContent = "请输入 token"; return; }
            document.cookie = COOKIE_NAME + "=" + encodeURIComponent(val) + "; path=/; SameSite=Lax";
            document.getElementById("cookie-status").textContent = "✅ 已保存 (" + val.substring(0, 20) + "…)";
        }
        function clearCookie() {
            document.cookie = COOKIE_NAME + "=; path=/; expires=Thu, 01 Jan 1970 00:00:00 GMT";
            document.getElementById("cookie-value").value = "";
            document.getElementById("cookie-status").textContent = "❌ 已清除";
        }
        // 页面加载时回填已有 cookie
        (function() {
            var existing = getCookie(COOKIE_NAME);
            if (existing) {
                document.getElementById("cookie-value").value = existing;
                document.getElementById("cookie-status").textContent = "✅ 已有 (" + existing.substring(0, 20) + "…)";
            }
        })();
        window.onload = function () {
            SwaggerUIBundle({
                url: "/openapi.json",
                dom_id: "#swagger-ui",
                deepLinking: true,
                presets: [SwaggerUIBundle.presets.apis, SwaggerUIStandalonePreset],
                plugins: [SwaggerUIBundle.plugins.DownloadUrl],
                layout: "StandaloneLayout",
                defaultModelsExpandDepth: -1,
                defaultModelExpandDepth: 3,
                docExpansion: "list",
                filter: true,
                showExtensions: true,
                showCommonExtensions: true,
            });
        };
    </script>
</body>
</html>"##;

/// 返回 Swagger UI 页面
async fn swagger_ui() -> HttpResponse {
    HttpResponse::Ok()
        .content_type("text/html; charset=utf-8")
        .body(SWAGGER_UI_HTML)
}

/// 返回经过 server URL 重写后的 openapi.json
async fn openapi_spec(state: web::Data<AppState>) -> HttpResponse {
    HttpResponse::Ok()
        .content_type("application/json; charset=utf-8")
        .body(state.openapi_spec.clone())
}

/// 重写 Set-Cookie 响应头：剥离 Domain 和 Secure 属性，
/// 使浏览器能将 cookie 存储到 localhost 下，而不是上游域名。
fn rewrite_set_cookie(value: &[u8]) -> Vec<u8> {
    let raw = String::from_utf8_lossy(value);
    let parts: Vec<&str> = raw.split(';').collect();

    if parts.is_empty() {
        return value.to_vec();
    }

    let mut result = String::new();
    // 第一部分是 cookie 键值对，始终保留
    result.push_str(parts[0].trim());

    for part in &parts[1..] {
        let trimmed = part.trim();
        let lower = trimmed.to_lowercase();
        // 剥离 Domain：否则浏览器会因为域名不匹配（localhost != api.codemao.cn）而拒绝存储
        if lower.starts_with("domain=") {
            continue;
        }
        // 剥离 Secure：localhost 通常是 HTTP 非 HTTPS
        if lower == "secure" {
            continue;
        }
        result.push_str("; ");
        result.push_str(part);
    }

    result.into_bytes()
}

/// 反向代理处理器：将请求转发到对应的上游 API 服务器
async fn proxy_handler(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Bytes,
    path: web::Path<(String, String)>,
) -> HttpResponse {
    let (backend, remaining_path) = path.into_inner();

    // 查找上游 URL
    let upstream = match state.upstreams.get(backend.as_str()) {
        Some(url) => *url,
        None => return HttpResponse::NotFound().body(format!("未知的后端: {}", backend)),
    };

    let mut upstream_url = format!("{}/{}", upstream, remaining_path);
    // 保留原始 query string
    let query = req.query_string();
    if !query.is_empty() {
        upstream_url = format!("{}?{}", upstream_url, query);
    }

    // 构建上游请求（需要转换 Method 类型，因为 actix-web 和 reqwest 依赖不同版本的 http crate）
    let method = reqwest::Method::from_bytes(req.method().as_str().as_bytes())
        .unwrap_or(reqwest::Method::GET);
    let mut upstream_req = state.client.request(method.clone(), &upstream_url);

    // 复制请求头（排除不需要转发或由 reqwest 自行处理的）
    for (name, value) in req.headers().iter() {
        let lower = name.as_str().to_lowercase();
        if lower == "host"
            || lower == "origin"
            || lower == "referer"
            || lower == "accept-encoding"
        {
            continue;
        }
        upstream_req = upstream_req.header(name.as_str(), value.as_bytes());
    }

    // 附带请求体
    if !body.is_empty() {
        upstream_req = upstream_req.body(body.to_vec());
    }

    // 调试日志：打印转发详情
    eprintln!("[proxy] → {} {}", method, upstream_url);
    for (name, value) in req.headers().iter() {
        eprintln!("[proxy]   {}: {}", name.as_str(), value.to_str().unwrap_or("<binary>"));
    }

    // 发送请求到上游
    match upstream_req.send().await {
        Ok(upstream_resp) => {
            let status = upstream_resp.status();
            eprintln!("[proxy] ← {} {} ({} bytes)", status.as_u16(), status.canonical_reason().unwrap_or(""), upstream_resp.content_length().unwrap_or(0));
            for (name, value) in upstream_resp.headers().iter() {
                eprintln!("[proxy]   {}: {}", name.as_str(), value.to_str().unwrap_or("<binary>"));
            }
            let mut response = HttpResponse::build(actix_web::http::StatusCode::from_u16(
                status.as_u16(),
            )
            .unwrap_or(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR));

            // 复制响应头（排除 reqwest 已自动处理的编解码头）
            // Set-Cookie 需要特殊处理：剥离 Domain 和 Secure 属性
            for (name, value) in upstream_resp.headers().iter() {
                let lower = name.as_str().to_lowercase();
                if lower == "transfer-encoding" || lower == "content-encoding" {
                    continue;
                }
                if lower == "set-cookie" {
                    let rewritten = rewrite_set_cookie(value.as_bytes());
                    response.insert_header((name.as_str(), rewritten.as_slice()));
                } else {
                    response.insert_header((name.as_str(), value.as_bytes()));
                }
            }

            match upstream_resp.bytes().await {
                Ok(resp_body) => {
                    let preview = String::from_utf8_lossy(&resp_body[..resp_body.len().min(500)]);
                    eprintln!("[proxy] ← body preview: {}", preview);
                    response.body(resp_body)
                }
                Err(e) => HttpResponse::InternalServerError()
                    .body(format!("读取上游响应失败: {}", e)),
            }
        }
        Err(e) => HttpResponse::BadGateway().body(format!("代理请求失败: {}", e)),
    }
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    let host = "0.0.0.0";
    let port = 8080;

    // 读取并重写 openapi.json 中的 server URLs
    let raw_spec = include_str!("../openapi.merged.json");
    let rewritten_spec = raw_spec
        .replace("\"https://api.codemao.cn\"", "\"/proxy/api\"")
        .replace("\"https://api-creation.codemao.cn\"", "\"/proxy/creation\"")
        .replace("\"https://socketcoll.codemao.cn\"", "\"/proxy/coll\"")
        .replace("\"name\": \"cookies\"", "\"name\": \"authorization\"");

    // 创建 HTTP 客户端（连接池复用，禁止自动跟随重定向）
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("创建 HTTP 客户端失败");

    // 上游映射表
    let mut upstreams = HashMap::new();
    upstreams.insert("api", "https://api.codemao.cn");
    upstreams.insert("creation", "https://api-creation.codemao.cn");
    upstreams.insert("coll", "https://socketcoll.codemao.cn");

    let app_state = web::Data::new(AppState {
        openapi_spec: rewritten_spec,
        client,
        upstreams,
    });

    println!("===========================================");
    println!("  编程猫社区 API 文档 - Swagger UI");
    println!("  启动地址: http://{}:{}", host, port);
    println!("  OpenAPI JSON: http://{}:{}/openapi.json", host, port);
    println!("  代理规则:");
    println!("    /proxy/api/*      → api.codemao.cn");
    println!("    /proxy/creation/* → api-creation.codemao.cn");
    println!("    /proxy/coll/*     → socketcoll.codemao.cn");
    println!("===========================================");

    HttpServer::new(move || {
        let cors = Cors::permissive();

        App::new()
            .wrap(cors)
            .app_data(app_state.clone())
            .route("/", web::get().to(swagger_ui))
            .route("/openapi.json", web::get().to(openapi_spec))
            .route("/proxy/{backend}/{path:.*}", web::route().to(proxy_handler))
    })
    .bind((host, port))?
    .run()
    .await
}
