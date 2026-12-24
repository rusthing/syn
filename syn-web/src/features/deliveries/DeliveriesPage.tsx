import { useEffect, useMemo, useState } from "react";
import { orderByParam } from "@/lib/table-sort";
import { Link, useNavigate } from "react-router-dom";
import { Search } from "lucide-react";
import { Button } from "@/components/ui/Button";
import { Input } from "@/components/ui/Field";
import { Panel, PanelState } from "@/components/ui/Panel";
import { Drawer } from "@/components/ui/Drawer";
import { PageHeader } from "@/components/page";
import { SpecTable, specColumnFilterParams, type SpecColumn, type SpecSort } from "@/components/SpecTable";
import type { ColumnFilterValues } from "@/components/crud/column-filter";
import { formatCompact, formatDuration } from "@/lib/time";
import type { Delivery, Verdict } from "@/lib/api/types";
import { useDeliveries } from "@/hooks/use-deliveries";
import { useAllTasks } from "@/hooks/use-tasks";
import { useDebounced } from "@/lib/use-debounce";
import { StageBadge, VerdictBadge } from "@/components/spec/badges";

const VERDICT_FILTERS: Array<{ value: "" | Verdict; label: string }> = [
  { value: "", label: "全部" },
  { value: "fatal", label: "失败" },
  { value: "retriable", label: "重试" },
  { value: "skip", label: "跳过" },
  { value: "success", label: "成功" },
];

const PAGE_SIZE = 25;

export function DeliveriesPage() {
  const [keyword, setKeyword] = useState("");
  const [page, setPage] = useState(1);
  const [sorts, setSorts] = useState<SpecSort[]>([]);
  const [colFilters, setColFilters] = useState<ColumnFilterValues>({});
  const [selected, setSelected] = useState<Delivery | null>(null);
  const navigate = useNavigate();

  const { data: tasks } = useAllTasks();

  /** 列声明：筛选条件都挂在列上，工具条只留跨字段关键字 */
  const columns: SpecColumn<Delivery>[] = [
    {
      key: "task_name",
      title: "任务",
      width: 132,
      render: (_value, d) => <span className="font-mono text-[11px]">{d.task_name || "—"}</span>,
      filter: { field: "task_name", options: (tasks ?? []).map((task) => ({ value: task.name, label: task.name })) },
    },
    {
      key: "create_ms",
      title: "时间",
      width: 108,
      className: "whitespace-nowrap font-mono text-[11px] text-muted",
      render: (_value, d) => formatCompact(d.create_ms),
      filter: { field: "create_ms", type: "datetime", precision: "datetime" },
    },
    {
      key: "op",
      title: "op",
      width: 64,
      align: "center",
      className: "font-mono text-[11px] uppercase text-muted",
      render: (_value, d) => d.op ?? "—",
      filter: { field: "op", options: [{ value: "insert", label: "insert" }, { value: "update", label: "update" }, { value: "delete", label: "delete" }] },
    },
    {
      key: "verdict",
      title: "结论",
      width: 84,
      render: (_value, d) => <VerdictBadge verdict={d.verdict} dot />,
      filter: { field: "verdict", options: VERDICT_FILTERS.filter((item) => item.value).map((item) => ({ value: item.value, label: item.label })) },
    },
    {
      key: "code",
      title: "分类码",
      width: 150,
      className: "font-mono text-[11px] text-ink-soft",
      render: (_value, d) => d.code,
      filter: { field: "code", type: "text", exact: true },
    },
    {
      key: "stage",
      title: "段",
      width: 62,
      render: (_value, d) => <StageBadge stage={d.stage} />,
      filter: {
        field: "stage",
       
        options: [
          { value: "mapping", label: "映射" },
          { value: "guard", label: "守卫" },
          { value: "action", label: "动作" },
          { value: "transport", label: "传输" },
          { value: "verdict", label: "判定" },
          { value: "extract", label: "抽取" },
        ],
      },
    },
    {
      key: "record_key",
      title: "记录键",
      width: 210,
      className: "font-mono text-[10.5px] text-muted",
      render: (_value, d) => <div className="max-w-[210px] truncate"><span title={d.record_key ?? ""}>{d.record_key ?? "—"}</span></div>,
      filter: { field: "record_key", type: "text", exact: true },
    },
    {
      key: "http_status",
      title: "HTTP",
      width: 78,
      align: "right",
      className: "font-mono text-[11px] text-muted",
      render: (_value, d) => d.http_status ?? "—",
      filter: { field: "http_status", type: "number" },
    },
    {
      key: "latency_ms",
      title: "耗时",
      width: 76,
      align: "right",
      className: "font-mono text-[11px] text-muted",
      render: (_value, d) => formatDuration(d.latency_ms),
      filter: { field: "latency_ms", type: "number" },
    },
    {
      key: "detail",
      title: "详情",
      width: 120,
      render: (_value, d) => (
        <div className="flex items-center gap-1">
          <button
            type="button"
            className="min-w-0 flex-1 truncate text-left text-[11px] text-muted hover:text-ink"
            title={d.detail ?? ""}
            onClick={() => setSelected(d)}
          >
            {d.detail ?? (d.request_body || d.response_body ? "查看报文" : "—")}
          </button>
          {d.group_id && (
            <button
              type="button"
              className="shrink-0 text-[10.5px] text-accent hover:underline"
              title="在错误分析中打开该问题组"
              onClick={() => navigate(`/errors?selected=${encodeURIComponent(d.group_id!)}&tab=groups`)}
            >归因</button>
          )}
        </div>
      ),
    },
  ];

  const debounced = useDebounced(keyword, 250);

  const query = useMemo(
    () => ({
      ...specColumnFilterParams(columns, colFilters),
      keyword: debounced.trim() || undefined,
      pageNum: page,
      pageSize: PAGE_SIZE,
      _orderBy: sorts.length > 0 ? orderByParam(sorts, "") : undefined,
    }),
    // columns 由本地数据派生，随 tasks 或语言变化重建；筛选/排序/分页才是真正的查询输入
    [columns, colFilters, debounced, page, sorts],
  );

  const { data, isLoading, error, refetch, isSuccess, isPlaceholderData } = useDeliveries(query);
  const total = data?.total ?? 0;
  const pages = Math.max(1, Math.ceil(total / PAGE_SIZE));

  // 后台刷新或数据清理使总页数缩小时，不能停留在已不存在的页码。
  // 翻页过渡期间保留的上一页数据不用于计算页数，否则会把新页码立刻夹回去。
  useEffect(() => {
    if (isSuccess && !isPlaceholderData && page > pages) setPage(pages);
  }, [isSuccess, isPlaceholderData, page, pages]);

  return (
    <>
      <PageHeader
        title="投递记录"
        subtitle="成功和跳过按去重记录判断，失败和重试看投递明细。成功和跳过返回 200，失败返回 400，重试返回 503，下游据此决定收下还是进死信。"
        actions={<Link to="/errors" className="inline-flex h-8 items-center rounded-lg border border-line-strong bg-surface px-2.5 text-[12px] font-medium text-ink-soft hover:bg-sunken">查看错误归因</Link>}
      />

      <div className="flex min-h-0 flex-1 flex-col">
      <Panel className="flex min-h-0 flex-1 flex-col">
        {error ? (
          <div className="flex min-h-0 flex-1 items-center justify-center">
            <PanelState
              title="投递记录加载失败"
              description={(error as Error).message}
              action={<Button size="sm" onClick={() => void refetch()}>重试</Button>}
            />
          </div>
        ) : (
        <SpecTable<Delivery>
          pageKey="deliveries"
          minWidth={960}
          columns={columns}
          dataSource={data?.list ?? []}
          rowKey="id"
          loading={isLoading}
          onReload={() => void refetch()}
          sorts={sorts}
          onSortsChange={(next) => { setPage(1); setSorts(next); }}
          columnFilters={colFilters}
          onColumnFiltersChange={(next) => { setPage(1); setColFilters(next); }}
          toolbarLeft={
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted" />
              <Input
                aria-label="关键字"
                value={keyword}
                placeholder="记录键 / 分类码"
                className="h-8 w-[210px] pl-8 text-[12.5px]"
                onChange={(event) => { setKeyword(event.target.value); setPage(1); }}
              />
            </div>
          }
          pagination={{ current: page, pageSize: PAGE_SIZE, total, onChange: (next) => setPage(next) }}
          locale={{ emptyText: <PanelState title="没有符合条件的投递记录" description="可清空列筛选或关键字后重试。" /> }}
        />
        )}
      </Panel>

      <p className="mt-2 shrink-0 px-1 text-[11px] leading-relaxed text-muted">
        「重试」不是执行器在重试：它把结论翻成 503 交还 sink，重试预算在 sink 的{" "}
        <code className="font-mono">http.retry.*</code> 里。执行器自己从不重试。
      </p>
      </div>

      <DeliveryDetail delivery={selected} onClose={() => setSelected(null)} />
    </>
  );
}

function DeliveryDetail({
  delivery,
  onClose,
}: {
  delivery: Delivery | null;
  onClose: () => void;
}) {
  const d = delivery;
  return (
    <Drawer
      open={d !== null}
      onClose={onClose}
      title={d ? `${d.task_name || "未命名任务"} · ${d.code}` : "投递详情"}
      badge={d ? <VerdictBadge verdict={d.verdict} dot /> : undefined}
      width={620}
    >
      {d && (
        <div className="space-y-4">
          <dl className="grid grid-cols-2 gap-x-4 gap-y-2 text-[11.5px]">
            <DetailItem label="topic" value={d.topic} />
            <DetailItem label="op" value={d.op} />
            <DetailItem label="段" value={d.stage} />
            <DetailItem label="HTTP" value={d.http_status == null ? "—" : String(d.http_status)} />
            <DetailItem label="耗时" value={formatDuration(d.latency_ms)} />
            <DetailItem label="记录键" value={d.record_key} />
            <DetailItem label="任务版本" value={d.task_version == null ? "历史未记录" : `v${d.task_version}`} />
            <DetailItem label="Kafka 坐标" value={d.source_partition == null || d.source_offset == null ? "未采集" : `${d.source_partition} / ${d.source_offset}`} />
            <DetailItem label="证据状态" value={d.evidence_complete === false ? "历史证据不完整" : d.evidence_complete ? "已采集" : "不适用/未知"} />
          </dl>
          <DetailBlock title="失败详情" body={d.detail} empty="—" />
          <DetailBlock title="请求体（映射后）" body={d.request_body} empty="映射段之前短路，没有请求体" />
          <DetailBlock title="下游响应体" body={d.response_body} empty="传输失败 / DB 直写失败，没有响应" />
        </div>
      )}
    </Drawer>
  );
}

function DetailItem({ label, value }: { label: string; value?: string | null }) {
  return (
    <div className="flex gap-2">
      <dt className="w-16 shrink-0 text-muted">{label}</dt>
      <dd className="min-w-0 break-all font-mono text-ink-soft">{value || "—"}</dd>
    </div>
  );
}

function DetailBlock({ title, body, empty }: { title: string; body?: string | null; empty: string }) {
  return (
    <section className="space-y-1.5">
      <h4 className="text-[11px] font-medium text-muted">{title}</h4>
      <pre className="max-h-64 overflow-auto rounded-md border border-line bg-sunken/60 p-2.5 font-mono text-[11px] leading-relaxed text-ink-soft">
        {body ?? empty}
      </pre>
    </section>
  );
}
