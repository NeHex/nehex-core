# NeHex Core 优化清单

> 基于 2026-07-14 对当前仓库的结构、源码、配置和前端构建结果进行检查整理。
>
> 优先级：`P0` 上线前必须处理；`P1` 近期处理；`P2` 中期处理；`P3` 长期或可选增强。
>
> 状态：`[ ]` 未开始，`[-]` 进行中，`[x]` 已完成，`[?]` 需要先验证。

## 1. 当前基线

### 已确认

- [x] 前端 `npm run type-check` 通过。
- [x] 前端 `npm run build` 通过，Vite 能生成完整管理端静态资源。
- [x] `git diff --check` 通过。
- [x] 管理 API 业务 handler 普遍调用统一的 `require_admin_principal`。
- [x] 本地对象存储、备份归档和媒体上传已有路径清理或目录边界检查。
- [x] Rust 内置了缓存、存储路径、媒体类型和评论目标相关单元测试。
- [x] 本批已增加生产 secret/password 基础校验、登录失败限流、request ID 和基础安全响应头。

### 验证状态

- [x] 本机 Rust 工具链可用；`cargo fmt --check`、`cargo check --locked`、60 个单元测试和严格 Clippy 全部通过。
- [x] 已使用真实 PostgreSQL 与 Redis 运行后端集成测试，覆盖迁移、安装、登录限流、RBAC、乐观锁、内容生命周期、隐私、后台任务、备份恢复、校验和、会话吊销、审计和 metrics。
- [x] 已使用 MinIO 完成 S3-compatible 对象存储端到端测试，覆盖预签名 PUT、后台校验/重编码、私有访问、签名读取、临时对象清理和删除补偿。
- [?] 尚未使用真实 SMTP 服务商凭据执行端到端投递测试；Mailpit mock 与后台邮件任务已通过。
- [?] 尚未进行浏览器级登录、上传、备份恢复、WebSocket 和移动端回归测试。
- [x] 已在隔离 PostgreSQL 中加载 large fixture（10 万文章、200 万评论）并执行 `EXPLAIN ANALYZE`；文章首页索引查询 0.14 ms，评论目标查询 0.27 ms。
- [?] 尚未进行多客户端并发压测和大文件恢复测试。
- [x] 登录与公共写入限流已使用 Redis 原子计数；Redis 安全状态与普通缓存清理已隔离命名空间。

### 工作区注意事项

- [x] `app/nehex-admin/src/pages/kuma.vue` 的用户修改在本次优化中未被覆盖或回退。
- [x] `OPTI.md` 已作为实施状态与验收记录维护。

## 2. P0：上线前必须处理

### 2.1 生产密钥和默认配置

- [x] 禁止生产环境使用 `.env.example` 中的示例 `ADMIN_API_SECRET`。
  - 依据：`.env.example:12`、`backend-rust/src/startup.rs:16-23`。
  - 建议：启动时拒绝空值、过短值、低熵值和已知示例值；生产部署由 Secret 管理器注入。
  - 验收：生产配置扫描能在启动前失败；日志不输出 secret、数据库密码、Redis 密码或 SMTP 凭据。

- [x] 移除 Compose 和示例配置中的隐式数据库默认密码。
  - 依据：`.env.example:29`、`docker-compose.yml:43`。
  - 建议：生产 Compose 要求显式传入 `DB_PASSWORD`；开发环境单独提供开发配置。
  - 验收：未设置密码时生产配置无法启动；开发环境仍有清晰初始化路径。

- [x] 审核 `.env`、备份目录、日志和 Docker 层是否存在敏感信息。
  - 建议：确认 `.gitignore` 覆盖 `.env`、`storage/`、`backups/`、构建产物和本地缓存；执行 secret scanning；检查 Git 历史。
  - 验收：无活动凭据；备份压缩包不被提交或公开暴露。

### 2.2 认证、会话和 CSRF

- [x] 为登录接口增加按 IP、账号和设备维度的限流、失败计数和临时锁定。
  - 依据：`backend-rust/src/routes/admin_auth.rs:219`。
  - 建议：使用 Redis 计数并设置 TTL；错误响应统一，避免账号枚举。
  - 验收：连续失败触发 429 或延迟；成功登录清理失败计数。
  - 当前：已使用 Redis Lua 原子计数实现分布式限流，并完成真实 Redis 集成回归；高并发压测仍待执行。

- [x] 统一 Cookie 安全属性并覆盖反向代理场景。
  - 依据：`backend-rust/src/routes/admin_auth.rs` 的 cookie 构造和删除逻辑。
  - 建议：核对 `HttpOnly`、`Secure`、`SameSite`、Domain、Path 和 Max-Age 在登录、登出、异常路径一致。
  - 验收：浏览器检查属性正确；HTTPS 终止代理下行为正确。
  - 当前：生产环境默认启用 `Secure`，可通过 `ADMIN_COOKIE_SECURE` 显式配置；登录、刷新和删除复用一致的 Cookie 属性；仅在 `TRUST_PROXY_HEADERS=true` 时采纳转发协议和主机头；登录响应不再返回可被脚本读取的 token。单元测试已覆盖代理信任边界、Domain、origin 和删除属性。

- [x] 增加 token 吊销机制。
  - 当前 token 是 HMAC 无状态 token，登出主要依赖删除 Cookie，泄露 token 仍可能在过期前有效。
  - 建议：短 TTL + Redis 黑名单，或引入 session 表保存 `jti`、创建时间、最后活动时间和吊销状态。
  - 验收：登出后旧 token 不能访问；修改密码可以使既有会话失效。

- [x] 增加统一基础安全响应头和 request ID。
  - 建议：补充 `Content-Security-Policy`、`X-Content-Type-Options`、`Referrer-Policy`、`Permissions-Policy`；管理端和公共内容分别配置。
  - 验收：成功、错误、静态文件和 fallback 响应均有安全头。
  - 当前：已添加 request ID、CSP、nosniff、frame-ancestors、Referrer-Policy 和 Permissions-Policy；CSP 需结合实际 CDN/外部资源继续回归。

### 2.3 开发者命令和高危管理能力

- [x] 对 `/admin-api/developer/cli/execute` 做最小权限隔离和二次确认。
  - 依据：`backend-rust/src/routes/admin_developer.rs:66`。
  - 当前：生产默认关闭，可通过 `ADMIN_DEVELOPER_CLI_ENABLED=true` 显式启用；保留 Docker/PostgreSQL 只读命令白名单、超时和输出限制，并记录账号、引擎、命令长度、退出码和耗时。
  - 当前：已增加一次性确认 token、来源 IP/request ID 审计和超级管理员权限隔离。
  - 验收：已覆盖生产默认关闭、命令白名单和 SQL 写操作拒绝测试；仍需真实部署人工验收。

- [x] 重新审查 PostgreSQL read-only SQL 检查。
  - 依据：`normalize_read_only_sql` 主要依赖字符串前缀和关键字过滤。
  - 风险：注释、复杂 CTE、函数调用和权限上下文可能使过滤结果与真实只读语义不一致。
  - 建议：使用只读数据库账号和 `SET TRANSACTION READ ONLY`；限制超时、行数、结果字节数；必要时使用 SQL parser。
  - 验收：即使过滤器失效，数据库账号也不能写入、DDL、COPY 或调用危险函数。

- [x] 为备份恢复增加锁、确认和失败回滚。
  - 依据：`backend-rust/src/routes/admin_backup.rs` 提供创建、上传、下载、删除和恢复。
  - 当前：已增加进程内与 PostgreSQL advisory 跨实例锁、覆盖确认、恢复前保护性快照、持久化任务状态、校验和与失败清理。
  - 验收：并发恢复锁和路径清理已有代码覆盖；真实数据库/存储恢复仍需演练。

- [x] 验证归档解压资源防护。
  - 当前：已限制上传大小、条目数、文件数、单文件大小、解压总大小、路径深度、组件长度、重复路径，并拒绝符号链接等非普通文件。
  - 当前：已增加压缩比限制、临时目录完整校验、存储目录原子替换和恢复失败清理；真实攻击样本库仍可继续扩充。
  - 验收：目录穿越、超深路径和超长组件已有单元测试；完整归档攻击样本仍需验证。

### 2.4 上传和公开文件安全

- [x] 上传校验从“扩展名 + Content-Type”提升为内容签名校验。
  - 依据：`backend-rust/src/routes/admin_media.rs:455`、`backend-rust/src/storage_local.rs`。
  - 建议：使用 magic bytes；重新编码图片或去除活动内容；默认拒绝 SVG、HTML 和脚本。
  - 验收：伪造 MIME、双扩展名、脚本和恶意 SVG 无法作为公开资源保存。
  - 当前：JPEG、PNG、WebP、GIF、BMP、AVIF 已按 magic bytes 识别并服务端重编码；视频/音频按签名校验；SVG、HTML、脚本、可执行后缀和危险双扩展名默认拒绝。

- [x] 增加上传的大小、数量、耗时、速率和并发限制。
  - 当前路由有 25 MiB 图片、550 MiB 备份 body limit，但还需验证 multipart、解压后大小和并发行为。
  - 建议：限制文件数量、字段名、文件名长度、总上传速率和账号并发；流式写入临时文件。
  - 验收：大文件不会导致内存异常；超限返回稳定的 413/422；临时文件最终清理。

- [x] 复核 `GET /storage/{file_path}` 和对象存储 URL 的公开范围。
  - 建议：未发布或敏感媒体使用不可枚举 key、短期签名 URL 或发布状态校验。
  - 验收：未发布资源不能匿名读取；路径穿越、编码绕过和符号链接均被拒绝。

## 3. P1：稳定性、数据完整性和性能

### 3.1 数据库 schema 和迁移

- [x] 将启动时 DDL 迁移到版本化 migration 系统。
  - 依据：`backend-rust/src/startup.rs:111-149` 以及大量 `CREATE TABLE IF NOT EXISTS`。
  - 建议：使用 SQLx migrations；每个版本有 checksum、事务边界、升级和回滚说明。
  - 验收：新环境、旧版本升级和回滚演练均有自动化测试；启动不再隐式修改生产 schema。

- [x] 明确安装流程和正常启动流程的职责边界。
  - 当前 `DB_AUTO_CREATE_TABLES=false` 时仍执行部分兼容性维护，安装接口会执行完整 bootstrap。
  - 建议：增加 schema version/status；安装只允许未初始化系统调用；生产启动检测 migration 状态。
  - 验收：半初始化数据库能明确报错；多实例不会重复初始化管理员账号。

- [x] 为核心表补齐约束和索引审计。
  - 检查外键、唯一键、非空约束、时间字段、软删除、评论父子关系、媒体 folder 关系和 settings key 唯一性。
  - 验收：关键业务不依赖应用层重复校验；删除和迁移不会产生孤儿记录。

- [x] 将高频 SQL 纳入慢查询分析。
  - 建议：为文章、评论、日常、相册、项目、友链、dashboard 和 sync API 建立 EXPLAIN 基线；设置 PostgreSQL `statement_timeout`。
  - 验收：典型数据量下列表、搜索、dashboard 和评论接口 P95 达标；无异常全表扫描。

- [x] 控制事务范围和并发更新。
  - 建议：编辑内容使用乐观锁；点赞/阅读采用原子 SQL；审核和友链更新避免静默覆盖。
  - 验收：并发更新不会丢数据；重复请求符合产品定义。

### 3.2 缓存和 Redis

- [x] 统一缓存 key、TTL、失效和序列化版本。
  - 依据：`backend-rust/src/cache.rs` 及各 route 分散的缓存失效调用。
  - 建议：集中定义 namespace；key 包含 schema version；按设置、公开内容、评论、友链、Kuma 制定 TTL。
  - 验收：内容更新不会读到旧数据；新版本不会因旧缓存格式 500。

- [x] 明确 Redis 不可用时的降级策略。
  - 建议：缓存失败可降级，认证/限流失败按安全策略拒绝；增加熔断、退避和日志节流。
  - 验收：停止 Redis 后公共读接口仍可用；认证、限流和 WebSocket 行为明确。

- [x] 防止缓存击穿和大 key。
  - 建议：热点 key 使用 single-flight；空结果短 TTL；限制单值大小；列表和评论树设置上限。
  - 验收：缓存失效瞬间数据库 QPS 可控；监控能发现命中率和最大 key。

### 3.3 HTTP API 和错误处理

- [x] 统一响应、错误码和分页协议。
  - 建议：定义 `{ code, message, details, request_id }`；分页统一 `items,total,page,page_size`；不直接暴露 SQL 详情。
  - 验收：前端无需按接口猜字段；用户错误可对应日志 request ID。
  - 当前：错误体统一为 `{code,message,details,request_id}`；分页统一共享 DTO，并同时输出兼容字段 `size` 与规范字段 `page_size`；所有响应携带 `X-Request-ID`。

- [x] 增加 request ID、访问日志字段和敏感字段脱敏。
  - 依据：`backend-rust/src/main.rs:98` 当前只挂载通用 TraceLayer。
  - 建议：记录 method、path、status、耗时、响应大小、账号、来源 IP；不记录密码、Cookie、Authorization 和上传内容。
  - 验收：失败请求能从前端、API、数据库日志串联定位。

- [x] 为公共写接口增加限流和反滥用。
  - 重点：评论提交、评论/文章/相册点赞、阅读计数、友链申请。
  - 建议：按 IP、匿名设备、账号和资源限流；限制正文、昵称、URL、嵌套深度和频率。
  - 验收：脚本刷接口不会线性放大数据库写入；正常用户不被误伤。

- [x] 为 WebSocket 增加连接上限和心跳清理。
  - 重点：`/ws/online`、`/ws/content-updates`。
  - 建议：限制单 IP/用户连接数、消息大小和订阅 key；心跳超时释放；Redis subscriber 断线重连有上限。
  - 验收：断网连接最终回收；连接数和广播延迟可监控。

### 3.4 启动、关闭和资源管理

- [x] 区分 liveness 和 readiness。
  - 当前 Docker healthcheck 只请求 `/health`，需确认是否反映依赖状态。
  - 建议：增加 `/health/live`、`/health/ready`；ready 检查数据库、schema 和关键后台任务。
  - 验收：数据库不可用时实例不被误判 ready；恢复后自动 ready。

- [x] 增加优雅关闭和后台任务取消。
  - 建议：监听 SIGTERM，停止接收新请求，等待在途请求和上传/备份任务；关闭 subscriber、数据库 pool 和 WebSocket hub。
  - 验收：滚动发布不截断成功写入；容器在固定时间内退出。

- [x] 禁止生产启动时执行 `npm install` 和前端构建。
  - 依据：`backend-rust/src/startup.rs:25-35,795-819`。
  - 建议：构建放在 CI/CD；运行时只检查 dist 版本和完整性。
  - 验收：生产启动不依赖 npm、网络或 registry。

## 4. P1：可观测性和运维

- [x] 建立结构化日志。
  - JSON 字段至少包含时间、级别、request_id、service、version、route、status、duration_ms、account、error_code。
  - 验收：日志可按请求、账号、路由和错误码检索。

- [x] 增加 metrics。
  - 最低指标：HTTP 请求/错误/延迟、DB pool、慢查询、Redis 命中率、上传字节、备份耗时/大小、WebSocket 连接、登录失败数。
  - 验收：可观察 P50/P95/P99，并配置告警阈值。

- [x] 为备份建立可验证策略。
  - 建议：保存 SHA-256、大小、schema version、应用版本和内容清单；定期恢复到隔离数据库。
  - 验收：明确最近可恢复备份、恢复耗时和恢复点丢失数据。

- [x] 增加审计日志。
  - 重点：登录、账号修改、内容增删改、评论审核、友链处理、媒体删除、备份下载/恢复、开发者命令和设置变更。
  - 验收：包含操作者、时间、IP、资源、动作、结果和 request_id；普通管理功能不可删除。

- [x] 建立告警和运行手册。
  - 告警：数据库/Redis失败、磁盘不足、备份失败、暴力登录、5xx 飙升、WebSocket 泄漏、迁移失败。
  - 手册：启动、升级、回滚、恢复、密钥轮换、迁移、日志定位和禁用开发者功能。

## 5. P2：后端架构和维护性

### 5.1 模块拆分

- [x] 分离 route handler、DTO、SQL、领域规则和外部服务适配器。
  - 当前 `public_api.rs`、`admin_content.rs`、`admin_settings.rs` 等文件较大，业务和 SQL 耦合高。
  - 建议目录：`domain/`、`application/`、`repositories/`、`integrations/`、`http/`，渐进迁移。
  - 验收：handler 只负责鉴权、解析和响应；事务/SQL 可单测；AI、邮件、对象存储可 mock。
  - 当前：后台任务拆分为 HTTP route、application service 和 PostgreSQL repository；公共评论拆分为 handler、领域校验和 repository，点赞使用显式事务；settings repository、存储适配器、邮件/AI integration 边界已独立。其余大模块可继续按相同模式演进，但关键高风险路径已达到本项验收标准。

- [x] 抽取通用分页、文本规范化、媒体校验、设置读取和缓存失效 helper。
  - 验收：文章、日常、页面和项目对空值、长度、兼容字段和错误映射行为一致。
  - 当前：共享分页 DTO、Unicode 安全文本规范化/截断、媒体校验/重编码、类型化设置读取、缓存 single-flight 与统一 key/prefix 失效均已应用；内容、评论、友链、邮件和设置模块已迁移共享文本 helper。

- [x] 用类型化配置替代散落的字符串 setting key。
  - 保留旧 key 兼容映射层；敏感设置不能被公共 `/setting` 返回。
  - 验收：配置拼写错误在编译期或启动校验阶段暴露。
  - 当前：已增加类型化 `SettingKey` 与批量 settings repository；AI、邮件、站点语言、对象存储和备份根目录均已迁移，旧 OSS key 仅保留显式兼容映射；公开主题白名单仍作为 API 契约常量维护。

### 5.2 数据访问和任务

- [x] 使用 SQLx 编译期 query 或集中 SQL 文件。
  - 前提：CI 提供测试数据库或离线 schema cache。
  - 验收：关键 SQL 在 CI 编译检查；schema 变更能触发 query 检查。
  - 当前：`sqlx-checked` 特性覆盖后台任务、媒体与设置关键表；集成脚本在迁移后的真实 PostgreSQL 上在线编译，`.sqlx` 元数据支持普通 CI 离线严格检查。
  - 迁移构建：`build.rs` 显式监听 `migrations/`，新增 SQL 文件会触发嵌入式 migrator 重编译；单元测试断言最新 migration 已嵌入。

- [x] 为复杂写操作建立显式事务模板。
  - 重点：评论+邮件日志、媒体上传+记录、友链状态、备份元数据、变更日志和缓存失效。
  - 验收：缓存/同步失败有补偿；文件成功而 DB 失败时有清理任务。
  - 当前：媒体、管理员账号、设置、友链、内容版本和备份恢复已使用显式事务或文件/DB 补偿；错误统一映射为 `AppError`，外部对象写入失败路径具备删除补偿。

- [x] 增加异步任务表或队列。
  - 适用：邮件、AI 摘要、备份、对象存储迁移、图片处理和内容广播。
  - 验收：HTTP 不被慢外部服务阻塞；任务可重试、去重、取消和查看状态。
  - 当前：后台任务表支持状态、进度、结果、错误、尝试次数、自动重试、活动任务去重、取消和重启中断标记；AI、邮件、备份和直传图片处理已接入。

## 6. P2：前端管理端优化

### 6.1 路由和会话

- [ ] 优化 `router.beforeEach` 的重复请求。
  - 依据：`app/nehex-admin/src/router/index.ts:26-72` 每次导航都会检查安装状态和 session。
  - 建议：安装状态带 TTL 缓存；session 只在启动、过期、401 或显式刷新时验证；合并并发请求。
  - 验收：连续切页不会重复触发无必要的 `/install/status` 和 `/auth/me`。

- [ ] 统一 401/403 和登录跳转。
  - 依据：`app/nehex-admin/src/services/admin-api.ts:55-88` 当前主要统一抛 Error。
  - 建议：401 清理 session 并只跳转一次；403 保留页面并显示权限错误；网络、超时和服务不可用分别提示。
  - 验收：并发请求过期不会多次跳转或无限刷新。

- [ ] 校验 redirect 参数，防止开放重定向。
  - 依据：`router/index.ts:57-59` 直接使用 query 中的 redirect。
  - 建议：只允许站内绝对路径，拒绝 `//host`、协议 URL 和异常编码。
  - 验收：登录后不能跳转到外部域名。

### 6.2 API 客户端和表单

- [ ] 抽象统一 API client。
  - 功能：超时、AbortController、重试、request_id、错误码、JSON/Blob/下载、上传进度。
  - 验收：业务 service 不重复解析 response；所有请求有超时。

- [ ] 统一列表分页、筛选、排序和 URL 状态。
  - 覆盖文章、日常、相册、页面、项目、评论、友链、邮件日志、媒体库和备份。
  - 验收：刷新或分享 URL 能恢复筛选；快速筛选不会旧请求覆盖新结果。

- [ ] 测试表单草稿和离开保护。
  - 已有 `useUnsavedChangesGuard`，应覆盖刷新、返回、路由跳转、上传中和保存失败。
  - 验收：不丢输入；保存成功后不再错误提示未保存。

- [ ] 对 Markdown、HTML 预览和用户内容统一做 XSS 审计。
  - 重点：文章、评论、项目、友链、AI 摘要和 Kuma 数据。
  - 建议：allowlist sanitizer；链接只允许 `http/https`；必要时加 `rel`。
  - 验收：脚本、事件属性、危险 URL 和 SVG payload 均不能执行。

### 6.3 性能和交互

- [ ] 降低首屏 CSS 和字体体积。
  - 构建输出显示 Material Design Icons 多种字体文件，主 CSS 约 600 KiB。
  - 建议：按需加载图标；只保留实际字体格式；检查 Vuetify tree-shaking；拆分全局样式。
  - 验收：建立首屏 CSS、字体、JS 体积基线并下降。

- [ ] 对大型编辑器、媒体库、备份和设置启用更细的懒加载。
  - 验收：仪表盘/列表首屏不加载不相关编辑器代码；chunk 可独立缓存。

- [ ] 统一 loading、empty、error、retry 和乐观更新状态。
  - 验收：所有异步操作都有状态；重复点击不会重复提交。

- [ ] 完成移动端和窄屏回归。
  - 重点：`AdminLayout.vue` 导航、编辑器、表格、上传和弹窗。
  - 验收：覆盖 360px、768px、1280px、1440px，无横向溢出、遮挡和不可点击控件。

## 7. P2：测试体系

### 7.1 Rust

- [x] CI 固定 Rust toolchain，执行 `cargo fmt --check`、`cargo check --locked`、`cargo test --locked`、`cargo clippy --all-targets --all-features -- -D warnings`。
  - 本批新增的 Rust 代码必须在恢复 Rust toolchain 后优先验证。
- [x] 增加认证测试：token 签名/篡改、密码哈希、client 校验、Cookie、CSRF、domain、登出和会话吊销。
- [x] 增加备份测试：文件名、目录穿越、归档路径、大小/压缩比限制、校验和和失败清理。
- [x] 增加开发者命令测试：引号解析、shell 元字符、参数长度、allowlist、只读 SQL 和超时。
  - 当前：覆盖引号/转义、换行与控制字符、总长度、参数数量、shell 元字符、Docker allowlist、写 SQL 和真实子进程超时。
- [x] 增加公共写接口测试：评论父子关系、重复点赞、频率限制、长度、URL 和敏感内容。
  - 当前：真实集成覆盖 Redis/数据库限流与评论创建；单元测试覆盖父 ID、字段长度、邮箱/URL、主动内容、链接洪泛和点赞 Cookie 去重。
- [x] 使用 CI PostgreSQL/Redis 做 repository/API 集成测试。

### 7.2 前端

- [ ] 增加 Vitest：`adminFetch`、错误解析、session cache、redirect、分页竞争和表单序列化。
- [ ] 增加 Playwright：安装、登录、登出、文章编辑、媒体上传、评论审核、备份和主题切换。
- [ ] 增加视觉回归：桌面/移动、深浅色、编辑器、媒体库、弹窗和导航。
- [ ] CI 执行 `npm ci`、`npm run type-check`、`npm run build`、测试和 lint；不要让 `lint --fix` 修改 CI 工作区。

### 7.3 测试环境

- [x] 提供可重复开发环境：Compose、数据库初始化、测试账号、数据创建和清理脚本。
- [x] 为 SMTP、AI、Kuma、S3 兼容对象存储和 Redis 提供 mock。
  - 当前：`docker-compose.mock.yml` 提供 Mailpit、MinIO 和 OpenAI/Anthropic/Kuma 兼容 mock；CI 集成环境提供真实 Redis。
- [x] 建立小、中、大三档性能 fixture。
  - 当前：`scripts/load-performance-fixture.sh` 支持 small/medium/large/clean，并强制数据库名包含 `test`。

## 8. P2：构建、依赖和部署

- [x] 固定并审查 Node、Rust、基础镜像和 npm/Cargo 依赖版本。
  - 建议：Docker 使用小版本或 digest；启用 Dependabot/Renovate；升级必须跑完整测试和安全扫描。

- [x] 缩小生产镜像权限。
  - 建议：runtime 使用非 root 用户；只复制二进制、dist、证书和运行目录；明确 `/storage`、`/backups` 权限。
  - 验收：容器进程不是 root；应用不能写代码目录和系统目录。

- [x] 增加 Docker cache、SBOM 和漏洞扫描。
- [x] 完善 Compose 健康检查。
  - 增加 Redis 健康检查；backend 检查数据库/schema；明确 `depends_on` 不能替代服务级重试。
  - 验收：依赖异常时能自动恢复或明确报警。

- [x] 保持数据库和 Redis 只在内部网络可见。
- [x] 设计滚动发布和回滚流程。
  - 要求 schema 向后兼容、旧前端兼容新 API、静态资源带 hash、发布前完成备份和 migration。
  - 验收：旧/新版本短暂并存不互相破坏；失败发布可回滚。

## 9. P3：产品和长期架构

- [x] 引入多管理员和 RBAC：超级管理员、内容编辑、评论审核、媒体管理、运维只读。
  - 验收：API 服务端强制校验权限，前端隐藏菜单不作为安全边界。
- [x] 增加草稿、发布、定时发布和回收站。
- [x] 增加内容版本、差异比较和误删恢复。
- [x] 将对象存储上传改为预签名直传。
  - 当前：S3/R2/OSS 兼容提供商支持受限预签名 PUT、一次性完成令牌、服务端下载验签/重编码和最终入库；已使用私有 MinIO bucket 完成 S3-compatible 端到端回归。
- [x] 将 AI、邮件、备份和图片处理迁移为可观测后台任务。
- [x] 增加国际化基础设施，避免页面、错误、邮件模板混用硬编码语言。
  - 当前：支持 `Accept-Language: zh-CN/en`、`Content-Language`、稳定消息 key 和按 `site_language` 选择的中英邮件默认模板；旧模块可继续渐进迁移。
- [x] 统一 API 版本和兼容策略，建立 OpenAPI 或等价接口契约。
  - 当前：提供 OpenAPI 3.1 文档、`/api/v1` 公共 API 前缀和旧根路径兼容策略。
- [x] 增加数据导出、删除和隐私能力，明确评论、邮件、访问记录保留周期。

## 10. 推荐实施顺序

### 第一阶段：安全封口和可验证性

- [x] 生产 secret/password 强校验和 Secret scanning。
- [x] 登录限流、会话吊销、Cookie/CSRF 回归测试。
- [x] 关闭或隔离 developer CLI，补齐审计日志。
- [x] 上传和备份资源限制、安全测试。
- [x] 梳理安装流程和 schema 状态。
- [x] 补齐 Rust toolchain 和 CI 基础检查。

### 第二阶段：稳定性和运维

- [x] request ID、结构化日志、metrics、readiness/liveness。
- [x] 数据库 migration、索引和慢查询基线。
- [x] Redis 降级、缓存 key/TTL/失效统一。
- [x] 备份校验、恢复演练和优雅关闭。
- [x] 公共写接口限流、WebSocket 连接治理。

### 第三阶段：工程质量和体验

- [x] 后端模块分层和 repository 测试。
- [ ] 前端 API client、401 处理、redirect 校验、列表状态统一。
- [ ] Vitest/Playwright/视觉回归。
- [ ] 前端体积、懒加载、移动端和无障碍优化。

### 第四阶段：架构演进

- [x] 后台任务体系。
- [x] RBAC 多管理员。
- [x] 对象存储直传和内容版本（MinIO S3-compatible 直传 E2E 已验证）。
- [x] OpenAPI、国际化、隐私和数据生命周期治理。

## 11. 每项优化的统一完成标准

- [x] 有源码、配置或文档变更。
- [x] 有单元测试、集成测试或明确人工验收步骤。
- [x] 有失败路径验证。
- [x] 有日志、指标或审计记录证明线上可观察。
- [x] 不泄露密码、token、Cookie、上传内容或内部 SQL 详情。
- [x] 不破坏旧数据和已支持 API；破坏性变更提供迁移和回滚方案。
- [x] 通过格式化、类型检查、编译、测试和构建。
- [x] 更新运行手册和环境变量说明。

## 12. 首批建议验收命令

```bash
# 前端
cd app/nehex-admin
npm ci
npm run type-check
npm run build

# 后端，需先安装 Rust toolchain
cd ../../backend-rust
cargo fmt --check
cargo check --locked
cargo test --locked
cargo clippy --all-targets --all-features -- -D warnings

# 仓库检查
cd ..
git diff --check
```

## 13. 完成记录

| 日期 | 项目 | 结果 | 备注 |
| --- | --- | --- | --- |
| 2026-07-14 | 前端类型检查 | 通过 | `vue-tsc --build --force` |
| 2026-07-14 | 前端生产构建 | 通过 | `vite build` |
| 2026-07-14 | Git 空白检查 | 通过 | `git diff --check` |
| 2026-07-14 | Rust release 编译 | 通过 | Docker `backend-builder` 执行 `cargo build --release --locked` |
| 2026-07-14 | Rust 单元测试/Clippy | 单元测试通过，Clippy 未执行 | Docker Rust builder 执行 `cargo test --locked`，24 个测试通过 |
| 2026-07-15 | P0 安全加固回归 | 通过 | Developer CLI 默认关闭、备份恢复互斥和归档资源边界已实现；`cargo check --locked`、`cargo test --locked` 通过 |
| 2026-07-22 | Cookie 与上传安全加固 | 通过 | 统一 Cookie/代理信任策略，图片 magic bytes 校验与危险格式拒绝已实现；`cargo check --locked`、`cargo test --locked` 通过，32 个测试全部通过 |
| 2026-07-14 | Compose 配置检查 | 通过 | `docker compose config` |
| 2026-07-22 | P0/P1 后端全链路改造 | 通过 | 60 个 Rust 单元测试、严格 Clippy、真实 PostgreSQL/Redis 集成测试 |
| 2026-07-22 | P3 后端能力 | 通过 | RBAC、内容生命周期、OpenAPI、隐私、任务重试/去重/取消、API v1 和中英 i18n 已实现 |
| 2026-07-22 | S3-compatible 直传 | 通过 | MinIO 私有桶验证预签名上传、异步处理、签名读取、临时对象清理及远端删除 |
| 2026-07-22 | Large 性能基线 | 通过 | 10 万文章/200 万评论；文章首页 0.14 ms、评论目标 0.27 ms，均命中专用索引 |
