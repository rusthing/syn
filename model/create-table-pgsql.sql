/*==============================================================*/
/* DBMS name:      PostgreSQL 9.x                               */
/* Created on:     2026/11/12 18:56:52                          */
/*==============================================================*/


/*==============================================================*/
/* Table: syn_task                                              */
/*==============================================================*/
create table syn_task (
   id                   INT8                 not null,
   name                 VARCHAR(100)         not null,
   topic                VARCHAR(255)         not null,
   sort_order           INT4                 not null default 100,
   enabled              BOOL                 not null default true,
   exclusive            BOOL                 not null default true,
   spec                 JSONB                not null,
   version              INT4                 not null default 1,
   remark               VARCHAR(500)         null,
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_SYN_TASK primary key (id)
);

comment on table syn_task is
'同步任务：规则与投递的载体。';

comment on column syn_task.id is
'ID
由 idworker 生成，全局唯一';

comment on column syn_task.name is
'名称
给人看的名字，列表页、投递记录与日志都按它指代任务
@len 1..=100';

comment on column syn_task.topic is
'来源 topic
push 入口是 Kafka 的 topic；poll 入口是虚拟 topic（source:{数据源编码}）
@len 1..=255';

comment on column syn_task.sort_order is
'排序值
同一主题内升序，越小越靠前；匹配与列表都按 (sort_order, id) 升序
@range 0..=9999';

comment on column syn_task.enabled is
'是否启用
停用只影响匹配，规则原样保留';

comment on column syn_task.exclusive is
'命中后是否停止匹配后续任务
false 表示这条记录还要继续喂给后面的任务（一分多）';

comment on column syn_task.spec is
'任务规则（target / match / mapping / guards / actions / rules）
嵌套结构，整体被执行器消费，没有任何一列参与检索，所以按 JSONB 存
target.kind=http 时 actions 是四态调用矩阵；kind=db 时 actions 必须为空：op 由记录自带，写库形状由 target.on_conflict 决定
判定段的输入跟着出口走：http 是下游响应，db 是合成响应 { "affected": n }，所以 db 只能看 $.affected
topic / sort_order / enabled / exclusive 以本表的列为准，spec 里的同名字段只是导入来源';

comment on column syn_task.version is
'配置版本号
每次发布 +1，执行器按版本判断是否需要重新拉快照
@range 1..=2147483647';

comment on column syn_task.remark is
'备注
@len 0..=500';

comment on column syn_task.creater_id is
'创建者ID
由框架在新增时写入当前操作者；无登录态的系统写入写 0';

comment on column syn_task.create_ms is
'创建时间戳
由框架在新增时写入当前时间
@unit ms';

comment on column syn_task.updater_id is
'更新者ID
由框架在修改时写入当前操作者；无登录态的系统写入写 0';

comment on column syn_task.update_ms is
'更新时间戳
由框架在修改时写入当前时间
@unit ms';

/*==============================================================*/
/* Index: syn_task_PK                                           */
/*==============================================================*/
create unique index syn_task_PK on syn_task (
id
);


/*==============================================================*/
/* Table: syn_task_version                                      */
/*==============================================================*/
create table syn_task_version (
   id                   INT8                 not null,
   task_id              INT8                 not null,
   version              INT4                 not null,
   spec                 JSONB                not null,
   remark               VARCHAR(500)         null,
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_SYN_TASK_VERSION primary key (id),
   constraint AK_TASK_ID_AND_VERSION_SYN_TASK_VERSION unique (task_id, version)
);

comment on table syn_task_version is
'任务配置的不可变版本快照：发布即固化一份，回滚只是把指针指回去。';

comment on column syn_task_version.id is
'ID
由 idworker 生成，全局唯一';

comment on column syn_task_version.task_id is
'所属任务 ID';

comment on column syn_task_version.version is
'版本号
与 syn_task.version 对应
@range 1..=2147483647';

comment on column syn_task_version.spec is
'该版本的完整任务规则（target / 五段 / 判定）';

comment on column syn_task_version.remark is
'发布说明（这一版改了什么）
排障时最有用的一列
@len 0..=500';

comment on column syn_task_version.creater_id is
'创建者ID
由框架在新增时写入当前操作者；无登录态的系统写入写 0';

comment on column syn_task_version.create_ms is
'创建时间戳
由框架在新增时写入当前时间
@unit ms';

comment on column syn_task_version.updater_id is
'更新者ID
由框架在修改时写入当前操作者；无登录态的系统写入写 0';

comment on column syn_task_version.update_ms is
'更新时间戳
由框架在修改时写入当前时间
@unit ms';

/*==============================================================*/
/* Index: syn_task_version_PK                                   */
/*==============================================================*/
create unique index syn_task_version_PK on syn_task_version (
id
);


/*==============================================================*/
/* Table: syn_idem                                              */
/*==============================================================*/
create table syn_idem (
   id                   INT8                 not null,
   task_id              INT8                 not null,
   idem_key             VARCHAR(255)         not null,
   verdict              INT2                 not null,
   code                 VARCHAR(64)          not null,
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_SYN_IDEM primary key (id),
   constraint AK_TASK_ID_AND_IDEM_KEY_SYN_IDEM unique (task_id, idem_key)
);

comment on table syn_idem is
'幂等记账：一条记录命中多个任务时，重投不能让已经成功的任务再写一次。';

comment on column syn_idem.id is
'ID
由 idworker 生成，全局唯一';

comment on column syn_idem.task_id is
'任务 ID
幂等按「任务维度」记账，不按记录维度：同一条记录的两个任务各自成功才算整体成功';

comment on column syn_idem.idem_key is
'幂等键
由调用方（sink）经 X-Idempotency-Key 传入，形如 topic:partition:offset
@len 1..=255';

comment on column syn_idem.verdict is
'该键上次的结论
重投时直接返回这个结论，不再执行
@enum SyncVerdict default=Success
  0=Success    成功
  1=Skip       跳过（条件不满足，不是错误）
  2=Fatal      业务失败（不可重试）
  3=Retriable  暂时失败（可重试）';

comment on column syn_idem.code is
'该键上次的分类码
如 OK / NOT_FOUND / TIMEOUT，用于区分「同一结论的不同原因」
@len 1..=64';

comment on column syn_idem.creater_id is
'创建者ID
由框架在新增时写入当前操作者；无登录态的系统写入写 0';

comment on column syn_idem.create_ms is
'创建时间戳
由框架在新增时写入当前时间
@unit ms';

comment on column syn_idem.updater_id is
'更新者ID
由框架在修改时写入当前操作者；无登录态的系统写入写 0';

comment on column syn_idem.update_ms is
'更新时间戳
由框架在修改时写入当前时间
@unit ms';

/*==============================================================*/
/* Index: syn_idem_PK                                           */
/*==============================================================*/
create unique index syn_idem_PK on syn_idem (
id
);

/*==============================================================*/
/* Index: idx_syn_idem_create_ms                                */
/*==============================================================*/
create index idx_syn_idem_create_ms on syn_idem (
create_ms
);


/*==============================================================*/
/* Table: syn_source                                            */
/*==============================================================*/
create table syn_source (
   id                   INT8                 not null,
   name                 VARCHAR(100)         not null,
   kind                 INT2                 not null,
   topic                VARCHAR(255)         not null,
   enabled              BOOL                 not null default true,
   interval_duration    VARCHAR(30)          not null default '60s',
   batch_size           INT4                 not null default 500,
   spec                 JSONB                not null,
   version              INT4                 not null default 1,
   remark               VARCHAR(500)         null,
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_SYN_SOURCE primary key (id),
   constraint AK_TOPIC_SYN_SOURCE unique (topic)
);

comment on table syn_source is
'数据抽取（poll）：一个抽取定义的一批数据可以同步到多个任务，任务侧不需要知道数据是推来的还是拉来的。';

comment on column syn_source.id is
'ID
由 idworker 生成，全局唯一';

comment on column syn_source.name is
'名称
@len 1..=100';

comment on column syn_source.kind is
'抽取方式
@enum SourceKind default=Sql
  0=Sql   SQL 库表抽取（spec.mode 决定全量快照或游标增量）
  1=Http  分页拉接口';

comment on column syn_source.topic is
'虚拟 topic
形如 source:adm_person_full；任务通过 topic 关联，五段规则不区分数据的来路
@len 1..=255';

comment on column syn_source.enabled is
'是否参与调度
停用不影响已配的游标，重新启用从原水位继续';

comment on column syn_source.interval_duration is
'期望的调度间隔
Duration 字符串，如 5s / 1m / 1h；实际触发由调度方保证（jobx 计划任务）
@len 1..=30';

comment on column syn_source.batch_size is
'单批行数
合并投递（dispatch.mode=batch）时这是一次请求的条数上限
@range 1..=5000';

comment on column syn_source.spec is
'抽取定义
sql：mode（cursor 游标增量 / snapshot 全量快照）、table、sql（可选，手写单条 select/with 覆盖表名）、cursor_field/cursor_type、tie_field/tie_type、snapshot_batched、wrap；http：地址与分页规则';

comment on column syn_source.version is
'配置版本号
@range 1..=2147483647';

comment on column syn_source.remark is
'备注
@len 0..=500';

comment on column syn_source.creater_id is
'创建者ID
由框架在新增时写入当前操作者；无登录态的系统写入写 0';

comment on column syn_source.create_ms is
'创建时间戳
由框架在新增时写入当前时间
@unit ms';

comment on column syn_source.updater_id is
'更新者ID
由框架在修改时写入当前操作者；无登录态的系统写入写 0';

comment on column syn_source.update_ms is
'更新时间戳
由框架在修改时写入当前时间
@unit ms';

/*==============================================================*/
/* Index: syn_source_PK                                         */
/*==============================================================*/
create unique index syn_source_PK on syn_source (
id
);


/*==============================================================*/
/* Table: syn_cursor                                            */
/*==============================================================*/
create table syn_cursor (
   id                   INT8                 not null,
   source_id            INT8                 not null,
   cursor_value         VARCHAR(500)         null,
   rows_synced          INT8                 not null default 0,
   last_run_ms          INT8                 null,
   last_error           VARCHAR(1000)        null,
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_SYN_CURSOR primary key (id),
   constraint AK_SOURCE_ID_SYN_CURSOR unique (source_id)
);

comment on table syn_cursor is
'数据抽取的水位（poll 模式）：单独一张表是因为它每轮都在写，而抽取配置是低频配置，混在一起会让读配置和推水位争同一行。';

comment on column syn_cursor.id is
'ID
由 idworker 生成，全局唯一';

comment on column syn_cursor.source_id is
'抽取定义 ID
一个抽取定义一条游标，不建历史多行';

comment on column syn_cursor.cursor_value is
'水位值
游标增量：JSON 数组 [主游标, 决胜字段]；全量快照：{"snapshot":{"offset":n,"rows":n}} 或 {"snapshot":{"done":true,"rows":n}}；http：页码 / token
下一轮从这里继续；为空表示还没跑过，首轮从头取
@len 0..=500';

comment on column syn_cursor.rows_synced is
'累计同步行数
用于判断「这条链路还活着吗」
@range 0..=9223372036854775807';

comment on column syn_cursor.last_run_ms is
'上一轮开始时间戳
超过 3 个周期没动就是卡住了
@unit ms';

comment on column syn_cursor.last_error is
'上一轮的错误摘要
成功一轮就清空；失败时保留最后一次的原因，不必翻日志
@len 0..=1000';

comment on column syn_cursor.creater_id is
'创建者ID
由框架在新增时写入当前操作者；无登录态的系统写入写 0';

comment on column syn_cursor.create_ms is
'创建时间戳
由框架在新增时写入当前时间
@unit ms';

comment on column syn_cursor.updater_id is
'更新者ID
由框架在修改时写入当前操作者；无登录态的系统写入写 0';

comment on column syn_cursor.update_ms is
'更新时间戳
由框架在修改时写入当前时间
@unit ms';

/*==============================================================*/
/* Index: syn_cursor_PK                                         */
/*==============================================================*/
create unique index syn_cursor_PK on syn_cursor (
id
);



/*==============================================================*/
/* Table: syn_datasource                                        */
/*==============================================================*/
create table syn_datasource (
   id                   INT8                 not null,
   code                 VARCHAR(64)          not null,
   name                 VARCHAR(100)         not null,
   engine               INT2                 not null default 0,
   url                  VARCHAR(500)         not null,
   max_connections      INT4                 not null default 4,
   enabled              BOOL                 not null default true,
   remark               VARCHAR(500)         null,
   version              INT4                 not null default 1,
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_SYN_DATASOURCE primary key (id),
   constraint AK_CODE_SYN_DATASOURCE unique (code)
);

comment on table syn_datasource is
'DB 数据源（连接配置）：连接串在本表维护，明文只写不回显；任务与来源按 code 引用。改动后由刷新信号失效各副本连接池。';

comment on column syn_datasource.id is
'ID
由 idworker 生成，全局唯一';

comment on column syn_datasource.code is
'数据源编码
对应 target.datasource 与 source.spec.datasource 要填的值
@len 1..=64';

comment on column syn_datasource.name is
'名称
@len 1..=100';

comment on column syn_datasource.engine is
'数据库引擎
0 PostgreSQL / 1 MySQL / 2 SQLite';


comment on column syn_datasource.url is
'连接串
含账号密码；明文只写不回显，列表与详情一律脱敏，编辑时留空表示不修改
@len 1..=500';

comment on column syn_datasource.max_connections is
'连接池上限
@range 1..=100';

comment on column syn_datasource.enabled is
'是否启用
停用后引用它的任务会解析不到数据源
@check is_enabled';

comment on column syn_datasource.remark is
'备注
@len 0..=500';

comment on column syn_datasource.version is
'配置版本号
@range 1..=2147483647';

comment on column syn_datasource.creater_id is
'创建者ID
由框架在新增时写入当前操作者；无登录态的系统写入写 0';

comment on column syn_datasource.create_ms is
'创建时间戳
由框架在新增时写入当前时间
@unit ms';

comment on column syn_datasource.updater_id is
'更新者ID
由框架在修改时写入当前操作者；无登录态的系统写入写 0';

comment on column syn_datasource.update_ms is
'更新时间戳
由框架在修改时写入当前时间
@unit ms';

/*==============================================================*/
/* Index: syn_datasource_PK                                     */
/*==============================================================*/
create unique index syn_datasource_PK on syn_datasource (
id
);



/*==============================================================*/
/* Table: syn_canvas_layout                                     */
/*==============================================================*/
create table syn_canvas_layout (
   id                   INT8                 not null,
   node_type            INT2                 not null,
   node_key             VARCHAR(128)         not null,
   x                    INT4                 not null,
   y                    INT4                 not null,
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_SYN_CANVAS_LAYOUT primary key (id),
   constraint AK_NODE_TYPE_AND_NODE_KEY_SYN_CANVAS_LAYOUT unique (node_type, node_key)
);

comment on table syn_canvas_layout is
'画布布局：拓扑页每个节点的世界坐标，按「节点类型 + 节点标识」存一行。节点不存在了残行无害（画布丢弃即可），不参与任何业务判断。';

comment on column syn_canvas_layout.id is
'ID
由 idworker 生成，全局唯一';

comment on column syn_canvas_layout.node_type is
'节点类型
@enum CanvasNodeType default=Task
  1=Datasource  数据源
  2=Source      数据抽取
  4=Task        任务';

comment on column syn_canvas_layout.node_key is
'节点标识
数据源填 code，数据抽取填 topic，任务填主键 id
@len 1..=128';

comment on column syn_canvas_layout.x is
'画布横坐标
世界坐标（不是屏幕坐标），与缩放无关；允许负值，表示拖到了初始画布左侧
@range -20000..=20000';

comment on column syn_canvas_layout.y is
'画布纵坐标
世界坐标（不是屏幕坐标），与缩放无关
@range 0..=20000';

comment on column syn_canvas_layout.creater_id is
'创建者ID
由框架在新增时写入当前操作者；无登录态的系统写入写 0';

comment on column syn_canvas_layout.create_ms is
'创建时间戳
由框架在新增时写入当前时间
@unit ms';

comment on column syn_canvas_layout.updater_id is
'更新者ID
由框架在修改时写入当前操作者；无登录态的系统写入写 0';

comment on column syn_canvas_layout.update_ms is
'更新时间戳
由框架在修改时写入当前时间
@unit ms';

/*==============================================================*/
/* Index: syn_canvas_layout_PK                                  */
/*==============================================================*/
create unique index syn_canvas_layout_PK on syn_canvas_layout (
id
);


/*==============================================================*/
/* Table: syn_delivery_log                                      */
/*==============================================================*/
create table syn_delivery_log (
   id                   INT8                 not null,
   task_id              INT8                 not null,
   task_name            VARCHAR(100)         not null,
   topic                VARCHAR(255)         not null,
   record_key           VARCHAR(255)         null,
   verdict              INT2                 not null,
   code                 VARCHAR(64)          not null,
   stage                VARCHAR(20)          not null,
   detail               TEXT                 null,
   op                   VARCHAR(8)           null,
   request_body         TEXT                 null,
   response_body        TEXT                 null,
   http_status          INT2                 null,
   latency_ms           INT4                 not null,
   group_id             INT8                 null,
   instance_id          INT8                 null,
   task_version         INT4                 null,
   source_type          VARCHAR(16)          null,
   source_id            INT8                 null,
   source_run_id        INT8                 null,
   source_partition     INT4                 null,
   source_offset        INT8                 null,
   kafka_timestamp_ms   INT8                 null,
   source_cursor        TEXT                 null,
   error_family         VARCHAR(64)          not null default 'legacy',
   raw_record           TEXT                 null,
   raw_record_truncated BOOL                 not null default false,
   request_method       VARCHAR(16)          null,
   request_url          TEXT                 null,
   request_truncated    BOOL                 not null default false,
   response_truncated   BOOL                 not null default false,
   detail_truncated     BOOL                 not null default false,
   event_kind           VARCHAR(16)          not null default 'failure',
   idem_id              INT8                 null,
   evidence_complete    BOOL                 not null default false,
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_SYN_DELIVERY_LOG primary key (id)
);

comment on table syn_delivery_log is
'投递明细：失败 / 重试等非终态的排障记录。成功与跳过仍在 syn_idem（幂等台账只记终态）。';

comment on column syn_delivery_log.id is
'ID
由 idworker 生成，全局唯一';

comment on column syn_delivery_log.task_id is
'任务 ID
弱引用 syn_task.id，不建外键：任务删除后历史明细仍应可查，也不能反过来阻塞删除';

comment on column syn_delivery_log.task_name is
'任务名称
落库时冗余一份，任务改名或删除后仍能看懂这条明细属于谁
@len 1..=100';

comment on column syn_delivery_log.topic is
'记录来源 topic（sink 推送的真实 topic，或自拉的 source:{编码}）
@len 1..=255';

comment on column syn_delivery_log.record_key is
'幂等键
sink 传入的 X-Idempotency-Key；自拉链路没有，留空
@len 0..=255';

comment on column syn_delivery_log.verdict is
'结论
只写入失败类结论：fatal / retriable
@enum SyncVerdict
  2=Fatal      业务失败（不可重试）
  3=Retriable  暂时失败（可重试）';

comment on column syn_delivery_log.code is
'分类码
如 TRANSPORT_TIMEOUT / WKB_INVALID / DB_CONSTRAINT
@len 1..=64';

comment on column syn_delivery_log.stage is
'得出结论的段
match / mapping / guard / action / transport / verdict
@len 1..=20';

comment on column syn_delivery_log.detail is
'失败/恢复详情
新失败完整保存（仅在快照上限处截断并置 detail_truncated）；历史行保持原文';

comment on column syn_delivery_log.op is
'变更操作
c / r / u / d；记录缺 op 或取值不合法时为空';

comment on column syn_delivery_log.request_body is
'实际发出的请求体快照（映射后的 JSON）
映射段之前短路时为空；超长截断';

comment on column syn_delivery_log.response_body is
'下游响应体快照（JSON）
传输失败 / DB 直写失败时为空；超长截断';

comment on column syn_delivery_log.http_status is
'下游 HTTP 状态码
没发出请求或传输失败时为空；DB 直写失败时为空';

comment on column syn_delivery_log.latency_ms is
'本任务从开始执行到得出结论的耗时
@unit ms';

comment on column syn_delivery_log.group_id is
'问题组 ID（弱引用 syn_error_group.id）；无法归并的降级/历史行可为空';

comment on column syn_delivery_log.instance_id is
'数据实例 ID（弱引用 syn_error_instance.id）；无法建立实例时为空';

comment on column syn_delivery_log.task_version is
'失败时任务配置版本；历史缺失为空，不回填伪造';

comment on column syn_delivery_log.source_type is
'来源类型：推送为 kafka，自拉为 sql/http；历史缺失为空';

comment on column syn_delivery_log.source_id is
'自拉抽取源 ID；推送链路或上下文缺失时为空';

comment on column syn_delivery_log.source_run_id is
'自拉本轮抽取运行 ID（弱引用 syn_source_run.id）';

comment on column syn_delivery_log.source_partition is
'Kafka 源分区；仅请求头明确提供时保存，缺失为 NULL，不填 0';

comment on column syn_delivery_log.source_offset is
'Kafka 源 offset；仅请求头明确提供时保存，缺失为 NULL，不填 0';

comment on column syn_delivery_log.kafka_timestamp_ms is
'Kafka 记录时间（毫秒），由 X-Kafka-Timestamp 可得时保存';

comment on column syn_delivery_log.source_cursor is
'自拉记录主键/游标上下文 JSON 文本；不可得时为空';

comment on column syn_delivery_log.error_family is
'稳定错误族；历史数据统一为 legacy，未知新错误为 unknown
@len 1..=64';

comment on column syn_delivery_log.raw_record is
'原始输入记录 JSON 文本；映射/守卫失败也保存，解析失败的推送原文可能为空';

comment on column syn_delivery_log.raw_record_truncated is
'原始记录是否超过快照上限并被截断';

comment on column syn_delivery_log.request_method is
'实际 HTTP 请求方法；未生成请求时为空
@len 0..=16';

comment on column syn_delivery_log.request_url is
'实际请求 URL；未生成请求时为空，不落请求头/凭据';

comment on column syn_delivery_log.request_truncated is
'请求体是否因快照上限被截断';

comment on column syn_delivery_log.response_truncated is
'响应体是否因快照上限被截断';

comment on column syn_delivery_log.detail_truncated is
'detail 是否因快照上限被截断；错误码、阶段和归一化原因独立保留';

comment on column syn_delivery_log.event_kind is
'事件类型：failure=失败事实，recovery=同任务同可靠键后续成功/跳过的恢复证据
@enum SynErrorEventKind default=failure
  failure   失败事件
  recovery  恢复事件';

comment on column syn_delivery_log.idem_id is
'恢复事件对应的 syn_idem.id；失败事件为空';

comment on column syn_delivery_log.evidence_complete is
'证据是否完整；历史回填行固定 false，新失败按实际采集情况标记';

comment on column syn_delivery_log.creater_id is
'创建者ID
系统写入，固定为 0';

comment on column syn_delivery_log.create_ms is
'创建时间戳
清理计划按它计算保留期
@unit ms';

comment on column syn_delivery_log.updater_id is
'更新者ID
明细只增不改，固定为 0';

comment on column syn_delivery_log.update_ms is
'更新时间戳
明细只增不改，与 create_ms 相同
@unit ms';

create unique index syn_delivery_log_PK on syn_delivery_log (
id
);

create index idx_syn_delivery_log_create_ms on syn_delivery_log (create_ms);
create index idx_syn_delivery_log_task_id on syn_delivery_log (task_id);
create index idx_syn_delivery_log_group on syn_delivery_log (group_id, create_ms);
create index idx_syn_delivery_log_instance on syn_delivery_log (instance_id, create_ms);
create index idx_syn_delivery_log_source_run on syn_delivery_log (source_run_id);
create index idx_syn_delivery_log_source_coord on syn_delivery_log (topic, source_partition, source_offset);
create index idx_syn_delivery_log_analysis on syn_delivery_log (event_kind, create_ms, task_id, code, error_family);


/*==============================================================*/
/* Table: syn_error_group                                        */
/*==============================================================*/
create table syn_error_group (
   id                   INT8                 not null,
   scope                VARCHAR(16)          not null,
   task_id              INT8                 null,
   task_name            VARCHAR(100)         null,
   source_id            INT8                 null,
   source_name          VARCHAR(100)         null,
   topic                VARCHAR(255)         null,
   stage                VARCHAR(20)          not null,
   code                 VARCHAR(64)          not null,
   error_family         VARCHAR(64)          not null,
   normalized_reason    TEXT                 null,
   fingerprint          VARCHAR(64)          not null,
   first_seen_ms        INT8                 not null,
   last_seen_ms         INT8                 not null,
   last_success_ms      INT8                 null,
   event_count          INT8                 not null default 0,
   instance_count       INT8                 not null default 0,
   recovered_count      INT8                 not null default 0,
   unrecovered_count    INT8                 not null default 0,
   uncorrelatable_count INT8                 not null default 0,
   unknown_count        INT8                 not null default 0,
   recovery_state       VARCHAR(20)          not null default 'unknown',
   last_detail          TEXT                 null,
   severity             VARCHAR(16)          not null default 'error',
   last_log_id          INT8                 null,
   last_source_run_id   INT8                 null,
   evidence_complete    BOOL                 not null default false,
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_SYN_ERROR_GROUP primary key (id),
   constraint AK_FINGERPRINT_SYN_ERROR_GROUP unique (fingerprint)
);

comment on table syn_error_group is '错误问题组：按任务/源、topic、阶段、错误码、错误族和归一化原因稳定归并；事件数与实例数分开计数。';
comment on column syn_error_group.id is 'ID；运行时由 idworker 生成，历史回填使用专用正 int8 序列';
comment on column syn_error_group.scope is '问题范围：delivery=任务投递，extract=数据抽取';
comment on column syn_error_group.task_id is '任务 ID（弱引用）；抽取问题为空';
comment on column syn_error_group.task_name is '任务名称快照';
comment on column syn_error_group.source_id is '抽取源 ID（弱引用）；投递问题按上下文可空';
comment on column syn_error_group.source_name is '抽取源名称快照';
comment on column syn_error_group.topic is '真实或虚拟 topic';
comment on column syn_error_group.stage is '失败阶段：mapping/guard/action/transport/verdict/extract 等';
comment on column syn_error_group.code is '稳定错误码';
comment on column syn_error_group.error_family is '稳定错误族；历史为 legacy，未知新错误为 unknown';
comment on column syn_error_group.normalized_reason is '归一化原因：仅替换易变变量，保留异常类型、字段/约束名和关键消息';
comment on column syn_error_group.fingerprint is 'scope/task/source/topic/stage/code/family/normalized_reason 的 SHA-256';
comment on column syn_error_group.first_seen_ms is '首次失败时间，毫秒';
comment on column syn_error_group.last_seen_ms is '最近失败时间，毫秒';
comment on column syn_error_group.last_success_ms is '最近成功抽取时间；不用于推断单条投递恢复';
comment on column syn_error_group.event_count is '失败事件次数';
comment on column syn_error_group.instance_count is '组内不同数据实例关系数';
comment on column syn_error_group.recovered_count is '组内已恢复实例关系数';
comment on column syn_error_group.unrecovered_count is '组内未恢复可靠键实例关系数';
comment on column syn_error_group.uncorrelatable_count is '组内无法自动关联恢复的实例关系数';
comment on column syn_error_group.unknown_count is '组内历史证据不足、无法判定恢复的实例关系数';
comment on column syn_error_group.recovery_state is '聚合状态：unrecovered/recovered/uncorrelatable/mixed/unknown';
comment on column syn_error_group.last_detail is '最近错误摘要（完整快照，列表按需返回）';
comment on column syn_error_group.severity is '严重程度：error/fatal';
comment on column syn_error_group.last_log_id is '最近失败事件 ID（弱引用）';
comment on column syn_error_group.last_source_run_id is '最近抽取运行 ID（弱引用）';
comment on column syn_error_group.evidence_complete is '组内证据是否完整；历史回填为 false';
comment on column syn_error_group.creater_id is '创建者 ID，系统写入为 0';
comment on column syn_error_group.create_ms is '创建时间，毫秒';
comment on column syn_error_group.updater_id is '更新者 ID，系统写入为 0';
comment on column syn_error_group.update_ms is '更新时间，毫秒';

create unique index syn_error_group_PK on syn_error_group (id);
create index idx_syn_error_group_last_seen on syn_error_group (last_seen_ms, recovery_state);
create index idx_syn_error_group_scope_task on syn_error_group (scope, task_id, source_id);
create index idx_syn_error_group_dimensions on syn_error_group (topic, stage, code, error_family);


/*==============================================================*/
/* Table: syn_error_instance                                     */
/*==============================================================*/
create table syn_error_instance (
   id                   INT8                 not null,
   task_id              INT8                 not null,
   task_name            VARCHAR(100)         not null,
   instance_key         VARCHAR(300)         not null,
   record_key           VARCHAR(255)         null,
   topic                VARCHAR(255)         null,
   source_id            INT8                 null,
   correlatable         BOOL                 not null default false,
   recovery_state       VARCHAR(20)          not null default 'unknown',
   first_failure_ms     INT8                 not null,
   last_failure_ms      INT8                 not null,
   failure_count        INT8                 not null default 0,
   last_group_id        INT8                 null,
   last_log_id          INT8                 null,
   recovered_ms         INT8                 null,
   recovery_idem_id     INT8                 null,
   recovery_verdict     INT2                 null,
   recovery_code        VARCHAR(64)          null,
   evidence_complete    BOOL                 not null default false,
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_SYN_ERROR_INSTANCE primary key (id),
   constraint AK_TASK_ID_AND_INSTANCE_KEY_SYN_ERROR_INSTANCE unique (task_id, instance_key)
);

comment on table syn_error_instance is '受影响数据实例：可靠键按任务唯一，可属于多个问题组；无可靠键时每次事件独立且不可关联。';
comment on column syn_error_instance.id is 'ID；运行时由 idworker 生成，历史回填使用专用正 int8 序列';
comment on column syn_error_instance.task_id is '任务 ID（弱引用）';
comment on column syn_error_instance.task_name is '任务名称快照';
comment on column syn_error_instance.instance_key is '可靠键实例使用原始幂等键；无键使用 event:{log_id} 等独立值';
comment on column syn_error_instance.record_key is '原始记录键；无可靠键或历史缺失时为空';
comment on column syn_error_instance.topic is '来源 topic';
comment on column syn_error_instance.source_id is '自拉抽取源 ID，可得时保存';
comment on column syn_error_instance.correlatable is '是否可按同任务同可靠键关联后续 success/skip';
comment on column syn_error_instance.recovery_state is '实例最新状态：unrecovered/recovered/uncorrelatable/unknown；组内状态见关联表';
comment on column syn_error_instance.first_failure_ms is '首次失败时间，毫秒';
comment on column syn_error_instance.last_failure_ms is '最近失败时间，毫秒';
comment on column syn_error_instance.failure_count is '累计失败事件数';
comment on column syn_error_instance.last_group_id is '最近失败问题组；不是唯一归属';
comment on column syn_error_instance.last_log_id is '最近失败事件 ID';
comment on column syn_error_instance.recovered_ms is '最近恢复时间；重新失败时清空，历史恢复事件仍保留';
comment on column syn_error_instance.recovery_idem_id is '恢复依据的 syn_idem.id';
comment on column syn_error_instance.recovery_verdict is '恢复结论：0=success，1=skip';
comment on column syn_error_instance.recovery_code is '恢复分类码';
comment on column syn_error_instance.evidence_complete is '证据是否完整；历史实例为 false';
comment on column syn_error_instance.creater_id is '创建者 ID，系统写入为 0';
comment on column syn_error_instance.create_ms is '创建时间，毫秒';
comment on column syn_error_instance.updater_id is '更新者 ID，系统写入为 0';
comment on column syn_error_instance.update_ms is '更新时间，毫秒';

create unique index syn_error_instance_PK on syn_error_instance (id);
create index idx_syn_error_instance_last_failure on syn_error_instance (last_failure_ms, recovery_state);
create index idx_syn_error_instance_record_key on syn_error_instance (task_id, record_key);
create index idx_syn_error_instance_source on syn_error_instance (source_id, topic);


/*==============================================================*/
/* Table: syn_error_group_instance                               */
/*==============================================================*/
create table syn_error_group_instance (
   id                   INT8                 not null,
   group_id             INT8                 not null,
   instance_id          INT8                 not null,
   task_id              INT8                 not null,
   recovery_state       VARCHAR(20)          not null default 'unknown',
   first_failure_ms     INT8                 not null,
   last_failure_ms      INT8                 not null,
   failure_count        INT8                 not null default 0,
   recovered_ms         INT8                 null,
   recovery_event_id    INT8                 null,
   evidence_complete    BOOL                 not null default false,
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_SYN_ERROR_GROUP_INSTANCE primary key (id),
   constraint AK_GROUP_ID_AND_INSTANCE_ID_SYN_ERROR_GROUP_INSTANCE unique (group_id, instance_id)
);

comment on table syn_error_group_instance is '问题组与实例的多对多关系：每个组独立维护恢复状态，其他键成功不会批量恢复。';
comment on column syn_error_group_instance.id is 'ID；运行时由 idworker 生成，历史回填使用专用正 int8 序列';
comment on column syn_error_group_instance.group_id is '问题组 ID（弱引用）';
comment on column syn_error_group_instance.instance_id is '数据实例 ID（弱引用）';
comment on column syn_error_group_instance.task_id is '任务 ID，冗余用于筛选';
comment on column syn_error_group_instance.recovery_state is '组内状态：unrecovered/recovered/uncorrelatable/unknown';
comment on column syn_error_group_instance.first_failure_ms is '组内首次失败时间，毫秒';
comment on column syn_error_group_instance.last_failure_ms is '组内最近失败时间，毫秒';
comment on column syn_error_group_instance.failure_count is '该实例在该组的失败事件数';
comment on column syn_error_group_instance.recovered_ms is '组内最近恢复时间';
comment on column syn_error_group_instance.recovery_event_id is '恢复事件 delivery_log.id';
comment on column syn_error_group_instance.evidence_complete is '组内关系证据是否完整';
comment on column syn_error_group_instance.creater_id is '创建者 ID，系统写入为 0';
comment on column syn_error_group_instance.create_ms is '创建时间，毫秒';
comment on column syn_error_group_instance.updater_id is '更新者 ID，系统写入为 0';
comment on column syn_error_group_instance.update_ms is '更新时间，毫秒';

create unique index syn_error_group_instance_PK on syn_error_group_instance (id);
create index idx_syn_egi_group_state on syn_error_group_instance (group_id, recovery_state, last_failure_ms);
create index idx_syn_egi_instance on syn_error_group_instance (instance_id, group_id);
create index idx_syn_egi_task on syn_error_group_instance (task_id);


/*==============================================================*/
/* Table: syn_source_run                                         */
/*==============================================================*/
create table syn_source_run (
   id                   INT8                 not null,
   source_id            INT8                 not null,
   source_name          VARCHAR(100)         not null,
   topic                VARCHAR(255)         not null,
   run_type             VARCHAR(20)          not null,
   status               VARCHAR(20)          not null,
   started_ms           INT8                 not null,
   finished_ms          INT8                 null,
   duration_ms          INT8                 not null default 0,
   rows_fetched         INT8                 not null default 0,
   rows_advanced        INT8                 not null default 0,
   success_count        INT8                 not null default 0,
   skip_count           INT8                 not null default 0,
   fatal_count          INT8                 not null default 0,
   retriable_count      INT8                 not null default 0,
   position_before      TEXT                 null,
   position_after       TEXT                 null,
   error_code           VARCHAR(64)          null,
   error_family         VARCHAR(64)          null,
   error_detail         TEXT                 null,
   group_id             INT8                 null,
   evidence_complete    BOOL                 not null default true,
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_SYN_SOURCE_RUN primary key (id)
);

comment on table syn_source_run is '数据抽取运行历史：成功、取数失败、投递受阻、跳过和并发中断均留痕；游标 last_error 仅保留最新摘要。';
comment on column syn_source_run.id is 'ID，由 idworker 生成';
comment on column syn_source_run.source_id is '抽取源 ID（弱引用）';
comment on column syn_source_run.source_name is '抽取源名称快照';
comment on column syn_source_run.topic is '虚拟 topic';
comment on column syn_source_run.run_type is '运行类型：sql_cursor/sql_snapshot/http';
comment on column syn_source_run.status is '状态：success/failed/stalled/skipped/concurrent';
comment on column syn_source_run.started_ms is '本轮开始时间，毫秒';
comment on column syn_source_run.finished_ms is '本轮结束时间，毫秒；异常中断可为空';
comment on column syn_source_run.duration_ms is '耗时，毫秒';
comment on column syn_source_run.rows_fetched is '本轮取到的行数（快照多批为累计）';
comment on column syn_source_run.rows_advanced is '实际越过水位的行数';
comment on column syn_source_run.success_count is 'success 结论数';
comment on column syn_source_run.skip_count is 'skip 结论数';
comment on column syn_source_run.fatal_count is 'fatal 结论数';
comment on column syn_source_run.retriable_count is 'retriable 结论数';
comment on column syn_source_run.position_before is '运行前水位';
comment on column syn_source_run.position_after is '运行后水位；并发未推进时为空';
comment on column syn_source_run.error_code is '取数/受阻错误码';
comment on column syn_source_run.error_family is '错误族；无错误为空';
comment on column syn_source_run.error_detail is '完整取数错误或投递受阻摘要';
comment on column syn_source_run.group_id is '对应抽取问题组 ID；无错误为空';
comment on column syn_source_run.evidence_complete is '运行证据是否完整';
comment on column syn_source_run.creater_id is '创建者 ID，系统写入为 0';
comment on column syn_source_run.create_ms is '创建时间，毫秒';
comment on column syn_source_run.updater_id is '更新者 ID，系统写入为 0';
comment on column syn_source_run.update_ms is '更新时间，毫秒';

create unique index syn_source_run_PK on syn_source_run (id);
create index idx_syn_source_run_source_start on syn_source_run (source_id, started_ms);
create index idx_syn_source_run_status_start on syn_source_run (status, started_ms);
create index idx_syn_source_run_group on syn_source_run (group_id);

-- 历史回填专用序列；运行时 ID 仍由 idworker 生成。增量迁移会在首次使用前
-- 跳过旧版回填可能已占用的主键，全新空库从 1 开始。
create sequence if not exists syn_error_group_backfill_seq
    as bigint start with 1 increment by 1 minvalue 1 maxvalue 9223372036854775807 no cycle;
create sequence if not exists syn_error_instance_backfill_seq
    as bigint start with 1 increment by 1 minvalue 1 maxvalue 9223372036854775807 no cycle;
create sequence if not exists syn_error_group_instance_backfill_seq
    as bigint start with 1 increment by 1 minvalue 1 maxvalue 9223372036854775807 no cycle;


alter table syn_task_version
   add constraint fk_task_id__from__syn_task foreign key (task_id)
      references syn_task (id)
      on delete cascade on update restrict;

alter table syn_idem
   add constraint fk_task_id__from__syn_task foreign key (task_id)
      references syn_task (id)
      on delete cascade on update restrict;

alter table syn_cursor
   add constraint fk_source_id__from__syn_source foreign key (source_id)
      references syn_source (id)
      on delete cascade on update restrict;

