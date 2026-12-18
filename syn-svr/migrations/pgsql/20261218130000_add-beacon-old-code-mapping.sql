-- 懋特 beacon.bcon → dtwrs.dtw_beacon 同步任务补 oldCode 映射。
-- 源端同一行改 mac 时 CDC 是 u 事件，after.mac 是新码、before.mac 是旧码；
-- 只送 after.mac 的话下游找不到旧码那一行，会把改码当成新增再插一条，旧码
-- 台账永远匹配不到报文。带上 before.mac 后 dtw-rs 按旧码命中就地改名、保留
-- 目标 id。新增 / 快照事件没有 before，on_null=omit 表示不携带该字段。
-- 按 topic + target.base 命中任务，不写死任务 ID；已存在 oldCode 映射时整段
-- 跳过，重复执行安全（线上已通过 PUT /syn/task/{id} 改到 v8，这里会跳过）。
-- 生效：本迁移随 syn-svr 启动执行，随后调 POST /syn/task/reload 重建任务快照。

begin;

with target_task as (
    select t.id
      from syn_task t
     where t.topic = 'mt-beacon-to-dtwrs-dtw-beacon'
       and t.spec #>> '{target,base}' = '/dtw/beacon'
       and not exists (
               select 1
                 from jsonb_array_elements(t.spec -> 'mapping' -> 'rows') as r(row)
                where r.row ->> 'to' = 'oldCode'
           )
), updated as (
    update syn_task t
       set spec = jsonb_set(
                      t.spec,
                      '{mapping,rows}',
                      jsonb_build_array(
                          jsonb_build_object(
                              'to', 'oldCode',
                              'from', '$.before.mac',
                              'fn', jsonb_build_array('trim'),
                              'on_null', 'omit',
                              'on_empty', 'omit'
                          )
                      ) || coalesce(t.spec #> '{mapping,rows}', '[]'::jsonb),
                      false
                  ),
           version = t.version + 1,
           updater_id = 2,
           update_ms = (extract(epoch from now()) * 1000)::bigint
      from target_task x
     where t.id = x.id
  returning t.id, t.version, t.spec, t.remark
)
insert into syn_task_version
    (id, task_id, version, spec, remark, creater_id, create_ms, updater_id, update_ms)
select coalesce((select max(id) from syn_task_version), 0) + row_number() over (order by u.id),
       u.id,
       u.version,
       u.spec,
       u.remark,
       2,
       (extract(epoch from now()) * 1000)::bigint,
       2,
       (extract(epoch from now()) * 1000)::bigint
  from updated u;

commit;
