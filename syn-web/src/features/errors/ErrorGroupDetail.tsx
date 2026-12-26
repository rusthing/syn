import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { ArrowUpRight } from "lucide-react";
import { Drawer } from "@/components/ui/Drawer";
import { SpecTable, specColumnFilterParams, type SpecColumn, type SpecSort } from "@/components/SpecTable";
import { orderByParam } from "@/lib/table-sort";
import type { ColumnFilterValues } from "@/components/crud/column-filter";
import { Button } from "@/components/ui/Button";
import { PanelState, Skeleton } from "@/components/ui/Panel";
import { useErrorEvents, useErrorInstances } from "@/hooks/use-error-analysis";
import { useAllTasks } from "@/hooks/use-tasks";
import { useSources } from "@/hooks/use-sources";
import { count, type ErrorEvent, type ErrorGroup, type ErrorInstance } from "@/lib/api/errors";
import { formatCompact, formatDuration } from "@/lib/time";
import { cn } from "@/lib/utils";
import { EvidenceBlock, EvidenceFact, EvidenceFacts, EvidenceNotice, evidenceText } from "./ErrorEvidence";
import { RecoveryBadge, familyLabel, recoveryHint, stageLabel } from "./ErrorBadges";

const PAGE_SIZE = 20;

/** 组内实例的排序键 → 后端白名单列名。 */
const INSTANCE_SORT_FIELDS: Record<string, string> = {
  record: "record_key",
  failures: "failure_count",
  last: "last_failure_ms",
  state: "recovery_state",
};

/** 组内实例恢复状态没有 `mixed`（只存在于组聚合状态）。 */
const INSTANCE_RECOVERY_OPTIONS = [
  { value: "unrecovered", label: "未恢复" },
  { value: "recovered", label: "已恢复" },
  { value: "uncorrelatable", label: "无法自动关联" },
  { value: "unknown", label: "历史证据不足" },
];

/** 问题组详情：先选受影响数据实例，再看该实例每次失败与恢复证据。 */
export function ErrorGroupDetail({
  group,
  onClose,
  onOpenEvent,
}: {
  group: ErrorGroup | null;
  onClose: () => void;
  onOpenEvent: (event: ErrorEvent) => void;
}) {
  const [instancePage, setInstancePage] = useState(1);
  const [instance, setInstance] = useState<ErrorInstance | null>(null);
  const [eventPage, setEventPage] = useState(1);
  /** 组内实例的列筛选：随分页请求下发，切换问题组时清空。 */
  const [instanceFilters, setInstanceFilters] = useState<ColumnFilterValues>({});
  const [instanceSorts, setInstanceSorts] = useState<SpecSort[]>([]);

  useEffect(() => {
    setInstancePage(1);
    setInstance(null);
    setEventPage(1);
    setInstanceFilters({});
    setInstanceSorts([]);
  }, [group?.id]);

  const instanceColumns: SpecColumn<ErrorInstance>[] = [
    {
      key: "record",
      dataIndex: "record",
      title: "记录 / 实例",
      sortable: true,
      // 后端组内实例排序白名单只有 record_key；筛选仍可分别按记录键与实例键查询。
      sortFields: ["record_key"],
      filter: {
        fields: [
          { label: "记录", field: "record_key", type: "text", required: false, placeholder: "记录键" },
          { label: "实例", field: "instance_key", type: "text", required: false, placeholder: "实例键" },
        ],
      },
      render: (_value, item) => (
        <span className="block min-w-0">
          <span className="block truncate font-mono text-[11px] text-ink-soft" title={item.recordKey ?? item.instanceKey}>
            {item.recordKey || item.instanceKey}
          </span>
          {!item.correlatable && <span className="mt-0.5 block text-[10px] text-warn">无可靠记录键</span>}
        </span>
      ),
    },
    {
      key: "failures",
      dataIndex: "failures",
      title: "组内失败",
      align: "right",
      className: "font-mono text-[11px]",
      sortable: true,
      filter: { field: "failure_count", type: "number", required: true, placeholder: "次数" },
      render: (_value, item) => count(item.groupFailureCount ?? item.failureCount),
    },
    {
      key: "last",
      dataIndex: "last",
      title: "最近失败",
      className: "whitespace-nowrap font-mono text-[10.5px] text-muted",
      sortable: true,
      filter: { field: "last_failure_ms", type: "datetime", precision: "datetime", required: true },
      render: (_value, item) => formatCompact(item.lastFailureMs),
    },
    {
      key: "state",
      dataIndex: "state",
      title: "恢复状态",
      sortable: true,
      filter: { field: "recovery_state", type: "text", required: true, options: INSTANCE_RECOVERY_OPTIONS },
      render: (_value, item) => <RecoveryBadge state={item.recoveryState} />,
    },
  ];

  const instancesQuery = useErrorInstances(group?.id, {
    pageNum: instancePage,
    pageSize: PAGE_SIZE,
    _orderBy: orderByParam(instanceSorts, "last_failure_ms:desc"),
    ...specColumnFilterParams(instanceColumns, instanceFilters, INSTANCE_SORT_FIELDS),
  });
  const eventsQuery = useErrorEvents(instance?.id, {
    pageNum: eventPage,
    pageSize: 100,
    _orderBy: "create_ms:asc",
  });
  const tasks = useAllTasks().data ?? [];
  const sources = useSources().data ?? [];

  const instances = instancesQuery.data?.list ?? [];
  const instanceTotal = instancesQuery.data?.total ?? 0;
  const events = eventsQuery.data?.list ?? [];
  const task = tasks.find((item) => item.id === group?.taskId);
  const source = sources.find((item) => item.id === group?.sourceId);

  return (
    <Drawer
      open={group !== null}
      onClose={onClose}
      width={860}
      title={group ? `${group.taskName || group.sourceName || group.topic || "未知来源"} · ${group.code}` : "问题详情"}
      subtitle={group ? `${stageLabel(group.stage)} / ${familyLabel(group.errorFamily)} / ${group.topic || "无 topic"}` : undefined}
      badge={group ? <RecoveryBadge state={group.recoveryState} /> : undefined}
    >
      {group && (
        <div className="space-y-5">
          <EvidenceNotice
            tone={group.recoveryState === "recovered" ? "success" : group.recoveryState === "uncorrelatable" || group.recoveryState === "unknown" ? "warn" : "info"}
            title={recoveryHint(group.recoveryState)}
          >
            {group.scope === "extract"
              ? "抽取运行失败按轮次记录；后续成功运行只说明抽取链路恢复，不能据此改写历史数据实例状态。"
              : "同组其他记录成功，不会批量恢复当前选中的数据实例。"}
          </EvidenceNotice>

          {!group.evidenceComplete && (
            <EvidenceNotice tone="neutral" title="这是历史或证据不完整的问题">
              任务版本、原始记录、Kafka 坐标或恢复关联可能缺失；缺失项保留为空，不代表当时没有发生。
            </EvidenceNotice>
          )}

          <section className="rounded-xl border border-line bg-sunken/35 p-3.5">
            <div className="mb-3 flex items-center gap-2">
              <h3 className="text-[12.5px] font-semibold text-ink">影响范围与最近错误</h3>
              <span className="ml-auto text-[10.5px] text-muted">最近发生 {formatCompact(group.lastSeenMs)}</span>
            </div>
            <div className="mb-3 grid grid-cols-2 gap-2 sm:grid-cols-4">
              <Metric label="失败事件" value={count(group.eventCount)} />
              <Metric label="数据实例" value={count(group.instanceCount)} />
              <Metric label="未恢复关系" value={count(group.unrecoveredCount)} tone="danger" />
              <Metric label="已恢复关系" value={count(group.recoveredCount)} tone="success" />
            </div>
            <EvidenceFacts>
              <EvidenceFact label="任务" value={group.taskName || "—"} />
              <EvidenceFact label="抽取源" value={group.sourceName || "—"} />
              <EvidenceFact label="阶段" value={stageLabel(group.stage)} mono />
              <EvidenceFact label="错误码" value={group.code} mono copy />
              <EvidenceFact label="首次发生" value={formatCompact(group.firstSeenMs)} />
              <EvidenceFact label="最近发生" value={formatCompact(group.lastSeenMs)} />
              <EvidenceFact label="归一化原因" value={group.normalizedReason || "—"} />
              <EvidenceFact label="指纹" value={group.fingerprint} mono copy />
            </EvidenceFacts>
            <div className="mt-3">
              <EvidenceBlock title="最近错误摘要" body={group.lastDetail} emptyText="没有额外错误摘要，请查看单次事件详情。" maxHeight={180} />
            </div>
            <div className="mt-3 flex flex-wrap gap-2">
              {task && <Link className="text-[11.5px] text-accent hover:underline" to="/tasks">查看任务配置 <ArrowUpRight className="inline size-3" /></Link>}
              {source && <Link className="text-[11.5px] text-accent hover:underline" to="/sources">查看抽取源 <ArrowUpRight className="inline size-3" /></Link>}
            </div>
          </section>

          <section className="space-y-2">
            <div className="flex items-center justify-between">
              <h3 className="text-[12.5px] font-semibold text-ink">受影响数据</h3>
              <span className="text-[10.5px] text-muted">选择一条记录查看尝试过程</span>
            </div>
            {instancesQuery.isLoading ? (
              <div className="space-y-2">{Array.from({ length: 4 }).map((_, i) => <Skeleton key={i} className="h-12 w-full" />)}</div>
            ) : (
              <SpecTable<ErrorInstance>
                pageKey="error-group-instances"
                minWidth={640}
                columns={instanceColumns}
                dataSource={instances}
                rowKey="id"
                loading={instancesQuery.isLoading}
                onReload={() => void instancesQuery.refetch()}
                rowClassName={(item) => cn(item.id === instance?.id && "bg-accent-soft/60")}
                onRow={(item) => ({ onClick: () => { setInstance(item); setEventPage(1); } })}
                sortFields={INSTANCE_SORT_FIELDS}
                sorts={instanceSorts}
                onSortsChange={(next) => {
                  setInstancePage(1);
                  setInstanceSorts(next);
                }}
                columnFilters={instanceFilters}
                onColumnFiltersChange={(next) => {
                  setInstancePage(1);
                  setInstanceFilters(next);
                }}
                pagination={{ current: instancePage, pageSize: PAGE_SIZE, total: instanceTotal, onChange: setInstancePage }}
                locale={{ emptyText: "没有可关联的数据实例；历史失败可能缺少任务或记录键。" }}
              />
            )}
          </section>

          {instance && (
            <section className="space-y-3 border-t border-line pt-4">
              <div>
                <h3 className="text-[12.5px] font-semibold text-ink">尝试与恢复时间线</h3>
                <p className="mt-0.5 break-all font-mono text-[10.5px] text-muted">{instance.recordKey || instance.instanceKey}</p>
              </div>
              <EvidenceFacts>
                <EvidenceFact label="恢复时间" value={instance.recoveredMs ? formatCompact(instance.recoveredMs) : "尚未检测到恢复"} />
                <EvidenceFact label="恢复依据" value={instance.recoveryVerdict ? `${instance.recoveryVerdict} / ${instance.recoveryCode || "—"}` : "无后续成功/跳过证据"} mono />
              </EvidenceFacts>
              {eventsQuery.isLoading ? <Skeleton className="h-24 w-full" /> : eventsQuery.error ? (
                <PanelState title="事件时间线加载失败" description={(eventsQuery.error as Error).message} action={<Button size="sm" onClick={() => void eventsQuery.refetch()}>重试</Button>} />
              ) : events.length === 0 ? (
                <div className="text-[12px] text-muted">该实例暂无事件记录。</div>
              ) : (
                <ol className="space-y-2">
                  {events.map((event) => (
                    <li key={event.id} className="relative rounded-lg border border-line bg-surface px-3 py-2.5">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className={cn("size-1.5 rounded-full", event.eventKind === "recovery" ? "bg-success" : event.verdict === "retriable" ? "bg-warn" : "bg-danger")} />
                        <span className="text-[11.5px] font-medium text-ink">{event.eventKind === "recovery" ? `恢复：${event.verdict}` : `${event.verdict} · ${event.code}`}</span>
                        <span className="text-[10.5px] text-muted">{stageLabel(event.stage)} · {formatCompact(event.createMs)}</span>
                        <Button className="ml-auto" size="xs" variant="ghost" onClick={() => onOpenEvent(event)}>查看完整证据</Button>
                      </div>
                      {event.detail && <p className="mt-1 line-clamp-2 break-all text-[11px] leading-relaxed text-muted">{event.detail}</p>}
                    </li>
                  ))}
                </ol>
              )}
              {(eventsQuery.data?.total ?? 0) > 100 && <p className="text-[11px] text-warn">该实例超过 100 条事件，当前仅显示最早的 100 条；请通过执行记录按时间缩小范围。</p>}
            </section>
          )}
        </div>
      )}
    </Drawer>
  );
}

function Metric({ label, value, tone }: { label: string; value: number; tone?: "danger" | "success" }) {
  return (
    <div className="rounded-lg border border-line/70 bg-surface px-2.5 py-2">
      <div className="text-[10.5px] text-muted">{label}</div>
      <div className={cn("mt-0.5 font-mono text-[18px] font-semibold leading-6 tnum", tone === "danger" ? "text-danger" : tone === "success" ? "text-success" : "text-ink")}>{value}</div>
    </div>
  );
}

/** 单事件全文抽屉：列表和时间线只传 ID 时也能复用。 */
export function EventEvidenceDrawer({ event, onClose }: { event: ErrorEvent | null; onClose: () => void }) {
  return (
    <Drawer
      open={event !== null}
      onClose={onClose}
      width={720}
      title={event ? `${event.eventKind === "recovery" ? "恢复证据" : "失败证据"} · ${event.code}` : "事件证据"}
      subtitle={event ? `${event.taskName} / ${formatCompact(event.createMs)}` : undefined}
    >
      {event && (
        <div className="space-y-4">
          {!event.evidenceComplete && <EvidenceNotice tone="neutral" title="该事件的证据不完整">历史记录可能未采集原始输入、任务版本或 Kafka 坐标；以下仅展示实际保存的内容。</EvidenceNotice>}
          <EvidenceFacts>
            <EvidenceFact label="任务版本" value={event.taskVersion == null ? "历史未记录" : `v${event.taskVersion}`} />
            <EvidenceFact label="阶段" value={stageLabel(event.stage)} mono />
            <EvidenceFact label="结论" value={event.verdict} mono />
            <EvidenceFact label="HTTP" value={event.httpStatus ?? "未产生 HTTP 响应"} />
            <EvidenceFact label="耗时" value={formatDuration(event.latencyMs)} />
            <EvidenceFact label="op" value={event.op || "—"} mono />
            <EvidenceFact label="topic" value={event.topic} mono copy />
            <EvidenceFact label="记录键" value={event.recordKey} mono copy />
            <EvidenceFact label="Kafka 坐标" value={event.sourcePartition == null || event.sourceOffset == null ? "未采集" : `${event.sourcePartition} / ${event.sourceOffset}`} mono copy />
            <EvidenceFact label="来源" value={[event.sourceType, event.sourceId].filter(Boolean).join(" / ") || "未记录"} />
            <EvidenceFact label="请求" value={event.requestMethod && event.requestUrl ? `${event.requestMethod} ${event.requestUrl}` : "未生成或未记录"} mono />
            <EvidenceFact label="事件 ID" value={event.id} mono copy />
          </EvidenceFacts>
          <EvidenceBlock title="错误详情 / 异常全文" body={event.detail} emptyText="没有保存错误详情。" truncated={event.detailTruncated} />
          <EvidenceBlock title="原始输入记录" body={event.rawRecord} emptyText="映射之前短路或历史未采集时可能没有原始记录；这不是空对象。" truncated={event.rawRecordTruncated} />
          <EvidenceBlock title="映射后请求体" body={event.requestBody} emptyText="执行到请求发送之前短路，或该失败没有请求体。" truncated={event.requestTruncated} />
          <EvidenceBlock title="下游响应体" body={event.responseBody} emptyText="传输失败、DB 直写失败或历史未采集时没有下游响应。" truncated={event.responseTruncated} />
          {event.sourceCursor && <EvidenceBlock title="自拉记录 / 游标上下文" body={evidenceText(event.sourceCursor)} emptyText="没有游标上下文。" />}
        </div>
      )}
    </Drawer>
  );
}
