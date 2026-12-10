//! # 数据源连接清单 DTO
//!
//! 校验注解与 `model/create-table-pgsql.sql` 的列注释一一对应
//! （`@len` / `@range` / `@check`）。业务 DTO **不含审计四列**：由框架在落库时填。
//!
//! `url` 是唯一「表里有、DTO 里可选」的字段：新增必填，修改留空/None 表示保持原连接串。

use robotech::api::U64;
use serde::{Deserialize, Serialize};
use crate::DbEngine;
use utoipa::ToSchema;
use validator::Validate;

/// # 保存数据源（新增与修改共用）
///
/// `url` 含账号密码，只在写入时收；读接口一律不回显（见 `SynDatasourceVo`）。
/// 修改时 `url` 留空（`None` / 空串）表示不改连接串，其余字段照常更新。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Validate)]
#[serde(rename_all = "camelCase")]
pub struct SynDatasourceSaveDto {
    /// 数据源编码
    #[validate(length(min = 1, max = 64, message = "编码长度需在 1..=64 之间"))]
    pub code: String,
    /// 名称
    #[validate(length(min = 1, max = 100, message = "名称长度需在 1..=100 之间"))]
    pub name: String,
    /// 数据库引擎：`postgres` / `mysql` / `sqlite`；缺省按连接串 scheme 推断
    #[serde(default)]
    pub engine: Option<DbEngine>,
    /// 连接串（含账号密码）。新增必填；修改留空/None 表示保持原值
    #[validate(length(min = 1, max = 500, message = "连接串长度需在 1..=500 之间"))]
    pub url: Option<String>,
    /// 连接池上限
    #[validate(range(min = 1, max = 100, message = "连接池上限需在 1..=100 之间"))]
    pub max_connections: u32,
    /// 是否启用（`@check is_enabled`：布尔类型本身即约束）
    pub enabled: bool,
    /// 备注
    #[validate(length(max = 500, message = "备注最长 500 字"))]
    pub remark: Option<String>,
}

/// # 启停数据源
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SynDatasourceEnabledDto {
    /// 是否启用
    pub enabled: bool,
}

/// # 测试数据源连接
///
/// 两种用法，按「有没有给新连接串」区分：
/// - 带 `url`：测这条还没保存的草稿（新增时先验证一下能不能连）；
/// - 只带 `id`：测库里已经存着的那条（编辑时不想为了测试重输密码）。
///
/// 连接串**只进不出**：响应里没有它，失败原因也只回服务端的原话或分类描述。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct SynDatasourceTestDto {
    /// 已保存的数据源 ID；不带 `url` 时用它取连接串
    pub id: Option<U64>,
    /// 草稿连接串；非空时优先用它
    pub url: Option<String>,
    /// 草稿引擎；与 `url` 一起给时用于显式指定驱动，缺省按 scheme 推断
    #[serde(default)]
    pub engine: Option<DbEngine>,
}

/// # 数据源列表查询
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct SynDatasourceQueryDto {
    /// 关键字，匹配 `code` / `name` / `remark`
    pub keyword: Option<String>,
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

impl SynDatasourceQueryDto {
    /// 排序表达式，缺省 code:asc
    pub fn order_by(&self) -> Option<String> {
        self.order_by
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| Some("code:asc".to_string()))
    }

    /// 页码，缺省 1
    pub fn page_num(&self) -> u64 {
        self.page_num.filter(|n| *n > 0).unwrap_or(1)
    }

    /// 每页条数，缺省 50，上限 500
    pub fn page_size(&self) -> u64 {
        self.page_size.filter(|n| *n > 0).unwrap_or(50).min(500)
    }
}
