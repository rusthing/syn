//! # 同步任务 DTO

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use validator::Validate;

/// # 保存任务（新增与修改共用）
///
/// 任务的索引列都从 `spec` 派生：`spec.topic → topic`、`spec.sort_order → sort_order`、
/// `spec.enabled → enabled`、`spec.exclusive → exclusive`。身份只有主键 `id`
/// （新增时由 idworker 生成），人读的名字就是 `name`，没有第二套编码。
///
/// 只提交一份规则、由服务端拆列，是为了避免「同一件事填两个地方」：
/// 若让调用方同时传 `topic` 和 `spec.topic`，两者不一致时行为就取决于读取顺序。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Validate)]
#[serde(rename_all = "camelCase")]
pub struct SynTaskSaveDto {
    /// 名称
    #[validate(length(min = 1, max = 100, message = "名称长度需在 1..=100 之间"))]
    pub name: String,
    /// 备注
    #[validate(length(max = 500, message = "备注最长 500 字"))]
    pub remark: Option<String>,
    /// 五段规则（JSONB 原样）
    pub spec: serde_json::Value,
}

/// # 启停任务
///
/// 单独一个接口而不是复用保存：停用只影响匹配，不动规则、不产生新版本。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SynTaskEnabledDto {
    /// 是否启用
    pub enabled: bool,
}

/// # 任务列表查询
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct SynTaskQueryDto {
    /// 关键字，匹配 `name` / `topic`
    pub keyword: Option<String>,
    /// 按 topic 精确筛
    pub topic: Option<String>,
    /// 按启用状态筛
    pub enabled: Option<bool>,
    /// 页码，从 1 开始
    pub page_num: Option<u64>,
    /// 每页条数
    pub page_size: Option<u64>,
    /// 排序，`列名:asc|desc`；缺省按下述默认排序
    #[serde(rename = "_orderBy")]
    pub order_by: Option<String>,
}

impl SynTaskQueryDto {
    /// 排序表达式，缺省 sort_order:asc,id:asc
    pub fn order_by(&self) -> Option<String> {
        self.order_by
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| Some("sort_order:asc,id:asc".to_string()))
    }

    /// 页码，缺省 1
    pub fn page_num(&self) -> u64 {
        self.page_num.filter(|n| *n > 0).unwrap_or(1)
    }

    /// 每页条数，缺省 20，上限 500（列表页不需要一次拉全表）
    pub fn page_size(&self) -> u64 {
        self.page_size.filter(|n| *n > 0).unwrap_or(20).min(500)
    }
}
