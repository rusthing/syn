//! # 错误分析只读查询
//!
//! 使用 PostgreSQL 原生参数绑定；排序字段先过白名单，再映射到固定列表达式。
//! 聚合查询完全未传时间边界时默认最近 30 天，单次最多查询 90 天；
//! 页大小上限 200，旧 delivery/idem 查询不在此模块。

use robotech::api::U64;
use robotech::db::get_db_conn;
use robotech::svc::SvcError;
use std::collections::HashMap;

use sea_orm::{ConnectionTrait, DbBackend, DbErr, Statement};
use syn_api::{
    SynErrorEventQueryDto, SynErrorEventVo, SynErrorGroupQueryDto, SynErrorGroupVo,
    SynErrorInstanceQueryDto, SynErrorInstanceVo, SynErrorOverviewVo, SynErrorTopGroupVo,
    SynSourceRunQueryDto, SynSourceRunVo, analysis_range,
};
use wheel_rs::time_utils::now_ms;

use super::{db_err, invalid};
use crate::web::ctrl::list_search::{ColKind, append_column_filters};

fn runtime(msg: impl Into<String>) -> SvcError {
    SvcError::Runtime(anyhow::anyhow!(msg.into()))
}

fn u64_id(v: Option<U64>) -> Option<i64> {
    v.map(|v| v.value() as i64)
}

fn opt_text(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn range(start: Option<i64>, end: Option<i64>) -> Result<(i64, i64), SvcError> {
    analysis_range(start, end, now_ms() as i64).map_err(|e| invalid("range", e))
}

/// 计算 SQL LIMIT/OFFSET 的有符号绑定值。
///
/// 页码从 1 开始；先做 checked 乘法，再分别限制到 i64，避免 debug 溢出、
/// release 回绕成负数，也避免把超出数据库 i64 的页码强制转换为正数或负数。
fn page_bounds(page_num: u64, page_size: u64) -> Result<(i64, i64), SvcError> {
    let page = page_num.max(1);
    let size = page_size.max(1);
    let offset = page
        .checked_sub(1)
        .and_then(|p| p.checked_mul(size))
        .ok_or_else(|| invalid("pageNum", "pageNum/pageSize 过大，无法计算分页偏移"))?;
    let limit = i64::try_from(size).map_err(|_| invalid("pageSize", "pageSize 超出支持范围"))?;
    let offset =
        i64::try_from(offset).map_err(|_| invalid("pageNum", "pageNum 过大，请缩小页码后重试"))?;
    Ok((limit, offset))
}

/// 单组详情可能没有任何筛选条件（包括默认时间窗），此时不能生成空 WHERE。
fn with_optional_filters(from: &str, filter: &[String]) -> String {
    if filter.is_empty() {
        from.to_string()
    } else {
        format!("{from} where {}", filter.join(" and "))
    }
}

/// 添加统一的失败时间条件。`default_window=false` 仅用于已由 group_id 限定的
/// 单组详情：两端都未显式传入时不限制时间，避免旧组深链看不到组内实例/恢复证据；
/// 只要显式传入任一边界，仍执行 30 天补齐与 90 天上限校验。
fn push_time_range(
    filter: &mut Vec<String>,
    vals: &mut Vec<sea_orm::Value>,
    time_col: &str,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    default_window: bool,
) -> Result<(), SvcError> {
    if !default_window && start_ms.is_none() && end_ms.is_none() {
        return Ok(());
    }
    let (start, end) = range(start_ms, end_ms)?;
    vals.push(start.into());
    let start_at = vals.len();
    vals.push(end.into());
    let end_at = vals.len();
    filter.push(format!(
        "{time_col} >= ${start_at} and {time_col} <= ${end_at}"
    ));
    Ok(())
}

async fn count_and_page(
    db: &impl ConnectionTrait,
    select_columns: &str,
    from_where: &str,
    values: Vec<sea_orm::Value>,
    order: &str,
    page_num: u64,
    page_size: u64,
) -> Result<(U64, U64, Vec<sea_orm::QueryResult>), SvcError> {
    let page = page_num.max(1);
    let (limit, offset) = page_bounds(page, page_size)?;
    let count_sql = format!("select count(*) as n from {from_where}");
    let total = db
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            count_sql,
            values.clone(),
        ))
        .await
        .map_err(db_err)?
        .map(|r| r.try_get::<i64>("", "n"))
        .transpose()
        .map_err(db_err)?
        .unwrap_or(0);
    let mut args = values;
    args.push(limit.into());
    let limit_at = args.len();
    args.push(offset.into());
    let offset_at = args.len();
    let sql = format!(
        "select {select_columns} from {from_where} order by {order} limit ${limit_at} offset ${offset_at}"
    );
    let rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            sql,
            args,
        ))
        .await
        .map_err(db_err)?;
    Ok((U64::from(page), U64::from(total.max(0) as u64), rows))
}

fn order_clause(
    raw: Option<String>,
    allowed: &[&str],
    alias: &str,
    default: &str,
    tie: &str,
) -> Result<String, SvcError> {
    order_clause_with_record_key(raw, allowed, alias, default, tie, alias)
}

/// `record_key` 位于实例表而不是组实例关系表，允许单独限定它的表别名。
fn order_clause_with_record_key(
    raw: Option<String>,
    allowed: &[&str],
    alias: &str,
    default: &str,
    tie: &str,
    record_key_alias: &str,
) -> Result<String, SvcError> {
    let mut out = Vec::new();
    if let Some(raw) = raw {
        for item in raw.split(',') {
            let item = item.trim();
            if item.is_empty() {
                continue;
            }
            let (col, dir) = if let Some(col) = item.strip_suffix(":desc") {
                (col.trim(), "desc")
            } else if let Some(col) = item.strip_suffix(":asc") {
                (col.trim(), "asc")
            } else {
                (item, "asc")
            };
            if !allowed.contains(&col) {
                return Err(runtime(format!("非法排序字段: {col}")));
            }
            let col_alias = if col == "record_key" || col == "instance_key" {
                record_key_alias
            } else {
                alias
            };
            out.push(format!("{col_alias}.{col} {dir}"));
        }
    }
    if out.is_empty() {
        out.push(format!("{alias}.{default} desc"));
    }
    out.push(format!("{alias}.{tie} desc"));
    Ok(out.join(", "))
}

/// 问题组固定排序白名单。
/// 问题组的可筛列：`(实体列名, 类型)`，别名 `g`。
const GROUP_COLUMNS: &[(&str, ColKind)] = &[
    ("scope", ColKind::Text),
    ("stage", ColKind::Text),
    ("code", ColKind::Text),
    ("error_family", ColKind::Text),
    ("recovery_state", ColKind::Text),
    ("topic", ColKind::Text),
    ("task_name", ColKind::Text),
    ("normalized_reason", ColKind::Text),
    ("event_count", ColKind::Int),
    ("instance_count", ColKind::Int),
    ("recovered_count", ColKind::Int),
    ("unrecovered_count", ColKind::Int),
    ("uncorrelatable_count", ColKind::Int),
    ("unknown_count", ColKind::Int),
    ("first_seen_ms", ColKind::Ms),
    ("last_seen_ms", ColKind::Ms),
    ("evidence_complete", ColKind::Bool),
];

/// 数据实例的可筛列，别名 `i`（组内视图同样以 `i` 为主表）。
const INSTANCE_COLUMNS: &[(&str, ColKind)] = &[
    ("task_name", ColKind::Text),
    ("instance_key", ColKind::Text),
    ("record_key", ColKind::Text),
    ("topic", ColKind::Text),
    ("recovery_state", ColKind::Text),
    ("failure_count", ColKind::Int),
    ("first_failure_ms", ColKind::Ms),
    ("last_failure_ms", ColKind::Ms),
    ("correlatable", ColKind::Bool),
];

/// 组内实例的可筛列，别名 `gi`：组内视图展示的是关系表上的组内计数与状态，
/// 筛选必须打在同一个别名上，否则界面上的数字和筛选结果对不上。
const GROUP_INSTANCE_COLUMNS: &[(&str, ColKind)] = &[
    ("recovery_state", ColKind::Text),
    ("failure_count", ColKind::Int),
    ("first_failure_ms", ColKind::Ms),
    ("last_failure_ms", ColKind::Ms),
    ("recovered_ms", ColKind::Ms),
    ("evidence_complete", ColKind::Bool),
];

/// 组内视图里只存在实例表上的列（关系表没有记录键），单独一组合并进来。
const GROUP_INSTANCE_INSTANCE_COLUMNS: &[(&str, ColKind)] = &[
    ("record_key", ColKind::Text),
    ("instance_key", ColKind::Text),
    ("task_name", ColKind::Text),
    ("topic", ColKind::Text),
];

/// 实例事件（`syn_delivery_log`）的可筛列，别名 `l`。
const EVENT_COLUMNS: &[(&str, ColKind)] = &[
    ("event_kind", ColKind::Text),
    ("stage", ColKind::Text),
    ("code", ColKind::Text),
    ("record_key", ColKind::Text),
    ("source_partition", ColKind::Int),
    ("source_offset", ColKind::Int),
    ("verdict", ColKind::Int),
    ("create_ms", ColKind::Ms),
];

/// 抽取运行的可筛列，别名 `r`。
const RUN_COLUMNS: &[(&str, ColKind)] = &[
    ("source_name", ColKind::Text),
    ("run_type", ColKind::Text),
    ("status", ColKind::Text),
    ("topic", ColKind::Text),
    ("error_code", ColKind::Text),
    ("error_family", ColKind::Text),
    ("success_count", ColKind::Int),
    ("skip_count", ColKind::Int),
    ("fatal_count", ColKind::Int),
    ("retriable_count", ColKind::Int),
    ("rows_fetched", ColKind::Int),
    ("rows_advanced", ColKind::Int),
    ("started_ms", ColKind::Ms),
    ("finished_ms", ColKind::Ms),
    ("duration_ms", ColKind::Int),
];

const GROUP_SORT: &[&str] = &[
    "first_seen_ms",
    "last_seen_ms",
    "event_count",
    "instance_count",
    "unrecovered_count",
    "recovery_state",
    "code",
    "normalized_reason",
    "stage",
];
const INSTANCE_SORT: &[&str] = &[
    "first_failure_ms",
    "last_failure_ms",
    "failure_count",
    "recovery_state",
    "record_key",
    "instance_key",
];
const EVENT_SORT: &[&str] = &["create_ms", "verdict", "code", "stage", "event_kind"];
const RUN_SORT: &[&str] = &[
    "started_ms",
    "finished_ms",
    "duration_ms",
    "status",
    "rows_fetched",
    "rows_advanced",
    "success_count",
    "skip_count",
    "fatal_count",
    "retriable_count",
];
/// 问题组恢复状态；`mixed` 只用于组聚合状态精确匹配。
const GROUP_RECOVERY_STATES: &[&str] = &[
    "unrecovered",
    "recovered",
    "uncorrelatable",
    "unknown",
    "mixed",
];
/// 实例及组内关系状态没有 `mixed`。
const INSTANCE_RECOVERY_STATES: &[&str] =
    &["unrecovered", "recovered", "uncorrelatable", "unknown"];

/// 错误分析查询服务。
pub struct SynErrorQuerySvc;

impl SynErrorQuerySvc {
    /// 问题组分页。
    pub async fn group_page(
        dto: SynErrorGroupQueryDto,
    ) -> Result<(U64, U64, Vec<SynErrorGroupVo>), SvcError> {
        Self::group_page_filtered(dto, None).await
    }

    /// 问题组分页（`search/page` 口径）：额外叠加表头列筛选条件。
    pub async fn group_page_filtered(
        dto: SynErrorGroupQueryDto,
        column: Option<&HashMap<String, String>>,
    ) -> Result<(U64, U64, Vec<SynErrorGroupVo>), SvcError> {
        let db = get_db_conn()?;
        let (start, end) = range(dto.start_ms, dto.end_ms)?;
        let mut vals = vec![];
        let mut filter = vec!["g.last_seen_ms >= $1 and g.last_seen_ms <= $2".to_string()];
        vals.push(start.into());
        vals.push(end.into());
        push_eq(&mut filter, &mut vals, "g.scope", opt_text(&dto.scope));
        push_eq(&mut filter, &mut vals, "g.task_id", u64_id(dto.task_id));
        push_eq(&mut filter, &mut vals, "g.source_id", u64_id(dto.source_id));
        push_eq(&mut filter, &mut vals, "g.topic", opt_text(&dto.topic));
        push_eq(&mut filter, &mut vals, "g.stage", opt_text(&dto.stage));
        push_eq(&mut filter, &mut vals, "g.code", opt_text(&dto.code));
        push_eq(
            &mut filter,
            &mut vals,
            "g.error_family",
            opt_text(&dto.error_family),
        );
        push_recovery_filter(
            &mut filter,
            &mut vals,
            "g.recovery_state",
            opt_text(&dto.recovery_state),
            GROUP_RECOVERY_STATES,
        )?;
        if let Some(v) = opt_text(&dto.verdict) {
            let verdict = failure_verdict(v)?;
            vals.push(verdict.into());
            let n = vals.len();
            filter.push(format!(
                "exists (select 1 from syn_delivery_log l where l.group_id=g.id \
                 and l.event_kind='failure' and l.verdict=${n})"
            ));
        }
        if let Some(v) = dto.evidence_complete {
            vals.push(v.into());
            filter.push(format!("g.evidence_complete = ${}", vals.len()));
        }
        if let Some(kw) = opt_text(&dto.keyword) {
            push_group_keyword_filter(&mut filter, &mut vals, kw);
        }
        if let Some(key) = opt_text(&dto.record_key) {
            vals.push(key.into());
            let n = vals.len();
            filter.push(format!(
                "exists (select 1 from syn_delivery_log l where l.group_id=g.id \
                 and l.event_kind='failure' and l.record_key=${n})"
            ));
        }
        if let Some(p) = dto.source_partition {
            vals.push(p.into());
            let n = vals.len();
            filter.push(format!(
                "exists (select 1 from syn_delivery_log l where l.group_id=g.id \
                 and l.event_kind='failure' and l.source_partition=${n})"
            ));
        }
        if let Some(o) = dto.source_offset {
            vals.push(o.into());
            let n = vals.len();
            filter.push(format!(
                "exists (select 1 from syn_delivery_log l where l.group_id=g.id \
                 and l.event_kind='failure' and l.source_offset=${n})"
            ));
        }
        if let Some(column) = column {
            append_column_filters(column, "g", GROUP_COLUMNS, &mut filter, &mut vals);
        }
        let from = format!("syn_error_group g where {}", filter.join(" and "));
        let order = order_clause(dto.order_by(), GROUP_SORT, "g", "last_seen_ms", "id")?;
        let (page, total, rows) = count_and_page(
            db.as_ref(),
            "g.*",
            &from,
            vals,
            &order,
            dto.page_num(),
            dto.page_size(),
        )
        .await?;
        let list = rows
            .iter()
            .map(group_vo)
            .collect::<Result<_, DbErr>>()
            .map_err(db_err)?;
        Ok((page, total, list))
    }

    /// 问题组详情。
    pub async fn group_get(id: i64) -> Result<SynErrorGroupVo, SvcError> {
        let db = get_db_conn()?;
        let row = db
            .query_one_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "select * from syn_error_group g where g.id=$1",
                vec![id.into()],
            ))
            .await
            .map_err(db_err)?
            .ok_or_else(|| SvcError::NotFound(format!("问题组 {id} 不存在")))?;
        group_vo(&row).map_err(db_err)
    }

    /// 组内实例分页；`group_id` 由路径强制指定。
    pub async fn group_instances(
        group_id: i64,
        mut dto: SynErrorInstanceQueryDto,
    ) -> Result<(U64, U64, Vec<SynErrorInstanceVo>), SvcError> {
        dto.group_id = Some(U64::from(group_id as u64));
        Self::instance_page(dto).await
    }

    /// 组内实例分页（`search/page` 口径）。
    pub async fn group_instances_filtered(
        group_id: i64,
        mut dto: SynErrorInstanceQueryDto,
        column: Option<&HashMap<String, String>>,
    ) -> Result<(U64, U64, Vec<SynErrorInstanceVo>), SvcError> {
        dto.group_id = Some(U64::from(group_id as u64));
        Self::instance_page_filtered(dto, column).await
    }

    /// 实例分页。指定 group_id 时使用组内状态与组内计数，否则使用实例最新状态。
    pub async fn instance_page(
        dto: SynErrorInstanceQueryDto,
    ) -> Result<(U64, U64, Vec<SynErrorInstanceVo>), SvcError> {
        Self::instance_page_filtered(dto, None).await
    }

    /// 实例分页（`search/page` 口径）。
    pub async fn instance_page_filtered(
        dto: SynErrorInstanceQueryDto,
        column: Option<&HashMap<String, String>>,
    ) -> Result<(U64, U64, Vec<SynErrorInstanceVo>), SvcError> {
        let db = get_db_conn()?;
        let gid = u64_id(dto.group_id);
        let mut vals = Vec::new();
        let (from, time_col, select_columns) = if gid.is_some() {
            (
                "syn_error_group_instance gi join syn_error_instance i on i.id=gi.instance_id",
                "gi.last_failure_ms",
                "i.id as id, gi.group_id as group_id, i.task_id, i.task_name, i.instance_key, \
                 i.record_key, i.topic, i.source_id, i.correlatable, \
                 gi.recovery_state as recovery_state, gi.first_failure_ms as first_failure_ms, \
                 gi.last_failure_ms as last_failure_ms, i.failure_count as total_failure_count, \
                 gi.failure_count as failure_count, gi.recovered_ms as recovered_ms, \
                 i.recovery_idem_id, i.recovery_verdict, i.recovery_code, \
                 gi.evidence_complete as evidence_complete",
            )
        } else {
            ("syn_error_instance i", "i.last_failure_ms", "i.*")
        };
        let state_col = if gid.is_some() {
            "gi.recovery_state"
        } else {
            "i.recovery_state"
        };
        let mut filter = Vec::new();
        push_time_range(
            &mut filter,
            &mut vals,
            time_col,
            dto.start_ms,
            dto.end_ms,
            gid.is_none(),
        )?;
        push_eq(&mut filter, &mut vals, "gi.group_id", gid);
        push_eq(&mut filter, &mut vals, "i.task_id", u64_id(dto.task_id));
        push_eq(&mut filter, &mut vals, "i.source_id", u64_id(dto.source_id));
        push_eq(&mut filter, &mut vals, "i.topic", opt_text(&dto.topic));
        let mut event_dimensions: Vec<(&str, Option<sea_orm::Value>)> = vec![
            ("l.stage", opt_text(&dto.stage).map(Into::into)),
            ("l.code", opt_text(&dto.code).map(Into::into)),
            (
                "l.error_family",
                opt_text(&dto.error_family).map(Into::into),
            ),
            (
                "l.verdict",
                opt_text(&dto.verdict)
                    .map(failure_verdict)
                    .transpose()?
                    .map(Into::into),
            ),
        ];
        event_dimensions.extend([
            ("l.source_partition", dto.source_partition.map(Into::into)),
            ("l.source_offset", dto.source_offset.map(Into::into)),
        ]);
        for (column, value) in event_dimensions {
            if let Some(value) = value {
                vals.push(value);
                let n = vals.len();
                filter.push(format!(
                    "exists (select 1 from syn_delivery_log l where l.instance_id=i.id \
                     and l.event_kind='failure' and {column}=${n})"
                ));
            }
        }
        push_recovery_filter(
            &mut filter,
            &mut vals,
            state_col,
            opt_text(&dto.recovery_state),
            INSTANCE_RECOVERY_STATES,
        )?;
        push_eq(&mut filter, &mut vals, "i.correlatable", dto.correlatable);
        push_eq(
            &mut filter,
            &mut vals,
            "i.record_key",
            opt_text(&dto.record_key),
        );
        if let Some(v) = dto.evidence_complete {
            vals.push(v.into());
            let evidence = if gid.is_some() {
                "gi.evidence_complete"
            } else {
                "i.evidence_complete"
            };
            filter.push(format!("{evidence} = ${}", vals.len()));
        }
        if let Some(kw) = opt_text(&dto.keyword) {
            push_instance_keyword_filter(&mut filter, &mut vals, kw);
        }
        if let Some(column) = column {
            // 组内视图同时有 `gi`（组内计数/状态）与 `i`（实例自身）两张表，
            // 白名单按别名拆开各追加一次，条件互不重叠。
            if dto.group_id.is_some() {
                append_column_filters(column, "gi", GROUP_INSTANCE_COLUMNS, &mut filter, &mut vals);
                append_column_filters(
                    column,
                    "i",
                    GROUP_INSTANCE_INSTANCE_COLUMNS,
                    &mut filter,
                    &mut vals,
                );
            } else {
                append_column_filters(column, "i", INSTANCE_COLUMNS, &mut filter, &mut vals);
            }
        }
        let from_where = with_optional_filters(from, &filter);
        let order = if gid.is_some() {
            // record_key 只在实例表；其余排序字段使用关系表的组内值。
            order_clause_with_record_key(
                dto.order_by(),
                INSTANCE_SORT,
                "gi",
                "last_failure_ms",
                "instance_id",
                "i",
            )?
        } else {
            order_clause(dto.order_by(), INSTANCE_SORT, "i", "last_failure_ms", "id")?
        };
        let (page, total, rows) = count_and_page(
            db.as_ref(),
            select_columns,
            &from_where,
            vals,
            &order,
            dto.page_num(),
            dto.page_size(),
        )
        .await?;
        let list = rows
            .iter()
            .map(|r| instance_vo(r, gid.is_some()))
            .collect::<Result<_, DbErr>>()
            .map_err(db_err)?;
        Ok((page, total, list))
    }

    /// 单实例详情。
    pub async fn instance_get(id: i64) -> Result<SynErrorInstanceVo, SvcError> {
        let db = get_db_conn()?;
        let row = db
            .query_one_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "select * from syn_error_instance i where i.id=$1",
                vec![id.into()],
            ))
            .await
            .map_err(db_err)?
            .ok_or_else(|| SvcError::NotFound(format!("数据实例 {id} 不存在")))?;
        instance_vo(&row, false).map_err(db_err)
    }

    /// 实例事件时间线。
    pub async fn event_page(
        instance_id: i64,
        dto: SynErrorEventQueryDto,
    ) -> Result<(U64, U64, Vec<SynErrorEventVo>), SvcError> {
        Self::event_page_filtered(instance_id, dto, None).await
    }

    /// 实例事件分页（`search/page` 口径）。
    pub async fn event_page_filtered(
        instance_id: i64,
        dto: SynErrorEventQueryDto,
        column: Option<&HashMap<String, String>>,
    ) -> Result<(U64, U64, Vec<SynErrorEventVo>), SvcError> {
        let db = get_db_conn()?;
        let mut vals = vec![instance_id.into()];
        let mut filter = vec!["l.instance_id=$1".to_string()];
        // 实例时间线默认返回该实例的全部事件；只有调用方显式给时间边界时才限窗，
        // 避免较老失败后的恢复证据被“最近 30 天”默认筛选隐藏。
        if dto.start_ms.is_some() || dto.end_ms.is_some() {
            let (start, end) = range(dto.start_ms, dto.end_ms)?;
            vals.push(start.into());
            let a = vals.len();
            vals.push(end.into());
            let b = vals.len();
            filter.push(format!("l.create_ms >= ${a} and l.create_ms <= ${b}"));
        }
        push_eq(
            &mut filter,
            &mut vals,
            "l.event_kind",
            opt_text(&dto.event_kind),
        );
        if let Some(v) = opt_text(&dto.verdict) {
            push_eq(&mut filter, &mut vals, "l.verdict", Some(all_verdict(v)?));
        }
        if let Some(column) = column {
            append_column_filters(column, "l", EVENT_COLUMNS, &mut filter, &mut vals);
        }
        let from = format!("syn_delivery_log l where {}", filter.join(" and "));
        let order = order_clause(dto.order_by(), EVENT_SORT, "l", "create_ms", "id")?;
        // 默认时间线应正序；order_clause 的默认 desc 只用于列表，这里显式改写默认表达式。
        let order = if dto.order_by().is_some() {
            order
        } else {
            "l.create_ms asc, l.id asc".to_string()
        };
        let (page, total, rows) = count_and_page(
            db.as_ref(),
            "l.*",
            &from,
            vals,
            &order,
            dto.page_num(),
            dto.page_size(),
        )
        .await?;
        let list = rows
            .iter()
            .map(event_vo)
            .collect::<Result<_, DbErr>>()
            .map_err(db_err)?;
        Ok((page, total, list))
    }

    /// 单事件完整证据。
    pub async fn event_get(id: i64) -> Result<SynErrorEventVo, SvcError> {
        let db = get_db_conn()?;
        let row = db
            .query_one_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "select * from syn_delivery_log l where l.id=$1",
                vec![id.into()],
            ))
            .await
            .map_err(db_err)?
            .ok_or_else(|| SvcError::NotFound(format!("事件 {id} 不存在")))?;
        event_vo(&row).map_err(db_err)
    }

    /// 抽取运行分页。
    pub async fn source_run_page(
        dto: SynSourceRunQueryDto,
    ) -> Result<(U64, U64, Vec<SynSourceRunVo>), SvcError> {
        Self::source_run_page_filtered(dto, None).await
    }

    /// 抽取运行分页（`search/page` 口径）。
    pub async fn source_run_page_filtered(
        dto: SynSourceRunQueryDto,
        column: Option<&HashMap<String, String>>,
    ) -> Result<(U64, U64, Vec<SynSourceRunVo>), SvcError> {
        let db = get_db_conn()?;
        let (start, end) = range(dto.start_ms, dto.end_ms)?;
        let mut vals = vec![start.into(), end.into()];
        let mut filter = vec!["r.started_ms >= $1 and r.started_ms <= $2".to_string()];
        push_eq(&mut filter, &mut vals, "r.source_id", u64_id(dto.source_id));
        push_eq(&mut filter, &mut vals, "r.topic", opt_text(&dto.topic));
        push_eq(&mut filter, &mut vals, "r.status", opt_text(&dto.status));
        push_eq(
            &mut filter,
            &mut vals,
            "r.error_code",
            opt_text(&dto.error_code),
        );
        push_eq(
            &mut filter,
            &mut vals,
            "r.error_family",
            opt_text(&dto.error_family),
        );
        if let Some(kw) = opt_text(&dto.keyword) {
            push_run_keyword_filter(&mut filter, &mut vals, kw);
        }
        if let Some(column) = column {
            append_column_filters(column, "r", RUN_COLUMNS, &mut filter, &mut vals);
        }
        let from = format!("syn_source_run r where {}", filter.join(" and "));
        let order = order_clause(dto.order_by(), RUN_SORT, "r", "started_ms", "id")?;
        let (page, total, rows) = count_and_page(
            db.as_ref(),
            "r.*",
            &from,
            vals,
            &order,
            dto.page_num(),
            dto.page_size(),
        )
        .await?;
        let list = rows
            .iter()
            .map(run_vo)
            .collect::<Result<_, DbErr>>()
            .map_err(db_err)?;
        Ok((page, total, list))
    }

    /// 错误总览；当前状态计数不受 24h 窗口限制。
    pub async fn overview() -> Result<SynErrorOverviewVo, SvcError> {
        let db = get_db_conn()?;
        let now = now_ms() as i64;
        let since = now - 86_400_000;
        let row = db
            .query_one_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                r#"
                select
                  (select count(*) from syn_error_group where recovery_state in ('unrecovered','mixed','uncorrelatable','unknown')) as unrecovered_groups,
                  (select count(*) from syn_delivery_log where event_kind='failure' and create_ms >= $1 and create_ms <= $2) as failure_events_24h,
                  (select count(distinct instance_id) from syn_delivery_log where event_kind='failure' and create_ms >= $1 and create_ms <= $2 and instance_id is not null) as affected_instances_24h,
                  (select coalesce(sum(unrecovered_count),0)::bigint from syn_error_group) as unrecovered_instances,
                  (select coalesce(sum(recovered_count),0)::bigint from syn_error_group) as recovered_instances,
                  (select coalesce(sum(uncorrelatable_count),0)::bigint from syn_error_group) as uncorrelatable_instances,
                  (select coalesce(sum(unknown_count),0)::bigint from syn_error_group) as unknown_instances,
                  (select count(*) from syn_source_run where status in ('failed','stalled') and started_ms >= $1 and started_ms <= $2) as source_failures_24h,
                  (select count(*) from syn_error_group where not evidence_complete) as incomplete_evidence_groups
                "#,
                vec![since.into(), now.into()],
            ))
            .await
            .map_err(db_err)?
            .ok_or_else(|| runtime("错误总览查询无结果"))?;
        let top_rows = db
            .query_all_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "select * from syn_error_group where last_seen_ms >= $1 \
                 order by event_count desc, last_seen_ms desc, id desc limit 10",
                vec![since.into()],
            ))
            .await
            .map_err(db_err)?;
        let top_groups = top_rows
            .iter()
            .map(|r| {
                Ok(SynErrorTopGroupVo {
                    id: U64::from(r.try_get::<i64>("", "id")? as u64),
                    task_name: r.try_get("", "task_name")?,
                    source_name: r.try_get("", "source_name")?,
                    topic: r.try_get("", "topic")?,
                    stage: r.try_get("", "stage")?,
                    code: r.try_get("", "code")?,
                    error_family: r.try_get("", "error_family")?,
                    last_detail: r.try_get("", "last_detail")?,
                    event_count: U64::from(r.try_get::<i64>("", "event_count")? as u64),
                    instance_count: U64::from(r.try_get::<i64>("", "instance_count")? as u64),
                    unrecovered_count: U64::from(r.try_get::<i64>("", "unrecovered_count")? as u64),
                    last_seen_ms: U64::from(r.try_get::<i64>("", "last_seen_ms")? as u64),
                })
            })
            .collect::<Result<Vec<_>, DbErr>>()
            .map_err(db_err)?;
        let count = |name: &str| -> Result<u64, SvcError> {
            let v: i64 = row.try_get("", name).map_err(db_err)?;
            Ok(v.max(0) as u64)
        };
        Ok(SynErrorOverviewVo {
            unrecovered_groups: U64::from(count("unrecovered_groups")?),
            failure_events_24h: U64::from(count("failure_events_24h")?),
            affected_instances_24h: U64::from(count("affected_instances_24h")?),
            unrecovered_instances: U64::from(count("unrecovered_instances")?),
            recovered_instances: U64::from(count("recovered_instances")?),
            uncorrelatable_instances: U64::from(count("uncorrelatable_instances")?),
            unknown_instances: U64::from(count("unknown_instances")?),
            source_failures_24h: U64::from(count("source_failures_24h")?),
            incomplete_evidence_groups: U64::from(count("incomplete_evidence_groups")?),
            top_groups,
            generated_ms: U64::from(now as u64),
        })
    }
}

/// 组列表关键字：同时搜索组级错误码/原因/最近详情，以及失败事件上的记录键和坐标。
/// 每个关键字各自绑定一个参数、各自一条 OR 条件，关键字之间由 `filter.join(" and ")` 取 AND；
/// 事件子查询必须保留 failure 限定。拆词 / 小写 / `!` 转义统一走 `robotech::keyword::like_patterns`。
fn push_group_keyword_filter(
    filter: &mut Vec<String>,
    vals: &mut Vec<sea_orm::Value>,
    keyword: &str,
) {
    for pattern in robotech::keyword::like_patterns(keyword) {
        vals.push(pattern.into());
        let n = vals.len();
        filter.push(format!(
            "(lower(g.code) like ${n} escape '!' \
              or coalesce(lower(g.normalized_reason),'') like ${n} escape '!' \
              or coalesce(lower(g.last_detail),'') like ${n} escape '!' \
              or exists (select 1 from syn_delivery_log l where l.group_id=g.id \
                  and l.event_kind='failure' and (coalesce(lower(l.record_key),'') like ${n} escape '!' \
                  or cast(l.source_partition as text) like ${n} escape '!' \
                  or cast(l.source_offset as text) like ${n} escape '!')))"
        ));
    }
}

fn push_instance_keyword_filter(
    filter: &mut Vec<String>,
    vals: &mut Vec<sea_orm::Value>,
    keyword: &str,
) {
    for pattern in robotech::keyword::like_patterns(keyword) {
        vals.push(pattern.into());
        let n = vals.len();
        filter.push(format!(
            "(lower(i.instance_key) like ${n} escape '!' \
              or coalesce(lower(i.record_key),'') like ${n} escape '!')"
        ));
    }
}

fn push_run_keyword_filter(
    filter: &mut Vec<String>,
    vals: &mut Vec<sea_orm::Value>,
    keyword: &str,
) {
    for pattern in robotech::keyword::like_patterns(keyword) {
        vals.push(pattern.into());
        let n = vals.len();
        filter.push(format!(
            "(lower(r.topic) like ${n} escape '!' \
              or lower(r.source_name) like ${n} escape '!' \
              or coalesce(lower(r.error_detail),'') like ${n} escape '!')"
        ));
    }
}

fn push_eq<T: Into<sea_orm::Value>>(
    filter: &mut Vec<String>,
    vals: &mut Vec<sea_orm::Value>,
    col: &str,
    value: Option<T>,
) {
    if let Some(value) = value {
        vals.push(value.into());
        filter.push(format!("{col} = ${}", vals.len()));
    }
}

/// 恢复状态支持逗号分隔的多值；逐项过固定枚举白名单，每个值单独绑定。
/// `col` 只允许调用方传代码中的固定列表达式，绝不来自请求。
fn push_recovery_filter(
    filter: &mut Vec<String>,
    vals: &mut Vec<sea_orm::Value>,
    col: &str,
    raw: Option<&str>,
    allowed: &[&str],
) -> Result<(), SvcError> {
    let Some(raw) = raw else { return Ok(()) };
    let states = parse_recovery_states(raw, allowed)?;
    let mut placeholders = Vec::with_capacity(states.len());
    for state in states {
        vals.push(state.into());
        placeholders.push(format!("${}", vals.len()));
    }
    filter.push(format!("{col} in ({})", placeholders.join(",")));
    Ok(())
}

fn parse_recovery_states<'a>(raw: &'a str, allowed: &[&str]) -> Result<Vec<&'a str>, SvcError> {
    let mut states = Vec::new();
    for item in raw.split(',') {
        let state = item.trim();
        if state.is_empty() {
            return Err(runtime("recoveryState 不能包含空状态"));
        }
        if !allowed.contains(&state) {
            return Err(runtime(format!("非法恢复状态: {state}")));
        }
        if !states.contains(&state) {
            states.push(state);
        }
    }
    Ok(states)
}

fn u64(v: i64) -> U64 {
    U64::from(v.max(0) as u64)
}
fn opt_u64(v: Option<i64>) -> Option<U64> {
    v.map(u64)
}

fn group_vo(r: &sea_orm::QueryResult) -> Result<SynErrorGroupVo, DbErr> {
    Ok(SynErrorGroupVo {
        id: u64(r.try_get("", "id")?),
        scope: r.try_get("", "scope")?,
        task_id: opt_u64(r.try_get("", "task_id")?),
        task_name: r.try_get("", "task_name")?,
        source_id: opt_u64(r.try_get("", "source_id")?),
        source_name: r.try_get("", "source_name")?,
        topic: r.try_get("", "topic")?,
        stage: r.try_get("", "stage")?,
        code: r.try_get("", "code")?,
        error_family: r.try_get("", "error_family")?,
        normalized_reason: r.try_get("", "normalized_reason")?,
        fingerprint: r.try_get("", "fingerprint")?,
        first_seen_ms: u64(r.try_get("", "first_seen_ms")?),
        last_seen_ms: u64(r.try_get("", "last_seen_ms")?),
        last_success_ms: opt_u64(r.try_get("", "last_success_ms")?),
        event_count: u64(r.try_get("", "event_count")?),
        instance_count: u64(r.try_get("", "instance_count")?),
        recovered_count: u64(r.try_get("", "recovered_count")?),
        unrecovered_count: u64(r.try_get("", "unrecovered_count")?),
        uncorrelatable_count: u64(r.try_get("", "uncorrelatable_count")?),
        unknown_count: u64(r.try_get("", "unknown_count")?),
        recovery_state: r.try_get("", "recovery_state")?,
        last_detail: r.try_get("", "last_detail")?,
        severity: r.try_get("", "severity")?,
        last_log_id: opt_u64(r.try_get("", "last_log_id")?),
        last_source_run_id: opt_u64(r.try_get("", "last_source_run_id")?),
        evidence_complete: r.try_get("", "evidence_complete")?,
    })
}

fn all_verdict(v: &str) -> Result<i16, SvcError> {
    match v.to_ascii_lowercase().as_str() {
        "success" => Ok(0),
        "skip" => Ok(1),
        "fatal" => Ok(2),
        "retriable" => Ok(3),
        _ => Err(runtime(format!("非法结论: {v}"))),
    }
}

fn failure_verdict(v: &str) -> Result<i16, SvcError> {
    match all_verdict(v)? {
        v @ (2 | 3) => Ok(v),
        _ => Err(runtime("失败事件仅支持 verdict=fatal/retriable")),
    }
}

fn verdict_name(v: i16) -> String {
    match v {
        0 => "success",
        1 => "skip",
        2 => "fatal",
        3 => "retriable",
        _ => "unknown",
    }
    .to_string()
}

fn instance_vo(r: &sea_orm::QueryResult, in_group: bool) -> Result<SynErrorInstanceVo, DbErr> {
    let recovery_state = if in_group {
        r.try_get::<String>("", "recovery_state")?
    } else {
        r.try_get::<String>("", "recovery_state")?
    };
    let recovered_ms: Option<i64> = r.try_get("", "recovered_ms")?;
    Ok(SynErrorInstanceVo {
        id: u64(r.try_get("", "id")?),
        group_id: if in_group {
            opt_u64(Some(r.try_get::<i64>("", "group_id")?))
        } else {
            None
        },
        task_id: u64(r.try_get("", "task_id")?),
        task_name: r.try_get("", "task_name")?,
        instance_key: r.try_get("", "instance_key")?,
        record_key: r.try_get("", "record_key")?,
        topic: r.try_get("", "topic")?,
        source_id: opt_u64(r.try_get("", "source_id")?),
        correlatable: r.try_get("", "correlatable")?,
        recovery_state,
        first_failure_ms: u64(r.try_get("", "first_failure_ms")?),
        last_failure_ms: u64(r.try_get("", "last_failure_ms")?),
        failure_count: u64(if in_group {
            r.try_get::<i64>("", "total_failure_count")?
        } else {
            r.try_get::<i64>("", "failure_count")?
        }),
        group_failure_count: if in_group {
            Some(u64(r.try_get::<i64>("", "failure_count")?))
        } else {
            None
        },
        recovered_ms: opt_u64(recovered_ms),
        recovery_idem_id: opt_u64(r.try_get("", "recovery_idem_id")?),
        recovery_verdict: r
            .try_get::<Option<i16>>("", "recovery_verdict")?
            .map(verdict_name),
        recovery_code: r.try_get("", "recovery_code")?,
        evidence_complete: if in_group {
            r.try_get("", "evidence_complete")?
        } else {
            r.try_get("", "evidence_complete")?
        },
    })
}

fn event_vo(r: &sea_orm::QueryResult) -> Result<SynErrorEventVo, DbErr> {
    let verdict: i16 = r.try_get("", "verdict")?;
    Ok(SynErrorEventVo {
        id: u64(r.try_get("", "id")?),
        group_id: opt_u64(r.try_get("", "group_id")?),
        instance_id: opt_u64(r.try_get("", "instance_id")?),
        task_id: u64(r.try_get("", "task_id")?),
        task_name: r.try_get("", "task_name")?,
        task_version: r.try_get("", "task_version")?,
        topic: r.try_get("", "topic")?,
        record_key: r.try_get("", "record_key")?,
        source_type: r.try_get("", "source_type")?,
        source_id: opt_u64(r.try_get("", "source_id")?),
        source_run_id: opt_u64(r.try_get("", "source_run_id")?),
        source_partition: r.try_get("", "source_partition")?,
        source_offset: r.try_get("", "source_offset")?,
        kafka_timestamp_ms: opt_u64(r.try_get("", "kafka_timestamp_ms")?),
        source_cursor: r.try_get("", "source_cursor")?,
        event_kind: r.try_get("", "event_kind")?,
        verdict: verdict_name(verdict),
        code: r.try_get("", "code")?,
        stage: r.try_get("", "stage")?,
        error_family: r.try_get("", "error_family")?,
        op: r.try_get("", "op")?,
        http_status: r
            .try_get::<Option<i16>>("", "http_status")?
            .and_then(|v| u16::try_from(v).ok()),
        latency_ms: u64(r.try_get::<i32>("", "latency_ms")? as i64),
        detail: r.try_get("", "detail")?,
        raw_record: r.try_get("", "raw_record")?,
        request_method: r.try_get("", "request_method")?,
        request_url: r.try_get("", "request_url")?,
        request_body: r.try_get("", "request_body")?,
        response_body: r.try_get("", "response_body")?,
        raw_record_truncated: r.try_get("", "raw_record_truncated")?,
        request_truncated: r.try_get("", "request_truncated")?,
        response_truncated: r.try_get("", "response_truncated")?,
        detail_truncated: r.try_get("", "detail_truncated")?,
        idem_id: opt_u64(r.try_get("", "idem_id")?),
        evidence_complete: r.try_get("", "evidence_complete")?,
        create_ms: u64(r.try_get("", "create_ms")?),
    })
}

fn run_vo(r: &sea_orm::QueryResult) -> Result<SynSourceRunVo, DbErr> {
    Ok(SynSourceRunVo {
        id: u64(r.try_get("", "id")?),
        source_id: u64(r.try_get("", "source_id")?),
        source_name: r.try_get("", "source_name")?,
        topic: r.try_get("", "topic")?,
        run_type: r.try_get("", "run_type")?,
        status: r.try_get("", "status")?,
        started_ms: u64(r.try_get("", "started_ms")?),
        finished_ms: opt_u64(r.try_get("", "finished_ms")?),
        duration_ms: u64(r.try_get("", "duration_ms")?),
        rows_fetched: u64(r.try_get("", "rows_fetched")?),
        rows_advanced: u64(r.try_get("", "rows_advanced")?),
        success_count: u64(r.try_get("", "success_count")?),
        skip_count: u64(r.try_get("", "skip_count")?),
        fatal_count: u64(r.try_get("", "fatal_count")?),
        retriable_count: u64(r.try_get("", "retriable_count")?),
        position_before: r.try_get("", "position_before")?,
        position_after: r.try_get("", "position_after")?,
        error_code: r.try_get("", "error_code")?,
        error_family: r.try_get("", "error_family")?,
        error_detail: r.try_get("", "error_detail")?,
        group_id: opt_u64(r.try_get("", "group_id")?),
        evidence_complete: r.try_get("", "evidence_complete")?,
        create_ms: u64(r.try_get("", "create_ms")?),
    })
}

#[cfg(test)]
mod tests {
    use super::{
        GROUP_RECOVERY_STATES, GROUP_SORT, INSTANCE_RECOVERY_STATES, INSTANCE_SORT, RUN_SORT,
        order_clause,
        order_clause_with_record_key, page_bounds, parse_recovery_states,
        push_group_keyword_filter, push_instance_keyword_filter, push_recovery_filter,
        push_run_keyword_filter, push_time_range, with_optional_filters,
    };
    use robotech::svc::SvcError;

    #[test]
    fn negative_database_ids_must_not_be_used_for_vo_ids() {
        // 当前 VO 辅助函数会把负 i64 钳成 0；历史主键因此必须为正，不能用负数哈希。
        assert_eq!(super::u64(-1).value(), 0);
    }

    #[test]
    fn recovery_multi_state_is_whitelisted_and_deduplicated() {
        let states = parse_recovery_states(
            " uncorrelatable, unknown,uncorrelatable ",
            GROUP_RECOVERY_STATES,
        )
        .unwrap();
        assert_eq!(states, vec!["uncorrelatable", "unknown"]);
        assert!(parse_recovery_states("uncorrelatable,unknown", INSTANCE_RECOVERY_STATES).is_ok());
        assert!(parse_recovery_states("mixed", GROUP_RECOVERY_STATES).is_ok());
        assert!(parse_recovery_states("mixed", INSTANCE_RECOVERY_STATES).is_err());
        assert!(parse_recovery_states("unknown,drop table x", GROUP_RECOVERY_STATES).is_err());
        assert!(parse_recovery_states("unknown,", GROUP_RECOVERY_STATES).is_err());
    }

    #[test]
    fn recovery_filter_uses_bound_in_values_after_existing_filters() {
        let mut filter = vec!["g.task_id = $1".to_string()];
        let mut values = vec![1_i64.into()];
        push_recovery_filter(
            &mut filter,
            &mut values,
            "g.recovery_state",
            Some("uncorrelatable,unknown"),
            GROUP_RECOVERY_STATES,
        )
        .unwrap();
        assert_eq!(filter[1], "g.recovery_state in ($2,$3)");
        assert_eq!(values.len(), 3);
    }

    #[test]
    fn group_instance_record_key_orders_from_instance_table() {
        let sql = order_clause_with_record_key(
            Some("record_key:asc".into()),
            INSTANCE_SORT,
            "gi",
            "last_failure_ms",
            "instance_id",
            "i",
        )
        .unwrap();
        assert!(sql.starts_with("i.record_key asc"), "{sql}");
        assert!(sql.ends_with("gi.instance_id desc"), "{sql}");
    }

    #[test]
    fn composite_column_sort_fields_are_accepted() {
        assert_eq!(
            order_clause(Some("code:asc,normalized_reason:asc".into()), GROUP_SORT, "g", "last_seen_ms", "id").unwrap(),
            "g.code asc, g.normalized_reason asc, g.id desc"
        );
        assert_eq!(
            order_clause(
                Some("success_count:asc,skip_count:asc,fatal_count:asc,retriable_count:asc".into()),
                RUN_SORT,
                "r",
                "started_ms",
                "id",
            )
            .unwrap(),
            "r.success_count asc, r.skip_count asc, r.fatal_count asc, r.retriable_count asc, r.id desc"
        );
        let sql = order_clause_with_record_key(
            Some("record_key:asc,instance_key:asc".into()),
            INSTANCE_SORT,
            "gi",
            "last_failure_ms",
            "instance_id",
            "i",
        )
        .unwrap();
        assert_eq!(sql, "i.record_key asc, i.instance_key asc, gi.instance_id desc");
    }

    #[test]
    fn rejects_unknown_sort_instead_of_concatenating_it() {
        let err = order_clause(
            Some("last_seen_ms desc; drop table x".into()),
            &["last_seen_ms"],
            "g",
            "last_seen_ms",
            "id",
        )
        .unwrap_err();
        assert!(err.to_string().contains("非法排序字段"));
    }

    #[test]
    fn stable_tiebreaker_is_appended() {
        let sql = order_clause(None, &["last_seen_ms"], "g", "last_seen_ms", "id").unwrap();
        assert_eq!(sql, "g.last_seen_ms desc, g.id desc");
    }

    #[test]
    fn like_keywords_escape_wildcards_and_declare_escape_char() {
        assert_eq!(robotech::keyword::like_pattern("100%"), "%100!%%");
        assert_eq!(robotech::keyword::like_pattern("a_b"), "%a!_b%");
        assert_eq!(robotech::keyword::like_pattern("!x"), "%!!x%");
        assert_eq!(robotech::keyword::like_pattern("a!%_b"), "%a!!!%!_b%");
        assert_eq!(robotech::keyword::like_pattern("ABC"), "%abc%");

        let mut group = Vec::new();
        let mut group_values = Vec::new();
        push_group_keyword_filter(&mut group, &mut group_values, "100%");
        assert_eq!(group_values.len(), 1);
        assert_eq!(group[0].matches("escape '!'").count(), 6);

        let mut instance = Vec::new();
        let mut instance_values = Vec::new();
        push_instance_keyword_filter(&mut instance, &mut instance_values, "a_b");
        assert_eq!(instance[0].matches("escape '!'").count(), 2);

        let mut run = Vec::new();
        let mut run_values = Vec::new();
        push_run_keyword_filter(&mut run, &mut run_values, "a_b");
        assert_eq!(run[0].matches("escape '!'").count(), 3);

        // 多关键字：拆成多条 AND 条件，各自绑定独立的占位符
        let mut multi = Vec::new();
        let mut multi_values = Vec::new();
        push_group_keyword_filter(&mut multi, &mut multi_values, "TIMEOUT 138");
        assert_eq!(multi.len(), 2);
        assert_eq!(multi_values.len(), 2);
        assert!(multi[0].contains("$1 escape '!'"));
        assert!(multi[1].contains("$2 escape '!'"));

        for values in [&group_values, &instance_values, &run_values] {
            let sea_orm::Value::String(Some(pattern)) = &values[0] else {
                panic!("keyword 必须绑定为字符串")
            };
            assert!(pattern.starts_with('%') && pattern.ends_with('%'));
        }
    }

    #[test]
    fn group_keyword_searches_error_facts_and_failure_coordinates() {
        let mut filter = Vec::new();
        let mut values = Vec::new();
        push_group_keyword_filter(&mut filter, &mut values, "TIMEOUT");
        assert_eq!(values.len(), 1, "同一关键字只绑定一次");
        let sql = &filter[0];
        for expected in [
            "lower(g.code) like $1 escape '!'",
            "coalesce(lower(g.normalized_reason),'') like $1 escape '!'",
            "coalesce(lower(g.last_detail),'') like $1 escape '!'",
            "coalesce(lower(l.record_key),'') like $1 escape '!'",
            "cast(l.source_partition as text) like $1 escape '!'",
            "cast(l.source_offset as text) like $1 escape '!'",
            "l.event_kind='failure'",
        ] {
            assert!(sql.contains(expected), "缺少 {expected}: {sql}");
        }
        assert_eq!(sql.matches(" or ").count(), 5, "各搜索域必须是 OR: {sql}");
    }

    #[test]
    fn group_instance_default_has_no_time_predicate_but_global_keeps_window() {
        let mut group_filter = Vec::new();
        let mut group_values = Vec::new();
        push_time_range(
            &mut group_filter,
            &mut group_values,
            "gi.last_failure_ms",
            None,
            None,
            false,
        )
        .unwrap();
        assert!(group_filter.is_empty());
        assert!(group_values.is_empty());
        assert_eq!(
            with_optional_filters("syn_error_group_instance gi", &group_filter),
            "syn_error_group_instance gi"
        );

        // 显式时间仍先绑定为 $1/$2，随后 group_id 为 $3，所有占位符按值顺序生成。
        let mut explicit_filter = Vec::new();
        let mut explicit_values = Vec::new();
        push_time_range(
            &mut explicit_filter,
            &mut explicit_values,
            "gi.last_failure_ms",
            Some(1_000),
            Some(2_000),
            false,
        )
        .unwrap();
        explicit_values.push(7_i64.into());
        let gid_at = explicit_values.len();
        explicit_filter.push(format!("gi.group_id = ${gid_at}"));
        assert_eq!(
            explicit_filter[0],
            "gi.last_failure_ms >= $1 and gi.last_failure_ms <= $2"
        );
        assert_eq!(explicit_filter[1], "gi.group_id = $3");
        assert_eq!(explicit_values.len(), 3);
        assert!(
            push_time_range(
                &mut Vec::new(),
                &mut Vec::new(),
                "gi.last_failure_ms",
                Some(0),
                None,
                false,
            )
            .is_ok()
        );
        assert!(
            push_time_range(
                &mut Vec::new(),
                &mut Vec::new(),
                "gi.last_failure_ms",
                Some(0),
                Some(91 * 86_400_000),
                false,
            )
            .is_err()
        );

        let mut global_filter = Vec::new();
        let mut global_values = Vec::new();
        push_time_range(
            &mut global_filter,
            &mut global_values,
            "i.last_failure_ms",
            None,
            None,
            true,
        )
        .unwrap();
        assert_eq!(global_filter.len(), 1);
        assert!(global_filter[0].starts_with("i.last_failure_ms >= $1"));
        assert_eq!(global_values.len(), 2);
    }

    #[test]
    fn page_bounds_are_checked_and_never_negative() {
        assert_eq!(page_bounds(1, 20).unwrap(), (20, 0));
        assert_eq!(page_bounds(3, 20).unwrap(), (20, 40));
        assert_eq!(page_bounds(0, 0).unwrap(), (1, 0));

        for (page, size) in [(u64::MAX, 20), (u64::MAX, u64::MAX), (1, u64::MAX)] {
            let err = page_bounds(page, size).unwrap_err();
            assert!(
                matches!(err, SvcError::Validation(_)),
                "应返回参数错误: {err}"
            );
        }
        // i64 能表示的最大 offset 必须原样转换，不能截断或变负。
        let size = 1;
        let page = i64::MAX as u64 + 1;
        assert_eq!(page_bounds(page, size).unwrap(), (1, i64::MAX));
    }
}
