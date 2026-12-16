-- syn 错误分析：问题组、数据实例、组实例关系、抽取运行与失败证据扩展。
-- 向前迁移：只新增表/列/索引并回填历史失败；不修改 syn_idem 唯一键、不伪造恢复。
-- 所有 DDL 可重复执行；历史回填只处理 2026-12-15 12:00:00+08:00 之前的旧事件，
-- 且不覆盖已经产生的恢复证据与计数。

alter table syn_delivery_log alter column detail type text;
alter table syn_delivery_log add column if not exists group_id int8 null;
alter table syn_delivery_log add column if not exists instance_id int8 null;
alter table syn_delivery_log add column if not exists task_version int4 null;
alter table syn_delivery_log add column if not exists source_type varchar(16) null;
alter table syn_delivery_log add column if not exists source_id int8 null;
alter table syn_delivery_log add column if not exists source_run_id int8 null;
alter table syn_delivery_log add column if not exists source_partition int4 null;
alter table syn_delivery_log add column if not exists source_offset int8 null;
alter table syn_delivery_log add column if not exists kafka_timestamp_ms int8 null;
alter table syn_delivery_log add column if not exists source_cursor text null;
alter table syn_delivery_log add column if not exists error_family varchar(64) not null default 'legacy';
alter table syn_delivery_log add column if not exists raw_record text null;
alter table syn_delivery_log add column if not exists raw_record_truncated bool not null default false;
alter table syn_delivery_log add column if not exists request_method varchar(16) null;
alter table syn_delivery_log add column if not exists request_url text null;
alter table syn_delivery_log add column if not exists request_truncated bool not null default false;
alter table syn_delivery_log add column if not exists response_truncated bool not null default false;
alter table syn_delivery_log add column if not exists detail_truncated bool not null default false;
alter table syn_delivery_log add column if not exists event_kind varchar(16) not null default 'failure';
alter table syn_delivery_log add column if not exists idem_id int8 null;
alter table syn_delivery_log add column if not exists evidence_complete bool not null default false;

comment on column syn_delivery_log.detail is '失败/恢复详情
新失败完整保存（仅在快照上限处截断并置 detail_truncated）；历史行保持原文';
comment on column syn_delivery_log.group_id is '问题组 ID（弱引用 syn_error_group.id）；无法归并的降级/历史行可为空';
comment on column syn_delivery_log.instance_id is '数据实例 ID（弱引用 syn_error_instance.id）；无法建立实例时为空';
comment on column syn_delivery_log.task_version is '失败时任务配置版本；历史缺失为空，不回填伪造';
comment on column syn_delivery_log.source_type is '来源类型：推送为 kafka，自拉为 sql/http；历史缺失为空';
comment on column syn_delivery_log.source_id is '自拉抽取源 ID；推送链路或上下文缺失时为空';
comment on column syn_delivery_log.source_run_id is '自拉本轮抽取运行 ID（弱引用 syn_source_run.id）';
comment on column syn_delivery_log.source_partition is 'Kafka 源分区；仅请求头明确提供时保存，缺失为 NULL，不填 0';
comment on column syn_delivery_log.source_offset is 'Kafka 源 offset；仅请求头明确提供时保存，缺失为 NULL，不填 0';
comment on column syn_delivery_log.kafka_timestamp_ms is 'Kafka 记录时间（毫秒），由 X-Kafka-Timestamp 可得时保存';
comment on column syn_delivery_log.source_cursor is '自拉记录主键/游标上下文 JSON 文本；不可得时为空';
comment on column syn_delivery_log.error_family is '稳定错误族；历史数据统一为 legacy，未知新错误为 unknown
@len 1..=64';
comment on column syn_delivery_log.raw_record is '原始输入记录 JSON 文本；映射/守卫失败也保存，解析失败的推送原文可能为空';
comment on column syn_delivery_log.raw_record_truncated is '原始记录是否超过快照上限并被截断';
comment on column syn_delivery_log.request_method is '实际 HTTP 请求方法；未生成请求时为空
@len 0..=16';
comment on column syn_delivery_log.request_url is '实际请求 URL；未生成请求时为空，不落请求头/凭据';
comment on column syn_delivery_log.request_truncated is '请求体是否因快照上限被截断';
comment on column syn_delivery_log.response_truncated is '响应体是否因快照上限被截断';
comment on column syn_delivery_log.detail_truncated is 'detail 是否因快照上限被截断；错误码、阶段和归一化原因独立保留';
comment on column syn_delivery_log.event_kind is '事件类型：failure=失败事实，recovery=同任务同可靠键后续成功/跳过的恢复证据
@enum SynErrorEventKind default=failure
  failure   失败事件
  recovery  恢复事件';
comment on column syn_delivery_log.idem_id is '恢复事件对应的 syn_idem.id；失败事件为空';
comment on column syn_delivery_log.evidence_complete is '证据是否完整；历史回填行固定 false，新失败按实际采集情况标记';

create index if not exists idx_syn_delivery_log_group on syn_delivery_log (group_id, create_ms);
create index if not exists idx_syn_delivery_log_instance on syn_delivery_log (instance_id, create_ms);
create index if not exists idx_syn_delivery_log_source_run on syn_delivery_log (source_run_id);
create index if not exists idx_syn_delivery_log_source_coord on syn_delivery_log (topic, source_partition, source_offset);
create index if not exists idx_syn_delivery_log_analysis on syn_delivery_log (event_kind, create_ms, task_id, code, error_family);

create table if not exists syn_error_group (
   id                   int8                 not null,
   scope                varchar(16)          not null,
   task_id              int8                 null,
   task_name            varchar(100)         null,
   source_id            int8                 null,
   source_name          varchar(100)         null,
   topic                varchar(255)         null,
   stage                varchar(20)          not null,
   code                 varchar(64)          not null,
   error_family         varchar(64)          not null,
   normalized_reason    text                 null,
   fingerprint          varchar(64)          not null,
   first_seen_ms        int8                 not null,
   last_seen_ms         int8                 not null,
   last_success_ms      int8                 null,
   event_count          int8                 not null default 0,
   instance_count       int8                 not null default 0,
   recovered_count      int8                 not null default 0,
   unrecovered_count    int8                 not null default 0,
   uncorrelatable_count int8                 not null default 0,
   unknown_count        int8                 not null default 0,
   recovery_state       varchar(20)          not null default 'unknown',
   last_detail          text                 null,
   severity             varchar(16)          not null default 'error',
   last_log_id          int8                 null,
   last_source_run_id   int8                 null,
   evidence_complete    bool                 not null default false,
   creater_id           int8                 not null,
   create_ms            int8                 not null,
   updater_id           int8                 not null,
   update_ms            int8                 not null,
   constraint pk_syn_error_group primary key (id)
);
create unique index if not exists ak_fingerprint_syn_error_group on syn_error_group (fingerprint);
create index if not exists syn_error_group_pk on syn_error_group (id);
create index if not exists idx_syn_error_group_last_seen on syn_error_group (last_seen_ms, recovery_state);
create index if not exists idx_syn_error_group_scope_task on syn_error_group (scope, task_id, source_id);
create index if not exists idx_syn_error_group_dimensions on syn_error_group (topic, stage, code, error_family);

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
comment on column syn_error_group.fingerprint is 'scope/task/source/topic/stage/code/family/normalized_reason 的 SHA-256；历史使用确定性 64 位摘要';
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

create table if not exists syn_error_instance (
   id                   int8                 not null,
   task_id              int8                 not null,
   task_name            varchar(100)         not null,
   instance_key         varchar(300)         not null,
   record_key           varchar(255)         null,
   topic                varchar(255)         null,
   source_id            int8                 null,
   correlatable         bool                 not null default false,
   recovery_state       varchar(20)          not null default 'unknown',
   first_failure_ms     int8                 not null,
   last_failure_ms      int8                 not null,
   failure_count        int8                 not null default 0,
   last_group_id        int8                 null,
   last_log_id          int8                 null,
   recovered_ms         int8                 null,
   recovery_idem_id     int8                 null,
   recovery_verdict     int2                 null,
   recovery_code        varchar(64)          null,
   evidence_complete    bool                 not null default false,
   creater_id           int8                 not null,
   create_ms            int8                 not null,
   updater_id           int8                 not null,
   update_ms            int8                 not null,
   constraint pk_syn_error_instance primary key (id)
);
create unique index if not exists ak_task_id_and_instance_key_syn_error_instance on syn_error_instance (task_id, instance_key);
create index if not exists syn_error_instance_pk on syn_error_instance (id);
create index if not exists idx_syn_error_instance_last_failure on syn_error_instance (last_failure_ms, recovery_state);
create index if not exists idx_syn_error_instance_record_key on syn_error_instance (task_id, record_key);
create index if not exists idx_syn_error_instance_source on syn_error_instance (source_id, topic);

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

create table if not exists syn_error_group_instance (
   id                   int8                 not null,
   group_id             int8                 not null,
   instance_id          int8                 not null,
   task_id              int8                 not null,
   recovery_state       varchar(20)          not null default 'unknown',
   first_failure_ms     int8                 not null,
   last_failure_ms      int8                 not null,
   failure_count        int8                 not null default 0,
   recovered_ms         int8                 null,
   recovery_event_id    int8                 null,
   evidence_complete    bool                 not null default false,
   creater_id           int8                 not null,
   create_ms            int8                 not null,
   updater_id           int8                 not null,
   update_ms            int8                 not null,
   constraint pk_syn_error_group_instance primary key (id)
);
create unique index if not exists ak_group_id_and_instance_id_syn_error_group_instance on syn_error_group_instance (group_id, instance_id);
create index if not exists syn_error_group_instance_pk on syn_error_group_instance (id);
create index if not exists idx_syn_egi_group_state on syn_error_group_instance (group_id, recovery_state, last_failure_ms);
create index if not exists idx_syn_egi_instance on syn_error_group_instance (instance_id, group_id);
create index if not exists idx_syn_egi_task on syn_error_group_instance (task_id);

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

create table if not exists syn_source_run (
   id                   int8                 not null,
   source_id            int8                 not null,
   source_name          varchar(100)         not null,
   topic                varchar(255)         not null,
   run_type             varchar(20)          not null,
   status               varchar(20)          not null,
   started_ms           int8                 not null,
   finished_ms          int8                 null,
   duration_ms          int8                 not null default 0,
   rows_fetched         int8                 not null default 0,
   rows_advanced        int8                 not null default 0,
   success_count        int8                 not null default 0,
   skip_count           int8                 not null default 0,
   fatal_count          int8                 not null default 0,
   retriable_count      int8                 not null default 0,
   position_before      text                 null,
   position_after       text                 null,
   error_code           varchar(64)          null,
   error_family         varchar(64)          null,
   error_detail         text                 null,
   group_id             int8                 null,
   evidence_complete    bool                 not null default true,
   creater_id           int8                 not null,
   create_ms            int8                 not null,
   updater_id           int8                 not null,
   update_ms            int8                 not null,
   constraint pk_syn_source_run primary key (id)
);
create index if not exists syn_source_run_pk on syn_source_run (id);
create index if not exists idx_syn_source_run_source_start on syn_source_run (source_id, started_ms);
create index if not exists idx_syn_source_run_status_start on syn_source_run (status, started_ms);
create index if not exists idx_syn_source_run_group on syn_source_run (group_id);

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

-- 历史回填专用正 int8 序列。它们不与 idworker 共用，也不尝试复用日志 ID：
-- 旧实现用 min(log.id)/log.id 做主键，可能与同表另一组/实例相撞；一旦主键冲突，
-- ON CONFLICT 业务唯一键无法接管，整组 INSERT 会失败并导致后续日志无法关联。
-- 序列从 1 开始且 IF NOT EXISTS，重跑继续使用原序列；新运行时仍由 idworker 生成 ID。
create sequence if not exists syn_error_group_backfill_seq
    as bigint start with 1 increment by 1 minvalue 1 maxvalue 9223372036854775807 no cycle;
create sequence if not exists syn_error_instance_backfill_seq
    as bigint start with 1 increment by 1 minvalue 1 maxvalue 9223372036854775807 no cycle;
create sequence if not exists syn_error_group_instance_backfill_seq
    as bigint start with 1 increment by 1 minvalue 1 maxvalue 9223372036854775807 no cycle;

-- 旧版回填可能已经把日志 ID 写进主键；仅在新序列尚未使用且已有行时，一次性跳到
-- 当前最大主键，避免 nextval 撞历史 ID。空表保持 start=1；一旦 is_called=true，
-- 重跑不再跟随运行时新产生的雪花 ID 推进，两个 ID 生成路径不互相改写状态。
select setval('syn_error_group_backfill_seq', m.max_id, true)
  from (select max(id) as max_id from syn_error_group) m,
       syn_error_group_backfill_seq s
 where not s.is_called and m.max_id is not null;
select setval('syn_error_instance_backfill_seq', m.max_id, true)
  from (select max(id) as max_id from syn_error_instance) m,
       syn_error_instance_backfill_seq s
 where not s.is_called and m.max_id is not null;
select setval('syn_error_group_instance_backfill_seq', m.max_id, true)
  from (select max(id) as max_id from syn_error_group_instance) m,
       syn_error_group_instance_backfill_seq s
 where not s.is_called and m.max_id is not null;

-- 旧 detail/request/response 的 1000/4000 字符截断以省略号结尾；只能据此识别明确截断。
-- error_family='legacy' 是迁移前旧写入的事实标记，不使用固定时间上界：升级晚于
-- 预定日期时， cutoff 之后、新版本启动之前的旧日志仍要被识别。
update syn_delivery_log
   set detail_truncated = true
 where event_kind = 'failure' and error_family = 'legacy'
   and detail_truncated = false and char_length(detail) = 1000 and right(detail, 1) = '…';
update syn_delivery_log
   set request_truncated = true
 where event_kind = 'failure' and error_family = 'legacy'
   and request_truncated = false and char_length(request_body) = 4000 and right(request_body, 1) = '…';
update syn_delivery_log
   set response_truncated = true
 where event_kind = 'failure' and error_family = 'legacy'
   and response_truncated = false and char_length(response_body) = 4000 and right(response_body, 1) = '…';

-- 历史分组：同 task/topic/stage/code 归并；source/version/normalized_reason 无证据不填。
-- 冲突场景：同 fingerprint 的组已存在（其 ID 可能来自旧版回填）时，本批插入跳过，
-- 随后的 UPDATE 按完全相同的 fingerprint 把仍缺 group_id 的失败事件挂到 existing.id。
-- 因此这里只允许 fingerprint 业务唯一键冲突，不允许 ON CONFLICT(id) 掩盖主键问题。
insert into syn_error_group (
    id, scope, task_id, task_name, source_id, source_name, topic, stage, code,
    error_family, normalized_reason, fingerprint, first_seen_ms, last_seen_ms,
    event_count, instance_count, recovery_state, last_detail, severity, last_log_id,
    evidence_complete, creater_id, create_ms, updater_id, update_ms
)
select nextval('syn_error_group_backfill_seq'), 'delivery', l.task_id, min(l.task_name),
       null, null, l.topic, l.stage, l.code,
       'legacy', null,
       substr(md5(concat_ws('|', 'delivery', l.task_id::text, coalesce(l.topic, ''), l.stage, l.code)) ||
              md5(concat_ws('|', 'syn-error-group-v1', l.task_id::text, coalesce(l.topic, ''), l.stage, l.code)), 1, 64),
       min(l.create_ms), max(l.create_ms), 0, 0, 'unknown',
       (array_agg(l.detail order by l.create_ms desc, l.id desc) filter (where l.detail is not null))[1],
       case when bool_or(l.verdict = 2) then 'fatal' else 'error' end, max(l.id),
       false, 0, min(l.create_ms), 0, min(l.create_ms)
  from syn_delivery_log l
 where l.event_kind = 'failure'
   and l.error_family = 'legacy'
   and l.group_id is null
 group by l.task_id, l.topic, l.stage, l.code
on conflict (fingerprint) do nothing;

-- 只补仍缺 group_id 的 failure 事件；不覆盖新版本已经写入的归因。
update syn_delivery_log l
   set group_id = g.id
  from syn_error_group g
 where l.event_kind = 'failure' and l.error_family = 'legacy' and l.group_id is null
   and g.scope = 'delivery'
   and g.fingerprint = substr(
       md5(concat_ws('|', 'delivery', l.task_id::text, coalesce(l.topic, ''), l.stage, l.code)) ||
       md5(concat_ws('|', 'syn-error-group-v1', l.task_id::text, coalesce(l.topic, ''), l.stage, l.code)), 1, 64);

-- 有非空 record_key 的旧事件视为可靠键实例，但恢复结论只能是 unknown：
-- 旧 syn_idem 只有当前终态，无法证明它发生在哪次失败之后。
-- 若同 (task_id, instance_key) 的实例已由运行时或旧回填创建，ON CONFLICT 只跳过插入，
-- 下面的 UPDATE 仍按 task_id + instance_key 复用已有实例 ID。
insert into syn_error_instance (
    id, task_id, task_name, instance_key, record_key, topic, source_id, correlatable,
    recovery_state, first_failure_ms, last_failure_ms, failure_count, last_log_id,
    evidence_complete, creater_id, create_ms, updater_id, update_ms
)
select nextval('syn_error_instance_backfill_seq'), l.task_id, min(l.task_name),
       l.record_key, l.record_key, min(l.topic), null, true,
       'unknown', min(l.create_ms), max(l.create_ms), count(*), max(l.id),
       false, 0, min(l.create_ms), 0, min(l.create_ms)
  from syn_delivery_log l
 where l.event_kind = 'failure' and l.error_family = 'legacy'
   and l.instance_id is null and l.record_key is not null and btrim(l.record_key) <> ''
 group by l.task_id, l.record_key
on conflict (task_id, instance_key) do nothing;

-- 无可靠键：每条历史事件都是独立实例，不能彼此归并恢复。
-- instance_key 仍由 event:{log_id} 形成稳定业务键，主键则使用专用序列而非 log.id。
insert into syn_error_instance (
    id, task_id, task_name, instance_key, record_key, topic, source_id, correlatable,
    recovery_state, first_failure_ms, last_failure_ms, failure_count, last_log_id,
    evidence_complete, creater_id, create_ms, updater_id, update_ms
)
select nextval('syn_error_instance_backfill_seq'), l.task_id, l.task_name,
       'event:' || l.id::text, null, l.topic, null, false,
       'uncorrelatable', l.create_ms, l.create_ms, 1, l.id,
       false, 0, l.create_ms, 0, l.create_ms
  from syn_delivery_log l
 where l.event_kind = 'failure' and l.error_family = 'legacy'
   and l.instance_id is null and (l.record_key is null or btrim(l.record_key) = '')
on conflict (task_id, instance_key) do nothing;

-- 只补仍缺 instance_id 的 failure 事件；已有关联（包括运行时关联）绝不覆盖。
update syn_delivery_log l
   set instance_id = i.id
  from syn_error_instance i
 where l.event_kind = 'failure' and l.error_family = 'legacy' and l.instance_id is null
   and i.task_id = l.task_id
   and i.instance_key = case
       when l.record_key is not null and btrim(l.record_key) <> '' then l.record_key
       else 'event:' || l.id::text end;

-- 已存在关系的组/实例对不再参与插入；缺失关系使用独立序列主键。
-- 若并发重跑导致同 (group_id, instance_id) 已存在，只跳过插入，不更新其 recovery_state、
-- recovered_ms、recovery_event_id，因此不会覆盖新产生的恢复证据。
insert into syn_error_group_instance (
    id, group_id, instance_id, task_id, recovery_state, first_failure_ms, last_failure_ms,
    failure_count, evidence_complete, creater_id, create_ms, updater_id, update_ms
)
select nextval('syn_error_group_instance_backfill_seq'), l.group_id, l.instance_id, l.task_id,
       case when i.correlatable then 'unknown' else 'uncorrelatable' end,
       min(l.create_ms), max(l.create_ms), count(*), false, 0, min(l.create_ms), 0, min(l.create_ms)
  from syn_delivery_log l
  join syn_error_instance i on i.id = l.instance_id
 where l.event_kind = 'failure' and l.error_family = 'legacy'
   and l.group_id is not null and l.instance_id is not null
   and not exists (
       select 1 from syn_error_group_instance old_gi
        where old_gi.group_id = l.group_id and old_gi.instance_id = l.instance_id
   )
 group by l.group_id, l.instance_id, l.task_id, i.correlatable
on conflict (group_id, instance_id) do nothing;

-- 实例累计失败次数/首末时间从失败事件重算，不覆盖恢复字段。
update syn_error_instance i set
    first_failure_ms = s.first_failure_ms,
    last_failure_ms = s.last_failure_ms,
    failure_count = s.failure_count,
    last_group_id = s.last_group_id,
    last_log_id = s.last_log_id
  from (
        select instance_id, min(create_ms) as first_failure_ms, max(create_ms) as last_failure_ms,
               count(*) as failure_count,
               (array_agg(group_id order by create_ms desc, id desc) filter (where group_id is not null))[1] as last_group_id,
               max(id) as last_log_id
          from syn_delivery_log
         where event_kind='failure' and instance_id is not null
         group by instance_id
       ) s
 where i.id = s.instance_id;

update syn_error_group_instance gi set
    first_failure_ms = s.first_failure_ms,
    last_failure_ms = s.last_failure_ms,
    failure_count = s.failure_count
  from (
        select group_id, instance_id, min(create_ms) as first_failure_ms,
               max(create_ms) as last_failure_ms, count(*) as failure_count
          from syn_delivery_log
         where event_kind='failure' and group_id is not null and instance_id is not null
         group by group_id, instance_id
       ) s
 where gi.group_id = s.group_id and gi.instance_id = s.instance_id;

-- 计数从不可变事实重算，重复执行不会累加；恢复状态取自组实例关系，不覆盖恢复证据。
update syn_error_group g
   set event_count = coalesce(s.event_count, 0),
       instance_count = coalesce(s.instance_count, 0),
       recovered_count = coalesce(s.recovered_count, 0),
       unrecovered_count = coalesce(s.unrecovered_count, 0),
       uncorrelatable_count = coalesce(s.uncorrelatable_count, 0),
       unknown_count = coalesce(s.unknown_count, 0),
       recovery_state = case
           when coalesce(s.recovered_count, 0) > 0 and (
                coalesce(s.unrecovered_count, 0) + coalesce(s.uncorrelatable_count, 0) +
                coalesce(s.unknown_count, 0)) > 0 then 'mixed'
           when coalesce(s.unrecovered_count, 0) > 0 then 'unrecovered'
           when coalesce(s.uncorrelatable_count, 0) > 0 then 'uncorrelatable'
           when coalesce(s.unknown_count, 0) > 0 then 'unknown'
           when coalesce(s.recovered_count, 0) > 0 then 'recovered'
           else 'unknown' end
  from (
        select g2.id,
               (select count(*) from syn_delivery_log l
                 where l.group_id = g2.id and l.event_kind = 'failure') as event_count,
               count(gi.id) as instance_count,
               count(gi.id) filter (where gi.recovery_state = 'recovered') as recovered_count,
               count(gi.id) filter (where gi.recovery_state = 'unrecovered') as unrecovered_count,
               count(gi.id) filter (where gi.recovery_state = 'uncorrelatable') as uncorrelatable_count,
               count(gi.id) filter (where gi.recovery_state = 'unknown') as unknown_count
          from syn_error_group g2
          left join syn_error_group_instance gi on gi.group_id = g2.id
         where g2.scope = 'delivery'
         group by g2.id
       ) s
 where g.id = s.id and g.scope = 'delivery';

-- 注意：不从 syn_idem 插入 recovery 事件，不更新 recovered_ms，不填版本/原文/坐标。
