//! # 错误分析只读接口
//!
//! 提供总览、问题组、组内实例、实例事件和抽取运行查询；没有重放、忽略或关闭等写操作。

use axum::Json;
use axum::extract::{Path, Query};
use robotech::api::{PageRx, Ro};
use robotech::macros::log_call;
use robotech::web::CtrlError;
use syn_api::{
    SynErrorEventQueryDto, SynErrorEventVo, SynErrorGroupQueryDto, SynErrorGroupVo,
    SynErrorInstanceQueryDto, SynErrorInstanceVo, SynErrorOverviewVo, SynSourceRunQueryDto,
    SynSourceRunVo,
};

use super::common::*;
use crate::svc::SynErrorQuerySvc;

#[utoipa::path(get, path = "/syn/delivery/error-overview",
    responses((status = OK, body = Ro<SynErrorOverviewVo>)))]
#[log_call]
pub async fn overview() -> Result<Json<Ro<SynErrorOverviewVo>>, CtrlError> {
    let data = SynErrorQuerySvc::overview().await?;
    Ok(ok("查询错误总览成功", data))
}

#[utoipa::path(get, path = "/syn/error-group/page",
    params(SynErrorGroupQueryDto),
    responses((status = OK, body = Ro<PageRx<SynErrorGroupVo>>)))]
#[log_call]
pub async fn group_page(
    Query(dto): Query<SynErrorGroupQueryDto>,
) -> Result<Json<Ro<PageRx<SynErrorGroupVo>>>, CtrlError> {
    let (page_num, total, list) = SynErrorQuerySvc::group_page(dto).await?;
    Ok(ok_page("查询问题组成功", page_num, total, list))
}

#[utoipa::path(get, path = "/syn/error-group/{id}",
    params(("id" = u64, Path, description = "问题组 ID")),
    responses((status = OK, body = Ro<SynErrorGroupVo>)))]
#[log_call]
pub async fn group_get(Path(id): Path<i64>) -> Result<Json<Ro<SynErrorGroupVo>>, CtrlError> {
    let data = SynErrorQuerySvc::group_get(id).await?;
    Ok(ok("查询问题组详情成功", data))
}

#[utoipa::path(get, path = "/syn/error-group/{id}/instance/page",
    params(("id" = u64, Path, description = "问题组 ID"), SynErrorInstanceQueryDto),
    responses((status = OK, body = Ro<PageRx<SynErrorInstanceVo>>)))]
#[log_call]
pub async fn group_instance_page(
    Path(id): Path<i64>,
    Query(dto): Query<SynErrorInstanceQueryDto>,
) -> Result<Json<Ro<PageRx<SynErrorInstanceVo>>>, CtrlError> {
    let (page_num, total, list) = SynErrorQuerySvc::group_instances(id, dto).await?;
    Ok(ok_page("查询组内实例成功", page_num, total, list))
}

#[utoipa::path(get, path = "/syn/error-instance/{id}",
    params(("id" = u64, Path, description = "数据实例 ID")),
    responses((status = OK, body = Ro<SynErrorInstanceVo>)))]
#[log_call]
pub async fn instance_get(Path(id): Path<i64>) -> Result<Json<Ro<SynErrorInstanceVo>>, CtrlError> {
    let data = SynErrorQuerySvc::instance_get(id).await?;
    Ok(ok("查询实例详情成功", data))
}

#[utoipa::path(get, path = "/syn/error-instance/{id}/event/page",
    params(("id" = u64, Path, description = "数据实例 ID"), SynErrorEventQueryDto),
    responses((status = OK, body = Ro<PageRx<SynErrorEventVo>>)))]
#[log_call]
pub async fn instance_event_page(
    Path(id): Path<i64>,
    Query(dto): Query<SynErrorEventQueryDto>,
) -> Result<Json<Ro<PageRx<SynErrorEventVo>>>, CtrlError> {
    let (page_num, total, list) = SynErrorQuerySvc::event_page(id, dto).await?;
    Ok(ok_page("查询实例事件成功", page_num, total, list))
}

#[utoipa::path(get, path = "/syn/delivery/log/{id}",
    params(("id" = u64, Path, description = "失败或恢复事件 ID")),
    responses((status = OK, body = Ro<SynErrorEventVo>)))]
#[log_call]
pub async fn event_get(Path(id): Path<i64>) -> Result<Json<Ro<SynErrorEventVo>>, CtrlError> {
    let data = SynErrorQuerySvc::event_get(id).await?;
    Ok(ok("查询事件证据成功", data))
}

#[utoipa::path(get, path = "/syn/source-run/page",
    params(SynSourceRunQueryDto),
    responses((status = OK, body = Ro<PageRx<SynSourceRunVo>>)))]
#[log_call]
pub async fn source_run_page(
    Query(dto): Query<SynSourceRunQueryDto>,
) -> Result<Json<Ro<PageRx<SynSourceRunVo>>>, CtrlError> {
    let (page_num, total, list) = SynErrorQuerySvc::source_run_page(dto).await?;
    Ok(ok_page("查询抽取运行成功", page_num, total, list))
}
