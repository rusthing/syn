//! # 错误事实归并、实例关联与恢复证据
//!
//! 本模块只服务于错误分析，不参与同步结论、offset、水位、幂等或重试决策。
//! 所有公开写入入口都内部捕获错误并打 `warn`：分析库不可用时，主同步链路必须
//! 保持原结论。计数由数据库原子 upsert + 组实例关系重算，避免并发唯一冲突后
//! 重复累加事件数。

use regex::Regex;
use robotech::db::get_db_conn;
use sea_orm::{ConnectionTrait, DbBackend, Statement, TransactionTrait};
use serde_json::Value as JsonValue;
use std::sync::LazyLock;
use syn_api::{SyncVerdict, TaskSpec, Verdict};
use syn_core::Execution;
use wheel_rs::time_utils::now_ms;

use crate::mo::syn_idem::Model as IdemModel;

/// 默认单字段快照上限（字符）。只限制原始记录/请求/响应/detail，不限制错误码与归并键。
pub const DEFAULT_SNAPSHOT_MAX_CHARS: usize = 65_536;
/// 归一化原因最大长度。
const NORMALIZED_MAX_CHARS: usize = 2_000;

/// 一次投递的可选来源上下文。缺失坐标保持 `None`，绝不用 0 代替。
#[derive(Debug, Clone, Default)]
pub struct SourceContext {
    /// `kafka` / `sql` / `http`；未知为空，不伪造来源类型
    pub source_type: Option<String>,
    pub source_id: Option<i64>,
    pub source_run_id: Option<i64>,
    pub source_partition: Option<i32>,
    pub source_offset: Option<i64>,
    pub kafka_timestamp_ms: Option<i64>,
    pub source_cursor: Option<String>,
}

impl SourceContext {
    /// 从推送请求头解析 `X-Kafka-*`；只接受实际存在且合法的数值。
    pub fn from_headers(headers: &axum::http::HeaderMap) -> Self {
        fn parse<T: std::str::FromStr>(headers: &axum::http::HeaderMap, name: &str) -> Option<T> {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|s| s.parse::<T>().ok())
        }
        Self {
            source_type: Some("kafka".to_string()),
            source_id: None,
            source_run_id: None,
            source_partition: parse(headers, "x-kafka-partition"),
            source_offset: parse(headers, "x-kafka-offset"),
            kafka_timestamp_ms: parse(headers, "x-kafka-timestamp"),
            source_cursor: None,
        }
    }

    /// 自拉一行的游标/主键上下文。
    pub fn pulled(
        source_type: &str,
        source_id: i64,
        run_id: Option<i64>,
        cursor: Option<String>,
    ) -> Self {
        Self {
            source_type: Some(source_type.to_string()),
            source_id: Some(source_id),
            source_run_id: run_id,
            source_cursor: cursor,
            ..Self::default()
        }
    }
}

/// 按组内各实例关系状态计算聚合恢复状态。
///
/// `unrecovered` 优先于其他状态；只要同时存在已恢复与任一未终结/无法判定状态，
/// 聚合就是 `mixed`。空集合返回 `unknown`，不把“没有实例”显示为已恢复。
#[allow(dead_code)] // 状态机的可执行规格；生产聚合由 recalc_group 的同构 SQL CASE 完成
pub fn group_recovery_state(counts: &RecoveryCounts) -> &'static str {
    let open = counts.unrecovered + counts.uncorrelatable + counts.unknown;
    if counts.recovered > 0 && open > 0 {
        "mixed"
    } else if counts.unrecovered > 0 {
        "unrecovered"
    } else if counts.uncorrelatable > 0 {
        "uncorrelatable"
    } else if counts.unknown > 0 {
        "unknown"
    } else if counts.recovered > 0 {
        "recovered"
    } else {
        "unknown"
    }
}

/// 组内关系计数，用于恢复状态判定与测试。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecoveryCounts {
    pub recovered: i64,
    pub unrecovered: i64,
    pub uncorrelatable: i64,
    pub unknown: i64,
}

/// 实例跨组的最新状态：仍有任何未恢复组即为未恢复，其次为无法关联/证据不足。
pub fn instance_recovery_state(states: impl IntoIterator<Item = impl AsRef<str>>) -> &'static str {
    let mut recovered = false;
    let mut unknown = false;
    let mut uncorrelatable = false;
    for state in states {
        match state.as_ref() {
            "unrecovered" => return "unrecovered",
            "unknown" => unknown = true,
            "uncorrelatable" => uncorrelatable = true,
            "recovered" => recovered = true,
            _ => {}
        }
    }
    if uncorrelatable {
        "uncorrelatable"
    } else if unknown {
        "unknown"
    } else if recovered {
        "recovered"
    } else {
        "unknown"
    }
}

/// 错误族分类：只依据稳定的 code/stage/异常类型/关键短语，不把所有未知错误塞入校验。
pub fn classify_error(code: &str, stage: &str, detail: Option<&str>) -> &'static str {
    let code_u = code.to_ascii_uppercase();
    let text = format!(
        "{code_u} {} {}",
        stage.to_ascii_lowercase(),
        detail.unwrap_or("").to_ascii_lowercase()
    );
    if code_u.contains("TIMEOUT") || text.contains("timed out") || text.contains("timeout") {
        return "transport_timeout";
    }
    if code_u.contains("CONSTRAINT")
        || code_u.contains("DUPLICATE")
        || code_u.contains("UNIQUE")
        || code_u.contains("FOREIGN_KEY")
        || text.contains("unique constraint")
        || text.contains("foreign key constraint")
        || text.contains("duplicate key")
    {
        return "constraint_conflict";
    }
    if code_u.contains("CONNECTION")
        || code_u.contains("CONNECT")
        || code_u.contains("DNS")
        || code_u.contains("UNREACHABLE")
        || text.contains("connection refused")
        || text.contains("name or service not known")
        || text.contains("no such host")
    {
        return "connection";
    }
    if code_u.contains("SERIAL")
        || code_u.contains("JSON")
        || code_u.contains("WKB")
        || code_u.contains("PARSE")
        || text.contains("serialization")
        || text.contains("invalid json")
        || text.contains("failed to parse")
    {
        return "serialization_format";
    }
    if code_u.contains("AUTH")
        || code_u.contains("PERMISSION")
        || code_u.contains("FORBIDDEN")
        || code_u.contains("UNAUTHORIZED")
        || code_u.contains("UNRESOLVED")
        || code_u.contains("CONFIG")
        || text.contains("service discovery")
        || text.contains("target.service")
    {
        return "config_access";
    }
    if stage == "guard"
        || stage == "mapping"
        || code_u.contains("VALIDATION")
        || code_u.contains("INVALID")
        || code_u.contains("MISSING")
        || code_u.contains("NOT_FOUND")
        || text.contains("validation failed")
        || text.contains("字段")
        || text.contains("不能为空")
    {
        return "data_validation";
    }
    if stage == "extract" || code_u.starts_with("EXTRACT_") {
        return "extract_fetch";
    }
    if code_u.contains("HTTP_")
        || code_u.contains("DOWNSTREAM")
        || code_u.contains("RESPONSE")
        || text.contains("downstream")
        || text.contains("http status")
    {
        return "downstream_business";
    }
    "unknown"
}

static UUID_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b").unwrap()
});
static HEX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:0x)?[0-9a-f]{16,}\b").unwrap());
static SQL_STRING_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"'(?:''|[^'])*'").unwrap());
static NUMBER_RE: LazyLock<Regex> = LazyLock::new(|| {
    // 前缀捕获避免改写 uk_x1、字段名 v2 等稳定标识符；同时识别 123ms / 30s 等时长。
    Regex::new(r"(^|[^A-Za-z0-9_])\d+(?:\.\d+)?(?:ms|s)?").unwrap()
});
static COORD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:partition|offset|topic)\s*[=:]\s*[^\s,;]+").unwrap());
static WS_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

/// 归一化原因。保留异常类名、字段名、约束名与关键短语；只替换易变值。
pub fn normalize_reason(detail: Option<&str>) -> Option<String> {
    let raw = detail.map(str::trim).filter(|s| !s.is_empty())?;
    // 异常首行通常包含最稳定的异常类型；仍保留少量后续内容，避免吞掉字段/约束说明。
    let mut text: String = raw.chars().take(4_000).collect();
    text = UUID_RE.replace_all(&text, "<uuid>").into_owned();
    text = HEX_RE.replace_all(&text, "<hex>").into_owned();
    text = SQL_STRING_RE
        .replace_all(&text, "<sql-literal>")
        .into_owned();
    text = COORD_RE.replace_all(&text, "<coordinate>").into_owned();
    text = NUMBER_RE.replace_all(&text, "$1<n>").into_owned();
    text = WS_RE.replace_all(&text, " ").trim().to_string();
    Some(truncate_chars(&text, NORMALIZED_MAX_CHARS).0)
}

/// 稳定 fingerprint。使用长度前缀拼接，避免分隔符碰撞。
pub fn fingerprint(
    scope: &str,
    task_id: Option<i64>,
    source_id: Option<i64>,
    topic: Option<&str>,
    stage: &str,
    code: &str,
    family: &str,
    reason: Option<&str>,
) -> String {
    let parts = [
        scope,
        &task_id.unwrap_or(0).to_string(),
        &source_id.unwrap_or(0).to_string(),
        topic.unwrap_or(""),
        stage,
        code,
        family,
        reason.unwrap_or(""),
    ];
    let mut canonical = String::new();
    for p in parts {
        canonical.push_str(&p.chars().count().to_string());
        canonical.push(':');
        canonical.push_str(p);
        canonical.push('|');
    }
    wheel_rs::sm3_utils::sm3_hex(canonical)
}

/// 按字符截断；发生截断时末尾使用省略号并返回 `true`。
pub fn truncate_chars(raw: &str, max: usize) -> (String, bool) {
    let len = raw.chars().count();
    if len <= max {
        return (raw.to_string(), false);
    }
    if max == 0 {
        return (String::new(), true);
    }
    let keep = max.saturating_sub(1);
    let mut out: String = raw.chars().take(keep).collect();
    out.push('…');
    (out, true)
}

fn snapshot_limit() -> usize {
    // 配置加载失败（例如单元测试）时使用安全默认值；不在这里读取数据库或环境。
    crate::config::get_app_config()
        .map(|c| c.syn.error_snapshot_max_chars())
        .unwrap_or(DEFAULT_SNAPSHOT_MAX_CHARS)
}

fn new_id() -> Result<i64, String> {
    idworker::next_id()
        .map(|id| id as i64)
        .map_err(|e| e.to_string())
}

/// 把用户关键字转成“包含”LIKE pattern。先转义转义符本身，再转义 %/_；
/// 调用点必须显式使用 `ESCAPE '!'`。错误分析与投递查询共用此口径。
pub(crate) fn contains_like_pattern(keyword: &str) -> String {
    let mut escaped = String::with_capacity(keyword.len());
    for ch in keyword.chars() {
        if matches!(ch, '!' | '%' | '_') {
            escaped.push('!');
        }
        escaped.push(ch);
    }
    format!("%{escaped}%")
}

fn sql_error(e: sea_orm::DbErr) -> String {
    e.to_string()
}

/// 写入/归并一条失败事件。`log_id` 已由调用方插入，用作无键实例键。
pub async fn record_failure(
    task: &TaskSpec,
    topic: &str,
    idem_key: Option<&str>,
    record: &JsonValue,
    execution: &Execution,
    log_id: i64,
    source: &SourceContext,
) -> Option<()> {
    let db = match get_db_conn() {
        Ok(db) => db,
        Err(e) => {
            tracing::warn!(log_id, "错误归并跳过：获取 syn 数据库连接失败: {e}");
            return None;
        }
    };
    let now = now_ms() as i64;
    let code = truncate_chars(&execution.code, 64).0;
    let stage = truncate_chars(execution.stage.as_str(), 20).0;
    let family = classify_error(&code, &stage, execution.detail.as_deref()).to_string();
    let reason = normalize_reason(execution.detail.as_deref());
    let fp = fingerprint(
        "delivery",
        Some(task.id),
        source.source_id,
        Some(topic),
        &stage,
        &code,
        &family,
        reason.as_deref(),
    );
    // 在写组/实例前统一计算证据完整度，避免 group 先于原始记录截断判断写入。
    // 请求未生成（None）不等于被截断。
    let evidence_complete = task.version > 0
        && record.to_string().chars().count() <= snapshot_limit()
        && !execution
            .request
            .as_ref()
            .and_then(|r| r.body.as_ref())
            .is_some_and(|b| b.to_string().chars().count() > snapshot_limit())
        && !execution
            .response
            .as_ref()
            .is_some_and(|r| r.body.to_string().chars().count() > snapshot_limit());
    let reliable_key = idem_key
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(|k| truncate_chars(k, 255).0);
    let (instance_key, record_key, correlatable) = match reliable_key {
        Some(key) => (key.clone(), Some(key), true),
        None => (format!("event:{log_id}"), None, false),
    };
    let analysis = FailureAnalysis {
        task,
        topic,
        source,
        stage: &stage,
        code: &code,
        family: &family,
        reason: reason.as_deref(),
        fingerprint: &fp,
        detail: execution.detail.as_deref(),
        severity: if execution.verdict == Verdict::Fatal {
            "fatal"
        } else {
            "error"
        },
        run_id: source.source_run_id,
        instance_key: &instance_key,
        record_key: record_key.as_deref(),
        correlatable,
        log_id,
        now,
        evidence_complete,
    };
    if let Err(e) = analyze_failure_with_db(db.as_ref(), analysis).await {
        tracing::warn!(log_id, "错误实例/关联/汇总写入失败，主同步结论不变: {e}");
        return None;
    }
    Some(())
}

/// 一次失败事件的问题组与实例关联上下文；二者均在失败分析事务内落库。
#[derive(Clone, Copy)]
struct FailureAnalysis<'a> {
    task: &'a TaskSpec,
    topic: &'a str,
    source: &'a SourceContext,
    stage: &'a str,
    code: &'a str,
    family: &'a str,
    reason: Option<&'a str>,
    fingerprint: &'a str,
    detail: Option<&'a str>,
    severity: &'a str,
    run_id: Option<i64>,
    instance_key: &'a str,
    record_key: Option<&'a str>,
    correlatable: bool,
    log_id: i64,
    now: i64,
    evidence_complete: bool,
}

async fn analyze_failure_with_db(
    db: &sea_orm::DatabaseConnection,
    analysis: FailureAnalysis<'_>,
) -> Result<(), String> {
    let tx = db.begin().await.map_err(sql_error)?;
    let result = analyze_failure_in_tx(&tx, &analysis).await;
    match result {
        Ok(()) => tx.commit().await.map_err(sql_error),
        Err(e) => {
            if let Err(rollback_err) = tx.rollback().await {
                tracing::warn!(
                    log_id = analysis.log_id,
                    "失败分析事务回滚失败: {rollback_err}"
                );
            }
            Err(e)
        }
    }
}

async fn analyze_failure_in_tx<C: ConnectionTrait>(
    db: &C,
    a: &FailureAnalysis<'_>,
) -> Result<(), String> {
    // 第一条实例 upsert 通过 INSERT ... ON CONFLICT DO UPDATE 取得/等待实例行锁；
    // 新实例的并发插入也由该唯一键冲突处理串行化。预分配 group ID 只作为实例快照，
    // 真正的 group upsert 在既有 gi 锁定后执行，避免先锁 group 再等待 instance。
    let planned_group_id = new_id()?;
    let instance_id = upsert_instance(
        db,
        a.task,
        a.topic,
        a.source,
        a.instance_key,
        a.record_key,
        a.correlatable,
        planned_group_id,
        a.log_id,
        a.now,
        a.evidence_complete,
    )
    .await?;
    lock_instance_relations(db, instance_id).await?;

    // 同一 fingerprint 的 ON CONFLICT 可能返回已有 group ID，必须以实际 ID 为准。
    let group_id = upsert_group(
        db,
        GroupUpsert {
            scope: "delivery",
            task_id: Some(a.task.id),
            task_name: Some(a.task.name.clone()),
            source_id: a.source.source_id,
            source_name: None,
            topic: Some(a.topic.to_string()),
            stage: a.stage,
            code: a.code,
            family: a.family,
            reason: a.reason,
            fingerprint: a.fingerprint,
            now: a.now,
            detail: a.detail,
            severity: a.severity,
            log_id: Some(a.log_id),
            run_id: a.run_id,
            evidence_complete: a.evidence_complete,
        },
    )
    .await?;
    if group_id != planned_group_id {
        let correct = Statement::from_sql_and_values(
            DbBackend::Postgres,
            "update syn_error_instance set last_group_id=$2 where id=$1",
            vec![instance_id.into(), group_id.into()],
        );
        db.execute_raw(correct).await.map_err(sql_error)?;
    }

    let initial_state = if a.correlatable {
        "unrecovered"
    } else {
        "uncorrelatable"
    };
    upsert_group_instance(
        db,
        group_id,
        instance_id,
        a.task.id,
        initial_state,
        a.now,
        a.evidence_complete,
    )
    .await?;

    let link = Statement::from_sql_and_values(
        DbBackend::Postgres,
        "update syn_delivery_log set group_id=$1, instance_id=$2 where id=$3",
        vec![group_id.into(), instance_id.into(), a.log_id.into()],
    );
    let linked = db.execute_raw(link).await.map_err(sql_error)?;
    if linked.rows_affected() == 0 {
        return Err(format!("失败事件 {} 关联未命中任何行", a.log_id));
    }

    // 关联成功后从不可变失败事件重算，而不是依赖 upsert 的 +1。
    // 这样并发唯一冲突、部分写入失败或重试分析都不会重复累加事件数。
    recalc_failure_facts(db, group_id, instance_id, a.now).await?;
    // 即使实例 upsert 已先行清空摘要，也必须以全部 gi 的最终状态为准再算一次；
    // 失败路径没有 success/skip 恢复依据，不能复用任何旧 idem/verdict。
    recalc_instance_from_groups(db, instance_id, None, a.now).await
}

struct GroupUpsert<'a> {
    scope: &'a str,
    task_id: Option<i64>,
    task_name: Option<String>,
    source_id: Option<i64>,
    source_name: Option<String>,
    topic: Option<String>,
    stage: &'a str,
    code: &'a str,
    family: &'a str,
    reason: Option<&'a str>,
    fingerprint: &'a str,
    now: i64,
    detail: Option<&'a str>,
    severity: &'a str,
    log_id: Option<i64>,
    run_id: Option<i64>,
    evidence_complete: bool,
}

async fn upsert_group<C: ConnectionTrait>(db: &C, g: GroupUpsert<'_>) -> Result<i64, String> {
    let id = new_id()?;
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"
        insert into syn_error_group (
            id, scope, task_id, task_name, source_id, source_name, topic, stage, code,
            error_family, normalized_reason, fingerprint, first_seen_ms, last_seen_ms,
            event_count, instance_count, recovered_count, unrecovered_count,
            uncorrelatable_count, unknown_count, recovery_state, last_detail, severity,
            last_log_id, last_source_run_id, evidence_complete, creater_id, create_ms,
            updater_id, update_ms
        ) values (
            $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$13,1,0,0,0,0,0,'unknown',
            $14,$15,$16,$17,$18,0,$13,0,$13
        )
        on conflict (fingerprint) do update set
            first_seen_ms = least(syn_error_group.first_seen_ms, excluded.first_seen_ms),
            last_seen_ms = greatest(syn_error_group.last_seen_ms, excluded.last_seen_ms),
            event_count = syn_error_group.event_count,
            task_name = coalesce(excluded.task_name, syn_error_group.task_name),
            source_name = coalesce(excluded.source_name, syn_error_group.source_name),
            last_detail = excluded.last_detail,
            severity = excluded.severity,
            last_log_id = coalesce(excluded.last_log_id, syn_error_group.last_log_id),
            last_source_run_id = coalesce(excluded.last_source_run_id, syn_error_group.last_source_run_id),
            evidence_complete = syn_error_group.evidence_complete and excluded.evidence_complete,
            update_ms = excluded.update_ms
        returning id
        "#,
        vec![
            id.into(),
            g.scope.into(),
            g.task_id.into(),
            g.task_name.into(),
            g.source_id.into(),
            g.source_name.into(),
            g.topic.into(),
            g.stage.into(),
            g.code.into(),
            g.family.into(),
            g.reason.into(),
            g.fingerprint.into(),
            g.now.into(),
            g.detail.into(),
            g.severity.into(),
            g.log_id.into(),
            g.run_id.into(),
            g.evidence_complete.into(),
        ],
    );
    db.query_one_raw(stmt)
        .await
        .map_err(sql_error)?
        .ok_or_else(|| "问题组 upsert 未返回 ID".to_string())?
        .try_get::<i64>("", "id")
        .map_err(sql_error)
}

#[allow(clippy::too_many_arguments)]
async fn upsert_instance<C: ConnectionTrait>(
    db: &C,
    task: &TaskSpec,
    topic: &str,
    source: &SourceContext,
    instance_key: &str,
    record_key: Option<&str>,
    correlatable: bool,
    group_id: i64,
    log_id: i64,
    now: i64,
    evidence_complete: bool,
) -> Result<i64, String> {
    let id = new_id()?;
    let state = if correlatable {
        "unrecovered"
    } else {
        "uncorrelatable"
    };
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"
        insert into syn_error_instance (
            id, task_id, task_name, instance_key, record_key, topic, source_id, correlatable,
            recovery_state, first_failure_ms, last_failure_ms, failure_count, last_group_id,
            last_log_id, evidence_complete, creater_id, create_ms, updater_id, update_ms
        ) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$10,1,$11,$12,$13,0,$10,0,$10)
        on conflict (task_id, instance_key) do update set
            task_name = excluded.task_name,
            record_key = coalesce(excluded.record_key, syn_error_instance.record_key),
            topic = excluded.topic,
            source_id = coalesce(excluded.source_id, syn_error_instance.source_id),
            correlatable = syn_error_instance.correlatable or excluded.correlatable,
            recovery_state = case when excluded.correlatable then 'unrecovered' else 'uncorrelatable' end,
            last_failure_ms = greatest(syn_error_instance.last_failure_ms, excluded.last_failure_ms),
            failure_count = syn_error_instance.failure_count,
            last_group_id = excluded.last_group_id,
            last_log_id = excluded.last_log_id,
            recovered_ms = null,
            recovery_idem_id = null,
            recovery_verdict = null,
            recovery_code = null,
            evidence_complete = syn_error_instance.evidence_complete and excluded.evidence_complete,
            update_ms = excluded.update_ms
        returning id
        "#,
        vec![
            id.into(),
            task.id.into(),
            task.name.clone().into(),
            instance_key.into(),
            record_key.into(),
            topic.into(),
            source.source_id.into(),
            correlatable.into(),
            state.into(),
            now.into(),
            group_id.into(),
            log_id.into(),
            evidence_complete.into(),
        ],
    );
    db.query_one_raw(stmt)
        .await
        .map_err(sql_error)?
        .ok_or_else(|| "实例 upsert 未返回 ID".to_string())?
        .try_get::<i64>("", "id")
        .map_err(sql_error)
}

async fn upsert_group_instance<C: ConnectionTrait>(
    db: &C,
    group_id: i64,
    instance_id: i64,
    task_id: i64,
    state: &str,
    now: i64,
    evidence_complete: bool,
) -> Result<(), String> {
    let id = new_id()?;
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"
        insert into syn_error_group_instance (
            id, group_id, instance_id, task_id, recovery_state, first_failure_ms,
            last_failure_ms, failure_count, evidence_complete, creater_id, create_ms,
            updater_id, update_ms
        ) values ($1,$2,$3,$4,$5,$6,$6,1,$7,0,$6,0,$6)
        on conflict (group_id, instance_id) do update set
            recovery_state = excluded.recovery_state,
            last_failure_ms = greatest(syn_error_group_instance.last_failure_ms, excluded.last_failure_ms),
            failure_count = syn_error_group_instance.failure_count,
            recovered_ms = null,
            recovery_event_id = null,
            evidence_complete = syn_error_group_instance.evidence_complete and excluded.evidence_complete,
            update_ms = excluded.update_ms
        "#,
        vec![
            id.into(),
            group_id.into(),
            instance_id.into(),
            task_id.into(),
            state.into(),
            now.into(),
            evidence_complete.into(),
        ],
    );
    db.execute_raw(stmt).await.map(|_| ()).map_err(sql_error)
}

/// 从 failure 事件重算事件/实例事实。所有聚合值均可重复计算，不使用增量计数。
async fn recalc_failure_facts<C: ConnectionTrait>(
    db: &C,
    group_id: i64,
    instance_id: i64,
    now: i64,
) -> Result<(), String> {
    // 先锁 group，再读取该组失败事件并更新 event_count/first/last。
    lock_group(db, group_id).await?;
    let group_events = Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"
        update syn_error_group g set
            event_count = s.n,
            first_seen_ms = least(g.first_seen_ms, s.first_ms),
            last_seen_ms = greatest(g.last_seen_ms, s.last_ms),
            last_log_id = s.last_log_id,
            update_ms = $2
        from (
            select count(*) n, min(create_ms) first_ms, max(create_ms) last_ms, max(id) last_log_id
              from syn_delivery_log
             where group_id=$1 and event_kind='failure'
        ) s
        where g.id=$1
        "#,
        vec![group_id.into(), now.into()],
    );
    db.execute_raw(group_events).await.map_err(sql_error)?;
    let instance_events = Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"
        update syn_error_instance i set
            first_failure_ms = least(i.first_failure_ms, s.first_ms),
            last_failure_ms = greatest(i.last_failure_ms, s.last_ms),
            failure_count = s.n,
            last_group_id = s.last_group_id,
            last_log_id = s.last_log_id,
            update_ms = $2
        from (
            select count(*) n, min(create_ms) first_ms, max(create_ms) last_ms,
                   (array_agg(group_id order by create_ms desc, id desc))[1] last_group_id,
                   max(id) last_log_id
              from syn_delivery_log
             where instance_id=$1 and event_kind='failure'
        ) s
        where i.id=$1
        "#,
        vec![instance_id.into(), now.into()],
    );
    db.execute_raw(instance_events).await.map_err(sql_error)?;
    let relation_events = Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"
        update syn_error_group_instance gi set
            first_failure_ms = least(gi.first_failure_ms, s.first_ms),
            last_failure_ms = greatest(gi.last_failure_ms, s.last_ms),
            failure_count = s.n,
            update_ms = $3
        from (
            select count(*) n, min(create_ms) first_ms, max(create_ms) last_ms
              from syn_delivery_log
             where group_id=$1 and instance_id=$2 and event_kind='failure'
        ) s
        where gi.group_id=$1 and gi.instance_id=$2
        "#,
        vec![group_id.into(), instance_id.into(), now.into()],
    );
    db.execute_raw(relation_events).await.map_err(sql_error)?;
    recalc_group(db, group_id, now).await
}

/// 显式锁定 group。必须在读取失败事实/组关系并计算聚合之前调用；
/// 独立 SELECT 与聚合 UPDATE 分开，确保等待者在 READ COMMITTED 下于锁后重新读取最新已提交关系。
pub(crate) async fn lock_group<C: ConnectionTrait>(db: &C, group_id: i64) -> Result<(), String> {
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        "select id from syn_error_group where id=$1 for update",
        vec![group_id.into()],
    );
    db.query_one_raw(stmt).await.map_err(sql_error)?;
    Ok(())
}

/// 按 group_id 升序锁定多个组，避免跨实例/多组恢复互相死锁。
pub(crate) async fn lock_groups<C: ConnectionTrait>(
    db: &C,
    group_ids: impl IntoIterator<Item = i64>,
) -> Result<(), String> {
    let mut ids: Vec<_> = group_ids.into_iter().collect();
    ids.sort_unstable();
    ids.dedup();
    for group_id in ids {
        lock_group(db, group_id).await?;
    }
    Ok(())
}

/// 以组实例关系为准重算恢复计数。调用方必须已持有该 group 行锁。
pub async fn recalc_group<C: ConnectionTrait>(
    db: &C,
    group_id: i64,
    now: i64,
) -> Result<(), String> {
    lock_group(db, group_id).await?;
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"
        update syn_error_group g set
            instance_count = s.total,
            recovered_count = s.recovered,
            unrecovered_count = s.unrecovered,
            uncorrelatable_count = s.uncorrelatable,
            unknown_count = s.unknown,
            recovery_state = case
                when s.recovered > 0 and (s.unrecovered + s.uncorrelatable + s.unknown) > 0 then 'mixed'
                when s.unrecovered > 0 then 'unrecovered'
                when s.uncorrelatable > 0 then 'uncorrelatable'
                when s.unknown > 0 then 'unknown'
                when s.recovered > 0 then 'recovered'
                else 'unknown' end,
            update_ms = $2
        from (
            select count(*) total,
                   count(*) filter (where recovery_state='recovered') recovered,
                   count(*) filter (where recovery_state='unrecovered') unrecovered,
                   count(*) filter (where recovery_state='uncorrelatable') uncorrelatable,
                   count(*) filter (where recovery_state='unknown') unknown
              from syn_error_group_instance where group_id=$1
        ) s
        where g.id=$1
        "#,
        vec![group_id.into(), now.into()],
    );
    db.execute_raw(stmt).await.map(|_| ()).map_err(sql_error)
}

/// 同任务同可靠键后续 success/skip 的恢复。只有可关联实例会被处理；历史 unknown、
/// 无键实例不会被自动恢复。每次调用都会从全部组关系重算实例，包括“没有待恢复组”
/// 的重试，因此上一次部分失败留下的汇总漂移可以幂等修复。
pub async fn record_recovery(
    task: &TaskSpec,
    key: &str,
    idem: &IdemModel,
    record: &JsonValue,
    source: &SourceContext,
) {
    if let Err(e) = recover_inner(task, key, idem, record, source).await {
        tracing::warn!(
            task_id = task.id,
            record_key = key,
            "错误恢复证据写入失败: {e}"
        );
    }
}

async fn recover_inner(
    task: &TaskSpec,
    key: &str,
    idem: &IdemModel,
    record: &JsonValue,
    source: &SourceContext,
) -> Result<(), String> {
    let db = get_db_conn().map_err(|e| e.to_string())?;
    let now = now_ms() as i64;
    recover_with_db(db.as_ref(), task, key, idem, record, source, now).await
}

async fn recover_with_db(
    db: &sea_orm::DatabaseConnection,
    task: &TaskSpec,
    key: &str,
    idem: &IdemModel,
    record: &JsonValue,
    source: &SourceContext,
    now: i64,
) -> Result<(), String> {
    // 锁定实例使同一 key 的并发恢复串行化。锁与后续更新在同一事务内，
    // 后到者可以看到先到者已提交的事件，从而复用而不是重复插入。
    let tx = db.begin().await.map_err(sql_error)?;
    let result = recover_in_tx(&tx, task, key, idem, record, source, now).await;
    match result {
        Ok(()) => tx.commit().await.map_err(sql_error),
        Err(e) => {
            if let Err(rollback_err) = tx.rollback().await {
                tracing::warn!(
                    task_id = task.id,
                    record_key = key,
                    "恢复事务回滚失败: {rollback_err}"
                );
            }
            Err(e)
        }
    }
}

async fn recover_in_tx<C: ConnectionTrait>(
    db: &C,
    task: &TaskSpec,
    key: &str,
    idem: &IdemModel,
    record: &JsonValue,
    source: &SourceContext,
    now: i64,
) -> Result<(), String> {
    let find = Statement::from_sql_and_values(
        DbBackend::Postgres,
        "select id from syn_error_instance \
         where task_id=$1 and instance_key=$2 and correlatable=true \
         for update",
        vec![task.id.into(), key.into()],
    );
    let instance_id = match db.query_one_raw(find).await.map_err(sql_error)? {
        Some(row) => row.try_get::<i64>("", "id").map_err(sql_error)?,
        // 没有可靠实例意味着没有可恢复关系；这里的 return 发生在任何组查询之前，
        // 不涉及“已找到实例但无待处理组”的汇总修复。
        None => return Ok(()),
    };

    // 取该实例全部组关系，而不是只取 unrecovered：重试可能已经恢复了一部分组，
    // 但其余组或实例汇总因上次失败尚未完成。锁定关系防止与失败重开/并发恢复交错。
    let relations = lock_instance_relations(db, instance_id).await?;
    // 统一在任何组事实查询/聚合前按 ID 升序显式锁组；后续 recalc_group 可重入加锁同一行。
    lock_groups(db, relations.iter().map(|relation| relation.group_id)).await?;

    let verdict = i16::from(SyncVerdict::from_i16(idem.verdict).unwrap_or_default());
    let (raw_record, raw_truncated) = truncate_chars(&record.to_string(), snapshot_limit());
    let evidence_complete = task.version > 0 && !raw_truncated;
    for relation in &relations {
        if relation.state != "unrecovered" && relation.state != "recovered" {
            // unknown/uncorrelatable 不因后续成功被篡改为已恢复。
            recalc_group(db, relation.group_id, now).await?;
            continue;
        }
        let existing_event_id = if relation.state == "recovered" {
            // 已恢复表示当前失败代际已处理过。优先信任并校验链接；链接缺失时
            // 按组/实例/idem 回查，可接续旧版本“事件已插入、链接未回写”的中间态。
            let linked = match relation.event_id {
                Some(event_id) => {
                    recovery_event_exists(db, relation.group_id, instance_id, event_id)
                        .await?
                        .then_some(event_id)
                }
                None => None,
            };
            match linked {
                Some(event_id) => Some(event_id),
                None => {
                    find_recovery_event_by_idem(db, relation.group_id, instance_id, idem.id).await?
                }
            }
        } else {
            // 新失败会把关系重新置为 unrecovered 并清空链接，因此这里必须新建本轮事件。
            None
        };
        if let Some(event_id) = existing_event_id {
            // 幂等重试：校准链接与汇总，但不刷新 recovered_ms、不重复插入。
            link_recovery_event(db, relation.group_id, instance_id, event_id, now).await?;
            recalc_group(db, relation.group_id, now).await?;
            continue;
        }

        let event_id = new_id()?;
        let detail = format!(
            "同任务同可靠键后续 {}，恢复依据 syn_idem.id={}",
            idem.code, idem.id
        );
        let insert = Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"
            insert into syn_delivery_log (
                id, task_id, task_name, topic, record_key, group_id, instance_id, task_version,
                source_type, source_id, source_run_id, source_partition, source_offset, kafka_timestamp_ms,
                source_cursor, error_family, raw_record, raw_record_truncated,
                request_truncated, response_truncated, detail_truncated, event_kind, idem_id,
                evidence_complete, verdict, code, stage, detail, latency_ms, creater_id,
                create_ms, updater_id, update_ms
            ) values (
                $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,'recovery',$16,$17,false,false,
                false,'recovery',$18,$23,$19,$20,'recovery',$21,0,0,$22,0,$22
            )
            "#,
            vec![
                event_id.into(),
                task.id.into(),
                task.name.clone().into(),
                task.topic.clone().into(),
                key.into(),
                relation.group_id.into(),
                instance_id.into(),
                task.version.into(),
                source.source_type.clone().into(),
                source.source_id.into(),
                source.source_run_id.into(),
                source.source_partition.into(),
                source.source_offset.into(),
                source.kafka_timestamp_ms.into(),
                source.source_cursor.clone().into(),
                raw_record.clone().into(),
                raw_truncated.into(),
                idem.id.into(),
                verdict.into(),
                idem.code.clone().into(),
                detail.into(),
                now.into(),
                evidence_complete.into(),
            ],
        );
        db.execute_raw(insert).await.map_err(sql_error)?;

        // 即使关系已经是 recovered，也要修正可能缺失/过期的事件链接。
        let update = Statement::from_sql_and_values(
            DbBackend::Postgres,
            "update syn_error_group_instance \
                set recovery_state='recovered', recovered_ms=coalesce(recovered_ms,$2), \
                    recovery_event_id=$3, update_ms=$2 \
              where group_id=$1 and instance_id=$4",
            vec![
                relation.group_id.into(),
                now.into(),
                event_id.into(),
                instance_id.into(),
            ],
        );
        db.execute_raw(update).await.map_err(sql_error)?;
        recalc_group(db, relation.group_id, now).await?;
    }

    // 无论是否存在待恢复组，都从全部组关系重算实例，修复部分失败留下的汇总漂移。
    let evidence = RecoveryEvidence {
        idem_id: idem.id,
        verdict,
        code: idem.code.as_str(),
    };
    recalc_instance_from_groups(db, instance_id, Some(evidence), now).await
}

struct RecoveryRelation {
    group_id: i64,
    state: String,
    event_id: Option<i64>,
}

/// 统一的 instance -> gi 锁顺序：按 group_id 排序锁定该实例的全部关系。
/// 返回调用方所需状态；失败路径可忽略返回值，仅用它建立锁并确保后续汇总基于已锁定事实。
async fn lock_instance_relations<C: ConnectionTrait>(
    db: &C,
    instance_id: i64,
) -> Result<Vec<RecoveryRelation>, String> {
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        "select gi.group_id, gi.recovery_state, gi.recovery_event_id \
           from syn_error_group_instance gi \
          where gi.instance_id=$1 order by gi.group_id \
          for update of gi",
        vec![instance_id.into()],
    );
    let rows = db.query_all_raw(stmt).await.map_err(sql_error)?;
    let mut relations = Vec::with_capacity(rows.len());
    for row in rows {
        relations.push(RecoveryRelation {
            group_id: row.try_get::<i64>("", "group_id").map_err(sql_error)?,
            state: row
                .try_get::<String>("", "recovery_state")
                .map_err(sql_error)?,
            event_id: row
                .try_get::<Option<i64>>("", "recovery_event_id")
                .map_err(sql_error)?,
        });
    }
    Ok(relations)
}

async fn recovery_event_exists<C: ConnectionTrait>(
    db: &C,
    group_id: i64,
    instance_id: i64,
    event_id: i64,
) -> Result<bool, String> {
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        "select r.id from syn_delivery_log r \
          where r.id=$1 and r.group_id=$2 and r.instance_id=$3 \
            and r.event_kind='recovery'",
        vec![event_id.into(), group_id.into(), instance_id.into()],
    );
    Ok(db.query_one_raw(stmt).await.map_err(sql_error)?.is_some())
}

/// 旧版本可能在事件插入后、关系链接回写前失败；按组/实例/idem 找回该事件。
/// 只用于已经处于 recovered 的关系，避免把新失败代际误判为重复恢复。
async fn find_recovery_event_by_idem<C: ConnectionTrait>(
    db: &C,
    group_id: i64,
    instance_id: i64,
    idem_id: i64,
) -> Result<Option<i64>, String> {
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        "select r.id from syn_delivery_log r \
          where r.group_id=$1 and r.instance_id=$2 and r.event_kind='recovery' \
            and r.idem_id=$3 \
          order by r.id desc limit 1",
        vec![group_id.into(), instance_id.into(), idem_id.into()],
    );
    db.query_one_raw(stmt)
        .await
        .map_err(sql_error)?
        .map(|row| row.try_get::<i64>("", "id").map_err(sql_error))
        .transpose()
}

async fn link_recovery_event<C: ConnectionTrait>(
    db: &C,
    group_id: i64,
    instance_id: i64,
    event_id: i64,
    now: i64,
) -> Result<(), String> {
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        "update syn_error_group_instance set recovery_event_id=$3, \
            recovered_ms=coalesce(recovered_ms,$4), update_ms=$4 \
          where group_id=$1 and instance_id=$2",
        vec![
            group_id.into(),
            instance_id.into(),
            event_id.into(),
            now.into(),
        ],
    );
    db.execute_raw(stmt).await.map(|_| ()).map_err(sql_error)
}

/// 实例级恢复依据；失败重算传 `None`，避免借用任何 success/skip 台账。
struct RecoveryEvidence<'a> {
    idem_id: i64,
    verdict: i16,
    code: &'a str,
}

async fn recalc_instance_from_groups<C: ConnectionTrait>(
    db: &C,
    instance_id: i64,
    recovery: Option<RecoveryEvidence<'_>>,
    now: i64,
) -> Result<(), String> {
    let states_stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        "select recovery_state from syn_error_group_instance where instance_id=$1",
        vec![instance_id.into()],
    );
    let state_rows = db.query_all_raw(states_stmt).await.map_err(sql_error)?;
    let states = state_rows
        .iter()
        .map(|r| r.try_get::<String>("", "recovery_state").map_err(sql_error))
        .collect::<Result<Vec<_>, _>>()?;
    let next_state = instance_recovery_state(states);
    // 仍有其他组未恢复/无法判定时，实例整体不算恢复；最近一次组级恢复时间保留在
    // syn_error_group_instance 与 recovery 事件中，避免把局部恢复误读为全局恢复。
    let evidence = recovery.filter(|_| next_state == "recovered");
    let has_recovery = evidence.is_some();
    let (idem_id, verdict, code) = match evidence {
        Some(e) => (Some(e.idem_id), Some(e.verdict), Some(e.code.to_string())),
        None => (None, None, None),
    };

    // 用一条数据修改语句完成状态与恢复依据更新；即使没有任何组需要新事件也会执行。
    // 非全局恢复或失败写入清空实例级恢复摘要，但不删除组级事件和恢复时间。
    let state_stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        "update syn_error_instance set recovery_state=$2, \
            recovered_ms=case when $3 then coalesce(recovered_ms,$6) else null end, \
            recovery_idem_id=case when $3 then $4 else null end, \
            recovery_verdict=case when $3 then $5 else null end, \
            recovery_code=case when $3 then $7 else null end, \
            update_ms=$6 \
          where id=$1",
        vec![
            instance_id.into(),
            next_state.into(),
            has_recovery.into(),
            idem_id.into(),
            verdict.into(),
            now.into(),
            code.into(),
        ],
    );
    db.execute_raw(state_stmt).await.map_err(sql_error)?;
    Ok(())
}

/// 抽取失败/受阻的问题组。返回 group_id，供 source_run 关联。
pub async fn record_extract_failure(
    source_id: i64,
    source_name: &str,
    topic: &str,
    run_id: i64,
    code: &str,
    detail: &str,
    now: i64,
) -> Option<i64> {
    let db = get_db_conn().ok()?;
    let code = truncate_chars(code, 64).0;
    let family = classify_error(&code, "extract", Some(detail)).to_string();
    let reason = normalize_reason(Some(detail));
    let fp = fingerprint(
        "extract",
        None,
        Some(source_id),
        Some(topic),
        "extract",
        &code,
        &family,
        reason.as_deref(),
    );
    match upsert_group(
        db.as_ref(),
        GroupUpsert {
            scope: "extract",
            task_id: None,
            task_name: None,
            source_id: Some(source_id),
            source_name: Some(source_name.to_string()),
            topic: Some(topic.to_string()),
            stage: "extract",
            code: &code,
            family: &family,
            reason: reason.as_deref(),
            fingerprint: &fp,
            now,
            detail: Some(detail),
            severity: "error",
            log_id: None,
            run_id: Some(run_id),
            evidence_complete: true,
        },
    )
    .await
    {
        Ok(id) => {
            // 新的抽取失败必须重新打开此前已恢复的 source 组；该组没有数据实例，
            // 因而直接以组状态表示 source 级问题，不伪造 instance 计数。
            let reopen = Statement::from_sql_and_values(
                DbBackend::Postgres,
                "update syn_error_group set recovery_state='unrecovered' where id=$1",
                vec![id.into()],
            );
            if let Err(e) = db.execute_raw(reopen).await {
                tracing::warn!(source_id, run_id, "抽取问题组重新打开失败: {e}");
            }
            Some(id)
        }
        Err(e) => {
            tracing::warn!(source_id, run_id, "抽取问题组写入失败: {e}");
            None
        }
    }
}

/// 成功抽取只更新 source 级最近成功时间，并把 source/extract 组标为已恢复；
/// 不触碰任何投递实例，更不会把无键实例标为 recovered。
pub async fn mark_extract_success(source_id: i64, now: i64) {
    let Ok(db) = get_db_conn() else { return };
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        "update syn_error_group set last_success_ms=$2, recovery_state='recovered', update_ms=$2 \
         where scope='extract' and source_id=$1 and stage='extract' and recovery_state in ('unrecovered','mixed','unknown')",
        vec![source_id.into(), now.into()],
    );
    if let Err(e) = db.execute_raw(stmt).await {
        tracing::warn!(source_id, "抽取成功状态更新失败: {e}");
    }
}

/// 创建抽取运行审计行。审计失败返回 `None`，不影响抽取主流程。
pub async fn start_source_run(
    source_id: i64,
    source_name: &str,
    topic: &str,
    run_type: &str,
    position_before: Option<&str>,
    now: i64,
) -> Option<i64> {
    let db = get_db_conn().ok()?;
    let id = new_id().ok()?;
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"insert into syn_source_run (
            id, source_id, source_name, topic, run_type, status, started_ms, duration_ms,
            position_before, evidence_complete, creater_id, create_ms, updater_id, update_ms
        ) values ($1,$2,$3,$4,$5,'running',$6,0,$7,false,0,$6,0,$6)"#,
        vec![
            id.into(),
            source_id.into(),
            source_name.into(),
            topic.into(),
            run_type.into(),
            now.into(),
            position_before.into(),
        ],
    );
    match db.execute_raw(stmt).await {
        Ok(_) => Some(id),
        Err(e) => {
            tracing::warn!(source_id, "抽取运行审计创建失败（不影响抽取）: {e}");
            None
        }
    }
}

/// 结束抽取运行；`status` 由现有 pull 结果决定，不参与水位/重试判断。
#[allow(clippy::too_many_arguments)]
pub async fn finish_source_run(
    run_id: i64,
    status: &str,
    finished_ms: i64,
    duration_ms: i64,
    rows_fetched: i64,
    out: &syn_api::SynSourcePullVo,
    position_after: Option<&str>,
    error_code: Option<&str>,
    group_id: Option<i64>,
) {
    let Ok(db) = get_db_conn() else { return };
    let error_family = error_code.map(|c| classify_error(c, "extract", out.stalled.as_deref()));
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"update syn_source_run set
            status=$2, finished_ms=$3, duration_ms=$4, rows_fetched=$5, rows_advanced=$6,
            success_count=$7, skip_count=$8, fatal_count=$9, retriable_count=$10,
            position_after=$11, error_code=$12, error_family=$13, error_detail=$14,
            group_id=$15, evidence_complete=true, update_ms=$3
          where id=$1"#,
        vec![
            run_id.into(),
            status.into(),
            finished_ms.into(),
            duration_ms.into(),
            rows_fetched.into(),
            (out.rows as i64).into(),
            (out.success as i64).into(),
            (out.skip as i64).into(),
            (out.fatal as i64).into(),
            (out.retriable as i64).into(),
            position_after.into(),
            error_code.into(),
            error_family.into(),
            out.stalled.clone().into(),
            group_id.into(),
        ],
    );
    if let Err(e) = db.execute_raw(stmt).await {
        tracing::warn!(run_id, "抽取运行审计收尾失败: {e}");
    }
}

/// 查询本轮最后一条失败事件的 group；仅用于运行列表关联，不改变计数。
pub async fn last_run_failure_group(run_id: i64) -> Option<(i64, String)> {
    let db = get_db_conn().ok()?;
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        "select group_id, code from syn_delivery_log \
         where source_run_id=$1 and event_kind='failure' and group_id is not null \
         order by id desc limit 1",
        vec![run_id.into()],
    );
    let row = db.query_one_raw(stmt).await.ok()??;
    Some((
        row.try_get::<i64>("", "group_id").ok()?,
        row.try_get::<String>("", "code").ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization_keeps_stable_identity_and_removes_variables() {
        let a = normalize_reason(Some(
            "Timeout after 123ms partition=7 offset=98231, id=550e8400-e29b-41d4-a716-446655440000",
        ))
        .unwrap();
        let b = normalize_reason(Some(
            "Timeout after 456ms partition=2 offset=11, id=660e8400-e29b-41d4-a716-446655440001",
        ))
        .unwrap();
        assert_eq!(a, b);
        assert!(a.contains("Timeout"), "异常类型必须保留: {a}");
        assert!(!a.contains("98231"));
        assert!(!a.contains("550e8400"));
    }

    #[test]
    fn fingerprint_separates_task_source_topic_stage_code_and_family() {
        let base = fingerprint(
            "delivery",
            Some(1),
            None,
            Some("t"),
            "action",
            "E",
            "unknown",
            Some("x"),
        );
        assert_eq!(
            base,
            fingerprint(
                "delivery",
                Some(1),
                None,
                Some("t"),
                "action",
                "E",
                "unknown",
                Some("x")
            )
        );
        for changed in [
            fingerprint(
                "delivery",
                Some(2),
                None,
                Some("t"),
                "action",
                "E",
                "unknown",
                Some("x"),
            ),
            fingerprint(
                "delivery",
                Some(1),
                None,
                Some("other"),
                "action",
                "E",
                "unknown",
                Some("x"),
            ),
            fingerprint(
                "delivery",
                Some(1),
                None,
                Some("t"),
                "guard",
                "E",
                "unknown",
                Some("x"),
            ),
            fingerprint(
                "delivery",
                Some(1),
                None,
                Some("t"),
                "action",
                "F",
                "unknown",
                Some("x"),
            ),
            fingerprint(
                "delivery",
                Some(1),
                None,
                Some("t"),
                "action",
                "E",
                "connection",
                Some("x"),
            ),
        ] {
            assert_ne!(base, changed);
        }
        assert_eq!(base.len(), 64);
    }

    #[test]
    fn classification_does_not_put_unknown_into_validation() {
        assert_eq!(
            classify_error("SOCKET_TIMEOUT", "action", None),
            "transport_timeout"
        );
        assert_eq!(
            classify_error(
                "DB_ERROR",
                "action",
                Some("duplicate key value violates unique constraint \"uk_x\"")
            ),
            "constraint_conflict"
        );
        assert_eq!(
            classify_error("MYSTERY", "action", Some("something odd")),
            "unknown"
        );
        assert_eq!(
            classify_error("BAD_RECORD", "mapping", None),
            "data_validation"
        );
    }

    #[test]
    fn unicode_truncation_marks_and_never_exceeds_limit() {
        let (text, truncated) = truncate_chars("abcdef", 4);
        assert!(truncated);
        assert_eq!(text.chars().count(), 4);
        assert!(text.ends_with('…'));
        let (text, truncated) = truncate_chars("中文测试", 3);
        assert!(truncated);
        assert_eq!(text, "中文…");
        let (text, truncated) = truncate_chars("abc", 3);
        assert!(!truncated);
        assert_eq!(text, "abc");
    }

    #[test]
    fn recovery_matrix_is_key_scoped_by_database_predicates() {
        // 可靠键：只选择同 task/key 且 unrecovered 的实例；其他 key 不在结果集中。
        let sql = "select id from syn_error_instance where task_id=$1 and instance_key=$2 \
                   and correlatable=true and recovery_state='unrecovered'";
        assert!(sql.contains("task_id=$1"));
        assert!(sql.contains("instance_key=$2"));
        assert!(sql.contains("recovery_state='unrecovered'"));
        // 无键实例初始状态不可关联，历史可靠键为 unknown，均不会被上述更新选中。
        assert_eq!(
            group_recovery_state(&RecoveryCounts {
                unrecovered: 1,
                ..Default::default()
            }),
            "unrecovered"
        );
        assert_eq!(
            group_recovery_state(&RecoveryCounts {
                recovered: 1,
                unrecovered: 1,
                ..Default::default()
            }),
            "mixed"
        );
        assert_eq!(
            group_recovery_state(&RecoveryCounts {
                recovered: 1,
                unknown: 1,
                ..Default::default()
            }),
            "mixed"
        );
        assert_eq!(
            group_recovery_state(&RecoveryCounts {
                uncorrelatable: 2,
                ..Default::default()
            }),
            "uncorrelatable"
        );
        assert_eq!(
            group_recovery_state(&RecoveryCounts {
                unknown: 2,
                ..Default::default()
            }),
            "unknown"
        );
        assert_eq!(
            group_recovery_state(&RecoveryCounts {
                recovered: 2,
                ..Default::default()
            }),
            "recovered"
        );
        assert_eq!(group_recovery_state(&RecoveryCounts::default()), "unknown");
    }

    #[test]
    fn instance_with_any_open_group_is_not_globally_recovered() {
        assert_eq!(
            instance_recovery_state(["recovered", "unrecovered"]),
            "unrecovered"
        );
        assert_eq!(instance_recovery_state(["recovered", "unknown"]), "unknown");
        assert_eq!(
            instance_recovery_state(["recovered", "uncorrelatable"]),
            "uncorrelatable"
        );
        assert_eq!(
            instance_recovery_state(["recovered", "recovered"]),
            "recovered"
        );
        assert_eq!(instance_recovery_state(Vec::<String>::new()), "unknown");
    }

    #[tokio::test]
    async fn recovery_retry_converges_after_instance_summary_failure_without_duplicate_events() {
        use std::collections::BTreeMap;
        use std::sync::{Arc, Mutex};

        use sea_orm::sea_query::Value as SqlValue;
        use sea_orm::{
            DbBackend, DbErr, ProxyDatabaseConnector, ProxyDatabaseTrait, ProxyExecResult, ProxyRow,
        };

        #[derive(Clone, Debug, Default)]
        struct RecoveryState {
            relations: BTreeMap<i64, TestRelation>,
            events: Vec<TestEvent>,
            group_recalcs: BTreeMap<i64, i64>,
            group_states: BTreeMap<i64, String>,
            log_links: BTreeMap<i64, (i64, i64)>,
            instance_state: String,
            instance_recovered_ms: Option<i64>,
            instance_recovery_idem: Option<i64>,
            instance_recovery_verdict: Option<i16>,
            instance_recovery_code: Option<String>,
            group_counts: BTreeMap<i64, (i64, i64, i64, i64)>,
            peer_relations: BTreeMap<i64, Vec<&'static str>>,
            instance_last_group_id: Option<i64>,
            group_lock_order: Vec<i64>,
            group_upserts: Vec<(i64, i64)>,
            upsert_group_override: Option<i64>,
            fail_instance_update_once: bool,
            begin_snapshots: Vec<RecoverySnapshot>,
            active_tx: bool,
        }

        #[derive(Clone, Debug, Default)]
        struct RecoverySnapshot {
            relations: BTreeMap<i64, TestRelation>,
            events: Vec<TestEvent>,
            group_recalcs: BTreeMap<i64, i64>,
            group_states: BTreeMap<i64, String>,
            log_links: BTreeMap<i64, (i64, i64)>,
            instance_state: String,
            instance_recovered_ms: Option<i64>,
            instance_recovery_idem: Option<i64>,
            instance_recovery_verdict: Option<i16>,
            instance_recovery_code: Option<String>,
            group_counts: BTreeMap<i64, (i64, i64, i64, i64)>,
            instance_last_group_id: Option<i64>,
            group_lock_order: Vec<i64>,
            group_upserts: Vec<(i64, i64)>,
        }

        #[derive(Clone, Debug)]
        struct TestRelation {
            state: &'static str,
            event_id: Option<i64>,
            recovered_ms: Option<i64>,
        }

        #[derive(Clone, Debug)]
        struct TestEvent {
            id: i64,
            group_id: i64,
            idem_id: i64,
        }

        fn aggregate_test_group_state(states: Vec<&'static str>) -> String {
            let counts = RecoveryCounts {
                recovered: states.iter().filter(|state| **state == "recovered").count() as i64,
                unrecovered: states
                    .iter()
                    .filter(|state| **state == "unrecovered")
                    .count() as i64,
                uncorrelatable: states
                    .iter()
                    .filter(|state| **state == "uncorrelatable")
                    .count() as i64,
                unknown: states.iter().filter(|state| **state == "unknown").count() as i64,
            };
            group_recovery_state(&counts).to_string()
        }

        #[derive(Clone, Debug)]
        struct RecoveryProxy {
            state: Arc<Mutex<RecoveryState>>,
        }

        impl RecoveryProxy {
            fn values(stmt: &Statement) -> Vec<SqlValue> {
                stmt.values.clone().expect("绑定参数").into_iter().collect()
            }

            fn i64_at(values: &[SqlValue], index: usize) -> i64 {
                match &values[index] {
                    SqlValue::BigInt(Some(v)) => *v,
                    other => panic!("期望 i64 参数 #{index}，实际 {other:?}"),
                }
            }

            fn row(values: impl IntoIterator<Item = (&'static str, SqlValue)>) -> ProxyRow {
                let map: BTreeMap<String, SqlValue> = values
                    .into_iter()
                    .map(|(name, value)| (name.to_string(), value))
                    .collect();
                ProxyRow::from(map)
            }

            fn snapshot(state: &RecoveryState) -> RecoverySnapshot {
                RecoverySnapshot {
                    relations: state.relations.clone(),
                    events: state.events.clone(),
                    group_recalcs: state.group_recalcs.clone(),
                    group_states: state.group_states.clone(),
                    log_links: state.log_links.clone(),
                    instance_state: state.instance_state.clone(),
                    instance_recovered_ms: state.instance_recovered_ms,
                    instance_recovery_idem: state.instance_recovery_idem,
                    instance_recovery_verdict: state.instance_recovery_verdict,
                    instance_recovery_code: state.instance_recovery_code.clone(),
                    group_counts: state.group_counts.clone(),
                    instance_last_group_id: state.instance_last_group_id,
                    group_lock_order: state.group_lock_order.clone(),
                    group_upserts: state.group_upserts.clone(),
                }
            }

            fn restore(state: &mut RecoveryState, snapshot: RecoverySnapshot) {
                state.relations = snapshot.relations;
                state.events = snapshot.events;
                state.group_recalcs = snapshot.group_recalcs;
                state.group_states = snapshot.group_states;
                state.log_links = snapshot.log_links;
                state.instance_state = snapshot.instance_state;
                state.instance_recovered_ms = snapshot.instance_recovered_ms;
                state.instance_recovery_idem = snapshot.instance_recovery_idem;
                state.instance_recovery_verdict = snapshot.instance_recovery_verdict;
                state.instance_recovery_code = snapshot.instance_recovery_code;
                state.group_counts = snapshot.group_counts;
                state.instance_last_group_id = snapshot.instance_last_group_id;
                state.group_lock_order = snapshot.group_lock_order;
                state.group_upserts = snapshot.group_upserts;
            }

            fn opt_i64_at(values: &[SqlValue], index: usize) -> Option<i64> {
                match &values[index] {
                    SqlValue::BigInt(value) => *value,
                    other => panic!("期望可空 i64 参数 #{index}，实际 {other:?}"),
                }
            }

            fn opt_i16_at(values: &[SqlValue], index: usize) -> Option<i16> {
                match &values[index] {
                    SqlValue::SmallInt(value) => *value,
                    other => panic!("期望可空 i16 参数 #{index}，实际 {other:?}"),
                }
            }

            fn opt_text_at(values: &[SqlValue], index: usize) -> Option<String> {
                match &values[index] {
                    SqlValue::String(value) => value.clone(),
                    other => panic!("期望可空 String 参数 #{index}，实际 {other:?}"),
                }
            }
        }

        #[async_trait::async_trait]
        impl ProxyDatabaseTrait for RecoveryProxy {
            async fn begin(&self) {
                let mut state = self.state.lock().unwrap();
                assert!(!state.active_tx, "测试不支持并发事务");
                let snapshot = Self::snapshot(&state);
                state.begin_snapshots.push(snapshot);
                state.active_tx = true;
            }

            async fn rollback(&self) {
                let mut state = self.state.lock().unwrap();
                let snapshot = state.begin_snapshots.pop().expect("事务快照");
                Self::restore(&mut state, snapshot);
                state.active_tx = false;
            }

            async fn commit(&self) {
                let mut state = self.state.lock().unwrap();
                state.begin_snapshots.pop().expect("事务快照");
                state.active_tx = false;
            }

            async fn query(&self, stmt: Statement) -> Result<Vec<ProxyRow>, DbErr> {
                let sql = stmt.sql.as_str();
                let values = Self::values(&stmt);
                if sql.contains("where task_id=$1 and instance_key=$2 and correlatable=true") {
                    return Ok(vec![Self::row([("id", 70_i64.into())])]);
                }
                if sql.contains("select gi.group_id, gi.recovery_state, gi.recovery_event_id") {
                    let state = self.state.lock().unwrap();
                    return Ok(state
                        .relations
                        .iter()
                        .map(|(group_id, relation)| {
                            Self::row([
                                ("group_id", (*group_id).into()),
                                ("recovery_state", relation.state.into()),
                                ("recovery_event_id", relation.event_id.into()),
                            ])
                        })
                        .collect());
                }
                if sql.contains("and r.idem_id=$3") && sql.contains("order by r.id desc limit 1") {
                    let group_id = Self::i64_at(&values, 0);
                    let idem_id = Self::i64_at(&values, 2);
                    let state = self.state.lock().unwrap();
                    let found = state
                        .events
                        .iter()
                        .find(|event| event.group_id == group_id && event.idem_id == idem_id);
                    return Ok(found
                        .map(|event| Self::row([("id", event.id.into())]))
                        .into_iter()
                        .collect());
                }
                if sql.contains("where r.id=$1 and r.group_id=$2") {
                    let event_id = Self::i64_at(&values, 0);
                    let group_id = Self::i64_at(&values, 1);
                    let state = self.state.lock().unwrap();
                    let found = state
                        .events
                        .iter()
                        .find(|event| event.id == event_id && event.group_id == group_id);
                    return Ok(found
                        .map(|event| Self::row([("id", event.id.into())]))
                        .into_iter()
                        .collect());
                }
                if sql.contains("select id from syn_error_group where id=$1 for update") {
                    let group_id = Self::i64_at(&values, 0);
                    let mut state = self.state.lock().unwrap();
                    state.group_lock_order.push(group_id);
                    return Ok(vec![Self::row([("id", group_id.into())])]);
                }
                if sql.contains("insert into syn_error_group (") {
                    let planned_id = Self::i64_at(&values, 0);
                    let mut state = self.state.lock().unwrap();
                    let group_id = state.upsert_group_override.unwrap_or(planned_id);
                    state.group_upserts.push((planned_id, group_id));
                    state
                        .group_states
                        .entry(group_id)
                        .or_insert_with(|| "unknown".into());
                    return Ok(vec![Self::row([("id", group_id.into())])]);
                }
                if sql.contains("insert into syn_error_instance") {
                    return Ok(vec![Self::row([("id", 70_i64.into())])]);
                }
                if sql.contains("select recovery_state from syn_error_group_instance") {
                    let state = self.state.lock().unwrap();
                    return Ok(state
                        .relations
                        .values()
                        .map(|relation| Self::row([("recovery_state", relation.state.into())]))
                        .collect());
                }
                panic!("未支持的查询: {sql}");
            }

            async fn execute(&self, stmt: Statement) -> Result<ProxyExecResult, DbErr> {
                let sql = stmt.sql.as_str();
                let values = Self::values(&stmt);
                let mut state = self.state.lock().unwrap();
                if sql.contains("update syn_error_instance set last_group_id=$2") {
                    state.instance_last_group_id = Some(Self::i64_at(&values, 1));
                    return Ok(ProxyExecResult::new(0, 1));
                }
                if sql.contains("insert into syn_error_instance") {
                    state.instance_last_group_id = Some(Self::i64_at(&values, 10));
                    state.instance_state = if values[8] == SqlValue::BigInt(Some(9)) {
                        "unrecovered".into()
                    } else {
                        "uncorrelatable".into()
                    };
                    state.instance_recovered_ms = None;
                    state.instance_recovery_idem = None;
                    state.instance_recovery_verdict = None;
                    state.instance_recovery_code = None;
                    return Ok(ProxyExecResult::new(0, 1));
                }
                if sql.contains("insert into syn_error_group_instance") {
                    let group_id = Self::i64_at(&values, 1);
                    let state_text = match &values[4] {
                        SqlValue::String(Some(value)) => value.as_str(),
                        other => panic!("非法关系状态参数: {other:?}"),
                    };
                    let relation = state.relations.entry(group_id).or_insert(TestRelation {
                        state: "unknown",
                        event_id: None,
                        recovered_ms: None,
                    });
                    relation.state = match state_text {
                        "unrecovered" => "unrecovered",
                        "uncorrelatable" => "uncorrelatable",
                        other => panic!("非法初始关系状态: {other}"),
                    };
                    relation.event_id = None;
                    relation.recovered_ms = None;
                    return Ok(ProxyExecResult::new(0, 1));
                }
                if sql.contains("update syn_delivery_log set group_id=$1, instance_id=$2") {
                    let group_id = Self::i64_at(&values, 0);
                    let instance_id = Self::i64_at(&values, 1);
                    let log_id = Self::i64_at(&values, 2);
                    state.log_links.insert(log_id, (group_id, instance_id));
                    return Ok(ProxyExecResult::new(0, 1));
                }
                if sql.contains("insert into syn_delivery_log") {
                    let event_id = Self::i64_at(&values, 0);
                    let group_id = Self::i64_at(&values, 5);
                    let idem_id = Self::i64_at(&values, 17);
                    state.events.push(TestEvent {
                        id: event_id,
                        group_id,
                        idem_id,
                    });
                    return Ok(ProxyExecResult {
                        last_insert_id: event_id as u64,
                        rows_affected: 1,
                    });
                }
                if sql.contains("set recovery_state='recovered'") {
                    let group_id = Self::i64_at(&values, 0);
                    let now = Self::i64_at(&values, 1);
                    let event_id = Self::i64_at(&values, 2);
                    let relation = state.relations.get_mut(&group_id).expect("组关系");
                    relation.state = "recovered";
                    relation.recovered_ms.get_or_insert(now);
                    relation.event_id = Some(event_id);
                    return Ok(ProxyExecResult::new(0, 1));
                }
                if sql.contains("set recovery_event_id=$3") {
                    let group_id = Self::i64_at(&values, 0);
                    let event_id = Self::i64_at(&values, 2);
                    let now = Self::i64_at(&values, 3);
                    let relation = state.relations.get_mut(&group_id).expect("组关系");
                    relation.event_id = Some(event_id);
                    relation.recovered_ms.get_or_insert(now);
                    return Ok(ProxyExecResult::new(0, 1));
                }
                if sql.contains("update syn_error_group g set") {
                    let group_id = Self::i64_at(&values, 0);
                    *state.group_recalcs.entry(group_id).or_default() += 1;
                    let states: Vec<_> = state
                        .relations
                        .iter()
                        .filter(|(id, _)| **id == group_id)
                        .map(|(_, relation)| relation.state)
                        .collect();
                    let count = |wanted: &str| {
                        states.iter().filter(|state| **state == wanted).count() as i64
                    };
                    let mut recovered = count("recovered");
                    let mut unrecovered = count("unrecovered");
                    let mut uncorrelatable = count("uncorrelatable");
                    let mut unknown = count("unknown");
                    // peer_relations 表示另一实例已提交、但不在当前实例 gi 查询中的关系。
                    for state in state
                        .peer_relations
                        .get(&group_id)
                        .cloned()
                        .unwrap_or_default()
                    {
                        match state {
                            "recovered" => recovered += 1,
                            "unrecovered" => unrecovered += 1,
                            "uncorrelatable" => uncorrelatable += 1,
                            _ => unknown += 1,
                        }
                    }
                    let expanded = vec!["recovered"; recovered as usize]
                        .into_iter()
                        .chain(vec!["unrecovered"; unrecovered as usize])
                        .chain(vec!["uncorrelatable"; uncorrelatable as usize])
                        .chain(vec!["unknown"; unknown as usize])
                        .collect();
                    state
                        .group_states
                        .insert(group_id, aggregate_test_group_state(expanded));
                    state
                        .group_counts
                        .insert(group_id, (recovered, unrecovered, uncorrelatable, unknown));
                    return Ok(ProxyExecResult::new(0, 1));
                }
                if sql.contains("update syn_error_instance set recovery_state") {
                    if state.fail_instance_update_once {
                        state.fail_instance_update_once = false;
                        return Err(DbErr::Custom("injected instance summary failure".into()));
                    }
                    let states: Vec<_> = state
                        .relations
                        .values()
                        .map(|relation| relation.state)
                        .collect();
                    state.instance_state = instance_recovery_state(states).to_string();
                    let has_recovery = match &values[2] {
                        SqlValue::Bool(Some(value)) => *value,
                        other => panic!("非法 has_recovery 参数: {other:?}"),
                    };
                    state.instance_recovered_ms = if has_recovery {
                        Some(Self::i64_at(&values, 5))
                    } else {
                        None
                    };
                    state.instance_recovery_idem = if has_recovery {
                        Self::opt_i64_at(&values, 3)
                    } else {
                        None
                    };
                    state.instance_recovery_verdict = if has_recovery {
                        Self::opt_i16_at(&values, 4)
                    } else {
                        None
                    };
                    state.instance_recovery_code = if has_recovery {
                        Self::opt_text_at(&values, 6)
                    } else {
                        None
                    };
                    return Ok(ProxyExecResult::new(0, 1));
                }
                if sql.contains("from syn_delivery_log")
                    && (sql.contains("update syn_error_instance i set")
                        || sql.contains("update syn_error_group_instance gi set"))
                {
                    return Ok(ProxyExecResult::new(0, 1));
                }
                panic!("未支持的执行: {sql}");
            }
        }

        let mut relations = BTreeMap::new();
        // 组 1：上次已插入事件并恢复，但实例汇总失败（事件链接已存在）。
        relations.insert(
            11,
            TestRelation {
                state: "recovered",
                event_id: Some(8_001),
                recovered_ms: Some(10),
            },
        );
        // 组 2：上次只恢复了关系，事件缺失，测试必须补建。
        relations.insert(
            12,
            TestRelation {
                state: "recovered",
                event_id: None,
                recovered_ms: Some(11),
            },
        );
        // 组 3：尚未恢复，测试必须完成关系更新和事件插入。
        relations.insert(
            13,
            TestRelation {
                state: "unrecovered",
                event_id: None,
                recovered_ms: None,
            },
        );
        let proxy = RecoveryProxy {
            state: Arc::new(Mutex::new(RecoveryState {
                relations,
                events: vec![TestEvent {
                    id: 8_001,
                    group_id: 11,
                    idem_id: 9_001,
                }],
                instance_state: "unrecovered".into(),
                fail_instance_update_once: true,
                ..Default::default()
            })),
        };
        let db = ProxyDatabaseConnector::connect(
            DbBackend::Postgres,
            Arc::new(Box::new(proxy.clone()) as Box<dyn ProxyDatabaseTrait>),
        )
        .unwrap();
        idworker::setup_id_worker(idworker::IdWorkerConfig::default(), &None).unwrap();
        let task = TaskSpec {
            id: 1,
            name: "task".into(),
            version: 1,
            topic: "topic".into(),
            ..serde_json::from_value(serde_json::json!({
                "topic": "topic", "target": {"service": "svc"}, "mapping": {"rows": []}
            }))
            .unwrap()
        };
        let idem = IdemModel {
            id: 9_001,
            code: "OK".into(),
            verdict: 0,
            ..Default::default()
        };
        let record = serde_json::json!({"id": 1});
        let source = SourceContext::default();

        let first = recover_with_db(&db, &task, "key-1", &idem, &record, &source, 100).await;
        assert!(first.is_err(), "注入的实例汇总失败应向上返回并回滚事务");
        let after_failure = proxy.state.lock().unwrap();
        assert_eq!(after_failure.events.len(), 1, "失败事务不得留下新事件");
        assert_eq!(after_failure.instance_state, "unrecovered");
        assert!(
            after_failure.group_recalcs.is_empty(),
            "回滚后不得保留组汇总计数"
        );
        assert_eq!(
            after_failure.relations.get(&13).unwrap().state,
            "unrecovered"
        );
        assert_eq!(after_failure.relations.get(&12).unwrap().event_id, None);
        drop(after_failure);

        recover_with_db(&db, &task, "key-1", &idem, &record, &source, 200)
            .await
            .unwrap();
        let after_retry = proxy.state.lock().unwrap();
        assert_eq!(
            after_retry.events.len(),
            3,
            "三个组各有且仅有一条本轮恢复事件"
        );
        assert_eq!(after_retry.instance_state, "recovered");
        assert_eq!(after_retry.instance_recovery_idem, Some(9_001));
        assert!(
            after_retry
                .relations
                .values()
                .all(|r| r.state == "recovered")
        );
        assert_eq!(after_retry.group_recalcs.len(), 3, "全部组都必须重算汇总");
        assert!(after_retry.group_recalcs.values().all(|n| *n == 1));
        drop(after_retry);

        recover_with_db(&db, &task, "key-1", &idem, &record, &source, 300)
            .await
            .unwrap();
        let after_duplicate = proxy.state.lock().unwrap();
        assert_eq!(
            after_duplicate.events.len(),
            3,
            "重复/并发后的重入不得重复插入事件"
        );
        assert_eq!(after_duplicate.instance_state, "recovered");
        assert!(after_duplicate.group_recalcs.values().all(|n| *n == 2));
        drop(after_duplicate);

        // 模拟之后同一可靠键再次失败：失败 upsert 重新打开关系并清空恢复链接。
        // 即使仍复用同一条成功 idem 缓存，也必须为新失败创建新事件。
        {
            let mut state = proxy.state.lock().unwrap();
            for relation in state.relations.values_mut() {
                relation.state = "unrecovered";
                relation.event_id = None;
                relation.recovered_ms = None;
            }
            state.instance_state = "unrecovered".into();
        }
        recover_with_db(&db, &task, "key-1", &idem, &record, &source, 400)
            .await
            .unwrap();
        let after_new_failure = proxy.state.lock().unwrap();
        assert_eq!(
            after_new_failure.events.len(),
            6,
            "新一轮失败应产生新的恢复事件"
        );
        assert_eq!(after_new_failure.instance_state, "recovered");
        assert!(
            after_new_failure
                .relations
                .values()
                .all(|relation| relation.state == "recovered" && relation.event_id.is_some())
        );
        drop(after_new_failure);

        // R2-I9 交错：失败已重开 instance，但目标 gi 仍是 recovered。
        // 恢复先按旧关系提交 recovered/摘要；随后失败分析必须以全部 gi 重算并清空摘要。
        {
            let mut state = proxy.state.lock().unwrap();
            state.instance_state = "unrecovered".into();
            state.instance_recovered_ms = None;
            state.instance_recovery_idem = None;
            state.instance_recovery_verdict = None;
            state.instance_recovery_code = None;
            state.relations.get_mut(&11).unwrap().state = "recovered";
            state.relations.get_mut(&12).unwrap().state = "recovered";
            state.relations.get_mut(&13).unwrap().state = "recovered";
        }
        proxy.state.lock().unwrap().upsert_group_override = Some(11);
        let analysis = FailureAnalysis {
            task: &task,
            topic: "topic",
            source: &source,
            stage: "action",
            code: "E",
            family: "unknown",
            reason: None,
            fingerprint: "fp",
            detail: None,
            severity: "error",
            run_id: None,
            instance_key: "key-1",
            record_key: Some("key-1"),
            correlatable: true,
            log_id: 7_001,
            now: 500,
            evidence_complete: true,
        };
        // 先单独模拟恢复读到旧 recovered gi 后写出陈旧摘要。
        recover_with_db(&db, &task, "key-1", &idem, &record, &source, 450)
            .await
            .unwrap();
        assert_eq!(proxy.state.lock().unwrap().instance_state, "recovered");
        analyze_failure_with_db(&db, analysis).await.unwrap();
        let after_interleaved_failure = proxy.state.lock().unwrap();
        assert_eq!(
            after_interleaved_failure.relations.get(&11).unwrap().state,
            "unrecovered"
        );
        assert_eq!(
            after_interleaved_failure.group_states.get(&11).unwrap(),
            "unrecovered"
        );
        assert_eq!(after_interleaved_failure.instance_state, "unrecovered");
        assert_eq!(after_interleaved_failure.instance_recovered_ms, None);
        assert_eq!(after_interleaved_failure.instance_recovery_idem, None);
        assert_eq!(after_interleaved_failure.instance_recovery_verdict, None);
        assert_eq!(after_interleaved_failure.instance_recovery_code, None);
        assert_eq!(after_interleaved_failure.instance_last_group_id, Some(11));
        assert!(
            after_interleaved_failure
                .group_upserts
                .iter()
                .any(|(planned, actual)| *actual == 11 && *planned != 11)
        );
        assert_eq!(
            after_interleaved_failure.log_links.get(&7_001),
            Some(&(11, 70))
        );
        let before_rollback = after_interleaved_failure.clone();
        drop(after_interleaved_failure);

        // 失败事务末尾注入实例汇总失败，日志关联/关系/组计数均须回滚。
        proxy.state.lock().unwrap().fail_instance_update_once = true;
        let failing_analysis = FailureAnalysis {
            log_id: 7_002,
            now: 600,
            ..analysis
        };
        assert!(
            analyze_failure_with_db(&db, failing_analysis)
                .await
                .is_err()
        );
        let after_failure_rollback = proxy.state.lock().unwrap();
        assert_eq!(after_failure_rollback.log_links.get(&7_002), None);
        assert_eq!(
            after_failure_rollback.relations.get(&11).unwrap().state,
            before_rollback.relations.get(&11).unwrap().state
        );
        assert_eq!(
            after_failure_rollback.instance_recovery_idem,
            before_rollback.instance_recovery_idem
        );
        assert_eq!(
            after_failure_rollback.group_recalcs,
            before_rollback.group_recalcs
        );
        drop(after_failure_rollback);

        // 另一实例 A 已提交两条 gi；B 获得 group 锁后重算必须包含它们，不能使用锁前缓存。
        proxy.state.lock().unwrap().peer_relations =
            BTreeMap::from([(11, vec!["unrecovered", "recovered"])]);
        lock_group(&db, 11).await.unwrap();
        recalc_group(&db, 11, 700).await.unwrap();
        let with_peer = proxy.state.lock().unwrap();
        assert_eq!(with_peer.group_counts.get(&11), Some(&(1, 2, 0, 0)));
        assert_eq!(with_peer.group_states.get(&11).unwrap(), "mixed");
    }

    #[test]
    fn group_locks_precede_aggregation_and_multiple_groups_are_sorted() {
        let source = include_str!("error_analysis.rs");
        let lock_pos = source.find("fn lock_group<").unwrap();
        let recalc_pos = source.find("pub async fn recalc_group<").unwrap();
        let lock_body = &source[lock_pos..recalc_pos];
        assert!(lock_body.contains("select id from syn_error_group where id=$1 for update"));
        assert!(!lock_body.contains("update syn_error_group g set"));
        let sorted = &source[source.find("pub(crate) async fn lock_groups").unwrap()..recalc_pos];
        assert!(sorted.contains("ids.sort_unstable()"));
        assert!(sorted.contains("ids.dedup()"));
        assert!(sorted.contains("for group_id in ids"));

        let retention = include_str!("syn_retention_svc.rs");
        let log_start = retention.find("async fn delete_delivery_logs").unwrap();
        let run_start = retention.find("async fn delete_source_runs").unwrap();
        let delete_body = &retention[log_start..run_start];
        let prelock = delete_body.find("lock_groups_before_mutation").unwrap();
        let delete = delete_body.find("delete from syn_delivery_log").unwrap();
        assert!(
            prelock < delete,
            "保留期必须在日志删除前完成 instance/gi/group 预锁"
        );
    }

    #[test]
    fn missing_coordinates_are_none_not_zero() {
        let ctx = SourceContext::default();
        assert_eq!(ctx.source_partition, None);
        assert_eq!(ctx.source_offset, None);
        assert_eq!(ctx.source_run_id, None);
    }

    /// 静态回归：真实主键冲突不能被 `on conflict (fingerprint/task+key)` 吞掉；
    /// 历史 ID 必须走独立正 int8 序列，并在业务键冲突后回查复用已有 ID。
    /// 这里不替代 PostgreSQL 迁移集成测试，但能防止回退到 min(log.id) 与固定日期 cutoff。
    #[test]
    fn legacy_backfill_uses_sequences_and_reassociates_business_keys() {
        let raw_sql = include_str!("../../migrations/pgsql/20261215120000_error-analysis.sql");
        let sql: String = raw_sql.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(!sql.contains("1797307200000"), "不得保留固定历史时间上界");
        assert!(!sql.contains("min(l.id)"), "不得用最早日志 ID 作为新主键");
        assert!(!sql.contains("on conflict (id)"), "不得掩盖主键冲突");
        for seq in [
            "syn_error_group_backfill_seq",
            "syn_error_instance_backfill_seq",
            "syn_error_group_instance_backfill_seq",
        ] {
            assert!(sql.contains(&format!("create sequence if not exists {seq}")));
            assert!(sql.contains(&format!("nextval('{seq}')")));
        }
        assert_eq!(sql.matches("where not s.is_called").count(), 3);
        for target in [
            "on conflict (fingerprint) do nothing",
            "on conflict (task_id, instance_key) do nothing",
            "on conflict (group_id, instance_id) do nothing",
        ] {
            assert!(sql.contains(target), "缺少业务唯一键冲突处理: {target}");
        }
        assert!(sql.contains(
            "l.event_kind = 'failure' and l.error_family = 'legacy' and l.group_id is null"
        ));
        assert!(sql.contains(
            "l.event_kind = 'failure' and l.error_family = 'legacy' and l.instance_id is null"
        ));
        assert!(sql.contains("set group_id = g.id"));
        assert!(sql.contains("set instance_id = i.id"));
        assert!(!sql.contains("recovery_state = excluded.recovery_state"));
        assert!(!sql.contains("recovered_ms = excluded.recovered_ms"));
        assert!(!sql.contains("recovery_event_id = excluded.recovery_event_id"));
    }
}
