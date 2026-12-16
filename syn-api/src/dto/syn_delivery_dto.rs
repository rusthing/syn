//! # 投递记录查询
//!
//! 只读。列表是 `syn_idem`（成功/跳过的幂等台账）与 `syn_delivery_log`
//! （失败/重试的投递明细）的并集，见 `vo/syn_delivery_vo.rs` 的口径表。

use robotech::api::U64;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// # 投递记录查询
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct SynDeliveryQueryDto {
    /// 关键字，匹配记录键 / 分类码（两张表都匹配）
    pub keyword: Option<String>,
    /// 按任务名称精确筛
    pub task_name: Option<String>,
    /// 任务 ID 精确筛
    pub task_id: Option<U64>,
    /// 抽取源 ID 精确筛（台账行无来源，不命中）
    pub source_id: Option<U64>,
    /// 失败阶段精确筛；台账行阶段为 verdict
    pub stage: Option<String>,
    /// 分类码精确筛（与 keyword 的模糊匹配不同）
    pub code: Option<String>,
    /// 错误族精确筛；历史失败为 legacy，台账行为空
    pub error_family: Option<String>,
    /// 开始时间（含），按行创建时间；不传则不限制，保持旧接口默认行为
    pub start_ms: Option<i64>,
    /// 结束时间（含）
    pub end_ms: Option<i64>,
    /// Kafka 源分区精确筛；NULL 坐标不会被当作 0
    pub source_partition: Option<i32>,
    /// Kafka offset 精确筛
    pub source_offset: Option<i64>,
    /// 可靠记录键精确筛
    pub record_key: Option<String>,
    /// 只看证据完整/不完整；台账行不参与该筛选
    pub evidence_complete: Option<bool>,
    /// 按结论筛：`success` / `skip` / `fatal` / `retriable`
    pub verdict: Option<String>,
    /// 页码，从 1 开始
    pub page_num: Option<u64>,
    /// 每页条数
    pub page_size: Option<u64>,
    /// 排序，`列名:asc|desc`；缺省按下述默认排序
    #[serde(rename = "_orderBy")]
    pub order_by: Option<String>,
}

impl SynDeliveryQueryDto {
    /// 排序表达式，缺省 create_ms:desc
    pub fn order_by(&self) -> Option<String> {
        self.order_by
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| Some("create_ms:desc".to_string()))
    }

    /// 页码，缺省 1
    pub fn page_num(&self) -> u64 {
        self.page_num.filter(|n| *n > 0).unwrap_or(1)
    }

    /// 每页条数，缺省 20，上限 500
    pub fn page_size(&self) -> u64 {
        self.page_size.filter(|n| *n > 0).unwrap_or(20).min(500)
    }

    /// 结论字符串归一成表里的 INT2；认不出来就忽略该条件（不报错、不查空）
    pub fn verdict_code(&self) -> Option<i16> {
        match self
            .verdict
            .as_deref()?
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "success" => Some(0),
            "skip" => Some(1),
            "fatal" => Some(2),
            "retriable" => Some(3),
            _ => None,
        }
    }
}
