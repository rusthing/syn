-- 懋特 beacon.bcon → dtwrs.dtw_beacon 同步任务补 mode 映射。
-- 源端 bcon.mode 与 dtw_beacon.mode 同名：1=蓝牙、3=UWB；老快照不带该列，
-- on_null=omit 表示本次不覆盖台账已有模式。按 topic + target.base 命中任务，
-- 不写死任务 ID；已存在 mode 映射时整段跳过，重复执行安全。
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
                where r.row ->> 'to' = 'mode'
           )
), updated as (
    update syn_task t
       set spec = jsonb_set(
                      t.spec,
                      '{mapping,rows}',
                      coalesce(t.spec #> '{mapping,rows}', '[]'::jsonb)
                        || jsonb_build_array(
                               jsonb_build_object(
                                   'to', 'mode',
                                   'from', '$.after.mode',
                                   'on_null', 'omit',
                                   'on_empty', 'keep'
                               )
                           ),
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
