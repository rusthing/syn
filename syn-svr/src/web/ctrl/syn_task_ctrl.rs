//! # 同步任务控制器
//!
//! 七个手写接口。没有用 `#[ctrl]`/`#[crud_dto]`：任务的 `topic/sort_order/enabled/
//! exclusive` 四列是 `spec` 的投影，接口只收 `{ name, spec, remark }`，让宏按表形状
//! 生成 DTO 会把这层约定冲掉（见 `dto/mod.rs`）。

use axum::Json;
use axum::debug_handler;
use axum::extract::{Path, Query};
use axum::http::HeaderMap;
use std::collections::HashMap;
use robotech::api::{PageRx, Ro, U64};
use robotech::dao::{ColumnValues, SearchParams};
use robotech::macros::log_call;
use robotech::web::CtrlError;
use syn_api::{SynTaskEnabledDto, SynTaskQueryDto, SynTaskSaveDto, SynTaskVo};

use super::common::*;
use crate::svc::SynTaskSvc;

/// # 通用检索分页
///
/// 列筛选 / `_keyword` / `_orderBy` / `_page` / `_size` 一律由 `SearchParams` 解析，
/// 与框架 `/{crud}/search/page` 口径一致。
#[utoipa::path(get, path = "/syn/task/search/page", responses((status = OK, body = Ro<PageRx<SynTaskVo>>)))]
#[debug_handler]
#[log_call]
pub async fn search_page(
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Ro<PageRx<SynTaskVo>>>, CtrlError> {
    let params = SearchParams::from_query(&query);
    let (page_num, total, list) = SynTaskSvc::search_page(params).await?;
    Ok(ok_page("查询同步任务成功", page_num, total, list))
}

/// # 列筛选「数据库值筛选」
///
/// 条件与 `/syn/task/search/page` 同源，只开放 `topic` 列；返回该列去重值。
#[utoipa::path(get, path = "/syn/task/search/values", responses((status = OK, body = Ro<ColumnValues>)))]
#[debug_handler]
#[log_call]
pub async fn search_values(
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Ro<ColumnValues>>, CtrlError> {
    let params = SearchParams::from_query(&query);
    let field = query
        .get("_field")
        .map(|value| value.trim())
        .unwrap_or_default();
    let value_keyword = query
        .get("_value")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty());
    let limit = query
        .get("_limit")
        .and_then(|value| value.trim().parse::<u32>().ok())
        .unwrap_or(robotech::dao::COLUMN_VALUES_DEFAULT_LIMIT);
    let with_count = query.get("_withCount").is_some_and(|value| {
        matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true")
    });
    let values = SynTaskSvc::search_values(params, field, value_keyword, limit, with_count).await?;
    Ok(ok("查询成功", values))
}

#[utoipa::path(get, path = "/syn/task/list", responses((status = OK, body = Ro<Vec<SynTaskVo>>)))]
#[debug_handler]
#[log_call]
pub async fn list() -> Result<Json<Ro<Vec<SynTaskVo>>>, CtrlError> {
    Ok(ok("查询任务列表成功", SynTaskSvc::list().await?))
}

#[utoipa::path(get, path = "/syn/task/page", responses((status = OK, body = Ro<PageRx<SynTaskVo>>)))]
#[debug_handler]
#[log_call]
pub async fn page(
    Query(dto): Query<SynTaskQueryDto>,
) -> Result<Json<Ro<PageRx<SynTaskVo>>>, CtrlError> {
    let (page_num, total, list) = SynTaskSvc::page(dto).await?;
    Ok(ok_page("查询任务分页成功", page_num, total, list))
}

#[utoipa::path(get, path = "/syn/task/{id}", responses((status = OK, body = Ro<SynTaskVo>)))]
#[debug_handler]
#[log_call]
pub async fn get_by_id(Path(id): Path<U64>) -> Result<Json<Ro<SynTaskVo>>, CtrlError> {
    Ok(ok("查询任务成功", SynTaskSvc::get(id).await?))
}

#[utoipa::path(post, path = "/syn/task", request_body = SynTaskSaveDto,
    responses((status = OK, body = Ro<SynTaskVo>)))]
#[debug_handler]
#[log_call]
pub async fn create(
    headers: HeaderMap,
    Json(dto): Json<SynTaskSaveDto>,
) -> Result<Json<Ro<SynTaskVo>>, CtrlError> {
    let user = operator(&headers)?;
    Ok(ok("任务已创建", SynTaskSvc::create(dto, user).await?))
}

#[utoipa::path(put, path = "/syn/task/{id}", request_body = SynTaskSaveDto,
    responses((status = OK, body = Ro<SynTaskVo>)))]
#[debug_handler]
#[log_call]
pub async fn modify(
    Path(id): Path<U64>,
    headers: HeaderMap,
    Json(dto): Json<SynTaskSaveDto>,
) -> Result<Json<Ro<SynTaskVo>>, CtrlError> {
    let user = operator(&headers)?;
    Ok(ok("任务已更新", SynTaskSvc::update(id, dto, user).await?))
}

#[utoipa::path(put, path = "/syn/task/{id}/enabled", request_body = SynTaskEnabledDto,
    responses((status = OK, body = Ro<SynTaskVo>)))]
#[debug_handler]
#[log_call]
pub async fn enabled(
    Path(id): Path<U64>,
    headers: HeaderMap,
    Json(dto): Json<SynTaskEnabledDto>,
) -> Result<Json<Ro<SynTaskVo>>, CtrlError> {
    let user = operator(&headers)?;
    Ok(ok("任务状态已更新", SynTaskSvc::set_enabled(id, dto, user).await?))
}

#[utoipa::path(delete, path = "/syn/task/{id}", responses((status = OK, description = "已删除")))]
#[debug_handler]
#[log_call]
pub async fn del_by_id(
    Path(id): Path<U64>,
    headers: HeaderMap,
) -> Result<Json<Ro<()>>, CtrlError> {
    let _ = operator(&headers)?;
    SynTaskSvc::remove(id).await?;
    Ok(empty("任务已删除"))
}
