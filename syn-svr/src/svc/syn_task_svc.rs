//! # 同步任务服务
//!
//! 任务的写入口只有一条：**提交五段规则，列由规则推导**。
//!
//! `topic` / `sort_order` / `enabled` / `exclusive` 在表里是列（要建索引、
//! 要能 `where topic = ? order by sort_order` 直接筛），在 `spec` 里是同名字段。
//! 如果让调用方两边都填，两者不一致时行为就取决于「读的时候以谁为准」——
//! 所以这里只认 `spec`，落库时把列写成 `spec` 的投影，读的时候（[`crate::store`]）
//! 再以列为准，两边永远相等。
//!
//! 任务的身份是主键 `id`，人读的名字是 `name`：没有第二套编码要同步维护，
//! 也就没有「改编码等于换身份」这类规则。
//!
//! ## 版本
//!
//! 每次保存 +1，并固化一份 `syn_task_version`。回滚「只是把指针指回去」这件事
//! 还没做，但快照先在，回滚才有材料。
//!
//! 启停**不**产生新版本：开关不是规则，给每次点击都记一版只会把历史淹掉。

use robotech::dao::{SearchParams, build_search_condition};
use sea_orm::{ColumnTrait, Condition, IntoActiveModel, TransactionTrait};
use syn_api::{
    SpecIssue, SynTaskEnabledDto, SynTaskQueryDto, SynTaskSaveDto, SynTaskVo, TaskSpec,
};
use tracing::info;
use validator::Validate;
use wheel_rs::time_utils::now_ms;

use super::invalid;
use crate::dao::{SynTaskDao, SynTaskVersionDao};
use crate::mo::syn_task::{ActiveModel, Column, Entity, Model};
use crate::mo::syn_task_version::{ActiveModel as VersionModel};
use crate::store;
use robotech::api::U64;
use robotech::db::get_db_conn;
use robotech::svc::SvcError;

/// # 任务服务
pub struct SynTaskSvc;

impl SynTaskSvc {
    /// # 分页
    ///
    /// 返回 `(实际页码, 总数, 列表)`：页码由 DAO 在超页时夹到最后一页，
    /// 响应里要回这个值，请求的 pageNum 才有意义。
    pub async fn page(dto: SynTaskQueryDto) -> Result<(U64, U64, Vec<SynTaskVo>), SvcError> {
        let db = get_db_conn()?;
        let mut cond = Condition::all();
        if let Some(kw) = dto.keyword.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            // 多关键字 AND + 单关键字跨列 OR、大小写不敏感、通配符按字面量：统一走 robotech。
            cond = cond.add(robotech::dao::build_like_condition(
                kw,
                &[Column::Name, Column::Topic],
            ));
        }
        if let Some(topic) = dto.topic.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            cond = cond.add(Column::Topic.eq(topic));
        }
        if let Some(enabled) = dto.enabled {
            cond = cond.add(Column::Enabled.eq(enabled));
        }

        let (page_num, total, list) = SynTaskDao::page_by_condition::<_, Model>(
            cond,
            &dto.order_by(),
            U64(dto.page_num()),
            U64(dto.page_size()),
            db.as_ref(),
        )
        .await?;
        Ok((
            page_num,
            total,
            list.into_iter().map(SynTaskVo::from).collect(),
        ))
    }

    /// # 通用检索分页
    ///
    /// 与框架 `/{crud}/search/page` 同口径：列条件（`字段-op` / `字段-0…`）、`_keyword`
    /// （命中 `like_columns`）、`_orderBy`、`_page`、`_size` 全部由 [`SearchParams`] 解析，
    /// 前端表格的列筛选参数可以直接下发。
    pub async fn search_page(
        params: SearchParams,
    ) -> Result<(U64, U64, Vec<SynTaskVo>), SvcError> {
        let db = get_db_conn()?;
        let cond = build_search_condition(&params, SynTaskDao::LIKE_COLUMNS);
        let order_by = params.to_query_map().get("_orderBy").cloned();
        let (page_num, total, list) = SynTaskDao::page_by_condition::<_, Model>(
            cond,
            &order_by,
            params.page(),
            params.size(),
            db.as_ref(),
        )
        .await?;
        Ok((
            page_num,
            total,
            list.into_iter().map(SynTaskVo::from).collect(),
        ))
    }

    /// # 按检索参数查询指定列的去重值（列筛选「数据库值筛选」）
    ///
    /// 只开放 `topic` 列；条件与 `search_page` 同源（`SynTaskDao::LIKE_COLUMNS`）。
    pub async fn search_values(
        params: SearchParams,
        field: &str,
        value_keyword: Option<&str>,
        limit: u32,
        with_count: bool,
    ) -> Result<robotech::dao::ColumnValues, SvcError> {
        const VALUE_FIELDS: &[&str] = &["topic"];
        if !VALUE_FIELDS.contains(&field) {
            return Err(invalid("_field", format!("字段 {field} 不允许数据库值筛选")));
        }
        let db = get_db_conn()?;
        let cond = build_search_condition(&params, SynTaskDao::LIKE_COLUMNS);
        let values = robotech::dao::query_column_values::<_, Entity>(
            db.as_ref(),
            cond,
            field,
            value_keyword,
            limit,
            with_count,
        )
        .await?;
        Ok(values)
    }

    /// # 全量列表
    ///
    /// 试跑页要按 topic 选任务，一次性给出比翻页省事；任务数量是「人维护的配置」，
    /// 不会多到需要流式。
    pub async fn list() -> Result<Vec<SynTaskVo>, SvcError> {
        let db = get_db_conn()?;
        let list = SynTaskDao::list_by_condition::<_, Model>(
            Condition::all(),
            &Some("sort_order:asc,id:asc".to_string()),
            db.as_ref(),
        )
        .await?;
        Ok(list.into_iter().map(SynTaskVo::from).collect())
    }

    /// # 单条
    pub async fn get(id: U64) -> Result<SynTaskVo, SvcError> {
        let db = get_db_conn()?;
        let model = SynTaskDao::get_by_id::<_, Model>(id, db.as_ref())
            .await?
            .ok_or_else(|| SvcError::NotFound(format!("任务 {id} 不存在")))?;
        Ok(SynTaskVo::from(model))
    }

    /// # 新建
    pub async fn create(dto: SynTaskSaveDto, user: U64) -> Result<SynTaskVo, SvcError> {
        dto.validate()?;
        let spec = parse_spec(&dto.spec)?;

        let db = get_db_conn()?;
        let tx = db.begin().await.map_err(db_err)?;
        let model = SynTaskDao::insert(build_model(&spec, &dto, None, user), &tx).await?;
        insert_version(&model, 1, &dto.remark, user, &tx).await?;
        tx.commit().await.map_err(db_err)?;

        info!("任务 {} 已创建（id={}）", model.name, model.id);
        // 本副本立即生效；别的副本靠 store 的巡检在下一拍跟上
        // 发刷新信号：所有副本（含本副本）收到后各自重建快照，见 crate::store
        store::on_task_changed().await;
        Ok(SynTaskVo::from(model))
    }

    /// # 修改
    pub async fn update(id: U64, dto: SynTaskSaveDto, user: U64) -> Result<SynTaskVo, SvcError> {
        dto.validate()?;
        let spec = parse_spec(&dto.spec)?;

        let db = get_db_conn()?;
        let existing = SynTaskDao::get_by_id::<_, Model>(id, db.as_ref())
            .await?
            .ok_or_else(|| SvcError::NotFound(format!("任务 {id} 不存在")))?;

        let version = existing.version + 1;
        let tx = db.begin().await.map_err(db_err)?;
        let model = SynTaskDao::update(
            build_model(&spec, &dto, Some(existing), user),
            &tx,
        )
        .await?;
        insert_version(&model, version, &dto.remark, user, &tx).await?;
        tx.commit().await.map_err(db_err)?;

        info!("任务 {} 已更新到 v{version}", model.name);
        // 发刷新信号：所有副本（含本副本）收到后各自重建快照，见 crate::store
        store::on_task_changed().await;
        Ok(SynTaskVo::from(model))
    }

    /// # 启停
    ///
    /// 不产生新版本（开关不是规则），但 `spec.enabled` 与列要一起改：
    /// 只改列会让 [`crate::store`] 每次加载都记一条「spec 与列不一致」的 warn。
    ///
    /// **必须 `ActiveValue::Set` 逐列写**：SeaORM 2.0 的 `into_active_model()` 带的是
    /// `Unchanged`，不进 UPDATE 的变更集。以前这里是「先改 model 字段、再
    /// `into_active_model()`」，结果 UPDATE 只写了 `updater_id` / `update_ms` ——
    /// 接口 200、`updateMs` 变了，开关却纹丝不动，前端看起来就是「停用失效」。
    pub async fn set_enabled(
        id: U64,
        dto: SynTaskEnabledDto,
        user: U64,
    ) -> Result<SynTaskVo, SvcError> {
        let db = get_db_conn()?;
        let model = SynTaskDao::get_by_id::<_, Model>(id, db.as_ref())
            .await?
            .ok_or_else(|| SvcError::NotFound(format!("任务 {id} 不存在")))?;

        // 列与 spec 是同一份事实的两处投影，必须一起写
        let mut spec = model.spec.clone();
        if let Some(obj) = spec.as_object_mut() {
            obj.insert("enabled".to_string(), serde_json::json!(dto.enabled));
        }
        let mut am = model.into_active_model();
        am.enabled = sea_orm::ActiveValue::Set(dto.enabled);
        am.spec = sea_orm::ActiveValue::Set(spec);
        am.updater_id = sea_orm::ActiveValue::Set(user.value() as i64);
        am.update_ms = sea_orm::ActiveValue::Set(now_ms() as i64);
        let model = SynTaskDao::update(am, db.as_ref()).await?;

        store::on_task_changed().await;
        Ok(SynTaskVo::from(model))
    }

    /// # 删除
    ///
    /// 版本快照与幂等台账都是 `on delete cascade`，一并清掉 —— 任务没了，
    /// 「哪个版本跑的」「这个键做过没有」就没有意义了。
    pub async fn remove(id: U64) -> Result<(), SvcError> {
        let db = get_db_conn()?;
        let model = SynTaskDao::get_by_id::<_, Model>(id, db.as_ref())
            .await?
            .ok_or_else(|| SvcError::NotFound(format!("任务 {id} 不存在")))?;
        let name = model.name.clone();
        SynTaskDao::delete(model.into_active_model(), db.as_ref()).await?;
        info!("任务 {name} 已删除");
        store::on_task_changed().await;
        Ok(())
    }
}

/// # 解析并校验五段规则
///
/// 两步分开报错：结构反序列化失败是「字段名/类型写错」，返回 400 并指出具体位置；
/// 结构合法但自相矛盾（比如没有兜底判定）由 `TaskSpec::validate` 给出带 `path` 的清单。
pub(crate) fn parse_spec(value: &serde_json::Value) -> Result<TaskSpec, SvcError> {
    let spec: TaskSpec = serde_json::from_value(value.clone())
        .map_err(|e| invalid("spec", format!("spec 结构不合法：{e}")))?;
    if let Err(issues) = spec.validate() {
        return Err(invalid("spec", format_issues(&issues)));
    }
    Ok(spec)
}

fn format_issues(issues: &[SpecIssue]) -> String {
    issues
        .iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join("；")
}

/// # 由规则推导出一条实体
///
/// `existing` 为 `None` 时是新建（版本 1、审计取当前时间），否则是修改
/// （版本 +1、保留创建审计）。
pub(crate) fn build_model(
    spec: &TaskSpec,
    dto: &SynTaskSaveDto,
    existing: Option<Model>,
    user: U64,
) -> ActiveModel {
    let uid = user.value() as i64;
    let now = now_ms() as i64;
    let mut am = match existing {
        Some(model) => {
            let version = model.version + 1;
            let mut am = model.into_active_model();
            am.version = sea_orm::ActiveValue::Set(version);
            am.updater_id = sea_orm::ActiveValue::Set(uid);
            am.update_ms = sea_orm::ActiveValue::Set(now);
            am
        }
        None => {
            let mut am = ActiveModel::default();
            am.version = sea_orm::ActiveValue::Set(1);
            am.creater_id = sea_orm::ActiveValue::Set(uid);
            am.updater_id = sea_orm::ActiveValue::Set(uid);
            am.create_ms = sea_orm::ActiveValue::Set(now);
            am.update_ms = sea_orm::ActiveValue::Set(now);
            am
        }
    };
    let spec_value = serde_json::to_value(spec).unwrap_or(serde_json::Value::Null);
    am.name = sea_orm::ActiveValue::Set(dto.name.trim().to_string());
    am.topic = sea_orm::ActiveValue::Set(spec.topic.clone());
    am.sort_order = sea_orm::ActiveValue::Set(spec.sort_order);
    am.enabled = sea_orm::ActiveValue::Set(spec.enabled);
    am.exclusive = sea_orm::ActiveValue::Set(spec.exclusive);
    am.spec = sea_orm::ActiveValue::Set(spec_value);
    am.remark = sea_orm::ActiveValue::Set(
        dto.remark
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    );
    am
}

/// # 固化一份版本快照
pub(crate) async fn insert_version<C: sea_orm::ConnectionTrait>(
    task: &Model,
    version: i32,
    remark: &Option<String>,
    user: U64,
    db: &C,
) -> Result<(), SvcError> {
    let uid = user.value() as i64;
    let now = now_ms() as i64;
    let mut am = VersionModel::default();
    am.task_id = sea_orm::ActiveValue::Set(task.id);
    am.version = sea_orm::ActiveValue::Set(version);
    am.spec = sea_orm::ActiveValue::Set(task.spec.clone());
    am.remark = sea_orm::ActiveValue::Set(remark.clone());
    am.creater_id = sea_orm::ActiveValue::Set(uid);
    am.updater_id = sea_orm::ActiveValue::Set(uid);
    am.create_ms = sea_orm::ActiveValue::Set(now);
    am.update_ms = sea_orm::ActiveValue::Set(now);
    SynTaskVersionDao::insert(am, db).await?;
    Ok(())
}

/// `ConnectionTrait` 的事务方法直接返回 `DbErr`，不在 `SvcError` 的 `From` 列表里
fn db_err(e: sea_orm::DbErr) -> SvcError {
    SvcError::Runtime(anyhow::anyhow!(e.to_string()))
}
