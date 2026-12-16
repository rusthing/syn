//! `SeaORM` Entity（表 `syn_error_group`）

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// # 错误问题组
///
/// 按应用内的任务/抽取源、topic、阶段、错误码、错误族和归一化原因聚合。
/// `fingerprint` 唯一；计数分别保存失败事件数与受影响实例数，不能混用。
#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize, Default)]
#[sea_orm(table_name = "syn_error_group")]
pub struct Model {
    /// 主键
    #[sea_orm(primary_key, auto_increment = false, unique)]
    pub id: i64,
    /// `delivery`=任务投递；`extract`=数据抽取
    pub scope: String,
    /// 任务 ID；抽取问题为空（弱引用，不建外键）
    pub task_id: Option<i64>,
    /// 任务名称快照
    pub task_name: Option<String>,
    /// 抽取源 ID；投递问题可为空
    pub source_id: Option<i64>,
    /// 抽取源名称快照
    pub source_name: Option<String>,
    /// 真实或虚拟 topic
    pub topic: Option<String>,
    /// 失败阶段
    pub stage: String,
    /// 稳定错误码
    pub code: String,
    /// 稳定错误族；历史回填为 `legacy`
    pub error_family: String,
    /// 归一化原因，不含易变 ID/坐标/SQL 字面量
    #[sea_orm(column_type = "Text")]
    pub normalized_reason: Option<String>,
    /// 归并指纹，SHA-256 小写 hex
    pub fingerprint: String,
    /// 首次失败时间（毫秒）
    pub first_seen_ms: i64,
    /// 最近失败时间（毫秒）
    pub last_seen_ms: i64,
    /// 最近一次成功抽取时间；不用于推断单条投递已恢复
    pub last_success_ms: Option<i64>,
    /// 失败事件数
    pub event_count: i64,
    /// 受影响的不同实例数
    pub instance_count: i64,
    /// 当前组内已恢复的实例关系数
    pub recovered_count: i64,
    /// 当前组内未恢复的可靠键实例数
    pub unrecovered_count: i64,
    /// 无法自动关联恢复的实例关系数
    pub uncorrelatable_count: i64,
    /// 历史证据不足、无法判定恢复的实例关系数
    pub unknown_count: i64,
    /// 聚合恢复状态：`unrecovered/recovered/uncorrelatable/mixed/unknown`
    pub recovery_state: String,
    /// 最近错误摘要
    #[sea_orm(column_type = "Text")]
    pub last_detail: Option<String>,
    /// 严重程度：`error` / `fatal`
    pub severity: String,
    /// 最近一条失败日志 ID
    pub last_log_id: Option<i64>,
    /// 最近一次抽取运行 ID
    pub last_source_run_id: Option<i64>,
    /// 证据是否完整；历史回填为 false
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
