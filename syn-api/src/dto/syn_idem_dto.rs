//! # 幂等台账 DTO
//!
//! 只读：这张表由执行器在带 `X-Idempotency-Key` 的请求里写，控制台只看不写。

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// # 幂等台账查询
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct SynIdemQueryDto {
    /// 关键字，匹配 `idem_key` / 任务名称
    pub keyword: Option<String>,
    /// 按任务名称精确筛
    pub task_name: Option<String>,
    /// 页码，从 1 开始
    pub page_num: Option<u64>,
    /// 每页条数
    pub page_size: Option<u64>,
    /// 排序，`列名:asc|desc`；缺省按下述默认排序
    #[serde(rename = "_orderBy")]
    pub order_by: Option<String>,
}

impl SynIdemQueryDto {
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
}
