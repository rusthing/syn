//! # 错误分析只读查询 DTO
//!
//! 所有时间均为毫秒时间戳。新聚合查询未传时间边界时默认最近 30 天，
//! 单次查询最多覆盖 90 天；旧投递/幂等接口不套用这个默认窗口，以保持兼容。

use robotech::api::U64;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// 聚合查询在完全未传时间边界时的默认窗口：30 天。
pub const DEFAULT_ANALYSIS_WINDOW_MS: i64 = 30 * 86_400_000;
/// 单次聚合查询允许的最大窗口：90 天（FR-8）。
pub const MAX_ANALYSIS_WINDOW_MS: i64 = 90 * 86_400_000;

fn page_num(v: Option<u64>) -> u64 {
    v.filter(|n| *n > 0).unwrap_or(1)
}
fn page_size(v: Option<u64>) -> u64 {
    v.filter(|n| *n > 0).unwrap_or(20).min(200)
}
fn order_by(v: &Option<String>) -> Option<String> {
    v.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// 解析查询时间窗：
/// - 两端都未传：以 `now_ms` 为终点取最近 30 天；
/// - 只传 end：以 end 为终点取最近 30 天；
/// - 只传 start：以 `now_ms` 为终点；若 start 过早（包括 0），夹到最近 90 天；
/// - 两端都传：必须 start <= end，且跨度不得超过 90 天。
///
/// `now_ms` 与显式边界都必须是非负毫秒时间戳。使用饱和减法避免极端时间戳溢出，
/// 任何返回窗口都满足 `end - start <= MAX_ANALYSIS_WINDOW_MS`。
pub fn analysis_range(
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    now_ms: i64,
) -> Result<(i64, i64), String> {
    if now_ms < 0 {
        return Err("当前时间不能为负数".to_string());
    }
    if start_ms.is_some_and(|v| v < 0) || end_ms.is_some_and(|v| v < 0) {
        return Err("startMs/endMs 不能为负数".to_string());
    }

    let end = end_ms.unwrap_or(now_ms);
    let start = match (start_ms, end_ms) {
        (None, None | Some(_)) => end.saturating_sub(DEFAULT_ANALYSIS_WINDOW_MS),
        (Some(start), None) => start.max(end.saturating_sub(MAX_ANALYSIS_WINDOW_MS)),
        (Some(start), Some(_)) => start,
    };

    if start > end {
        return Err("startMs 不能大于 endMs".to_string());
    }
    if end.saturating_sub(start) > MAX_ANALYSIS_WINDOW_MS {
        return Err("单次查询时间范围不能超过 90 天，请缩小时间窗口".to_string());
    }
    Ok((start, end))
}

/// # 问题组分页/筛选
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema, IntoParams)]
#[serde(default, rename_all = "camelCase")]
pub struct SynErrorGroupQueryDto {
    /// 开始时间（含），按最近失败时间筛选
    pub start_ms: Option<i64>,
    /// 结束时间（含）
    pub end_ms: Option<i64>,
    /// `delivery` / `extract`
    pub scope: Option<String>,
    /// 任务 ID
    pub task_id: Option<U64>,
    /// 抽取源 ID
    pub source_id: Option<U64>,
    /// topic 精确匹配
    pub topic: Option<String>,
    /// 阶段
    pub stage: Option<String>,
    /// 错误码
    pub code: Option<String>,
    /// 错误族
    pub error_family: Option<String>,
    /// 恢复状态，支持逗号分隔多值（如 `uncorrelatable,unknown`）；
    /// 可选 `unrecovered/recovered/uncorrelatable/unknown/mixed`，逐项精确匹配
    pub recovery_state: Option<String>,
    /// 失败结论：fatal/retriable（EXISTS 失败事件）
    pub verdict: Option<String>,
    /// 记录键或 Kafka 坐标关键字（EXISTS 失败事件）
    pub keyword: Option<String>,
    /// 只看证据完整/不完整
    pub evidence_complete: Option<bool>,
    /// 记录键精确匹配（EXISTS）
    pub record_key: Option<String>,
    /// Kafka 分区精确匹配（EXISTS）
    pub source_partition: Option<i32>,
    /// Kafka offset 精确匹配（EXISTS）
    pub source_offset: Option<i64>,
    page_num: Option<u64>,
    page_size: Option<u64>,
    #[serde(rename = "_orderBy")]
    order_by: Option<String>,
}

impl SynErrorGroupQueryDto {
    pub fn page_num(&self) -> u64 {
        page_num(self.page_num)
    }
    pub fn page_size(&self) -> u64 {
        page_size(self.page_size)
    }
    pub fn order_by(&self) -> Option<String> {
        order_by(&self.order_by)
    }
}

/// # 组内实例分页/筛选；也用于实例列表
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema, IntoParams)]
#[serde(default, rename_all = "camelCase")]
pub struct SynErrorInstanceQueryDto {
    /// 问题组 ID；路径接口会强制覆盖
    pub group_id: Option<U64>,
    /// 开始时间（含），按最近失败时间筛选
    pub start_ms: Option<i64>,
    /// 结束时间（含）
    pub end_ms: Option<i64>,
    /// 任务 ID
    pub task_id: Option<U64>,
    /// 抽取源 ID
    pub source_id: Option<U64>,
    /// topic 精确匹配
    pub topic: Option<String>,
    /// 失败阶段精确匹配（EXISTS 失败事件）
    pub stage: Option<String>,
    /// 错误码精确匹配（EXISTS 失败事件）
    pub code: Option<String>,
    /// 错误族精确匹配（EXISTS 失败事件）
    pub error_family: Option<String>,
    /// 失败结论：fatal/retriable（EXISTS 失败事件）
    pub verdict: Option<String>,
    /// 恢复状态，支持逗号分隔多值（如 `uncorrelatable,unknown`）；
    /// 可选 `unrecovered/recovered/uncorrelatable/unknown`，逐项精确匹配
    pub recovery_state: Option<String>,
    /// 是否可按可靠键自动关联
    pub correlatable: Option<bool>,
    /// 原始记录键精确匹配
    pub record_key: Option<String>,
    /// Kafka 源分区精确匹配（EXISTS 失败事件）
    pub source_partition: Option<i32>,
    /// Kafka offset 精确匹配（EXISTS 失败事件）
    pub source_offset: Option<i64>,
    /// 关键字，匹配实例键/记录键
    pub keyword: Option<String>,
    /// 只看证据完整/不完整
    pub evidence_complete: Option<bool>,
    page_num: Option<u64>,
    page_size: Option<u64>,
    #[serde(rename = "_orderBy")]
    order_by: Option<String>,
}

impl SynErrorInstanceQueryDto {
    pub fn page_num(&self) -> u64 {
        page_num(self.page_num)
    }
    pub fn page_size(&self) -> u64 {
        page_size(self.page_size)
    }
    pub fn order_by(&self) -> Option<String> {
        order_by(&self.order_by)
    }
}

/// # 实例事件时间线
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema, IntoParams)]
#[serde(default, rename_all = "camelCase")]
pub struct SynErrorEventQueryDto {
    /// 开始时间（含）
    pub start_ms: Option<i64>,
    /// 结束时间（含）
    pub end_ms: Option<i64>,
    /// `failure` / `recovery`
    pub event_kind: Option<String>,
    /// 结论：success/skip/fatal/retriable
    pub verdict: Option<String>,
    page_num: Option<u64>,
    page_size: Option<u64>,
    #[serde(rename = "_orderBy")]
    order_by: Option<String>,
}

impl SynErrorEventQueryDto {
    pub fn page_num(&self) -> u64 {
        page_num(self.page_num)
    }
    pub fn page_size(&self) -> u64 {
        page_size(self.page_size)
    }
    /// 用户显式排序；默认正序由服务层处理，同毫秒以 ID 正序稳定排序
    pub fn order_by(&self) -> Option<String> {
        order_by(&self.order_by)
    }
}

/// # 抽取运行分页
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema, IntoParams)]
#[serde(default, rename_all = "camelCase")]
pub struct SynSourceRunQueryDto {
    /// 开始时间（含），按本轮开始时间筛选
    pub start_ms: Option<i64>,
    /// 结束时间（含）
    pub end_ms: Option<i64>,
    /// 抽取源 ID
    pub source_id: Option<U64>,
    /// 虚拟 topic
    pub topic: Option<String>,
    /// `success/failed/stalled/skipped/concurrent`
    pub status: Option<String>,
    /// 错误码
    pub error_code: Option<String>,
    /// 错误族
    pub error_family: Option<String>,
    /// 关键字，匹配错误摘要/topic/源名称
    pub keyword: Option<String>,
    page_num: Option<u64>,
    page_size: Option<u64>,
    #[serde(rename = "_orderBy")]
    order_by: Option<String>,
}

impl SynSourceRunQueryDto {
    pub fn page_num(&self) -> u64 {
        page_num(self.page_num)
    }
    pub fn page_size(&self) -> u64 {
        page_size(self.page_size)
    }
    pub fn order_by(&self) -> Option<String> {
        order_by(&self.order_by).or_else(|| Some("started_ms:desc".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_ANALYSIS_WINDOW_MS, MAX_ANALYSIS_WINDOW_MS, analysis_range};

    const NOW: i64 = 200 * 86_400_000;

    #[test]
    fn missing_or_end_only_boundaries_use_bounded_30_day_window() {
        assert_eq!(
            analysis_range(None, None, NOW).unwrap(),
            (NOW - DEFAULT_ANALYSIS_WINDOW_MS, NOW)
        );
        let end = 100 * 86_400_000;
        assert_eq!(
            analysis_range(None, Some(end), NOW).unwrap(),
            (end - DEFAULT_ANALYSIS_WINDOW_MS, end)
        );
        assert_eq!(
            analysis_range(None, Some(i64::MAX), NOW).unwrap(),
            (i64::MAX - DEFAULT_ANALYSIS_WINDOW_MS, i64::MAX)
        );
    }

    #[test]
    fn start_only_zero_is_clamped_to_90_days_before_now() {
        assert_eq!(
            analysis_range(Some(0), None, NOW).unwrap(),
            (NOW - MAX_ANALYSIS_WINDOW_MS, NOW)
        );
        let old = NOW - MAX_ANALYSIS_WINDOW_MS - 1;
        assert_eq!(
            analysis_range(Some(old), None, NOW).unwrap(),
            (NOW - MAX_ANALYSIS_WINDOW_MS, NOW)
        );
        let recent = NOW - DEFAULT_ANALYSIS_WINDOW_MS;
        assert_eq!(
            analysis_range(Some(recent), None, NOW).unwrap(),
            (recent, NOW)
        );
    }

    #[test]
    fn explicit_range_rejects_overflow_reversed_and_negative_boundaries() {
        assert!(analysis_range(Some(0), Some(MAX_ANALYSIS_WINDOW_MS + 1), NOW).is_err());
        assert!(analysis_range(Some(200), Some(100), NOW).is_err());
        assert!(analysis_range(Some(-1), None, NOW).is_err());
        assert!(analysis_range(None, Some(-1), NOW).is_err());
        assert!(analysis_range(None, None, -1).is_err());
        // 端点差值即使用 i64::MIN 附近的非法值也不能以溢出方式绕过校验。
        assert!(analysis_range(Some(0), Some(i64::MAX), NOW).is_err());
    }

    #[test]
    fn exactly_90_days_is_allowed() {
        let start = 1_000;
        let end = start + MAX_ANALYSIS_WINDOW_MS;
        assert_eq!(
            analysis_range(Some(start), Some(end), NOW).unwrap(),
            (start, end)
        );
    }
}
