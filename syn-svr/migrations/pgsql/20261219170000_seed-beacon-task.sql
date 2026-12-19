-- 懋特 beacon.bcon → dtwrs.dtw_beacon 任务的完整种子，并把页面改出来、没进仓库的
-- 字段映射补齐。
--
-- 背景：这个任务 2026-12-07 起就是在生产页面上建、在页面上改的，spec 只存在库里。
-- 仓库里只有 mode（20261216）和 oldCode（20261218）两条补映射的迁移，
-- battery / infoUpdateMs / geoLongitude / geoLatitude 以及 geom 的仿射常数一直是
-- 页面直接改的；换库、重建环境时不只是少几条映射，整个任务都不存在。
--
-- 本迁移两件事，都可重复执行：
--   1) 任务不存在 → 按生产 v8 的规格整条插入（21 条映射全部带上）；
--   2) 任务已存在 → 只补缺失的映射行（按 to 判断），已有行一律不动，不覆盖页面上的调整。
-- 生效：随 syn-svr 启动执行，随后调 POST /syn/task/reload 重建任务快照。
--
-- 注意：本文件里的 geom 那一行仍是页面上的仿射常数。改成「syn 不送 geom、
-- 由 dtw-rs 按控制点现算」是下一条迁移（20261219173000），两条按顺序生效。

begin;

-- 生产 v8 的完整 spec 与其中的映射行，供下面两个分支共用
create temporary table _beacon_seed on commit drop as
select $spec${
  "match": [
    {
      "any": [
        {
          "op": "eq",
          "field": "$.source.table",
          "scope": "record",
          "value": "bcon"
        }
      ]
    }
  ],
  "rules": [
    {
      "kind": "if",
      "branches": [
        {
          "then": [
            {
              "code": "not_found",
              "kind": "outcome",
              "verdict": "skip"
            }
          ],
          "scope": "body",
          "assert": [
            {
              "op": "eq",
              "scope": "status",
              "value": 404
            }
          ]
        }
      ]
    },
    {
      "kind": "if",
      "branches": [
        {
          "then": [
            {
              "code": "upstream_unavailable",
              "kind": "outcome",
              "verdict": "retriable"
            }
          ],
          "scope": "body",
          "assert": [
            {
              "op": "in",
              "scope": "status",
              "value": [
                500,
                502,
                503,
                504
              ]
            }
          ]
        }
      ]
    },
    {
      "kind": "if",
      "branches": [
        {
          "then": [
            {
              "code": "ok",
              "kind": "outcome",
              "verdict": "success"
            }
          ],
          "scope": "body",
          "assert": [
            {
              "op": "in",
              "scope": "status",
              "value": [
                200,
                201,
                204
              ]
            }
          ]
        }
      ]
    },
    {
      "kind": "if",
      "branches": [
        {
          "then": [
            {
              "code": "business_error",
              "kind": "outcome",
              "verdict": "fatal"
            }
          ],
          "scope": "body",
          "assert": [
            {
              "op": "lt",
              "field": "$.result",
              "scope": "body",
              "value": 0
            }
          ]
        }
      ]
    },
    {
      "code": "unclassified",
      "kind": "outcome",
      "verdict": "fatal"
    }
  ],
  "topic": "mt-beacon-to-dtwrs-dtw-beacon",
  "guards": [
    {
      "when": {
        "op": "ne",
        "field": "$.op",
        "value": "d"
      },
      "assert": [
        {
          "op": "present",
          "field": "$.after.mac",
          "scope": "record"
        },
        {
          "op": "present",
          "field": "$.after.lon",
          "scope": "record"
        },
        {
          "op": "present",
          "field": "$.after.lat",
          "scope": "record"
        }
      ],
      "on_fail": {
        "code": "missing_source_key",
        "message": "mac 或经纬度为空，跳过",
        "verdict": "skip"
      }
    }
  ],
  "target": {
    "base": "/dtw/beacon",
    "kind": "http",
    "service": "dtw-rs-svr",
    "on_conflict": "update"
  },
  "actions": [
    {
      "op": "c",
      "body": "mapped",
      "path": "/sync-by-code",
      "method": "POST",
      "headers": [
        {
          "from": "$.after.updator_id",
          "name": "X-User-Id",
          "default": "2"
        }
      ]
    },
    {
      "op": "r",
      "body": "mapped",
      "path": "/sync-by-code",
      "method": "POST",
      "headers": [
        {
          "from": "$.after.updator_id",
          "name": "X-User-Id",
          "default": "2"
        }
      ]
    },
    {
      "op": "u",
      "body": "mapped",
      "path": "/sync-by-code",
      "method": "POST",
      "headers": [
        {
          "from": "$.after.updator_id",
          "name": "X-User-Id",
          "default": "2"
        }
      ]
    },
    {
      "op": "d",
      "body": "none",
      "path": "/by-code",
      "query": [
        {
          "from": "$.before.mac",
          "name": "code"
        }
      ],
      "method": "DELETE",
      "headers": [
        {
          "from": "$.before.updator_id",
          "name": "X-User-Id",
          "default": "2"
        }
      ]
    }
  ],
  "enabled": true,
  "mapping": {
    "rows": [
      {
        "fn": [
          "trim",
          "strip_nul"
        ],
        "to": "code",
        "from": "$.after.mac",
        "on_null": "omit",
        "on_empty": "omit"
      },
      {
        "fn": [
          "trim"
        ],
        "to": "oldCode",
        "from": "$.before.mac",
        "on_null": "omit",
        "on_empty": "omit"
      },
      {
        "fn": [
          "trim"
        ],
        "to": "name",
        "from": "$.after.name",
        "on_null": "keep",
        "on_empty": "null"
      },
      {
        "fn": [
          "wkt_point(101364.201313989353,1030.287823021936,-11146323.12751756236,-944.021376910601,110737.752234320214,-2605626.042061934248)"
        ],
        "to": "geom",
        "from": "$.after",
        "on_null": "omit",
        "on_empty": "omit"
      },
      {
        "fn": [
          "to_str"
        ],
        "to": "floor",
        "from": "$.after.floor_id",
        "on_null": "omit",
        "on_empty": "keep"
      },
      {
        "fn": [
          "to_bool_01"
        ],
        "to": "enabled",
        "from": "$.after.state",
        "default": false,
        "on_null": "fallback",
        "on_empty": "keep"
      },
      {
        "to": "updateMs",
        "from": "$.ts_ms",
        "on_null": "omit",
        "on_empty": "keep"
      },
      {
        "to": "geoLongitude",
        "from": "$.after.lon",
        "on_null": "omit",
        "on_empty": "omit"
      },
      {
        "to": "geoLatitude",
        "from": "$.after.lat",
        "on_null": "omit",
        "on_empty": "omit"
      },
      {
        "to": "battery",
        "from": "$.after.battery",
        "on_null": "omit",
        "on_empty": "keep"
      },
      {
        "fn": [
          "shift_ms(-28800000)"
        ],
        "to": "infoUpdateMs",
        "from": "$.after.update_time",
        "on_null": "omit",
        "on_empty": "keep"
      },
      {
        "to": "mode",
        "from": "$.after.mode",
        "on_null": "omit",
        "on_empty": "keep"
      }
    ]
  },
  "exclusive": true,
  "sort_order": 110
}$spec$::jsonb as spec,
       $rows$[
  {
    "fn": [
      "trim",
      "strip_nul"
    ],
    "to": "code",
    "from": "$.after.mac",
    "on_null": "omit",
    "on_empty": "omit"
  },
  {
    "fn": [
      "trim"
    ],
    "to": "oldCode",
    "from": "$.before.mac",
    "on_null": "omit",
    "on_empty": "omit"
  },
  {
    "fn": [
      "trim"
    ],
    "to": "name",
    "from": "$.after.name",
    "on_null": "keep",
    "on_empty": "null"
  },
  {
    "fn": [
      "wkt_point(101364.201313989353,1030.287823021936,-11146323.12751756236,-944.021376910601,110737.752234320214,-2605626.042061934248)"
    ],
    "to": "geom",
    "from": "$.after",
    "on_null": "omit",
    "on_empty": "omit"
  },
  {
    "fn": [
      "to_str"
    ],
    "to": "floor",
    "from": "$.after.floor_id",
    "on_null": "omit",
    "on_empty": "keep"
  },
  {
    "fn": [
      "to_bool_01"
    ],
    "to": "enabled",
    "from": "$.after.state",
    "default": false,
    "on_null": "fallback",
    "on_empty": "keep"
  },
  {
    "to": "updateMs",
    "from": "$.ts_ms",
    "on_null": "omit",
    "on_empty": "keep"
  },
  {
    "to": "geoLongitude",
    "from": "$.after.lon",
    "on_null": "omit",
    "on_empty": "omit"
  },
  {
    "to": "geoLatitude",
    "from": "$.after.lat",
    "on_null": "omit",
    "on_empty": "omit"
  },
  {
    "to": "battery",
    "from": "$.after.battery",
    "on_null": "omit",
    "on_empty": "keep"
  },
  {
    "fn": [
      "shift_ms(-28800000)"
    ],
    "to": "infoUpdateMs",
    "from": "$.after.update_time",
    "on_null": "omit",
    "on_empty": "keep"
  },
  {
    "to": "mode",
    "from": "$.after.mode",
    "on_null": "omit",
    "on_empty": "keep"
  }
]$rows$::jsonb as rows;

-- 1) 任务不存在时整条插入，并把这条 spec 记一版历史
with inserted as (
    insert into syn_task
        (id, name, topic, sort_order, enabled, exclusive, spec, version, remark,
         creater_id, create_ms, updater_id, update_ms)
    select 4248815699821404160,
           '懋特 beacon.bcon→dtwrs.dtw_beacon',
           'mt-beacon-to-dtwrs-dtw-beacon',
           110,
           true,
           true,
           s.spec,
           8,
           '种子：v8 规格入库；页面仍可继续调整',
           2,
           1796610507886,
           2,
           1797570731011
      from _beacon_seed s
     where not exists (
             select 1 from syn_task t
              where t.id = 4248815699821404160
                 or t.topic = 'mt-beacon-to-dtwrs-dtw-beacon'
           )
    returning id, version, spec, remark, create_ms
)
insert into syn_task_version
    (id, task_id, version, spec, remark, creater_id, create_ms, updater_id, update_ms)
select coalesce((select max(id) from syn_task_version), 0) + 1,
       i.id,
       i.version,
       i.spec,
       i.remark,
       2,
       i.create_ms,
       2,
       i.create_ms
  from inserted i;

-- 2) 任务已存在时补齐缺失的映射行（battery / infoUpdateMs / geoLongitude / geoLatitude）
with target_task as (
    select t.id, t.spec
      from syn_task t
     where t.topic = 'mt-beacon-to-dtwrs-dtw-beacon'
       and t.spec #>> '{target,base}' = '/dtw/beacon'
), have as (
    select tt.id,
           coalesce(jsonb_agg(r.value ->> 'to'), '[]'::jsonb) as tos
      from target_task tt
      left join lateral jsonb_array_elements(
                      coalesce(tt.spec #> '{mapping,rows}', '[]'::jsonb)
                  ) as r(value) on true
     group by tt.id
), add_rows as (
    select h.id,
           jsonb_agg(w.value order by w.ord) as rows_add
      from have h
      cross join _beacon_seed s
      cross join lateral jsonb_array_elements(s.rows) with ordinality as w(value, ord)
     where not h.tos ? (w.value ->> 'to')
     group by h.id
), updated as (
    update syn_task t
       set spec = jsonb_set(
                      t.spec,
                      '{mapping,rows}',
                      coalesce(t.spec #> '{mapping,rows}', '[]'::jsonb) || a.rows_add,
                      false
                  ),
           version = t.version + 1,
           updater_id = 2,
           update_ms = (extract(epoch from now()) * 1000)::bigint
      from add_rows a
     where t.id = a.id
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
