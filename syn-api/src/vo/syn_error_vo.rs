//! # 错误分析只读 VO
//!
//! ID/时间戳使用 U64 字符串；可空字段在 JSON 中省略。列表不含完整原文与堆栈，
//! 只有单事件详情返回完整快照（仍受写入时的快照上限约束）。

use robotech::api::U64;
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;
use utoipa::ToSchema;

/// # 问题组列表/详情
#[skip_serializing_none]
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SynErrorGroupVo {
    pub id: U64,
    pub scope: String,
    pub task_id: Option<U64>,
    pub task_name: Option<String>,
    pub source_id: Option<U64>,
    pub source_name: Option<String>,
    pub topic: Option<String>,
    pub stage: String,
    pub code: String,
    pub error_family: String,
    pub normalized_reason: Option<String>,
    pub fingerprint: String,
    pub first_seen_ms: U64,
    pub last_seen_ms: U64,
    pub last_success_ms: Option<U64>,
    /// 失败事件次数（不是实例数）
    pub event_count: U64,
    /// 不同数据实例数
    pub instance_count: U64,
    pub recovered_count: U64,
    pub unrecovered_count: U64,
    pub uncorrelatable_count: U64,
    pub unknown_count: U64,
    pub recovery_state: String,
    pub last_detail: Option<String>,
    pub severity: String,
    pub last_log_id: Option<U64>,
    pub last_source_run_id: Option<U64>,
    pub evidence_complete: bool,
}

/// # 数据实例
#[skip_serializing_none]
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SynErrorInstanceVo {
    pub id: U64,
    /// 经组内实例接口返回时所在的组；全局实例详情可为空
    pub group_id: Option<U64>,
    pub task_id: U64,
    pub task_name: String,
    pub instance_key: String,
    pub record_key: Option<String>,
    pub topic: Option<String>,
    pub source_id: Option<U64>,
    pub correlatable: bool,
    /// 组内状态；全局实例详情返回实例最新状态
    pub recovery_state: String,
    pub first_failure_ms: U64,
    pub last_failure_ms: U64,
    pub failure_count: U64,
    /// 组内失败次数（有 group_id 时）
    pub group_failure_count: Option<U64>,
    pub recovered_ms: Option<U64>,
    pub recovery_idem_id: Option<U64>,
    pub recovery_verdict: Option<String>,
    pub recovery_code: Option<String>,
    pub evidence_complete: bool,
}

/// # 事件详情/时间线
#[skip_serializing_none]
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SynErrorEventVo {
    pub id: U64,
    pub group_id: Option<U64>,
    pub instance_id: Option<U64>,
    pub task_id: U64,
    pub task_name: String,
    pub task_version: Option<i32>,
    pub topic: Option<String>,
    pub record_key: Option<String>,
    pub source_type: Option<String>,
    pub source_id: Option<U64>,
    pub source_run_id: Option<U64>,
    pub source_partition: Option<i32>,
    pub source_offset: Option<i64>,
    pub kafka_timestamp_ms: Option<U64>,
    pub source_cursor: Option<String>,
    pub event_kind: String,
    pub verdict: String,
    pub code: String,
    pub stage: String,
    pub error_family: String,
    pub op: Option<String>,
    pub http_status: Option<u16>,
    pub latency_ms: U64,
    pub detail: Option<String>,
    pub raw_record: Option<String>,
    pub request_method: Option<String>,
    pub request_url: Option<String>,
    pub request_body: Option<String>,
    pub response_body: Option<String>,
    pub raw_record_truncated: bool,
    pub request_truncated: bool,
    pub response_truncated: bool,
    pub detail_truncated: bool,
    pub idem_id: Option<U64>,
    pub evidence_complete: bool,
    pub create_ms: U64,
}

/// # 抽取运行
#[skip_serializing_none]
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SynSourceRunVo {
    pub id: U64,
    pub source_id: U64,
    pub source_name: String,
    pub topic: String,
    pub run_type: String,
    pub status: String,
    pub started_ms: U64,
    pub finished_ms: Option<U64>,
    pub duration_ms: U64,
    pub rows_fetched: U64,
    pub rows_advanced: U64,
    pub success_count: U64,
    pub skip_count: U64,
    pub fatal_count: U64,
    pub retriable_count: U64,
    pub position_before: Option<String>,
    pub position_after: Option<String>,
    pub error_code: Option<String>,
    pub error_family: Option<String>,
    pub error_detail: Option<String>,
    pub group_id: Option<U64>,
    pub evidence_complete: bool,
    pub create_ms: U64,
}

/// # 高频问题
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SynErrorTopGroupVo {
    pub id: U64,
    pub task_name: Option<String>,
    pub source_name: Option<String>,
    pub topic: Option<String>,
    pub stage: String,
    pub code: String,
    pub error_family: String,
    pub last_detail: Option<String>,
    pub event_count: U64,
    pub instance_count: U64,
    pub unrecovered_count: U64,
    pub last_seen_ms: U64,
}

/// # 错误总览
///
/// `failureEvents24h` 严格指最近 24 小时 failure 事件；`unrecoveredGroups` 是
/// 当前状态为 `unrecovered/mixed/uncorrelatable/unknown` 的问题组数，即尚未全部
/// 恢复或无法判定恢复的组（全量当前状态，不受 24h 窗口限制）。
/// `affectedInstances24h` 是 24h 内有失败事件的不同实例数；`uncorrelatableInstances`
/// 与 `unknownInstances` 分开返回，“无法自动关联”卡片为两者之和。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SynErrorOverviewVo {
    pub unrecovered_groups: U64,
    pub failure_events_24h: U64,
    pub affected_instances_24h: U64,
    /// 当前未恢复的可靠键实例关系数（跨组求和，不是唯一键数）
    pub unrecovered_instances: U64,
    /// 当前已恢复实例关系数（跨组求和）
    pub recovered_instances: U64,
    /// 当前无法自动关联的实例关系数（跨组求和）
    pub uncorrelatable_instances: U64,
    /// 历史证据不足的实例关系数（跨组求和）
    pub unknown_instances: U64,
    /// 24h 内抽取运行失败/受阻次数
    pub source_failures_24h: U64,
    pub incomplete_evidence_groups: U64,
    pub top_groups: Vec<SynErrorTopGroupVo>,
    pub generated_ms: U64,
}
