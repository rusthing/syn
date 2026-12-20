import { useState } from "react";
import { Fingerprint, Search } from "lucide-react";
import { Button } from "@/components/ui/Button";
import { Input } from "@/components/ui/Field";
import { PanelState } from "@/components/ui/Panel";
import { PageHeader } from "@/components/page";
import { SpecTable, specColumnFilterParams, type SpecColumn } from "@/components/SpecTable";
import type { ColumnFilterValues } from "@/components/crud/column-filter";
import { formatCompact, formatRelative } from "@/lib/time";
import { useIdem } from "@/hooks/use-idem";
import { useDebounced } from "@/hooks/use-debounce";
import type { IdemRecord } from "@/lib/api/types";
import { VerdictBadge } from "@/components/spec/badges";
import { cn } from "@/lib/utils";

/** 后端排序字段：列 dataIndex → 实体列名（`_orderBy` 与列筛选都按这个口径走） */
const SORT_FIELDS: Record<string, string> = {
  idem_key: "idem_key",
  verdict: "verdict",
  first_ms: "create_ms",
  last_ms: "update_ms",
};

/** 「最近结论」的枚举码：与 `SyncVerdict` 一致（0 成功 / 1 跳过 / 2 失败 / 3 可重试） */
const VERDICT_OPTIONS = [
  { value: "0", label: "成功" },
  { value: "1", label: "跳过" },
  { value: "2", label: "失败" },
  { value: "3", label: "可重试" },
];

/** 台账一页 25 行：与其它列表一致，切片由后端做 */
const PAGE_SIZE = 25;

/**
 * 幂等台账。
 *
 * 键是 `(task_id, idem_key)`：同一个 key 在同一个任务下只成功一次，重复的记为
 * 「命中」。扇出时每个任务各记各的 —— 共用一个 key 空间会让「A 成功、B 失败」
 * 变成「B 被 A 挡掉」。
 */
export function IdemPage() {
  const [keyword, setKeyword] = useState("");
  const [page, setPage] = useState(1);
  const [sort, setSort] = useState<{ key: string; dir: "asc" | "desc" } | null>(null);
  const [columnFilters, setColumnFilters] = useState<ColumnFilterValues>({});
  const debounced = useDebounced(keyword, 250);

  // 列必须在查询之前定义：列筛选参数由 columns 推导，声明顺序反了读到的是 TDZ。
  // 任务名不在台账表里（台账只存 task_id），后端按名称先查任务再按 `task_id IN` 收窄，
  // 所以这一列给独立字段名，其余列按 `SORT_FIELDS` 推断实体列。
  const columns: SpecColumn<IdemRecord>[] = [
    {
      title: "任务",
      dataIndex: "task_name",
      width: 150,
      sortable: true,
      fixed: "left",
      filter: { field: "task_name", required: true, placeholder: "任务名" },
      render: (value) => <span className="font-mono text-[11px]">{String(value ?? "")}</span>,
    },
    {
      title: "幂等键",
      dataIndex: "idem_key",
      width: 320,
      sortable: true,
      ellipsis: true,
      filter: { required: true, placeholder: "幂等键片段" },
      render: (value) => (
        <span className="font-mono text-[11px] text-ink-soft" title={String(value ?? "")}>
          {String(value ?? "")}
        </span>
      ),
    },
    {
      // 一个键只有一行，表里没有「命中次数」字段，`hits` 由前端固定给 1：
      // 既不能排序也不能筛选（SQL 里没有这一列）。
      title: "命中次数",
      dataIndex: "hits",
      width: 92,
      align: "center",
      render: (_value, record) => (
        <span
          className={cn(
            "tnum inline-flex min-w-6 items-center justify-center rounded px-1.5 font-mono text-[11px]",
            record.hits > 1 ? "bg-warn-soft text-warn" : "bg-ink/[0.05] text-muted",
          )}
        >
          {record.hits}
        </span>
      ),
    },
    {
      title: "最近结论",
      dataIndex: "verdict",
      width: 84,
      sortable: true,
      filter: { type: "number", options: VERDICT_OPTIONS, required: true },
      render: (value) => <VerdictBadge verdict={value as IdemRecord["verdict"]} />,
    },
    {
      title: "首次",
      dataIndex: "first_ms",
      width: 132,
      align: "right",
      sortable: true,
      filter: { type: "datetime", precision: "datetime", required: true },
      render: (value) => (
        <span className="font-mono text-[10.5px] text-muted">
          {typeof value === "number" ? formatCompact(value) : "—"}
        </span>
      ),
    },
    {
      title: "最近",
      dataIndex: "last_ms",
      width: 132,
      align: "right",
      sortable: true,
      filter: { type: "datetime", precision: "datetime", required: true },
      render: (value) => (
        <span className="font-mono text-[10.5px] text-muted">
          {typeof value === "number" ? formatRelative(value) : "—"}
        </span>
      ),
    },
  ];

  // 列筛选与关键字随分页请求一起发给后端：`total` 是筛选后的总数，翻页才有意义。
  const { data, isLoading, error, refetch } = useIdem({
    _page: page,
    _size: PAGE_SIZE,
    _keyword: debounced.trim() || undefined,
    _orderBy: sort ? `${sort.key}:${sort.dir}` : undefined,
    ...specColumnFilterParams(columns, columnFilters, SORT_FIELDS),
  });

  const list = data?.list ?? [];
  const dup = list.filter((r) => r.hits > 1).length;

  return (
    <>
      <PageHeader
        title="幂等台账"
        subtitle="快照重放、重叠回读、人工重投可能送来同一份数据；命中已有记录就按已处理对待，不再写库、不再发下游。"
      />

      <div className="flex min-h-0 flex-1 flex-col">
        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-3 py-2.5">
          <div className="relative">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted" />
            <Input
              value={keyword}
              placeholder="幂等键 / 任务"
              className="h-8 w-[240px] pl-8 text-[12.5px]"
              onChange={(e) => {
                setKeyword(e.target.value);
                setPage(1);
              }}
            />
          </div>
          {dup > 0 && (
            <span className="ml-auto text-[11.5px] text-warn">本页重复命中 {dup} 条</span>
          )}
        </div>

        {error && !isLoading && (
          <div className="mb-3 rounded-lg border border-line bg-surface p-4">
            <PanelState
              title="幂等台账加载失败"
              description={(error as Error).message}
              action={
                <Button size="sm" onClick={() => void refetch()}>
                  重试
                </Button>
              }
            />
          </div>
        )}

        <SpecTable<IdemRecord>
          pageKey="idem"
          minWidth={820}
          onReload={() => void refetch()}
          columns={columns}
          dataSource={list}
          loading={isLoading}
          sort={sort ? { field: sort.key, dir: sort.dir } : null}
          onSortChange={(next) => {
            setPage(1);
            setSort(next ? { key: next.field, dir: next.dir } : null);
          }}
          sortFields={SORT_FIELDS}
          columnFilters={columnFilters}
          onColumnFiltersChange={(next) => {
            setPage(1);
            setColumnFilters(next);
          }}
          pagination={{
            current: page,
            pageSize: PAGE_SIZE,
            total: data?.total ?? 0,
            onChange: (next) => setPage(next),
          }}
          locale={{ emptyText: "还没有幂等记录。台账在第一次成功投递后开始积累。" }}
        />
      </div>

      <div className="mt-3 flex shrink-0 items-start gap-2 rounded-xl border border-line bg-surface px-3 py-2.5">
        <Fingerprint className="mt-0.5 size-4 shrink-0 text-muted" />
        <p className="text-[11.5px] leading-relaxed text-muted">
          键由执行器生成：<code className="font-mono">topic + 主键 + 版本号</code> 的摘要。同一条记录改报文重投不会命中
          —— 那是「新的处理」，不该被旧台账挡住。命中次数持续增长的键，通常在说明上游在反复重放。
        </p>
      </div>
    </>
  );
}
