-- 懋特 beacon.bcon → dtwrs.dtw_beacon：不再由 syn 送 geom。
--
-- 起因：geom 有两个作者，参数还不是同一套。
--   * syn 任务的 geom 行用 wkt_point(6 个仿射常数) 从 lon/lat 算 Unity 坐标，
--     常数是 2026-12-07 定版后写死在 spec 里的；
--   * dtw-rs 的 POST /dtw/beacon/rebuild-geom 用 dtw_control_point 的标定现算。
-- 控制点 2026-12-14 调整过之后，两边对同一个点差 1~4 m（分厂仓库一带 3.2 m、
-- 最大 4.1 m），谁后写谁赢：rebuild 把台账改对，下一条报文又按老仿射写回去。
-- 2026-12-18 那次重算改了 447 行，之后这 447 行只要来一条报文就会被改回旧值。
--
-- 处理：位置只留一个作者。syn 删掉 geom 映射，只送 geoLongitude / geoLatitude，
-- 由 dtw-rs 在 sync-by-code 里按当前控制点现算（与 rebuild-geom 同一个格式化函数）。
-- 因此本迁移必须**在 dtw-rs 支持 geom 缺省之后再执行**，否则同步会因 geom 为空被拒。
--
-- 可重复执行；没有 geom 行时整段跳过。

begin;

with target_task as (
    select t.id, t.spec
      from syn_task t
     where t.topic = 'mt-beacon-to-dtwrs-dtw-beacon'
       and t.spec #>> '{target,base}' = '/dtw/beacon'
       and exists (
               select 1
                 from jsonb_array_elements(t.spec #> '{mapping,rows}') as r(row)
                where r.row ->> 'to' = 'geom'
           )
), updated as (
    update syn_task t
       set spec = jsonb_set(
                      t.spec,
                      '{mapping,rows}',
                      (
                          select coalesce(jsonb_agg(r.row order by r.ord), '[]'::jsonb)
                            from jsonb_array_elements(t.spec #> '{mapping,rows}')
                                 with ordinality as r(row, ord)
                           where r.row ->> 'to' <> 'geom'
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
