# 编程猫社区 API 文档

基于 Swagger UI 的[编程猫社区](https://shequ.codemao.cn) API 交互式文档，支持在线 Try it out 测试。

## 功能

- **Swagger UI** — 浏览全部 142 个 API 接口，含请求/响应 Schema
- **反向代理** — Try it out 请求通过 Rust 后端转发，无 CORS 问题
- **Cookie 注入** — 页面顶部粘贴 Token 一键写入 Cookie，认证后即可调用需登录的接口

## 快速开始

```bash
cargo run
# 浏览器访问 http://localhost:8080
```

## 路由

| 路径 | 说明 |
|------|------|
| `/` | Swagger UI 页面 |
| `/openapi.json` | 重写后的 OpenAPI 规范（server URL 指向本地代理） |
| `/proxy/api/*` | → `api.codemao.cn` |
| `/proxy/creation/*` | → `api-creation.codemao.cn` |
| `/proxy/coll/*` | → `socketcoll.codemao.cn` |

## 认证使用

1. 打开 `http://localhost:8080`
2. 在页面顶部 `🍪 authorization=` 输入框粘贴 JWT Token
3. 点击 **保存**
4. 选择接口 → Try it out → Execute，请求自动携带认证 Cookie

## 技术栈

- **Rust** (actix-web) — HTTP 服务 + 反向代理
- **reqwest** — 上游请求转发
- **Swagger UI 5** — API 文档渲染

## 数据来源

本项目的 OpenAPI 文档合并自以下来源：

- **[lambdark](https://github.com/lambdark/codemao-api)** 收集的接口文档（[在线文档](https://codemao.lambdark.com/)）
- **[CodemaoEDUTools](https://github.com/Wangs-official/CodemaoEDUTools)** — WangZixu 逆向整理的 API 参考
- **JS Bundle 逆向** — 使用 Claude Code 阅读 `shequ.codemao.cn` 前端打包代码挖出的未公开接口

共计覆盖认证、用户、社区、作品、评论、Nemo、教育云等业务领域。

## License

本项目代码部分 (src/) 以 **木兰宽松许可证 v2 (Mulan PSL v2)** 发布。

API 文档内容来自社区贡献，分别按原许可使用：
- [lambdark/codemao-api](https://github.com/lambdark/codemao-api) — CC BY 4.0
- [CodemaoEDUTools](https://github.com/Wangs-official/CodemaoEDUTools) — Apache 2.0
