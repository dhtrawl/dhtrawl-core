# dhtrawl 数据库契约

[简体中文](./database.md) | [English](./database.en.md)

**Contract Version:** v1  
**Status:** Draft  
**Applies to:** PostgreSQL raw database `bitmagnet` written by `dhtrawl-core`, and all read-only consumers/plugins.

本文定义核心数据库的表结构、写入所有权、版本化只读视图、增量消费方式和消费者约束。数据库是 `dhtrawl` 与其他服务之间的主要契约面。

## 1. 所有权与权限

- `dhtrawl-core` 是核心数据库（默认库名 `bitmagnet`）的**唯一写入者**。
- 所有其他服务（搜索消费者、插件、分析任务、前端后端容器）MUST 使用只读角色，例如 `bitmagnet_reader`。
- 插件/消费者的结果、缓存、刮削元数据、认证会话等 MUST 写入自己的数据库或 schema，不得写入核心原始表。
- 核心数据库 MUST NOT 被插件或消费者要求修改 schema；schema 变更只能通过 `dhtrawl-core` 的迁移完成。

只读授权示例：

```sql
CREATE ROLE bitmagnet_reader LOGIN PASSWORD 'replace-me';
GRANT CONNECT ON DATABASE bitmagnet TO bitmagnet_reader;
GRANT USAGE ON SCHEMA public TO bitmagnet_reader;
GRANT SELECT ON ALL TABLES IN SCHEMA public TO bitmagnet_reader;
ALTER DEFAULT PRIVILEGES IN SCHEMA public
  GRANT SELECT ON TABLES TO bitmagnet_reader;
```

实际部署中只授予需要的表/视图权限，不授予 `INSERT/UPDATE/DELETE`。

## 2. 核心表（v1）

### 2.1 `torrents`

保存每个 info_hash 的原始种子元数据：

| 列 | 类型 | 说明 |
|---|---|---|
| `info_hash` | `bytea` PK | 20 字节 info hash |
| `name` | `text` | 种子名称（meta info 的 name/最佳名称） |
| `size` | `bigint` | 总大小字节数 |
| `private` | `boolean` | 是否 private torrent |
| `files_status` | `"FilesStatus"` enum | `no_info` / `single` / `multi` / `over_threshold` |
| `files_count` | `integer` | 文件数量（元数据已知时） |
| `extension` | `text` generated | 单文件扩展名（由 name 派生） |
| `created_at` | `timestamptz` | 首次入库时间 |
| `updated_at` | `timestamptz` | 最近一次 upsert 更新时间 |

### 2.2 `torrent_files`

保存种子文件路径和大小，最多保留配置阈值内的非 padding 文件：

- `info_hash`、`index`、`path`、`extension`（generated）、`size`、`created_at`、`updated_at`；
- 主键 `(info_hash, path)`，唯一约束 `(info_hash, index)`；
- 消费者按 `info_hash` 关联 `torrents` 查询文件列表。

### 2.3 `torrent_pieces`

开启 `save_pieces` 时保存：

- `info_hash` PK、`piece_length`、`pieces`、`created_at`；
- 未开启时不写入；消费者 MUST 处理该表为空的情况。

### 2.4 来源与种子统计

- `torrent_sources`：`key`、`name`、`created_at`、`updated_at`；
- `torrents_torrent_sources`：
  - `source`、`info_hash`、`seeders`、`leechers`、`created_at`、`updated_at`；
  - 主键 `(source, info_hash)`；
  - DHT 爬虫的 `scrape` 结果写入 `seeders`/`leechers`（未知时为 `NULL`）。

迁移清理后，非爬虫来源字段（如 `import_id`、`published_at`）不再属于核心契约；如需导入数据，由外部消费者自行处理。

### 2.5 `key_values`

保存爬虫内部键值状态，例如：

- `blocked_torrents`：blocking 列表；
- `auth.session_secret`：如 core 保留本地会话签名使用。

消费者 MUST NOT 依赖 `key_values` 的内部 key，除非本文明确列出。

### 2.6 迁移表

- `goose_db_version` 由 `dhtrawl-core` 维护，记录已应用迁移版本。

## 3. 从核心 schema 删除的内容（v1 清理）

新迁移（拟编号 `00031`，具体编号以实施时为准）MUST 删除以下分类/刮削/非爬虫表及字段：

- 分类/内容表：`torrent_contents`、`torrent_hints`、`content`、`content_attributes`、`content_collections`、`content_collections_content`、`metadata_sources`；
- 队列/任务：`queue_jobs`；
- 外围业务：`torrent_tags`、`saved_searches`、`rss_feeds`、`prowlarr_indexer_state`、`import_batches`；
- 未使用的 `bloom_filters`（如实施确认无引用）；
- 与登录/审计相关的表如 `auth_users`、`auth_api_keys` 若保留在 core API 中则保留，否则移出核心 schema 并删除；
- `torrent_contents` 的生成列和所有 content/分类索引一并删除。

该迁移是**破坏性**的：旧分类/刮削/队列数据不可恢复。MUST 在迁移说明和部署文档中明确提示，迁移前由运维自行备份/归档需要的数据。

## 4. 版本化只读视图

外部消费者 SHOULD 优先读取版本化视图，而不是直接依赖内部表。v1 提供：

### 4.1 `v_torrents_v1`

面向搜索/列表消费者的稳定视图，至少包含：

- `info_hash`（原始 `bytea`）与 `info_hash_hex`（`encode(info_hash, 'hex')`）；
- `name`、`size`、`private`、`files_status`（text）、`files_count`、`extension`；
- `created_at`、`updated_at`；
- `seeders`、`leechers`（对 `torrents_torrent_sources` 取最大值，NULL 表示未知）。

视图不得包含分类、刮削、内容元数据字段。

### 4.2 `v_torrent_files_v1`

面向文件级消费者的稳定视图，至少包含：

- `info_hash`（原始 `bytea`）、`info_hash_hex`；
- `index`、`path`、`extension`、`size`、`created_at`、`updated_at`。

## 5. 增量消费契约

消费者直接连接 PostgreSQL 时 SHOULD 使用游标增量拉取，不建议全表扫描：

```sql
-- 新入库种子
SELECT info_hash_hex, name, size, created_at, updated_at
FROM v_torrents_v1
WHERE (created_at, info_hash) > ($1, $2)
ORDER BY created_at ASC, info_hash ASC
LIMIT $3;
```

```sql
-- 被更新过的种子（同名 key 幂等 upsert）
SELECT info_hash_hex, name, size, created_at, updated_at
FROM v_torrents_v1
WHERE (updated_at, info_hash) > ($1, $2)
ORDER BY updated_at ASC, info_hash ASC
LIMIT $3;
```

约束：

- `created_at` 表示首次入库，后续重复发现/upsert MUST NOT 修改 `created_at`；
- `updated_at` 在种子元数据或来源 seeders/leechers 发生变化时更新；
- 消费者 MUST 按 `info_hash` 做幂等处理，允许游标边界重复读取；
- 核心提供或要求提供 `(created_at, info_hash)`、`(updated_at, info_hash)` 索引以支持游标扫描；
- 消费者每次查询 MUST 设置 `statement_timeout`/分页限制，不得在主库执行无索引大范围聚合；
- 重搜索/全文索引建议由消费者自建或使用只读副本，核心主库只保留低开销原始索引。

## 6. 索引策略

核心主库保留：

- 现有主键/唯一约束和基础查询索引（`name`、`size`、`created_at`、`info_hash` 关联索引等）；
- 增量消费索引：`torrents (created_at, info_hash)`、`torrents (updated_at, info_hash)`；
- 是否增加 `pg_trgm` / FTS 索引 MUST 以实际写入压测为准；如增加，MUST 在 benchmark/优化文档记录写入开销；消费者不得擅自要求核心库新增重索引。

## 7. 保留策略与 schema 演进

- 核心数据默认长期保留；是否清理低活跃/孤儿种子由部署配置和后续契约修订决定，不得在未通知消费者的情况下静默删除。
- 核心表/视图变更 MUST 通过迁移完成，并在本契约中更新版本号、兼容说明和迁移提示。
- 消费者/插件必须先兼容旧视图，再迁移到新版本；删除旧视图 MUST 至少经过一个兼容周期或明确版本升级说明。
