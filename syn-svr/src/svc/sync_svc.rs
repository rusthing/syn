//! # 记录转发
//!
//! 一个 topic 下可能有多个任务。按 `sort_order` 升序找匹配的任务：
//! 默认命中第一个就停；前面的任务标了 `exclusive: false` 就继续往下找，
//! 一条记录可以同时同步到多个下游。
//!
//! 没选到任务不是错误：返回 `skip`，sink 正常提交 offset。topic 里出现不该同步的
//! 记录（上游多发了、别的任务负责）是常态，不能让它变成死信。
//!
//! ## 幂等
//!
//! 请求带 `X-Idempotency-Key` 时，按 `(task_id, key)` 查 `syn_idem`：**只记终态**
//! （success / skip）。失败结论不记账，因为重投本来就该再试一次；把 retriable
//! 记下来再原样返回，等于让这条记录永远不会被重试。
//!
//! 键不是 sink 给的原值，而是「原值 + 事件内容指纹」（见 [`super::idem_key`]）：
//! sink 给的是 `topic-partition-offset`，topic 重建后 offset 会从 0 重来，只按
//! offset 判重会把新事件当成旧事件跳过（2026-12-16 懋特 beacon 删除丢批即此因）。
//!
//! 失败 / 重试的明细另落 `syn_delivery_log`（见 [`record_failure`]）：那张表只增不改，
//! 用于回答「在哪一段失败、为什么、下游回了什么、花了多久」，与幂等台账互不干扰。
//!
//! ## 两种投递
//!
//! `target.kind` 决定最后一步：http 走服务名解析 + `HttpTransport`，db 走 `DbSinks`
//! 的 `insert ... on conflict`。前四段与判定段完全共用，见 `syn-core::engine`。

use sea_orm::{ColumnTrait, Condition};
use serde_json::Value;
use std::time::Instant;
use syn_api::{SyncVerdict, TaskSpec, Verdict};
use syn_core::{Execution, Stage};
use wheel_rs::time_utils::now_ms;

use crate::dao::{SynDeliveryLogDao, SynIdemDao};
use crate::db_sink::DbSinks;
use crate::mo::syn_delivery_log::ActiveModel as DeliveryActive;
use crate::mo::syn_idem::ActiveModel as IdemActive;
use crate::mo::syn_idem::Column as IdemColumn;
use crate::mo::syn_idem::Model as IdemModel;
use crate::store;
use crate::svc::error_analysis::{self, SourceContext};
use crate::transport::HttpTransport;

/// # 一次转发的结论
#[derive(Debug, Clone)]
pub struct SyncOutcome {
    /// 结论（多任务时取最严重的一个）
    pub verdict: Verdict,
    /// 分类码
    pub code: String,
    /// 命中的任务（多任务用逗号连接）
    pub task: Option<String>,
    /// 得出结论的段
    pub stage: &'static str,
    /// 补充说明
    pub detail: Option<String>,
    /// 每个任务的独立结论，失败排查时看这个
    pub results: Vec<TaskResult>,
}

/// # 单个任务的结果
#[derive(Debug, Clone)]
pub struct TaskResult {
    /// 任务标识
    pub task: String,
    /// 结论
    pub verdict: Verdict,
    /// 分类码
    pub code: String,
}

impl SyncOutcome {
    /// 返回给 sink 的 HTTP 状态码
    pub fn http_status(&self) -> u16 {
        self.verdict.http_status()
    }

    fn skip(code: &str, detail: impl Into<String>) -> Self {
        Self {
            verdict: Verdict::Skip,
            code: code.to_string(),
            task: None,
            stage: Stage::Match.as_str(),
            detail: Some(detail.into()),
            results: Vec::new(),
        }
    }

    fn fatal(code: &str, stage: Stage, detail: impl Into<String>) -> Self {
        Self {
            verdict: Verdict::Fatal,
            code: code.to_string(),
            task: None,
            stage: stage.as_str(),
            detail: Some(detail.into()),
            results: Vec::new(),
        }
    }
}

/// # 处理一条记录
///
/// `idem_key` 由 sink 给（`topic:partition:offset`）。自拉链路不传：它的重复由
/// 「水位不推进 + 下游 upsert」吸收，不需要再记一份台账。
pub async fn handle(topic: &str, record: &Value, idem_key: Option<&str>) -> SyncOutcome {
    handle_with_source(topic, record, idem_key, SourceContext::default()).await
}

/// 带来源坐标/抽取运行上下文的处理入口；同步结论与 [`handle`] 完全一致。
pub async fn handle_with_source(
    topic: &str,
    record: &Value,
    idem_key: Option<&str>,
    source: SourceContext,
) -> SyncOutcome {
    // 偏移会随 topic 重建被复用，键里必须带事件指纹，见 [`crate::svc::idem_key`]
    let idem_key = idem_key.map(|key| crate::svc::idem_key::compose(key, record));
    let idem_key = idem_key.as_deref();

    let snapshot = store::snapshot();
    let mut ordered: Vec<&TaskSpec> = snapshot.iter().filter(|t| t.topic == topic).collect();

    if ordered.is_empty() {
        return SyncOutcome::skip("no_task_for_topic", format!("topic {topic} 下没有任务"));
    }
    // 快照加载时已排序，这里再排一次是为了不依赖加载顺序
    ordered.sort_by_key(|t| (t.sort_order, t.id));

    let mut chosen: Vec<&TaskSpec> = Vec::new();
    for task in ordered {
        if syn_core::matches(task, record) {
            chosen.push(task);
            if task.exclusive {
                break;
            }
        }
    }
    if chosen.is_empty() {
        return SyncOutcome::skip("no_match", "没有任务的条件命中");
    }

    let mut executions: Vec<Execution> = Vec::with_capacity(chosen.len());
    for task in chosen {
        // 命中台账就直接复用上次的结论，不再打下游
        if let Some(key) = idem_key
            && let Some((cached, idem)) = cached_execution(task, key).await
        {
            // 静默复用是 2026-12-16 删除丢批后最难查的一环：至少留一条 debug
            tracing::debug!(task = %task.name, key, verdict = ?cached.verdict, "幂等命中，复用上次结论");
            if matches!(cached.verdict, Verdict::Success | Verdict::Skip) {
                // 失败后重投到既有成功台账也可完成恢复；状态已恢复时该调用为 no-op。
                error_analysis::record_recovery(task, key, &idem, record, &source).await;
            }
            executions.push(cached);
            continue;
        }

        let started = Instant::now();
        let execution = if task.target.is_db() {
            syn_core::execute_db(task, record, &DbSinks).await
        } else {
            // 服务名 → 实例地址走注册中心，配置里不出现 URL（见 crate::registry）
            let base_url = match crate::registry::resolve_base_url(&task.target.service).await {
                Ok(url) => url,
                // 部署配置问题，不是数据问题：必须显式失败，不能猜一个地址发出去
                Err(e) => {
                    let execution = Execution::stop(
                        task,
                        Verdict::Fatal,
                        "TARGET_UNRESOLVED",
                        Stage::Action,
                        e.clone(),
                    );
                    record_failure(topic, task, idem_key, record, &execution, latency_ms(started), &source).await;
                    return SyncOutcome::fatal("TARGET_UNRESOLVED", Stage::Action, e);
                }
            };
            syn_core::execute(task, record, &base_url, &HttpTransport).await
        };
        let elapsed = latency_ms(started);
        if let Some(key) = idem_key {
            remember(task, key, record, &execution, &source).await;
        }
        record_failure(topic, task, idem_key, record, &execution, elapsed, &source).await;
        executions.push(execution);
    }

    aggregate(executions)
}

/// 本任务耗时（毫秒），按 `i32` 落库；超过约 24 天也截到上限，不让一次异常把写入搞失败
fn latency_ms(started: Instant) -> i32 {
    started.elapsed().as_millis().min(i32::MAX as u128) as i32
}

/// # 记一条失败明细
///
/// 只记 fatal / retriable：success / skip 已由幂等台账负责，再写一份没有意义。
/// 写入失败只记 debug —— 排障表不能反过来把已经算出的结论打回重试。
async fn record_failure(
    topic: &str,
    task: &TaskSpec,
    idem_key: Option<&str>,
    record: &Value,
    execution: &Execution,
    latency_ms: i32,
    source: &SourceContext,
) {
    if !matches!(execution.verdict, Verdict::Fatal | Verdict::Retriable) {
        return;
    }
    let Ok(db) = robotech::db::get_db_conn() else {
        // 拿不到连接也要落 warn 日志：明细写不进去时，进程日志是唯一回溯入口
        warn_failure(topic, task, idem_key, record, execution, latency_ms);
        return;
    };
    let now = now_ms() as i64;
    let mut am = DeliveryActive::default();
    am.task_id = sea_orm::ActiveValue::Set(task.id);
    am.task_name = sea_orm::ActiveValue::Set(truncate(&task.name, 100));
    am.topic = sea_orm::ActiveValue::Set(truncate(topic, 255));
    am.record_key = sea_orm::ActiveValue::Set(idem_key.map(|k| truncate(k, 255)));
    am.verdict = sea_orm::ActiveValue::Set(i16::from(SyncVerdict::from(execution.verdict)));
    am.code = sea_orm::ActiveValue::Set(truncate(&execution.code, 64));
    am.stage = sea_orm::ActiveValue::Set(truncate(execution.stage.as_str(), 20));
    let snapshot_max = crate::config::get_app_config()
        .map(|c| c.syn.error_snapshot_max_chars())
        .unwrap_or(error_analysis::DEFAULT_SNAPSHOT_MAX_CHARS);
    // 完整异常/守卫详情独立保存，不套用请求/响应的短快照上限；
    // detail_truncated 只反映历史明确截断或未来写入路径的截断。
    let detail_snapshot = execution.detail.as_deref().map(|d| (d.to_string(), false));
    let request_snapshot = execution
        .request
        .as_ref()
        .and_then(|r| r.body.as_ref())
        .map(|b| error_analysis::truncate_chars(&b.to_string(), snapshot_max));
    let response_snapshot = execution
        .response
        .as_ref()
        .map(|r| error_analysis::truncate_chars(&r.body.to_string(), snapshot_max));
    let raw_snapshot = error_analysis::truncate_chars(&record.to_string(), snapshot_max);
    let family = error_analysis::classify_error(
        &execution.code,
        execution.stage.as_str(),
        execution.detail.as_deref(),
    );
    am.detail = sea_orm::ActiveValue::Set(detail_snapshot.as_ref().map(|(v, _)| v.clone()));
    am.detail_truncated = sea_orm::ActiveValue::Set(detail_snapshot.as_ref().is_some_and(|(_, t)| *t));
    // 变更操作从原始记录取；映射段之前就短路时，request 快照还没渲染出来
    am.op = sea_orm::ActiveValue::Set(op_label(record));
    am.request_body = sea_orm::ActiveValue::Set(request_snapshot.as_ref().map(|(v, _)| v.clone()));
    am.request_truncated = sea_orm::ActiveValue::Set(request_snapshot.as_ref().is_some_and(|(_, t)| *t));
    am.response_body = sea_orm::ActiveValue::Set(response_snapshot.as_ref().map(|(v, _)| v.clone()));
    am.response_truncated = sea_orm::ActiveValue::Set(response_snapshot.as_ref().is_some_and(|(_, t)| *t));
    am.raw_record = sea_orm::ActiveValue::Set(Some(raw_snapshot.0));
    am.raw_record_truncated = sea_orm::ActiveValue::Set(raw_snapshot.1);
    am.task_version = sea_orm::ActiveValue::Set((task.version > 0).then_some(task.version));
    am.source_type = sea_orm::ActiveValue::Set(source.source_type.clone());
    am.source_id = sea_orm::ActiveValue::Set(source.source_id);
    am.source_run_id = sea_orm::ActiveValue::Set(source.source_run_id);
    am.source_partition = sea_orm::ActiveValue::Set(source.source_partition);
    am.source_offset = sea_orm::ActiveValue::Set(source.source_offset);
    am.kafka_timestamp_ms = sea_orm::ActiveValue::Set(source.kafka_timestamp_ms);
    am.source_cursor = sea_orm::ActiveValue::Set(source.source_cursor.clone());
    am.request_method = sea_orm::ActiveValue::Set(
        execution.request.as_ref().map(|r| truncate(r.method.as_str(), 16)),
    );
    am.request_url = sea_orm::ActiveValue::Set(execution.request.as_ref().map(|r| r.url.clone()));
    am.error_family = sea_orm::ActiveValue::Set(family.to_string());
    am.event_kind = sea_orm::ActiveValue::Set("failure".to_string());
    am.evidence_complete = sea_orm::ActiveValue::Set(
        task.version > 0
            && !raw_snapshot.1
            && !request_snapshot.as_ref().is_some_and(|(_, t)| *t)
            && !response_snapshot.as_ref().is_some_and(|(_, t)| *t)
            && !detail_snapshot.as_ref().is_some_and(|(_, t)| *t),
    );
    // DB 直写失败时没有真实 HTTP 响应，留空；传输失败同样为空
    am.http_status = sea_orm::ActiveValue::Set(
        execution
            .response
            .as_ref()
            .and_then(|r| i16::try_from(r.status).ok()),
    );
    am.latency_ms = sea_orm::ActiveValue::Set(latency_ms);
    am.creater_id = sea_orm::ActiveValue::Set(0);
    am.updater_id = sea_orm::ActiveValue::Set(0);
    am.create_ms = sea_orm::ActiveValue::Set(now);
    am.update_ms = sea_orm::ActiveValue::Set(now);
    match SynDeliveryLogDao::insert(am, db.as_ref()).await {
        Ok(log) => {
            error_analysis::record_failure(
                task,
                topic,
                idem_key,
                record,
                execution,
                log.id,
                source,
            )
            .await;
        }
        Err(e) => {
            // 分析写入失败必须可观测，但不能改变同步结论或触发重试。
            tracing::warn!("投递明细写入失败（不影响同步结论）: {e}");
        }
    }

    warn_failure(topic, task, idem_key, record, execution, latency_ms);
}

/// 失败结论打一条 warn 日志：明细落库失败时，运维还能从进程日志按 topic / 记录键回溯
fn warn_failure(
    topic: &str,
    task: &TaskSpec,
    idem_key: Option<&str>,
    record: &Value,
    execution: &Execution,
    latency_ms: i32,
) {
    let req_body = execution
        .request
        .as_ref()
        .and_then(|r| r.body.as_ref())
        .map(|b| b.to_string());
    let resp_body = execution.response.as_ref().map(|r| r.body.to_string());
    tracing::warn!(
        topic = topic,
        task = %task.name,
        verdict = execution.verdict.as_str(),
        code = %execution.code,
        stage = execution.stage.as_str(),
        record_key = ?idem_key,
        op = ?op_label(record),
        http = execution.response.as_ref().map(|r| r.status),
        latency_ms,
        request = ?req_body,
        response = ?resp_body,
        detail = execution.detail.as_deref(),
        "投递结论：{}",
        execution.verdict.as_str(),
    );
}

/// 记录上的变更操作文本；缺 op / 取值不合法时返回 `None`
fn op_label(record: &Value) -> Option<String> {
    record
        .get("op")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// 按字符截断到列宽，超长时用省略号收尾（PostgreSQL 的 varchar 按字符计）
fn truncate(s: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

/// # 查幂等台账
///
/// 台账按 `task_id` 存，快照里的 `TaskSpec.id` 就是主键，直接查，不再反查。
async fn cached_execution(task: &TaskSpec, key: &str) -> Option<(Execution, IdemModel)> {
    let db = robotech::db::get_db_conn().ok()?;
    let row = SynIdemDao::get_by_condition::<_, IdemModel>(
        Condition::all()
            .add(IdemColumn::TaskId.eq(task.id))
            .add(IdemColumn::IdemKey.eq(key)),
        db.as_ref(),
    )
    .await
    .ok()??;
    let verdict = Verdict::from(SyncVerdict::from_i16(row.verdict).unwrap_or_default());
    let code = row.code.clone();
    let execution = Execution::stop(
        task,
        verdict,
        code,
        Stage::Verdict,
        format!("幂等命中 {key}，复用上次结论"),
    );
    Some((execution, row))
}

/// # 记终态
///
/// 只记 success / skip。唯一键冲突说明另一个副本已经记过，不是错误（两边结论相同）。
async fn remember(task: &TaskSpec, key: &str, record: &Value, execution: &Execution, source: &SourceContext) {
    if !matches!(execution.verdict, Verdict::Success | Verdict::Skip) {
        return;
    }
    let Ok(db) = robotech::db::get_db_conn() else {
        return;
    };
    let now = now_ms() as i64;
    let mut am = IdemActive::default();
    am.task_id = sea_orm::ActiveValue::Set(task.id);
    am.idem_key = sea_orm::ActiveValue::Set(key.to_string());
    am.verdict = sea_orm::ActiveValue::Set(i16::from(SyncVerdict::from(execution.verdict)));
    am.code = sea_orm::ActiveValue::Set(execution.code.clone());
    am.creater_id = sea_orm::ActiveValue::Set(0);
    am.updater_id = sea_orm::ActiveValue::Set(0);
    am.create_ms = sea_orm::ActiveValue::Set(now);
    am.update_ms = sea_orm::ActiveValue::Set(now);
    match SynIdemDao::insert(am, db.as_ref()).await {
        Ok(idem) => error_analysis::record_recovery(task, key, &idem, record, source).await,
        Err(e) => {
            tracing::debug!("幂等台账写入跳过（多半是并发重复）: {e}");
            // 并发插入冲突时 cached_execution 可能发生在台账可见之前；重查一次，
            // 让后续成功也能恢复未恢复实例。已恢复时 record_recovery 是 no-op。
            if let Some((_, idem)) = cached_execution(task, key).await {
                error_analysis::record_recovery(task, key, &idem, record, source).await;
            }
        }
    }
}

/// # 汇总多个任务
///
/// 取**最严重**的结论：只要有一个 fatal，整条记录就是 fatal。
/// 这是 fanout 唯一正确的语义 —— 报成功会让失败的那个下游永远补不上；
/// 重复执行由 sink 的幂等键兜住（带 `X-Idempotency-Key` 时下游自己去重）。
fn aggregate(executions: Vec<Execution>) -> SyncOutcome {
    let worst = executions
        .iter()
        .max_by_key(|e| severity(e.verdict))
        .expect("调用方保证至少一个");

    SyncOutcome {
        verdict: worst.verdict,
        code: worst.code.clone(),
        task: Some(
            executions
                .iter()
                .map(|e| e.task.as_str())
                .collect::<Vec<_>>()
                .join(","),
        ),
        stage: worst.stage.as_str(),
        detail: worst.detail.clone(),
        results: executions
            .into_iter()
            .map(|e| TaskResult {
                task: e.task,
                verdict: e.verdict,
                code: e.code,
            })
            .collect(),
    }
}

/// # 结论严重度（fanout 汇总取最大）
///
/// - `Fatal > Retriable`：确定失败要压过暂时失败；
/// - `Retriable > Success`：有任务没送出去就不能报成功；
/// - `Success > Skip`：`Skip` 只说明「这条记录与某个任务无关」，只要还有任务真正
///   投递成功，整条记录就是成功。反过来（`Skip` 压过 `Success`）会把「已下发到一个
///   下游」的响应说成跳过，`detail` 也会停在「没有任务的条件命中」，排查时看不出
///   数据其实已经到了下游。全部任务都跳过时才轮到 `Skip`。
fn severity(v: Verdict) -> u8 {
    match v {
        Verdict::Skip => 0,
        Verdict::Success => 1,
        Verdict::Retriable => 2,
        Verdict::Fatal => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::{severity, truncate};
    use syn_api::Verdict;

    #[test]
    fn truncate_never_splits_a_char() {
        assert_eq!(truncate("abc", 5), "abc");
        // 中文按字符截断，不能按字节切（会切出半个字符导致写入失败）
        assert_eq!(truncate("中文字符", 3).chars().count(), 3);
        assert_eq!(truncate("中文字符", 3), "中文…");
        // 极端列宽也不 panic
        assert_eq!(truncate("abc", 0), "");
    }

    #[test]
    fn severity_puts_success_above_skip() {
        // fanout 里「一个跳过、一个成功」必须汇总成成功，不能汇总成跳过
        assert!(severity(Verdict::Skip) < severity(Verdict::Success));
        assert!(severity(Verdict::Success) < severity(Verdict::Retriable));
        assert!(severity(Verdict::Retriable) < severity(Verdict::Fatal));
    }
}
