//! `SeaORM` Entity（表 `syn_error_instance`）

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// # 受影响数据实例
///
/// 可靠键实例由 `(task_id, instance_key)` 唯一确定，可先后进入多个问题组；
/// 本表只保存实例的最新全局状态，组内状态在 [`super::syn_error_group_instance`]。
/// 无可靠键时每次事件使用独立 `instance_key`，且 `correlatable=false`。
#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize, Default)]
#[sea_orm(table_name = "syn_error_instance")]
pub struct Model {
    /// 主键
    #[sea_orm(primary_key, auto_increment = false, unique)]
    pub id: i64,
    /// 任务 ID
    pub task_id: i64,
    /// 任务名称快照
    pub task_name: String,
    /// 可靠键；无键时为 `event:{log_id}` 等每次事件独立值
    pub instance_key: String,
    /// 原始记录键；无可靠键或历史缺失时为空
    pub record_key: Option<String>,
    /// 来源 topic
    pub topic: Option<String>,
    /// 来源 ID（自拉链路可得时）
    pub source_id: Option<i64>,
    /// 是否可按同任务同可靠键关联后续 success/skip
    pub correlatable: bool,
    /// `unrecovered/recovered/uncorrelatable/unknown`
    pub recovery_state: String,
    /// 首次失败时间（毫秒）
    pub first_failure_ms: i64,
    /// 最近失败时间（毫秒）
    pub last_failure_ms: i64,
    /// 累计失败事件数
    pub failure_count: i64,
    /// 最近失败问题组；不是实例的唯一归属组
    pub last_group_id: Option<i64>,
    /// 最近失败日志 ID
    pub last_log_id: Option<i64>,
    /// 最近一次恢复时间；重新失败时清空，历史恢复仍在 recovery 事件中
    pub recovered_ms: Option<i64>,
    /// 恢复所依据的幂等台账 ID
    pub recovery_idem_id: Option<i64>,
    /// 恢复结论：success/skip 对应的数值
    pub recovery_verdict: Option<i16>,
    /// 恢复分类码
    pub recovery_code: Option<String>,
    /// 是否具备完整证据；历史实例为 false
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
