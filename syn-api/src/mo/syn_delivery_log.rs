//! `SeaORM` Entity（表 `syn_delivery_log`）

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// # 投递/恢复事件明细
///
/// `event_kind=failure` 是 fatal / retriable 失败事实；`event_kind=recovery` 是
/// 同任务同可靠键后续 success/skip 的恢复证据。旧接口只投影 failure 行。
/// `task_id` 是弱引用，任务删除后历史明细仍可查；分析表同样不建跨表外键。
#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize, Default)]
#[sea_orm(table_name = "syn_delivery_log")]
pub struct Model {
    /// 主键
    #[sea_orm(primary_key, auto_increment = false, unique)]
    pub id: i64,
    /// 任务 ID（抽取级事件为 0 的旧约定不用于 source_run；本表始终对应任务）
    pub task_id: i64,
    /// 任务名称（落库时冗余）
    pub task_name: String,
    /// 记录来源 topic
    pub topic: String,
    /// 幂等/可靠记录键；自拉链路或缺失时为空
    pub record_key: Option<String>,
    /// 问题组 ID；未归并的历史/降级事件为空
    pub group_id: Option<i64>,
    /// 数据实例 ID；无法建立实例时为空
    pub instance_id: Option<i64>,
    /// 任务配置版本；历史缺失为空，不伪造
    pub task_version: Option<i32>,
    /// 来源类型：推送为 `kafka`，自拉为 `sql` / `http`；历史缺失为空
    pub source_type: Option<String>,
    /// 自拉抽取源 ID（可得时）
    pub source_id: Option<i64>,
    /// 本轮抽取运行 ID
    pub source_run_id: Option<i64>,
    /// Kafka 分区；请求头未提供时为空，绝不填 0
    pub source_partition: Option<i32>,
    /// Kafka offset；未提供时为空，绝不填 0
    pub source_offset: Option<i64>,
    /// Kafka 记录时间（毫秒），可得时保存
    pub kafka_timestamp_ms: Option<i64>,
    /// 自拉记录的主键/游标上下文（JSON 文本，可得时）
    #[sea_orm(column_type = "Text")]
    pub source_cursor: Option<String>,
    /// 稳定错误族；历史回填为 `legacy`
    pub error_family: String,
    /// 原始记录 JSON 文本；解析失败的推送报文可能为空
    #[sea_orm(column_type = "Text")]
    pub raw_record: Option<String>,
    /// 原始记录是否因快照上限被截断
    pub raw_record_truncated: bool,
    /// 实际请求方法
    pub request_method: Option<String>,
    /// 实际请求 URL（不含自制凭据；现有请求头不落库）
    #[sea_orm(column_type = "Text")]
    pub request_url: Option<String>,
    /// 请求体是否截断
    pub request_truncated: bool,
    /// 响应体是否截断
    pub response_truncated: bool,
    /// detail 是否截断；新失败 detail 默认完整保存
    pub detail_truncated: bool,
    /// 事件类型：`failure` / `recovery`
    pub event_kind: String,
    /// 恢复事件对应的 syn_idem ID
    pub idem_id: Option<i64>,
    /// 证据是否完整；历史回填为 false
    pub evidence_complete: bool,
    /// 结论：failure 为 fatal/retriable，recovery 为 success/skip，见 `SyncVerdict`
    pub verdict: i16,
    /// 分类码
    pub code: String,
    /// 得出结论的段；恢复事件为 `recovery`
    pub stage: String,
    /// 失败/恢复详情
    #[sea_orm(column_type = "Text")]
    pub detail: Option<String>,
    /// 变更操作：`c` / `r` / `u` / `d`
    pub op: Option<String>,
    /// 实际发出的请求体快照（映射后的 JSON）
    #[sea_orm(column_type = "Text")]
    pub request_body: Option<String>,
    /// 下游响应体快照
    #[sea_orm(column_type = "Text")]
    pub response_body: Option<String>,
    /// 下游 HTTP 状态码
    pub http_status: Option<i16>,
    /// 本任务执行耗时（毫秒）
    pub latency_ms: i32,
    /// 创建者
    pub creater_id: i64,
    /// 创建时间（毫秒）
    pub create_ms: i64,
    /// 更新者
    pub updater_id: i64,
    /// 更新时间（毫秒）
    pub update_ms: i64,
}

impl ActiveModelBehavior for ActiveModel {}
