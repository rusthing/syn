import { useEffect, useMemo, useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { ChevronLeft, ChevronRight, Filter, Search } from "lucide-react";
import { Button } from "@/components/ui/Button";
import { Input, Select } from "@/components/ui/Field";
import { Panel, PanelState, Skeleton } from "@/components/ui/Panel";
import { Drawer } from "@/components/ui/Drawer";
import { PageHeader } from "@/components/page";
import { TableFoot, TableShell, Td, Th } from "@/components/table";
import { cn } from "@/lib/utils";
import { formatCompact, formatDuration, fromDateTimeLocal, toDateTimeLocal } from "@/lib/time";
import type { Delivery, Verdict } from "@/lib/api/types";
import { useDeliveries } from "@/hooks/use-deliveries";
import { useAllTasks } from "@/hooks/use-tasks";
import { useDebounced } from "@/hooks/use-debounce";
import { StageBadge, VerdictBadge } from "@/components/spec/badges";

const VERDICT_FILTERS: Array<{ value: "" | Verdict; label: string }> = [
  { value: "", label: "全部" },
  { value: "fatal", label: "失败" },
  { value: "retriable", label: "重试" },
  { value: "skip", label: "跳过" },
  { value: "success", label: "成功" },
];

const PAGE_SIZE = 25;

/** 列设置里的条目：与表头一一对应（序号列不在其中，固定保留） */
const COLUMNS = [
  { key: "task", label: "任务" },
  { key: "create", label: "时间" },
  { key: "op", label: "op" },
  { key: "verdict", label: "结论" },
  { key: "code", label: "分类码" },
  { key: "stage", label: "段" },
  { key: "record", label: "记录键" },
  { key: "http", label: "HTTP" },
  { key: "latency", label: "耗时" },
  { key: "detail", label: "详情" },
];

export function DeliveriesPage() {
  const [taskName, setTaskName] = useState("");
  const [verdict, setVerdict] = useState<"" | Verdict>("");
  const [keyword, setKeyword] = useState("");
  const [stage, setStage] = useState("");
  const [code, setCode] = useState("");
  const [recordKey, setRecordKey] = useState("");
  const [startMs, setStartMs] = useState("");
  const [endMs, setEndMs] = useState("");
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [page, setPage] = useState(1);
  const [sort, setSort] = useState<{ key: string; dir: "asc" | "desc" } | null>(null);
  const [selected, setSelected] = useState<Delivery | null>(null);
  const navigate = useNavigate();

  /** 三态：未激活 → 升序 → 降序 → 未激活（回到后端默认排序） */
  const handleSort = (key: string) => {
    setPage(1);
    setSort((current) => {
      if (current?.key !== key) return { key, dir: "asc" };
      return current.dir === "asc" ? { key, dir: "desc" } : null;
    });
  };

  const debounced = useDebounced(keyword, 250);
  const { data: tasks } = useAllTasks();

  const query = useMemo(
    () => ({
      task_name: taskName || undefined,
      verdict: verdict || undefined,
      keyword: debounced.trim() || undefined,
      stage: stage || undefined,
      code: code.trim() || undefined,
      record_key: recordKey.trim() || undefined,
      start_ms: startMs || undefined,
      end_ms: endMs || undefined,
      pageNum: page,
      pageSize: PAGE_SIZE,
      _orderBy: sort ? `${sort.key}:${sort.dir}` : undefined,
    }),
    [taskName, verdict, debounced, stage, code, recordKey, startMs, endMs, page, sort],
  );

  const { data, isLoading, error, refetch, isFetching, isSuccess, isPlaceholderData } = useDeliveries(query);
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
        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-3 py-2.5">
          <div className="relative">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted" />
            <Input
              value={keyword}
              placeholder="记录键 / 分类码"
              className="h-8 w-[210px] pl-8 text-[12.5px]"
              onChange={(e) => {
                setKeyword(e.target.value);
                setPage(1);
              }}
            />
          </div>
          <Select
            value={taskName}
            className="h-8 w-[190px] text-[12px]"
            onChange={(e) => {
              setTaskName(e.target.value);
              setPage(1);
            }}
          >
            <option value="">全部任务</option>
            {(tasks ?? []).map((t) => (
              <option key={t.id} value={t.name}>
                {t.name}
              </option>
            ))}
          </Select>
          <Select
            aria-label="失败阶段"
            value={stage}
            className="h-8 w-[118px] text-[12px]"
            onChange={(e) => { setStage(e.target.value); setPage(1); }}
          >
            <option value="">全部阶段</option>
            <option value="mapping">映射</option>
            <option value="guard">守卫</option>
            <option value="action">动作</option>
            <option value="transport">传输</option>
            <option value="verdict">判定</option>
            <option value="extract">抽取</option>
          </Select>
          <Input
            aria-label="错误码"
            value={code}
            placeholder="精确错误码"
            className="h-8 w-[140px] text-[12px]"
            onChange={(e) => { setCode(e.target.value); setPage(1); }}
          />
          <Button
            size="sm"
            variant={advancedOpen || recordKey || startMs || endMs ? "primary" : "secondary"}
            icon={<Filter className="size-3.5" />}
            onClick={() => setAdvancedOpen((open) => !open)}
          >
            更多筛选{[recordKey, startMs, endMs].filter(Boolean).length > 0 ? ` (${[recordKey, startMs, endMs].filter(Boolean).length})` : ""}
          </Button>
          <div className="flex items-center gap-1">
            {VERDICT_FILTERS.map((item) => (
              <button
                key={item.value || "all"}
                type="button"
                onClick={() => {
                  setVerdict(item.value);
                  setPage(1);
                }}
                className={cn(
                  "h-8 rounded-md border px-2.5 text-[12px] transition-colors",
                  verdict === item.value
                    ? "border-accent/40 bg-accent-soft font-medium text-accent"
                    : "border-line bg-surface text-ink-soft hover:bg-sunken",
                )}
              >
                {item.label}
              </button>
            ))}
          </div>
        </div>

        {advancedOpen && (
          <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line bg-sunken/25 px-3 py-2">
            <Input
              aria-label="记录键精确匹配"
              value={recordKey}
              placeholder="记录键精确匹配"
              className="h-8 w-[230px] text-[12px]"
              onChange={(e) => { setRecordKey(e.target.value); setPage(1); }}
            />
            <label className="flex items-center gap-1.5 text-[11px] text-muted">
              开始
              <input
                type="datetime-local"
                aria-label="开始时间"
                value={toDateTimeLocal(startMs)}
                className="h-8 w-[175px] rounded-lg border border-line-strong bg-surface px-2 text-[11px] text-ink"
                onChange={(e) => { setStartMs(fromDateTimeLocal(e.target.value) ?? ""); setPage(1); }}
              />
            </label>
            <label className="flex items-center gap-1.5 text-[11px] text-muted">
              结束
              <input
                type="datetime-local"
                aria-label="结束时间"
                value={toDateTimeLocal(endMs)}
                className="h-8 w-[175px] rounded-lg border border-line-strong bg-surface px-2 text-[11px] text-ink"
                onChange={(e) => { setEndMs(fromDateTimeLocal(e.target.value) ?? ""); setPage(1); }}
              />
            </label>
            <Button size="xs" variant="ghost" onClick={() => { setRecordKey(""); setStartMs(""); setEndMs(""); }}>清空更多条件</Button>
            <span className="text-[10.5px] text-muted">时间筛选按记录产生时刻；空值不会按 0 坐标匹配。</span>
          </div>
        )}

        <TableShell
          pageKey="deliveries"
          minWidth={960}
          total={total}
          onRefresh={() => void refetch()}
          refreshing={isFetching}
          columns={COLUMNS}
        >
            <thead>
              <tr>
                <Th sticky sortKey="task_name" sort={sort} onSort={handleSort} className="w-[132px]">
                  任务
                </Th>
                <Th sortKey="create_ms" sort={sort} onSort={handleSort} className="w-[108px]">
                  时间
                </Th>
                <Th align="center" sortKey="op" sort={sort} onSort={handleSort} className="w-[64px]">
                  op
                </Th>
                <Th sortKey="verdict" sort={sort} onSort={handleSort} className="w-[84px]">
                  结论
                </Th>
                <Th sortKey="code" sort={sort} onSort={handleSort} className="w-[150px]">
                  分类码
                </Th>
                <Th sortKey="stage" sort={sort} onSort={handleSort} className="w-[62px]">
                  段
                </Th>
                <Th sortKey="record_key" sort={sort} onSort={handleSort} className="w-[210px]">
                  记录键
                </Th>
                <Th align="right" sortKey="http_status" sort={sort} onSort={handleSort} className="w-[78px]">
                  HTTP
                </Th>
                <Th align="right" sortKey="latency_ms" sort={sort} onSort={handleSort} className="w-[76px]">
                  耗时
                </Th>
                <Th stickyRight className="w-[120px]">
                  详情
                </Th>
              </tr>
            </thead>
            <tbody>
              {isLoading || error || (data?.list ?? []).length === 0 ? (
                <tr>
                  <td colSpan={11} className="border-b border-line px-3 py-2">
                    <div className="flex min-h-[240px] items-center justify-center">
                      {isLoading ? (
                        <div className="w-full space-y-2 p-3">
                          {Array.from({ length: 6 }).map((_, i) => (
                            <Skeleton key={i} className="h-9 w-full" />
                          ))}
                        </div>
                      ) : error ? (
                        <PanelState
                          title="投递记录加载失败"
                          description={(error as Error).message}
                          action={
                            <Button size="sm" onClick={() => void refetch()}>
                              重试
                            </Button>
                          }
                        />
                      ) : (
                        <span className="text-[12px] text-muted">没有符合条件的投递记录。</span>
                      )}
                    </div>
                  </td>
                </tr>
              ) : (data?.list ?? []).map((d) => (
                <tr key={`${d.source}-${d.id}`} className="hover:bg-sunken/50">
                  <Td sticky mono className="text-[11px]">
                    {d.task_name || "—"}
                  </Td>
                  <Td mono className="whitespace-nowrap text-[11px] text-muted">
                    {formatCompact(d.create_ms)}
                  </Td>
                  <Td align="center" mono className="text-[11px] uppercase text-muted">
                    {d.op ?? "—"}
                  </Td>
                  <Td>
                    <VerdictBadge verdict={d.verdict} dot />
                  </Td>
                  <Td mono className="text-[11px] text-ink-soft">
                    {d.code}
                  </Td>
                  <Td>
                    <StageBadge stage={d.stage} />
                  </Td>
                  <Td mono className="max-w-[210px] truncate text-[10.5px] text-muted" >
                    <span title={d.record_key ?? ""}>{d.record_key ?? "—"}</span>
                  </Td>
                  <Td align="right" mono className="text-[11px] text-muted">
                    {d.http_status ?? "—"}
                  </Td>
                  <Td align="right" mono className="text-[11px] text-muted">
                    {formatDuration(d.latency_ms)}
                  </Td>
                  <Td stickyRight className="max-w-[140px]">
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
                  </Td>
                </tr>
              ))}
            </tbody>
            <tfoot>
              <TableFoot colSpan={10}>
                <div className="flex items-center justify-between">
                  <span>
                    第 {page} / {pages} 页 · 每页 {PAGE_SIZE} 条
                  </span>
                  <div className="flex items-center gap-1">
                    <Button
                      size="xs"
                      variant="ghost"
                      icon={<ChevronLeft className="size-3" />}
                      disabled={page <= 1}
                      onClick={() => setPage((p) => Math.max(1, p - 1))}
                    >
                      上一页
                    </Button>
                    <Button
                      size="xs"
                      variant="ghost"
                      iconRight={<ChevronRight className="size-3" />}
                      disabled={page >= pages}
                      onClick={() => setPage((p) => Math.min(pages, p + 1))}
                    >
                      下一页
                    </Button>
                  </div>
                </div>
              </TableFoot>
            </tfoot>
          </TableShell>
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
