//! `SeaORM` Entity（表 `syn_source_run`）

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// # 数据抽取运行历史
///
/// 每轮手动或调度抽取一行，覆盖成功、取数失败、投递受阻、跳过和中断返回。
/// `syn_cursor.last_error` 仍保留最新摘要，本表保存可追溯的多次运行。
#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize, Default)]
#[sea_orm(table_name = "syn_source_run")]
pub struct Model {
    /// 主键
    #[sea_orm(primary_key, auto_increment = false, unique)]
    pub id: i64,
    /// 抽取源 ID（弱引用）
    pub source_id: i64,
    /// 抽取源名称快照
    pub source_name: String,
    /// 虚拟 topic
    pub topic: String,
    /// `sql_cursor/sql_snapshot/http`
    pub run_type: String,
    /// `success/failed/stalled/skipped/concurrent`
    pub status: String,
    /// 本轮开始时间（毫秒）
    pub started_ms: i64,
    /// 本轮结束时间（毫秒）；未正常结束可为空
    pub finished_ms: Option<i64>,
    /// 耗时（毫秒）
    pub duration_ms: i64,
    /// 取到的行数
    pub rows_fetched: i64,
    /// 实际越过水位的行数
    pub rows_advanced: i64,
    /// success 结论数
    pub success_count: i64,
    /// skip 结论数
    pub skip_count: i64,
    /// fatal 结论数
    pub fatal_count: i64,
    /// retriable 结论数
    pub retriable_count: i64,
    /// 运行前水位
    #[sea_orm(column_type = "Text")]
    pub position_before: Option<String>,
    /// 运行后水位；并发未推进时为空
    #[sea_orm(column_type = "Text")]
    pub position_after: Option<String>,
    /// 错误码
    pub error_code: Option<String>,
    /// 错误族
    pub error_family: Option<String>,
    /// 完整错误/受阻摘要
    #[sea_orm(column_type = "Text")]
    pub error_detail: Option<String>,
    /// 对应抽取问题组
    pub group_id: Option<i64>,
    /// 证据是否完整
    pub evidence_complete: bool,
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
