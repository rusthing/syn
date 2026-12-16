//! `SeaORM` Entity（表 `syn_error_group_instance`）

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// # 问题组与数据实例的多对多关系
///
/// 同一可靠键可能因不同错误进入多个组。每个组单独维护恢复状态，
/// 这样某个键后续成功时，只把当前仍未恢复的组内关系标记恢复。
#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize, Default)]
#[sea_orm(table_name = "syn_error_group_instance")]
pub struct Model {
    /// 主键
    #[sea_orm(primary_key, auto_increment = false, unique)]
    pub id: i64,
    /// 问题组 ID
    pub group_id: i64,
    /// 数据实例 ID
    pub instance_id: i64,
    /// 任务 ID（便于按任务筛选）
    pub task_id: i64,
    /// 组内恢复状态：`unrecovered/recovered/uncorrelatable/unknown`
    pub recovery_state: String,
    /// 组内首次失败时间（毫秒）
    pub first_failure_ms: i64,
    /// 组内最近失败时间（毫秒）
    pub last_failure_ms: i64,
    /// 该实例在该组的失败事件数
    pub failure_count: i64,
    /// 最近一次组内恢复时间
    pub recovered_ms: Option<i64>,
    /// 恢复事件所在 delivery_log ID
    pub recovery_event_id: Option<i64>,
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
