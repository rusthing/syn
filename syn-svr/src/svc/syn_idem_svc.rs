//! # 幂等台账服务
//!
//! 只读。`syn_idem` 由执行器在带 `X-Idempotency-Key` 的同步请求里写，控制台不提供
//! 写接口：手改台账等于把「这次到底做没做过」变成可以商量的事。
//!
//! 列表要显示任务**名称**而不是雪花 ID，所以查完台账再按 `task_id` 批量回查一次
//! `syn_task`。两次查询换来的是「台账表里不冗余存名称」—— 名称可改、ID 不变，
//! 冗余进去就得跟着改。

use robotech::api::U64;
use robotech::dao::{SearchParams, build_search_condition};
use robotech::db::get_db_conn;
use robotech::svc::SvcError;
use sea_orm::{ColumnTrait, Condition, ConnectionTrait};
use std::collections::{HashMap, HashSet};
use syn_api::{SynIdemQueryDto, SynIdemVo};

use crate::dao::{SynIdemDao, SynTaskDao};
use crate::mo::syn_idem::{Column as IdemColumn, Model as IdemModel};
use crate::mo::syn_task::{Column as TaskColumn, Model as TaskModel};

/// # 幂等台账服务
pub struct SynIdemSvc;

impl SynIdemSvc {
    /// # 分页
    /// 返回 `(实际页码, 总数, 列表)`；页码超页时由 DAO 夹到最后一页。
    pub async fn page(dto: SynIdemQueryDto) -> Result<(U64, U64, Vec<SynIdemVo>), SvcError> {
        let db = get_db_conn()?;
        let mut cond = Condition::all();
        if let Some(kw) = dto.keyword.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            // 多关键字 AND + 单关键字跨列 OR、大小写不敏感、通配符按字面量：统一走 robotech。
            cond = cond.add(robotech::dao::build_like_condition(
                kw,
                &[IdemColumn::IdemKey, IdemColumn::Code],
            ));
        }
        if let Some(name) = dto.task_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let tasks = SynTaskDao::list_by_condition::<_, TaskModel>(
                Condition::all().add(TaskColumn::Name.eq(name)),
                &None,
                db.as_ref(),
            )
            .await?;
            let ids: Vec<i64> = tasks.into_iter().map(|m| m.id).collect();
            // 没这个任务时传空集合而不是跳过条件：`IN ()` 查不到数据，才是「筛选了但没结果」
            cond = cond.add(IdemColumn::TaskId.is_in(ids));
        }

        let (page_num, total, rows) = SynIdemDao::page_by_condition::<_, IdemModel>(
            cond,
            &dto.order_by(),
            U64(dto.page_num()),
            U64(dto.page_size()),
            db.as_ref(),
        )
        .await?;

        let names = task_names(&rows, db.as_ref()).await?;
        let list = rows
            .into_iter()
            .map(|row| {
                let task_name = names.get(&row.task_id).cloned().unwrap_or_default();
                SynIdemVo {
                    id: U64::from(row.id),
                    task_name,
                    idem_key: row.idem_key,
                    verdict: syn_api::SyncVerdict::from_i16(row.verdict).unwrap_or_default(),
                    code: row.code,
                    create_ms: U64::from(row.create_ms),
                    update_ms: U64::from(row.update_ms),
                }
            })
            .collect();
        Ok((page_num, total, list))
    }

    /// # 通用检索分页
    ///
    /// 列条件、`_keyword`、`_orderBy`、`_page`、`_size` 由 [`SearchParams`] 解析，与框架
    /// `/{crud}/search/page` 同口径；`task_name` 跨表按名称筛，仍按业务参数处理。
    pub async fn search_page(
        params: SearchParams,
    ) -> Result<(U64, U64, Vec<SynIdemVo>), SvcError> {
        let db = get_db_conn()?;
        let raw = params.to_query_map();
        let mut cond = build_search_condition(&params, SynIdemDao::LIKE_COLUMNS);
        // 任务名不在台账表里，只能先按名称查任务、再按 `task_id IN` 收窄范围。
        // 条件形状与 `search/page` 一致（`task_name-v0` + `task_name-op=ct`），
        // 列筛选与 `_keyword` 走的都是这一条。
        if let Some(task_cond) = task_name_condition(&raw) {
            let tasks = SynTaskDao::list_by_condition::<_, TaskModel>(
                Condition::all().add(task_cond),
                &None,
                db.as_ref(),
            )
            .await?;
            let ids: Vec<i64> = tasks.into_iter().map(|model| model.id).collect();
            // 没这个任务时传空集合而不是跳过条件：`IN ()` 查不到数据，才是「筛了但没结果」
            cond = cond.add(IdemColumn::TaskId.is_in(ids));
        }
        let order_by = raw.get("_orderBy").cloned();
        let (page_num, total, rows) = SynIdemDao::page_by_condition::<_, IdemModel>(
            cond,
            &order_by,
            params.page(),
            params.size(),
            db.as_ref(),
        )
        .await?;
        let names = task_names(&rows, db.as_ref()).await?;
        let list = rows
            .into_iter()
            .map(|row| {
                let task_name = names.get(&row.task_id).cloned().unwrap_or_default();
                SynIdemVo {
                    id: U64::from(row.id),
                    task_name,
                    idem_key: row.idem_key,
                    verdict: syn_api::SyncVerdict::from_i16(row.verdict).unwrap_or_default(),
                    code: row.code,
                    create_ms: U64::from(row.create_ms),
                    update_ms: U64::from(row.update_ms),
                }
            })
            .collect();
        Ok((page_num, total, list))
    }
}

/// # 任务名条件
///
/// 台账表没有任务名列，任务名筛选要先落到 `syn_task` 上。这里只解析
/// `task_name`（等值）/ `task_name-0` + `task_name-op`（`ct`/`sw`/`ew`），
/// 其余运算符对跨表列没有意义，按包含处理。
fn task_name_condition(raw: &HashMap<String, String>) -> Option<Condition> {
    let (value, op) = match raw.get("task_name") {
        Some(value) => (value, None),
        None => (raw.get("task_name-0")?, raw.get("task_name-op").map(String::as_str)),
    };
    let value = value.trim().to_owned();
    if value.is_empty() {
        return None;
    }
    let expr = match op {
        Some("sw") => TaskColumn::Name.starts_with(value),
        Some("ew") => TaskColumn::Name.ends_with(value),
        Some("eq") => TaskColumn::Name.eq(value),
        Some("ey") => TaskColumn::Name.is_null(),
        Some("ny") => TaskColumn::Name.is_not_null(),
        _ => TaskColumn::Name.contains(value),
    };
    Some(Condition::all().add(expr))
}

/// # 批量取 `task_id → 任务名称`
pub(crate) async fn task_names<C: ConnectionTrait>(
    rows: &[IdemModel],
    db: &C,
) -> Result<HashMap<i64, String>, SvcError> {
    let ids: Vec<i64> = rows
        .iter()
        .map(|r| r.task_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let tasks = SynTaskDao::list_by_condition::<_, TaskModel>(
        Condition::all().add(TaskColumn::Id.is_in(ids)),
        &None,
        db,
    )
    .await?;
    Ok(tasks.into_iter().map(|m| (m.id, m.name)).collect())
}
