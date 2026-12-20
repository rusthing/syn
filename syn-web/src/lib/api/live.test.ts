/**
 * 实时模式 wire → 实体的契约测试。
 *
 * 这些断言锁的不是「转换逻辑写对了」，而是**后端的输出形状**：哪天有人把
 * `SynTaskVo` 改成 snake_case、把 `U64` 换成数字、或在 `SyncVerdict` 上挂了
 * serde 字符串序列化，前端不会白屏也不会报错，只会安静地显示错数据。
 * 所以每个转换点都要有一个用例，改 VO 时这里先红。
 *
 * 只 stub `fetch`，不启动服务：这一层的职责是拆信封与改字段名，不是连通性。
 */

import { afterEach, describe, expect, it, vi } from "vitest";
import {
  liveDatasources,
  liveDeliveries,
  liveIdem,
  liveOverview,
  liveRegistry,
  liveSources,
  liveTasks,
} from "./live";
import type { SourceSaveInput } from "./types";

function reply(extra: unknown) {
  return {
    ok: true,
    status: 200,
    text: () =>
      Promise.resolve(
        JSON.stringify({ result: 1, msg: "ok", timestamp: "1763000000000", extra }),
      ),
  } as unknown as Response;
}

/** 按调用顺序给出若干响应；同时把每次的 URL 记下来，验 query 参数改名 */
function stubFetch(...extras: unknown[]) {
  const urls: string[] = [];
  const spy = vi.fn((input: string | URL | Request) => {
    urls.push(String(input));
    const extra = extras.shift();
    return Promise.resolve(reply(extra));
  });
  vi.stubGlobal("fetch", spy);
  return urls;
}

/** 写请求要连 method / body 一起看：字段改名和字典整数都只在这里能验到 */
function capture(...extras: unknown[]) {
  const calls: Array<{ url: string; init: RequestInit }> = [];
  const spy = vi.fn((input: string | URL | Request, init?: RequestInit) => {
    calls.push({ url: String(input), init: init ?? {} });
    return Promise.resolve(reply(extras.shift()));
  });
  vi.stubGlobal("fetch", spy);
  return calls;
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const taskVo = {
  id: "18446744073709551615",
  name: "人员同步",
  topic: "adm.person",
  sortOrder: 10,
  enabled: true,
  exclusive: true,
  version: 3,
  spec: { topic: "adm.person", sort_order: 10, target: {}, mapping: { rows: [] } },
  createrId: "100237",
  createMs: "1763000000000",
  updaterId: "100238",
  updateMs: "1763000001000",
};

describe("liveTasks", () => {
  it("PageRx → Page：total 去字符串，审计列回 snake_case，排序列以 VO 为准", async () => {
    stubFetch({ pageNum: "1", total: "7", list: [taskVo] });
    const page = await liveTasks.page({ _page: 2, enabled: false });

    expect(page.total).toBe(7);
    expect(page.list).toHaveLength(1);
    const task = page.list[0];
    expect(task.id).toBe("18446744073709551615"); // U64 不被 Number 截断
    expect(task.sort_order).toBe(10);
    expect(task.name).toBe("人员同步");
    expect(task.creater_id).toBe("100237");
    expect(task.create_ms).toBe("1763000000000");
    expect(task.updater_id).toBe("100238");
    expect(task.update_ms).toBe("1763000001000");
    // 后端没有逐任务统计：诚实置 0，不编数
    expect(task.stats).toEqual({
      total: 0,
      success: 0,
      skip: 0,
      fatal: 0,
      retriable: 0,
      p95_ms: 0,
      last_hit_ms: null,
    });
  });

  it("列表走 search/page（列筛选只有它认），分页用 `_page` / `_size`", async () => {
    const urls = stubFetch({ total: "0", list: [] });
    await liveTasks.page({ _page: 2, _size: 20, enabled: false, _keyword: "人" });
    expect(urls[0]).toContain("/syn/task/search/page");
    expect(urls[0]).toContain("_page=2");
    expect(urls[0]).toContain("_size=20");
    expect(urls[0]).toContain("_keyword=");
    // 列筛选的等值参数原样透传，`false` 不能被当成空值丢掉
    expect(urls[0]).toContain("enabled=false");
  });

  it("reload 的 Ro<u64>.extra → { count }", async () => {
    stubFetch(12);
    await expect(liveTasks.reload()).resolves.toEqual({ count: 12 });
  });

  it("remove 的 Ro<()> 没有 extra，落成 null", async () => {
    stubFetch(undefined);
    await expect(liveTasks.remove("1")).resolves.toBeNull();
  });

  it("toggle 发 PUT /enabled 且只取权威 enabled，不解析完整任务实体", async () => {
    const calls = capture({ ...taskVo, enabled: false });
    await expect(liveTasks.toggle("18446744073709551615", false)).resolves.toEqual({
      id: "18446744073709551615",
      enabled: false,
    });
    expect(calls[0].url).toContain("/syn/task/18446744073709551615/enabled");
    expect(calls[0].init.method).toBe("PUT");
    expect(JSON.parse(String(calls[0].init.body))).toEqual({ enabled: false });
  });

  it("toggle 的 extra 为 null 时不抛错，退回请求值（成功的启停不能被判成失败）", async () => {
    capture(null);
    await expect(liveTasks.toggle("1", true)).resolves.toEqual({ id: "1", enabled: true });
  });
});

describe("liveSources", () => {
  const sourceVo = {
    id: "42",
    code: "adm_person",
    name: "人员表",
    kind: 0,
    topic: "source:adm_person",
    enabled: true,
    intervalDuration: "30s",
    batchSize: 500,
    spec: {
      datasource: "adm",
      mode: "cursor",
      table: "adm.person",
      cursor_field: "updated_at",
      cursor_type: "timestamptz",
      tie_field: "id",
      tie_type: "bigint",
    },
    version: 1,
    cursor: {
      position: "1763003520,8821",
      rowsSynced: 184320,
      lastRunMs: "1763003520000",
      lastError: null,
    },
    createrId: "0",
    createMs: "1762900000000",
    updaterId: "0",
    updateMs: "1763003520000",
  };

  it("字典整数 → 小写字符串，游标字段名与层级按前端实体还原", async () => {
    stubFetch([sourceVo]);
    const [source] = await liveSources.list();
    expect(source.kind).toBe("sql");
    expect(source.interval_duration).toBe("30s");
    expect(source.batch_size).toBe(500);
    expect(source.cursor).toEqual({
      position: "1763003520,8821",
      updated_ms: "1763003520000",
      rows_total: 184320,
    });
    expect(source.last_run_ms).toBe("1763003520000");
    expect(source.last_error).toBeNull();
    expect(source.last_rows).toBe(0); // 后端不存上一轮行数
  });

  it("pull：durationMs → duration_ms，并把本轮行数回填下一次 list", async () => {
    stubFetch(
      { rows: 37, durationMs: 128, success: 37, skip: 0, fatal: 0, retriable: 0, position: "p1" },
      [{ ...sourceVo, cursor: { ...sourceVo.cursor } }],
    );
    const result = await liveSources.pull("42");
    expect(result.rows).toBe(37);
    expect(result.duration_ms).toBe(128);
    expect(result.stalled).toBeNull();

    const [source] = await liveSources.list();
    expect(source.last_rows).toBe(37);
  });

  it("pull?reset=true：http 全量重跑要带上参数，fullDone 映射成 full_done", async () => {
    const calls = capture({
      rows: 0,
      durationMs: 12,
      success: 0,
      skip: 0,
      fatal: 0,
      retriable: 0,
      fullDone: true,
    });
    const result = await liveSources.pull("42", true);
    expect(calls[0]?.url).toContain("/syn/source/42/pull?reset=true");
    expect(result.full_done).toBe(true);
  });

  it("pull 不带 reset 时不加查询串，fullDone 缺省为 null", async () => {
    const calls = capture({ rows: 5, durationMs: 30, success: 5, skip: 0, fatal: 0, retriable: 0 });
    const result = await liveSources.pull("42");
    expect(calls[0]?.url).not.toContain("reset");
    expect(result.full_done).toBeNull();
  });

  it("pull 被卡住时把 stalled 透出来，界面才能说明为什么没继续推进", async () => {
    stubFetch({
      rows: 3,
      durationMs: 90,
      success: 3,
      skip: 0,
      fatal: 1,
      retriable: 0,
      stalled: "GUARD_FAILED",
    });
    await expect(liveSources.pull("42")).resolves.toMatchObject({
      rows: 3,
      stalled: "GUARD_FAILED",
    });
  });

  const saveInput: SourceSaveInput = {
    name: "人员表",
    kind: "sql",
    topic: "source:adm_person",
    enabled: true,
    intervalDuration: "30s",
    batchSize: 500,
    spec: {
      datasource: "adm",
      mode: "cursor",
      table: "adm.person",
      cursor_field: "updated_at",
      cursor_type: "timestamptz",
      tie_field: "id",
      tie_type: "bigint",
    },
    remark: "",
  };

  it("create 把 kind 的字符串转成 #[dic] 的 INT2，并去掉空 topic/remark", async () => {
    const calls = capture(sourceVo);
    await liveSources.create(saveInput);

    expect(calls[0].url).toBe("/syn/source");
    expect(calls[0].init.method).toBe("POST");
    const body = JSON.parse(String(calls[0].init.body));
    expect(body.kind).toBe(0); // sql
    expect(body.intervalDuration).toBe("30s");
    expect(body.spec.table).toBe("adm.person"); // JSONB 内部保持 snake_case
    expect(body.spec.cursor_field).toBe("updated_at");
    expect(body).not.toHaveProperty("id");
    expect(body.topic).toBe("source:adm_person");
    expect(body).not.toHaveProperty("remark");
  });

  it("http 数据抽取的 kind 是 1；写字符串会被后端 serde 挡掉", async () => {
    const calls = capture(sourceVo);
    await liveSources.create({ ...saveInput, kind: "http" });
    expect(JSON.parse(String(calls[0].init.body)).kind).toBe(1);
  });

  it("update 走 PUT /syn/source/{id}，id 不进 body", async () => {
    const calls = capture(sourceVo);
    await liveSources.update("18446744073709551615", { ...saveInput, id: "18446744073709551615" });
    expect(calls[0].url).toBe("/syn/source/18446744073709551615"); // U64 不截断
    expect(calls[0].init.method).toBe("PUT");
    expect(JSON.parse(String(calls[0].init.body))).not.toHaveProperty("id");
  });

  it("remove 走 DELETE，Vo 里的 remark 回到前端实体", async () => {
    const calls = capture(undefined, [{ ...sourceVo, remark: "联调用" }]);
    await expect(liveSources.remove("42")).resolves.toBeNull();
    expect(calls[0].init.method).toBe("DELETE");
    const [source] = await liveSources.list();
    expect(source.remark).toBe("联调用");
  });
});

describe("liveDatasources", () => {
  /** 完整 VO：U64 字符串、camelCase 审计列、脱敏 target，绝不含 url */
  const datasourceVo = {
    id: "18446744073709551615",
    code: "dtw",
    name: "定位库",
    target: "pgsql:5432/dtwrs_ui",
    maxConnections: 4,
    enabled: true,
    remark: "主库，只读账号",
    version: 3,
    createrId: "100237",
    createMs: "1762900000000",
    updaterId: "100238",
    updateMs: "1763000001000",
  };

  it("list：U64 字符串不截断、null 兜住、camelCase 审计列回 snake_case", async () => {
    const calls = capture([
      datasourceVo,
      // 最小 VO（真实后端只保证六项）+ target 为 null + maxConnections 是字符串
      { id: "42", code: "adm", name: "人员库", target: null, maxConnections: "8", enabled: false },
    ]);
    const rows = await liveDatasources.list();
    expect(calls[0].url).toBe("/syn/datasource/list");
    expect(rows[0]).toEqual({
      id: "18446744073709551615", // U64 不被 Number 截断
      code: "dtw",
      // 后端 VO 没带 engine 时按 postgres 兜底（多驱动之前的数据源都是 PG）
      engine: "postgres",
      name: "定位库",
      target: "pgsql:5432/dtwrs_ui",
      maxConnections: 4,
      enabled: true,
      remark: "主库，只读账号",
      version: 3,
      creater_id: "100237",
      create_ms: "1762900000000",
      updater_id: "100238",
      update_ms: "1763000001000",
    });
    // 形状漂移不报错：后端没给的字段诚实补 0 / null / 空串，界面显示「—」
    expect(rows[1]).toEqual({
      id: "42",
      code: "adm",
      engine: "postgres",
      name: "人员库",
      target: null,
      maxConnections: 8,
      enabled: false,
      remark: null,
      version: 0,
      creater_id: "",
      create_ms: "",
      updater_id: "",
      update_ms: "",
    });
    // 读接口一律是脱敏 VO，明文 url 绝不出现在实体里
    expect(rows[0]).not.toHaveProperty("url");
  });

  it("page：total 从 U64 字符串转 number，list 逐行走 toDatasource", async () => {
    stubFetch({ pageNum: "1", total: "2", list: [datasourceVo] });
    const page = await liveDatasources.page({ pageNum: 1, enabled: true });
    expect(page.total).toBe(2);
    expect(page.list[0].id).toBe("18446744073709551615");
    expect(page.list[0].code).toBe("dtw");
  });

  it("get 走 /syn/datasource/{id}，返回脱敏 VO（无 url）", async () => {
    const calls = capture(datasourceVo);
    const row = await liveDatasources.get("18446744073709551615");
    expect(calls[0].url).toBe("/syn/datasource/18446744073709551615");
    expect(row.code).toBe("dtw");
    expect(row).not.toHaveProperty("url");
  });

  const saveInput = {
    code: "dtw",
    name: "定位库",
    url: "postgres://user:pwd@db:5432/dtw",
    maxConnections: 4,
    enabled: true,
    remark: "主库",
  };

  it("create 带 url 明文走 POST；body 是 camelCase，与 DTO 同形", async () => {
    const calls = capture(datasourceVo);
    await liveDatasources.create(saveInput);
    expect(calls[0].url).toBe("/syn/datasource");
    expect(calls[0].init.method).toBe("POST");
    expect(JSON.parse(String(calls[0].init.body))).toEqual({
      code: "dtw",
      name: "定位库",
      url: "postgres://user:pwd@db:5432/dtw",
      maxConnections: 4,
      enabled: true,
      remark: "主库",
    });
  });

  it("update 编辑态 url 留空 → body 里省掉 url（不修改连接串）", async () => {
    const calls = capture(datasourceVo);
    await liveDatasources.update("18446744073709551615", { ...saveInput, url: "" });
    expect(calls[0].url).toBe("/syn/datasource/18446744073709551615");
    expect(calls[0].init.method).toBe("PUT");
    const body = JSON.parse(String(calls[0].init.body));
    expect(body).not.toHaveProperty("url");
    expect(body.code).toBe("dtw");
  });

  it("setEnabled 走 PUT /enabled，body 只带 enabled", async () => {
    const calls = capture(datasourceVo);
    await liveDatasources.setEnabled("42", false);
    expect(calls[0].url).toBe("/syn/datasource/42/enabled");
    expect(calls[0].init.method).toBe("PUT");
    expect(JSON.parse(String(calls[0].init.body))).toEqual({ enabled: false });
  });

  it("remove 走 DELETE，Ro<()> 落成 null", async () => {
    const calls = capture(undefined);
    await expect(liveDatasources.remove("42")).resolves.toBeNull();
    expect(calls[0].url).toBe("/syn/datasource/42");
    expect(calls[0].init.method).toBe("DELETE");
  });
});

describe("liveRegistry", () => {
  it("services：camelCase 原样，healthy 字符串转 number，缺省留 undefined", async () => {
    const calls = capture([
      { name: "dtw-rs-svr", healthy: "3" },
      { name: "alarm-svr" },
    ]);
    const rows = await liveRegistry.services();
    expect(calls[0].url).toBe("/syn/registry/services");
    expect(rows[0]).toEqual({ name: "dtw-rs-svr", healthy: 3 });
    expect(rows[1].name).toBe("alarm-svr");
    expect(rows[1].healthy).toBeUndefined();
  });
});

describe("liveDeliveries / liveIdem / liveOverview", () => {
  it("投递记录 camelCase → snake_case，可空字段缺省补 null/空串", async () => {
    stubFetch({
      total: "1",
      list: [
        {
          id: "9",
          taskName: "人员同步",
          verdict: "success",
          code: "ok",
          stage: "verdict",
          recordKey: "adm.person:0:17",
          latencyMs: 0,
          httpStatus: 200,
          createMs: "1763000000000",
        },
      ],
    });
    const page = await liveDeliveries.page({ task_name: "人员同步" });
    expect(page.list[0]).toMatchObject({
      task_name: "人员同步",
      record_key: "adm.person:0:17",
      latency_ms: 0,
      http_status: 200,
      create_ms: "1763000000000",
      topic: "",
      op: null,
      detail: null,
    });
  });

  it("投递查询的 task_name 要改名成 taskName", async () => {
    const urls = stubFetch({ total: "0", list: [] });
    await liveDeliveries.page({ task_name: "abc", verdict: "fatal" });
    expect(urls[0]).toContain("taskName=abc");
    expect(urls[0]).not.toContain("task_name");
  });

  it("幂等台账 INT2 verdict → 字符串，一行一个键所以 hits = 1", async () => {
    stubFetch({
      total: "2",
      list: [
        {
          id: "1",
          taskName: "t1",
          idemKey: "k1",
          verdict: 2,
          code: "bad",
          createMs: "1763000000000",
          updateMs: "1763000001000",
        },
        {
          id: "2",
          taskName: "t2",
          idemKey: "k2",
          verdict: 3,
          code: "retry",
          createMs: "1763000000000",
          updateMs: "1763000002000",
        },
      ],
    });
    const page = await liveIdem.page();
    expect(page.list[0]).toEqual({
      id: "1",
      task_name: "t1",
      idem_key: "k1",
      hits: 1,
      verdict: "fatal",
      first_ms: "1763000000000",
      last_ms: "1763000001000",
    });
    expect(page.list[1].verdict).toBe("retriable");
  });

  it("总览：统计列回 snake_case，hourMs 从 U64 字符串转成画图用的 number", async () => {
    stubFetch({
      window: "24h",
      total: 100,
      success: 95,
      skip: 2,
      fatal: 2,
      retriable: 1,
      p95Ms: 0,
      tasks: 4,
      enabledTasks: 3,
      sources: 2,
      stalledSources: 1,
      series: [{ hourMs: "1762999200000", success: 10, fatal: 1, retriable: 0 }],
      topFailures: [{ code: "GUARD_FAILED", taskName: "t1", count: 2 }],
    });
    const data = await liveOverview.get("24h");
    expect(data).toMatchObject({
      p95_ms: 0,
      enabled_tasks: 3,
      stalled_sources: 1,
      top_failures: [{ code: "GUARD_FAILED", task_name: "t1", count: 2 }],
    });
    expect(data.series[0]).toEqual({
      hour_ms: 1762999200000,
      success: 10,
      fatal: 1,
      retriable: 0,
    });
  });
});
