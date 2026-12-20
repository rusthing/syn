//! # 幂等台账控制器
//!
//! 只读分页。台账由执行器写，控制台不提供任何修改入口。

use axum::Json;
use axum::debug_handler;
use axum::extract::Query;
use std::collections::HashMap;
use robotech::api::{PageRx, Ro};
use robotech::dao::SearchParams;
use robotech::macros::log_call;
use robotech::web::CtrlError;
use syn_api::{SynIdemQueryDto, SynIdemVo};

use super::common::*;
use crate::svc::SynIdemSvc;

/// # 通用检索分页
///
/// 列筛选 / `_keyword` / `_orderBy` / `_page` / `_size` 一律由 `SearchParams` 解析。
#[utoipa::path(get, path = "/syn/idem/search/page",
    responses((status = OK, body = Ro<PageRx<SynIdemVo>>)))]
#[debug_handler]
#[log_call]
pub async fn search_page(
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Ro<PageRx<SynIdemVo>>>, CtrlError> {
    let params = SearchParams::from_query(&query);
    let (page_num, total, list) = SynIdemSvc::search_page(params).await?;
    Ok(ok_page("查询幂等台账成功", page_num, total, list))
}

#[utoipa::path(get, path = "/syn/idem/page",
    responses((status = OK, body = Ro<PageRx<SynIdemVo>>)))]
#[debug_handler]
#[log_call]
pub async fn page(
    Query(dto): Query<SynIdemQueryDto>,
) -> Result<Json<Ro<PageRx<SynIdemVo>>>, CtrlError> {
    let (page_num, total, list) = SynIdemSvc::page(dto).await?;
    Ok(ok_page("查询幂等台账成功", page_num, total, list))
}
