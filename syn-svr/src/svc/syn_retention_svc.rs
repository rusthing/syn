//! # 保留期清理
//!
//! 清理同步运行不断增长的事实与聚合：
//!
//! - `syn_idem`：每条成功/跳过的记录都记一行，用于重投去重；
//! - `syn_delivery_log`：失败事实与恢复证据；
//! - `syn_source_run`：抽取运行历史；
//! - `syn_error_group_instance` / `syn_error_instance` / `syn_error_group`：
//!   只有对应事实已删除、没有剩余引用且自身超过保留期时才清理。
//!
//! 保留口径是事件/运行时间严格早于 cutoff（`<`，边界时刻本身保留）。每批 DELETE
//! 都有上限；投递事件、关系删除后会在同一事务内重算受影响的聚合计数与最近事件，
//! 避免留下计数无法下钻或 `last_log_id` 指向已删除行的问题组。
//!
//! 调度由 jobx 清理计划负责（见 `crate::wkr::cleanup_wkr`），不在进程内起定时器。

use std::collections::BTreeSet;

use robotech::db::get_db_conn;
use robotech::svc::SvcError;
use sea_orm::{ConnectionTrait, DbBackend, Statement, TransactionTrait};
use wheel_rs::time_utils::now_ms;

use super::{db_err, error_analysis};

/// 各类数据的删除行数，直接进入清理任务结果。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SynRetentionCounts {
    pub idem: u64,
    pub delivery_log: u64,
    pub source_run: u64,
    pub group_instance: u64,
    pub instance: u64,
    pub group: u64,
}

impl SynRetentionCounts {
    /// 中文任务结果；新增类别时保持顺序稳定。
    pub fn summary(&self, retention_days: u32, batch_size: u32) -> String {
        format!(
            "保留 {retention_days} 天，每批 {batch_size} 条，清理幂等台账 {}、投递/恢复事件 {}、\
             抽取运行 {}、组实例关系 {}、错误实例 {}、问题组 {}",
            self.idem,
            self.delivery_log,
            self.source_run,
            self.group_instance,
            self.instance,
            self.group
        )
    }
}

/// # 过期数据清理
pub struct SynRetentionSvc;

impl SynRetentionSvc {
    /// 清理早于保留期的数据。`retention_days` 与 `batch_size` 由调用方保证 ≥ 1；
    /// 这里仍把批大小钳到至少 1，避免配置错误导致死循环。
    pub async fn cleanup(
        retention_days: u32,
        batch_size: u32,
    ) -> Result<SynRetentionCounts, SvcError> {
        let db = get_db_conn()?;
        let cutoff = now_ms() as i64 - i64::from(retention_days) * 86_400_000;
        let batch = u64::from(batch_size.max(1));
        let now = now_ms() as i64;
        let mut counts = SynRetentionCounts::default();

        counts.idem = delete_in_batches(db.as_ref(), "syn_idem", cutoff, batch).await?;
        counts.source_run = delete_source_runs(db.as_ref(), cutoff, batch, now).await?;
        counts.delivery_log = delete_delivery_logs(db.as_ref(), cutoff, batch, now).await?;
        counts.group_instance = delete_orphan_relations(db.as_ref(), cutoff, batch, now).await?;
        counts.instance = delete_orphan_instances(db.as_ref(), cutoff, batch).await?;
        counts.group = delete_orphan_groups(db.as_ref(), cutoff, batch).await?;

        Ok(counts)
    }
}

/// # 按 `create_ms` 分批删除没有下游聚合引用的表
///
/// PostgreSQL 的 `delete` 不支持 `limit`，所以用主键 `id in (select ... limit n)`
/// 圈定本批要删的行。`table` 只会传本文件里的常量名，不拼用户输入。
async fn delete_in_batches<C: ConnectionTrait>(
    db: &C,
    table: &'static str,
    cutoff: i64,
    batch: u64,
) -> Result<u64, SvcError> {
    let mut total = 0u64;
    loop {
        let n = db
            .execute_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                format!(
                    "delete from {table} where ctid in \
                     (select ctid from {table} where create_ms < $1 \
                      order by create_ms, id limit $2)"
                ),
                vec![cutoff.into(), (batch as i64).into()],
            ))
            .await
            .map_err(db_err)?
            .rows_affected();
        total += n;
        if n < batch {
            break;
        }
    }
    Ok(total)
}

#[derive(Default)]
struct Affected {
    groups: BTreeSet<i64>,
    instances: BTreeSet<i64>,
    pairs: BTreeSet<(i64, i64)>,
}

impl Affected {
    fn push_log(&mut self, group_id: Option<i64>, instance_id: Option<i64>) {
        if let Some(id) = group_id {
            self.groups.insert(id);
        }
        if let Some(id) = instance_id {
            self.instances.insert(id);
        }
        if let (Some(group_id), Some(instance_id)) = (group_id, instance_id) {
            self.pairs.insert((group_id, instance_id));
        }
    }

    fn pairs_json(&self) -> Result<Option<String>, SvcError> {
        if self.pairs.is_empty() {
            return Ok(None);
        }
        let pairs: Vec<_> = self
            .pairs
            .iter()
            .map(|(group_id, instance_id)| serde_json::json!([group_id, instance_id]))
            .collect();
        serde_json::to_string(&pairs)
            .map(Some)
            .map_err(|e| SvcError::Runtime(anyhow::anyhow!("受影响关系序列化失败: {e}")))
    }

    fn groups_json(&self) -> Result<Option<String>, SvcError> {
        ids_json(&self.groups)
    }

    fn instances_json(&self) -> Result<Option<String>, SvcError> {
        ids_json(&self.instances)
    }
}

fn ids_json(ids: &BTreeSet<i64>) -> Result<Option<String>, SvcError> {
    if ids.is_empty() {
        return Ok(None);
    }
    serde_json::to_string(&ids.iter().copied().collect::<Vec<_>>())
        .map(Some)
        .map_err(|e| SvcError::Runtime(anyhow::anyhow!("清理 ID 集合序列化失败: {e}")))
}

/// 删除一批投递/恢复事件，并在同一事务内修正受影响的聚合。
async fn delete_delivery_logs(
    db: &sea_orm::DatabaseConnection,
    cutoff: i64,
    batch: u64,
    now: i64,
) -> Result<u64, SvcError> {
    let mut total = 0u64;
    loop {
        let tx = db.begin().await.map_err(db_err)?;
        // 先预查候选及关联，不加锁；随后在任何 log/gi DELETE/UPDATE 之前预锁。
        let candidates = match tx
            .query_all_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                r#"
                select l.id, l.group_id, l.instance_id
                  from syn_delivery_log l
                 where l.create_ms < $1
                 order by l.create_ms, l.id
                 limit $2
                "#,
                vec![cutoff.into(), (batch as i64).into()],
            ))
            .await
        {
            Ok(rows) => rows,
            Err(e) => {
                rollback(tx).await;
                return Err(db_err(e));
            }
        };
        let candidate_count = candidates.len() as u64;
        let mut candidates_affected = Affected::default();
        let mut candidate_ids = Vec::with_capacity(candidates.len());
        for row in &candidates {
            candidate_ids.push(row.try_get::<i64>("", "id").map_err(db_err)?);
            candidates_affected.push_log(
                row.try_get::<Option<i64>>("", "group_id").map_err(db_err)?,
                row.try_get::<Option<i64>>("", "instance_id")
                    .map_err(db_err)?,
            );
        }
        if let Err(e) = lock_groups_before_mutation(&tx, &candidates_affected).await {
            rollback(tx).await;
            return Err(e);
        }

        // 最终删除重查 cutoff；只把实际删除的事件用于 unlink 和 affected。
        let candidate_ids_json = serde_json::to_string(&candidate_ids)
            .map_err(|e| SvcError::Runtime(anyhow::anyhow!("候选事件序列化失败: {e}")))?;
        let rows = match tx
            .query_all_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                r#"
                delete from syn_delivery_log l
                 where l.id in (select value::int8 from jsonb_array_elements_text($1::jsonb))
                   and l.create_ms < $2
                returning l.id, l.group_id, l.instance_id
                "#,
                vec![candidate_ids_json.into(), cutoff.into()],
            ))
            .await
        {
            Ok(rows) => rows,
            Err(e) => {
                rollback(tx).await;
                return Err(db_err(e));
            }
        };
        let n = rows.len() as u64;
        let mut affected = Affected::default();
        let mut event_ids = BTreeSet::new();
        for row in &rows {
            event_ids.insert(row.try_get::<i64>("", "id").map_err(db_err)?);
            let group_id = row.try_get::<Option<i64>>("", "group_id").map_err(db_err)?;
            let instance_id = row
                .try_get::<Option<i64>>("", "instance_id")
                .map_err(db_err)?;
            affected.push_log(group_id, instance_id);
        }
        if let Some(json) = ids_json(&event_ids)? {
            let unlink = Statement::from_sql_and_values(
                DbBackend::Postgres,
                r#"
                update syn_error_group_instance gi
                   set recovery_event_id = null, update_ms = $2
                 where gi.recovery_event_id in (
                       select value::int8 from jsonb_array_elements_text($1::jsonb)
                 )
                "#,
                vec![json.into(), now.into()],
            );
            if let Err(e) = tx.execute_raw(unlink).await.map_err(db_err) {
                rollback(tx).await;
                return Err(e);
            }
        }
        if let Err(e) = recalc_after_log_delete(&tx, &affected, now).await {
            rollback(tx).await;
            return Err(e);
        }
        if let Err(e) = tx.commit().await.map_err(db_err) {
            return Err(e);
        }
        total += n;
        if candidate_count < batch {
            break;
        }
    }
    Ok(total)
}

/// 运行记录按“本轮结束时间”判断；异常缺少结束时间时回退到开始时间。
/// 这样跨保留期的长任务不会因为 started_ms 较老而被误删。
async fn delete_source_runs(
    db: &sea_orm::DatabaseConnection,
    cutoff: i64,
    batch: u64,
    now: i64,
) -> Result<u64, SvcError> {
    let mut total = 0u64;
    loop {
        let tx = db.begin().await.map_err(db_err)?;
        let rows = match tx
            .query_all_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                r#"
                delete from syn_source_run
                 where id in (
                       select id from syn_source_run
                        where coalesce(finished_ms, started_ms) < $1
                        order by started_ms, id
                        limit $2
                 )
                returning id
                "#,
                vec![cutoff.into(), (batch as i64).into()],
            ))
            .await
        {
            Ok(rows) => rows,
            Err(e) => {
                rollback(tx).await;
                return Err(db_err(e));
            }
        };
        let n = rows.len() as u64;
        let mut ids = BTreeSet::new();
        for row in &rows {
            ids.insert(row.try_get::<i64>("", "id").map_err(db_err)?);
        }
        if let Some(json) = ids_json(&ids)? {
            let stmt = Statement::from_sql_and_values(
                DbBackend::Postgres,
                r#"
                update syn_error_group g
                   set last_source_run_id = null, update_ms = $2
                 where g.last_source_run_id in (
                       select value::int8 from jsonb_array_elements_text($1::jsonb)
                 )
                "#,
                vec![json.clone().into(), now.into()],
            );
            if let Err(e) = tx.execute_raw(stmt).await.map_err(db_err) {
                rollback(tx).await;
                return Err(e);
            }
            let unlink_logs = Statement::from_sql_and_values(
                DbBackend::Postgres,
                r#"
                update syn_delivery_log l
                   set source_run_id = null, update_ms = $2
                 where l.source_run_id in (
                       select value::int8 from jsonb_array_elements_text($1::jsonb)
                 )
                "#,
                vec![json.into(), now.into()],
            );
            if let Err(e) = tx.execute_raw(unlink_logs).await.map_err(db_err) {
                rollback(tx).await;
                return Err(e);
            }
        }
        if let Err(e) = tx.commit().await.map_err(db_err) {
            return Err(e);
        }
        total += n;
        if n < batch {
            break;
        }
    }
    Ok(total)
}

/// 删除已经没有任何失败/恢复事件的组实例关系。
/// 近期恢复时间仍在保留期内时保留关系，避免抹掉尚未过期的恢复结论。
async fn delete_orphan_relations(
    db: &sea_orm::DatabaseConnection,
    cutoff: i64,
    batch: u64,
    now: i64,
) -> Result<u64, SvcError> {
    let mut total = 0u64;
    loop {
        let tx = db.begin().await.map_err(db_err)?;
        let candidates = match tx
            .query_all_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                r#"
                select gi.id, gi.group_id, gi.instance_id
                  from syn_error_group_instance gi
                 where gi.last_failure_ms < $1
                   and (gi.recovered_ms is null or gi.recovered_ms < $1)
                   and not exists (
                       select 1 from syn_delivery_log l
                        where l.group_id = gi.group_id
                          and l.instance_id = gi.instance_id
                   )
                 order by gi.last_failure_ms, gi.id
                 limit $2
                "#,
                vec![cutoff.into(), (batch as i64).into()],
            ))
            .await
        {
            Ok(rows) => rows,
            Err(e) => {
                rollback(tx).await;
                return Err(db_err(e));
            }
        };
        let candidate_count = candidates.len() as u64;
        let mut candidates_affected = Affected::default();
        let mut candidate_ids = Vec::with_capacity(candidates.len());
        for row in &candidates {
            candidate_ids.push(row.try_get::<i64>("", "id").map_err(db_err)?);
            candidates_affected.push_log(
                Some(row.try_get::<i64>("", "group_id").map_err(db_err)?),
                Some(row.try_get::<i64>("", "instance_id").map_err(db_err)?),
            );
        }
        if let Err(e) = lock_groups_before_mutation(&tx, &candidates_affected).await {
            rollback(tx).await;
            return Err(e);
        }

        let candidate_ids_json = serde_json::to_string(&candidate_ids)
            .map_err(|e| SvcError::Runtime(anyhow::anyhow!("候选关系序列化失败: {e}")))?;
        let rows = match tx
            .query_all_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                r#"
                delete from syn_error_group_instance gi
                 where gi.id in (select value::int8 from jsonb_array_elements_text($1::jsonb))
                   and gi.last_failure_ms < $2
                   and (gi.recovered_ms is null or gi.recovered_ms < $2)
                   and not exists (
                       select 1 from syn_delivery_log l
                        where l.group_id = gi.group_id
                          and l.instance_id = gi.instance_id
                   )
                returning gi.group_id, gi.instance_id
                "#,
                vec![candidate_ids_json.into(), cutoff.into()],
            ))
            .await
        {
            Ok(rows) => rows,
            Err(e) => {
                rollback(tx).await;
                return Err(db_err(e));
            }
        };
        let n = rows.len() as u64;
        let mut affected = Affected::default();
        for row in &rows {
            affected.push_log(
                Some(row.try_get::<i64>("", "group_id").map_err(db_err)?),
                Some(row.try_get::<i64>("", "instance_id").map_err(db_err)?),
            );
        }
        if let Err(e) = recalc_after_relation_delete(&tx, &affected, now).await {
            rollback(tx).await;
            return Err(e);
        }
        if let Err(e) = tx.commit().await.map_err(db_err) {
            return Err(e);
        }
        total += n;
        if candidate_count < batch {
            break;
        }
    }
    Ok(total)
}

/// 实例只有在没有任何事件、没有组关系且恢复时间也已过期时才删除。
async fn delete_orphan_instances<C: ConnectionTrait>(
    db: &C,
    cutoff: i64,
    batch: u64,
) -> Result<u64, SvcError> {
    let mut total = 0u64;
    loop {
        let n = db
            .execute_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                r#"
                delete from syn_error_instance i
                 where i.id in (
                       select i2.id from syn_error_instance i2
                        where i2.last_failure_ms < $1
                          and (i2.recovered_ms is null or i2.recovered_ms < $1)
                          and not exists (
                              select 1 from syn_delivery_log l where l.instance_id = i2.id
                          )
                          and not exists (
                              select 1 from syn_error_group_instance gi
                               where gi.instance_id = i2.id
                          )
                        order by i2.last_failure_ms, i2.id
                        limit $2
                 )
                "#,
                vec![cutoff.into(), (batch as i64).into()],
            ))
            .await
            .map_err(db_err)?
            .rows_affected();
        total += n;
        if n < batch {
            break;
        }
    }
    Ok(total)
}

/// 问题组只有在没有投递事件、组关系和抽取运行引用，且最近失败/成功均已过期时才删除。
async fn delete_orphan_groups<C: ConnectionTrait>(
    db: &C,
    cutoff: i64,
    batch: u64,
) -> Result<u64, SvcError> {
    let mut total = 0u64;
    loop {
        let n = db
            .execute_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                r#"
                delete from syn_error_group g
                 where g.id in (
                       select g2.id from syn_error_group g2
                        where g2.last_seen_ms < $1
                          and (g2.last_success_ms is null or g2.last_success_ms < $1)
                          and not exists (
                              select 1 from syn_delivery_log l where l.group_id = g2.id
                          )
                          and not exists (
                              select 1 from syn_error_group_instance gi
                               where gi.group_id = g2.id
                          )
                          and not exists (
                              select 1 from syn_source_run r
                               where r.group_id = g2.id or r.id = g2.last_source_run_id
                          )
                        order by g2.last_seen_ms, g2.id
                        limit $2
                 )
                "#,
                vec![cutoff.into(), (batch as i64).into()],
            ))
            .await
            .map_err(db_err)?
            .rows_affected();
        total += n;
        if n < batch {
            break;
        }
    }
    Ok(total)
}

async fn recalc_after_log_delete<C: ConnectionTrait>(
    db: &C,
    affected: &Affected,
    now: i64,
) -> Result<(), SvcError> {
    // 已在任何 DELETE/unlink 之前完成 instance -> gi 预锁；这里只按 group ID 锁组。
    if let Some(json) = affected.groups_json()? {
        error_analysis::lock_groups(db, affected.groups.iter().copied())
            .await
            .map_err(|e| SvcError::Runtime(anyhow::anyhow!(e)))?;
        if let Some(pairs_json) = affected.pairs_json()? {
            recalc_relation_facts(db, &pairs_json, now).await?;
        }
        recalc_group_summaries(db, &json, now).await?;
    }
    if let Some(json) = affected.instances_json()? {
        recalc_instance_summaries(db, &json, now).await?;
    }
    Ok(())
}

async fn recalc_after_relation_delete<C: ConnectionTrait>(
    db: &C,
    affected: &Affected,
    now: i64,
) -> Result<(), SvcError> {
    if let Some(json) = affected.groups_json()? {
        error_analysis::lock_groups(db, affected.groups.iter().copied())
            .await
            .map_err(|e| SvcError::Runtime(anyhow::anyhow!(e)))?;
        recalc_group_summaries(db, &json, now).await?;
    }
    if let Some(json) = affected.instances_json()? {
        recalc_instance_summaries(db, &json, now).await?;
    }
    Ok(())
}

/// 在任何 log/gi DELETE/UPDATE 之前，按实例 ID 升序锁定本批实例及其全部 gi。
/// 不展开到整组其他实例：relation facts 只更新这里实际锁定的 group/instance 对。
async fn lock_groups_before_mutation<C: ConnectionTrait>(
    db: &C,
    candidates: &Affected,
) -> Result<(), SvcError> {
    for instance_id in &candidates.instances {
        let stmt = Statement::from_sql_and_values(
            DbBackend::Postgres,
            "select id from syn_error_instance where id=$1 for update",
            vec![(*instance_id).into()],
        );
        db.query_one_raw(stmt).await.map_err(db_err)?;
        let gi = Statement::from_sql_and_values(
            DbBackend::Postgres,
            "select gi.group_id from syn_error_group_instance gi \
              where gi.instance_id=$1 order by gi.group_id for update of gi",
            vec![(*instance_id).into()],
        );
        db.query_all_raw(gi).await.map_err(db_err)?;
    }
    error_analysis::lock_groups(db, candidates.groups.iter().copied())
        .await
        .map_err(|e| SvcError::Runtime(anyhow::anyhow!(e)))
}

/// 重算已预锁 group/instance 对的失败次数与首末失败时间。
/// `pairs_json` 是 `[[group_id, instance_id], ...]`，不得扩大到整组未锁实例。
async fn recalc_relation_facts<C: ConnectionTrait>(
    db: &C,
    pairs_json: &str,
    now: i64,
) -> Result<(), SvcError> {
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"
        with affected as (
            select (value->>0)::int8 as group_id,
                   (value->>1)::int8 as instance_id
              from jsonb_array_elements($1::jsonb)
        ), stats as (
            select l.group_id, l.instance_id, count(*) as n,
                   min(l.create_ms) as first_ms, max(l.create_ms) as last_ms
              from syn_delivery_log l
              join affected a on a.group_id = l.group_id and a.instance_id = l.instance_id
             where l.event_kind = 'failure'
             group by l.group_id, l.instance_id
        )
        update syn_error_group_instance gi
           set failure_count = s.n,
               first_failure_ms = s.first_ms,
               last_failure_ms = s.last_ms,
               update_ms = $2
          from stats s
         where gi.group_id = s.group_id and gi.instance_id = s.instance_id
        "#,
        vec![pairs_json.into(), now.into()],
    );
    db.execute_raw(stmt).await.map_err(db_err)?;

    // 已没有失败事件的关系先将次数归零；首末时间保留到关系本身被删除。
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"
        with affected as (
            select (value->>0)::int8 as group_id,
                   (value->>1)::int8 as instance_id
              from jsonb_array_elements($1::jsonb)
        )
        update syn_error_group_instance gi
           set failure_count = 0, update_ms = $2
          from affected a
         where gi.group_id = a.group_id and gi.instance_id = a.instance_id
           and not exists (
               select 1 from syn_delivery_log l
                where l.group_id = gi.group_id
                  and l.instance_id = gi.instance_id
                  and l.event_kind = 'failure'
           )
        "#,
        vec![pairs_json.into(), now.into()],
    );
    db.execute_raw(stmt).await.map_err(db_err)?;
    Ok(())
}

/// 以剩余失败事件和组关系重算 group 汇总及恢复状态。
async fn recalc_group_summaries<C: ConnectionTrait>(
    db: &C,
    group_ids_json: &str,
    now: i64,
) -> Result<(), SvcError> {
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"
        with affected as (
            select value::int8 as id from jsonb_array_elements_text($1::jsonb)
        ), facts as (
            select l.group_id as id, count(*) as n, min(l.create_ms) as first_ms,
                   max(l.create_ms) as last_ms,
                   (array_agg(l.id order by l.create_ms desc, l.id desc))[1] as last_log_id,
                   (array_agg(l.detail order by l.create_ms desc, l.id desc))[1] as last_detail
              from syn_delivery_log l
              join affected a on a.id = l.group_id
             where l.event_kind = 'failure'
             group by l.group_id
        ), relations as (
            select gi.group_id as id, count(*) as total,
                   count(*) filter (where gi.recovery_state = 'recovered') as recovered,
                   count(*) filter (where gi.recovery_state = 'unrecovered') as unrecovered,
                   count(*) filter (where gi.recovery_state = 'uncorrelatable') as uncorrelatable,
                   count(*) filter (where gi.recovery_state = 'unknown') as unknown
              from syn_error_group_instance gi
              join affected a on a.id = gi.group_id
             group by gi.group_id
        )
        update syn_error_group g
           set event_count = coalesce(f.n, 0),
               first_seen_ms = coalesce(f.first_ms, g.first_seen_ms),
               last_seen_ms = coalesce(f.last_ms, g.last_seen_ms),
               last_log_id = f.last_log_id,
               last_detail = f.last_detail,
               instance_count = coalesce(r.total, 0),
               recovered_count = coalesce(r.recovered, 0),
               unrecovered_count = coalesce(r.unrecovered, 0),
               uncorrelatable_count = coalesce(r.uncorrelatable, 0),
               unknown_count = coalesce(r.unknown, 0),
               recovery_state = case
                   when coalesce(r.recovered, 0) > 0 and (
                        coalesce(r.unrecovered, 0) + coalesce(r.uncorrelatable, 0) +
                        coalesce(r.unknown, 0)) > 0 then 'mixed'
                   when coalesce(r.unrecovered, 0) > 0 then 'unrecovered'
                   when coalesce(r.uncorrelatable, 0) > 0 then 'uncorrelatable'
                   when coalesce(r.unknown, 0) > 0 then 'unknown'
                   when coalesce(r.recovered, 0) > 0 then 'recovered'
                   else 'unknown' end,
               update_ms = $2
          from affected a
          left join facts f on f.id = a.id
          left join relations r on r.id = a.id
         where g.id = a.id
        "#,
        vec![group_ids_json.into(), now.into()],
    );
    db.execute_raw(stmt).await.map_err(db_err)?;
    Ok(())
}

/// 重算实例失败计数，并按剩余组关系恢复实例级状态。
async fn recalc_instance_summaries<C: ConnectionTrait>(
    db: &C,
    instance_ids_json: &str,
    now: i64,
) -> Result<(), SvcError> {
    let stmt = Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"
        with affected as (
            select value::int8 as id from jsonb_array_elements_text($1::jsonb)
        ), facts as (
            select l.instance_id as id, count(*) as n, min(l.create_ms) as first_ms,
                   max(l.create_ms) as last_ms,
                   (array_agg(l.group_id order by l.create_ms desc, l.id desc))[1] as last_group_id,
                   (array_agg(l.id order by l.create_ms desc, l.id desc))[1] as last_log_id
              from syn_delivery_log l
              join affected a on a.id = l.instance_id
             where l.event_kind = 'failure'
             group by l.instance_id
        ), relation_states as (
            select gi.instance_id as id,
                   bool_or(gi.recovery_state = 'unrecovered') as has_unrecovered,
                   bool_or(gi.recovery_state = 'uncorrelatable') as has_uncorrelatable,
                   bool_or(gi.recovery_state = 'unknown') as has_unknown,
                   bool_or(gi.recovery_state = 'recovered') as has_recovered
              from syn_error_group_instance gi
              join affected a on a.id = gi.instance_id
             group by gi.instance_id
        ), computed as (
            select a.id,
                   case
                       when coalesce(s.has_unrecovered, false) then 'unrecovered'
                       when coalesce(s.has_uncorrelatable, false) then 'uncorrelatable'
                       when coalesce(s.has_unknown, false) then 'unknown'
                       when coalesce(s.has_recovered, false) then 'recovered'
                       else 'unknown' end as next_state
              from affected a
              left join relation_states s on s.id = a.id
        )
        update syn_error_instance i
           set failure_count = coalesce(f.n, 0),
               first_failure_ms = coalesce(f.first_ms, i.first_failure_ms),
               last_failure_ms = coalesce(f.last_ms, i.last_failure_ms),
               last_group_id = f.last_group_id,
               last_log_id = f.last_log_id,
               recovery_state = c.next_state,
               recovered_ms = case when c.next_state = 'recovered' then i.recovered_ms else null end,
               recovery_idem_id = case when c.next_state = 'recovered' then i.recovery_idem_id else null end,
               recovery_verdict = case when c.next_state = 'recovered' then i.recovery_verdict else null end,
               recovery_code = case when c.next_state = 'recovered' then i.recovery_code else null end,
               update_ms = $2
          from computed c
          left join facts f on f.id = c.id
         where i.id = c.id
        "#,
        vec![instance_ids_json.into(), now.into()],
    );
    db.execute_raw(stmt).await.map_err(db_err)?;
    Ok(())
}

async fn rollback(tx: sea_orm::DatabaseTransaction) {
    if let Err(e) = tx.rollback().await {
        tracing::warn!("清理批次回滚失败: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::Affected;

    #[test]
    fn affected_pairs_are_sorted_json_tuples() {
        let mut affected = Affected::default();
        affected.push_log(Some(12), Some(70));
        affected.push_log(Some(11), Some(71));
        affected.push_log(Some(12), Some(70));
        assert_eq!(
            affected.groups.iter().copied().collect::<Vec<_>>(),
            [11, 12]
        );
        assert_eq!(
            affected.instances.iter().copied().collect::<Vec<_>>(),
            [70, 71]
        );
        assert_eq!(
            affected.pairs_json().unwrap().as_deref(),
            Some("[[11,71],[12,70]]")
        );
    }

    #[test]
    fn retention_mutations_follow_prelock_and_final_delete_rechecks_guards() {
        let source = include_str!("syn_retention_svc.rs");
        let log_start = source.find("async fn delete_delivery_logs").unwrap();
        let run_start = source.find("async fn delete_source_runs").unwrap();
        let logs = &source[log_start..run_start];
        let prelock = logs.find("lock_groups_before_mutation").unwrap();
        let delete = logs.find("delete from syn_delivery_log l").unwrap();
        let unlink = logs.find("update syn_error_group_instance gi").unwrap();
        assert!(
            prelock < delete && prelock < unlink,
            "日志删除/解绑前必须预锁"
        );
        let final_delete = &logs[delete..];
        assert!(final_delete.contains("l.create_ms < $2"));
        assert!(final_delete.contains("returning l.id, l.group_id, l.instance_id"));

        let relation_start = source.find("async fn delete_orphan_relations").unwrap();
        let instance_delete = source.find("async fn delete_orphan_instances").unwrap();
        let relations = &source[relation_start..instance_delete];
        let prelock = relations.find("lock_groups_before_mutation").unwrap();
        let delete = relations
            .find("delete from syn_error_group_instance gi")
            .unwrap();
        assert!(prelock < delete, "删除 gi 前必须预锁");
        let final_delete = &relations[delete..];
        for guard in [
            "gi.last_failure_ms < $2",
            "gi.recovered_ms is null or gi.recovered_ms < $2",
            "not exists (",
            "l.group_id = gi.group_id",
            "l.instance_id = gi.instance_id",
        ] {
            assert!(
                final_delete.contains(guard),
                "最终删除缺少保护条件: {guard}"
            );
        }

        let facts_start = source.find("async fn recalc_relation_facts").unwrap();
        let facts_end = source.find("async fn recalc_group_summaries").unwrap();
        let facts = &source[facts_start..facts_end];
        assert!(facts.contains("jsonb_array_elements($1::jsonb)"));
        assert!(facts.contains("a.group_id = l.group_id and a.instance_id = l.instance_id"));
        assert!(
            !facts.contains("a.id = l.group_id"),
            "不得按整组更新未锁实例"
        );
    }
}
