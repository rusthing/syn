import { useEffect, useMemo, useRef, useState, type ComponentProps } from "react";
import { AlertTriangle, RefreshCw, RotateCcw, Search, ShieldQuestion, SlidersHorizontal } from "lucide-react";
import { PageHeader } from "@/components/page";
import { Button, Input, Select } from "@/components/ui/primitives";
import { Panel, PanelState } from "@/components/ui/Panel";
import { Drawer } from "@/components/ui/Drawer";
import { SpecTable, type SpecColumn } from "@/components/SpecTable";
import { Badge } from "@/components/ui/Badge";
import { useAllTasks } from "@/hooks/use-tasks";
import { useSources } from "@/hooks/use-sources";
import { useErrorGroups, useErrorOverview, useSourceRuns } from "@/hooks/use-error-analysis";
import { useQuery } from "@tanstack/react-query";
import { count, errorAnalysisApi, type ErrorEvent, type ErrorGroup, type SourceRun } from "@/lib/api/errors";
import type { ReactNode } from "react";
import { formatCompact, formatDuration } from "@/lib/time";
import { DateRangePicker } from "@/components/ui/date-range-picker";
import { msToRangeValue, rangeValueToMs } from "@/lib/date-range";
import { cn } from "@/lib/utils";
import {
  type ErrorQueueParams,
  analysisRangeError,
  coordinateError,

  shouldLoadGroupById,
  useErrorQueueUrl,
} from "./error-url";
import { RecoveryBadge, StageTag, familyLabel, stageLabel } from "./ErrorBadges";
import { EventEvidenceDrawer, ErrorGroupDetail } from "./ErrorGroupDetail";
import { EvidenceBlock, EvidenceFact, EvidenceFacts, EvidenceNotice } from "./ErrorEvidence";

const PAGE_SIZE = 20;
const FAMILY_OPTIONS = [
  "transport_timeout",
  "serialization_format",
  "data_validation",
  "constraint_conflict",
  "connection",
  "config_access",
  "downstream_business",
  "extract_fetch",
  "unknown",
  "legacy",
] as const;

function daysAgo(days: number): string {
  return String(Date.now() - days * 86_400_000);
}

export function ErrorAnalysisPage() {
  const { params, update } = useErrorQueueUrl();
  const [mode, setMode] = useState<"groups" | "runs">(params.tab === "runs" ? "runs" : "groups");
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [selectedGroup, setSelectedGroup] = useState<ErrorGroup | null>(null);
  const [selectedEvent, setSelectedEvent] = useState<ErrorEvent | null>(null);
  const [selectedRun, setSelectedRun] = useState<SourceRun | null>(null);
  const runPage = params.runPage;
  const runStatus = params.runStatus ?? "";
  const rangeError = analysisRangeError(params);
  const invalidFilterError = rangeError ?? (mode === "groups" ? coordinateError(params) : null);
  const [refreshingEvent, setRefreshingEvent] = useState(false);

  const tasks = useAllTasks().data ?? [];
  const sources = useSources().data ?? [];
  const overview = useErrorOverview();

  useEffect(() => setMode(params.tab === "runs" ? "runs" : "groups"), [params.tab]);

  const query = useMemo(() => ({
    taskId: params.taskId,
    sourceId: params.sourceId,
    scope: params.scope,
    stage: params.stage,
    code: params.code,
    errorFamily: params.errorFamily,
    verdict: params.verdict,
    topic: params.topic,
    recordKey: params.recordKey,
    sourcePartition: params.sourcePartition ? Number(params.sourcePartition) : undefined,
    sourceOffset: params.sourceOffset,
    recoveryState: params.recovery,
    keyword: params.keyword,
    // 未显式给 start 时由后端按 end（缺省为当前时间）推导最近 30 天；
    // 这里不能用“当前时间-30d”覆盖旧 end，否则历史深链会形成反向窗口。
    startMs: params.startMs,
    endMs: params.endMs,
    pageNum: params.page,
    pageSize: PAGE_SIZE,
    _orderBy: "last_seen_ms:desc",
  }), [params]);

  const groupsQuery = useErrorGroups(query, mode === "groups" && !invalidFilterError);
  const runsQuery = useSourceRuns({
    sourceId: params.sourceId,
    status: runStatus || undefined,
    startMs: params.startMs,
    endMs: params.endMs,
    pageNum: runPage,
    pageSize: PAGE_SIZE,
  }, mode === "runs" && !invalidFilterError);

  const data = groupsQuery.data;
  const groups = data?.list ?? [];
  const total = data?.total ?? 0;
  const pages = Math.max(1, Math.ceil(total / PAGE_SIZE));
  const runs = runsQuery.data?.list ?? [];
  const runTotal = runsQuery.data?.total ?? 0;
  const runPages = Math.max(1, Math.ceil(runTotal / PAGE_SIZE));
  const loading = mode === "groups" ? groupsQuery.isLoading : runsQuery.isLoading;
  const error = mode === "groups" ? groupsQuery.error : runsQuery.error;
  const refetch = mode === "groups" ? groupsQuery.refetch : runsQuery.refetch;
  const fetching = mode === "groups" ? groupsQuery.isFetching : runsQuery.isFetching;

  useEffect(() => {
    if (groupsQuery.isSuccess && !groupsQuery.isPlaceholderData && params.page > pages) update({ page: pages });
  }, [groupsQuery.isSuccess, groupsQuery.isPlaceholderData, params.page, pages, update]);
  useEffect(() => {
    if (runsQuery.isSuccess && !runsQuery.isPlaceholderData && runPage > runPages) update({ runPage: runPages });
  }, [runsQuery.isSuccess, runsQuery.isPlaceholderData, runPage, runPages, update]);

  const selectedInList = groups.find((group) => group.id === params.selected);
  const needsDirectGroup = shouldLoadGroupById({ selected: params.selected, mode, selectedInList, loadedGroupId: selectedGroup?.id });
  const directGroupQuery = useQuery({
    queryKey: ["error-group", params.selected],
    queryFn: () => errorAnalysisApi.group(params.selected!),
    enabled: needsDirectGroup,
    retry: 0,
    staleTime: 15_000,
  });

  useEffect(() => {
    if (mode !== "groups" || !params.selected) {
      setSelectedGroup(null);
      return;
    }
    if (selectedGroup?.id === params.selected) return;
    if (selectedInList) {
      setSelectedGroup(selectedInList);
    } else if (directGroupQuery.data?.id === params.selected) {
      setSelectedGroup(directGroupQuery.data);
    } else {
      // URL 已切到另一个目标时，不能继续展示上一个组；加载失败也保留重试提示。
      setSelectedGroup(null);
    }
  }, [params.selected, mode, selectedInList, directGroupQuery.data, selectedGroup?.id]);

  const activeGroupFilters = [
    params.taskId, params.sourceId, params.scope, params.stage, params.code,
    params.errorFamily, params.verdict, params.topic, params.recordKey,
    params.sourcePartition, params.sourceOffset, params.recovery, params.keyword,
    params.startMs, params.endMs,
  ].filter(Boolean).length;
  const activeRunFilters = [params.sourceId, params.runStatus, params.startMs, params.endMs]
    .filter(Boolean).length;
  const activeFilters = mode === "groups" ? activeGroupFilters : activeRunFilters;
  const advancedCount = [
    params.code, params.errorFamily, params.verdict, params.topic,
    params.recordKey, params.sourcePartition, params.sourceOffset, params.startMs, params.endMs,
  ].filter(Boolean).length;
  useEffect(() => {
    if (advancedCount > 0) setShowAdvanced(true);
  }, [advancedCount > 0]);
  const resetFilters = () => {
    update({
      taskId: undefined, sourceId: undefined, scope: undefined, stage: undefined,
      code: undefined, errorFamily: undefined, verdict: undefined, topic: undefined,
      recordKey: undefined, sourcePartition: undefined, sourceOffset: undefined,
      recovery: undefined, keyword: undefined, startMs: undefined, endMs: undefined,
      runStatus: undefined, page: 1, runPage: 1,
    });
  };
  const patchFilters = (patch: Partial<ErrorQueueParams>) => update({ ...patch, page: 1, runPage: 1 });
  const switchMode = (next: "groups" | "runs", patch: Partial<ErrorQueueParams> = {}) => {
    setMode(next);
    update({ tab: next, selected: undefined, ...patch });
  };
  /** 统一时间范围控件：收起态一个按钮；空端仍按单边条件下发。 */
  const rangeInputs = (
    <DateRangePicker
      label="时间"
      precision="datetime"
      value={{ start: msToRangeValue(params.startMs, "datetime"), end: msToRangeValue(params.endMs, "datetime") }}
      onChange={(next) => {
        const start = rangeValueToMs(next.start, "datetime", "start");
        const end = rangeValueToMs(next.end, "datetime", "end");
        patchFilters({
          startMs: start === undefined ? undefined : String(start),
          endMs: end === undefined ? undefined : String(end),
        });
      }}
    />
  );

  const openGroup = (group: ErrorGroup) => {
    setSelectedGroup(group);
    update({ selected: group.id, tab: mode });
  };

  const closeGroup = () => {
    setSelectedGroup(null);
    update({ selected: undefined });
  };

  const openEvent = async (event: ErrorEvent) => {
    // 列表中的事件通常已含全文；仍按 ID 拉取一次，避免旧接口/裁剪字段导致证据不全。
    setSelectedEvent(event);
    setRefreshingEvent(true);
    try {
      setSelectedEvent(await errorAnalysisApi.event(event.id));
    } catch {
      // 保留时间线已返回的内容，由详情标识可能不完整；不阻断排障。
    } finally {
      setRefreshingEvent(false);
    }
  };

  const groupColumns: SpecColumn<ErrorGroup>[] = [
    {
      key: "problem",
      title: "问题 / 错误码",
      render: (_value, group) => (
        <div className="max-w-[310px]">
          <div className="flex items-center gap-1.5">
            <span className="font-mono text-[11.5px] font-medium text-ink">{group.code}</span>
            {group.scope === "extract" && <Badge tone="violet">抽取</Badge>}
          </div>
          <div className="mt-0.5 truncate text-[10.5px] text-muted" title={group.lastDetail ?? group.normalizedReason ?? ""}>
            {group.lastDetail || group.normalizedReason || familyLabel(group.errorFamily)}
          </div>
        </div>
      ),
    },
    {
      key: "source",
      title: "任务 / 来源",
      render: (_value, group) => (
        <>
          <div className="max-w-[170px] truncate text-[11.5px]" title={group.taskName ?? group.sourceName ?? ""}>{group.taskName || group.sourceName || "未知来源"}</div>
          <div className="max-w-[170px] truncate font-mono text-[10px] text-muted" title={group.topic ?? ""}>{group.topic || "—"}</div>
        </>
      ),
    },
    {
      key: "stage",
      title: "阶段",
      render: (_value, group) => (
        <>
          <StageTag stage={group.stage} />
          <div className="mt-0.5 text-[10px] text-muted">{familyLabel(group.errorFamily)}</div>
        </>
      ),
    },
    {
      key: "counts",
      title: "事件 / 实例",
      align: "right",
      className: "font-mono",
      render: (_value, group) => (
        <>
          <span className="text-[12px] font-semibold text-ink">{count(group.eventCount)}</span>
          <span className="mx-1 text-muted">/</span>
          <span>{count(group.instanceCount)}</span>
        </>
      ),
    },
    {
      key: "recovery",
      title: "恢复状态",
      render: (_value, group) => (
        <>
          <RecoveryBadge state={group.scope === "extract" ? "not_applicable" : group.recoveryState} />
          <div className="mt-0.5 text-[10px] text-muted">
            {group.scope === "extract" ? "按抽取轮次核查" : `${count(group.unrecoveredCount)} 未恢复 · ${count(group.uncorrelatableCount) + count(group.unknownCount)} 无法关联`}
          </div>
        </>
      ),
    },
    {
      key: "last",
      title: "最近发生",
      className: "whitespace-nowrap font-mono text-[10.5px] text-muted",
      render: (_value, group) => formatCompact(group.lastSeenMs),
    },
    {
      key: "evidence",
      title: "证据",
      render: (_value, group) => (group.evidenceComplete ? <Badge tone="success">完整</Badge> : <Badge tone="warn">有缺口</Badge>),
    },
    {
      key: "actions",
      title: "",
      width: 86,
      render: (_value, group) => (
        <Button size="xs" variant="ghost" onClick={(event) => { event.stopPropagation(); openGroup(group); }}>分析</Button>
      ),
    },
  ];

  const runColumns: SpecColumn<SourceRun>[] = [
    {
      key: "source",
      title: "抽取源 / topic",
      render: (_value, run) => (
        <>
          <div className="text-[11.5px] text-ink-soft">{run.sourceName}</div>
          <div className="max-w-[210px] truncate font-mono text-[10px] text-muted">{run.topic}</div>
        </>
      ),
    },
    { key: "status", title: "状态", render: (_value, run) => <RunStatusBadge status={run.status} /> },
    {
      key: "time",
      title: "开始 / 耗时",
      className: "whitespace-nowrap font-mono text-[10.5px] text-muted",
      render: (_value, run) => (<>{formatCompact(run.startedMs)}<div>{formatDuration(run.durationMs)}</div></>),
    },
    {
      key: "rows",
      title: "读取 / 推进",
      align: "right",
      className: "font-mono",
      render: (_value, run) => <>{count(run.rowsFetched)} / {count(run.rowsAdvanced)}</>,
    },
    {
      key: "verdicts",
      title: "成功 / 跳过 / 失败 / 重试",
      align: "right",
      className: "font-mono text-[11px]",
      render: (_value, run) => (
        <>
          <span className="text-success">{count(run.successCount)}</span> / {count(run.skipCount)} / <span className="text-danger">{count(run.fatalCount)}</span> / <span className="text-warn">{count(run.retriableCount)}</span>
        </>
      ),
    },
    {
      key: "error",
      title: "错误",
      render: (_value, run) => (
        <div className="max-w-[280px] truncate text-[11px] text-danger" title={run.errorDetail ?? ""}>{run.errorCode || run.errorDetail || "—"}</div>
      ),
    },
    {
      key: "actions",
      title: "",
      width: 86,
      render: (_value, run) => (
        <Button size="xs" variant="ghost" onClick={(event) => { event.stopPropagation(); setSelectedRun(run); }}>详情</Button>
      ),
    },
  ];

  return (
    <div className="flex h-full min-h-0 flex-col overflow-y-auto">
      <div className="shrink-0">
        <PageHeader
          title="错误分析"
          subtitle="先定位影响范围和同类原因，再逐条核对原始报文、失败阶段与恢复证据。计数口径：事件 ≠ 受影响数据实例。"
          actions={<Button size="sm" variant="secondary" icon={<RefreshCw className={cn("size-3.5", fetching && "animate-spin")} />} onClick={() => void refetch()}>刷新</Button>}
        />
      </div>

      <div className="mb-3 grid shrink-0 grid-cols-2 gap-2 md:grid-cols-5">
        <OverviewMetric label="未恢复问题组" value={count(overview.data?.unrecoveredGroups)} hint="当前仍有未恢复实例关系" tone="danger" onClick={() => switchMode("groups", { recovery: "unrecovered", page: 1 })} />
        <OverviewMetric label="24h 失败事件" value={count(overview.data?.failureEvents24h)} hint="每次失败各计一次" onClick={() => switchMode("groups", { startMs: daysAgo(1), endMs: undefined, page: 1 })} />
        <OverviewMetric label="24h 受影响实例" value={count(overview.data?.affectedInstances24h)} hint="同一实例可产生多次事件" onClick={() => switchMode("groups", { startMs: daysAgo(1), endMs: undefined, page: 1 })} />
        <OverviewMetric label="无法关联或证据不足" value={count(overview.data?.uncorrelatableInstances) + count(overview.data?.unknownInstances)} hint="缺少可靠键，或历史恢复状态未知" tone="warn" onClick={() => switchMode("groups", { recovery: "uncorrelatable,unknown", page: 1 })} />
        <OverviewMetric label="24h 抽取失败" value={count(overview.data?.sourceFailures24h)} hint="取数失败或投递受阻轮次" onClick={() => switchMode("runs", { runStatus: "failed", startMs: daysAgo(1), endMs: undefined, runPage: 1 })} />
      </div>

      {count(overview.data?.incompleteEvidenceGroups) > 0 && (
        <div className="mb-3">
          <EvidenceNotice tone="neutral" title={`${count(overview.data?.incompleteEvidenceGroups)} 个问题组包含不完整历史证据`}>
            旧日志可能没有原始记录、任务版本或可靠恢复关联；页面会明确标记缺失，不会补造数据。
          </EvidenceNotice>
        </div>
      )}

      {needsDirectGroup && (directGroupQuery.isPending || directGroupQuery.error) && (
        <div className="mb-2 flex shrink-0 items-center justify-between gap-3 rounded-lg border border-line bg-sunken/40 px-3 py-2 text-[11.5px] text-muted" role="status">
          {directGroupQuery.error ? (
            <>
              <span>无法按链接打开目标问题组：{(directGroupQuery.error as Error).message}。链接中的问题 ID 已保留。</span>
              <Button size="xs" variant="secondary" onClick={() => void directGroupQuery.refetch()}>重试加载</Button>
            </>
          ) : <span>正在按问题 ID 加载详情…</span>}
        </div>
      )}

      <div className="mb-2 flex shrink-0 items-center gap-1 border-b border-line">
        <ModeTab active={mode === "groups"} onClick={() => switchMode("groups")}>投递问题</ModeTab>
        <ModeTab active={mode === "runs"} onClick={() => switchMode("runs")}>抽取运行</ModeTab>
        <span className="ml-auto pb-1 text-[10.5px] text-muted">
          {invalidFilterError ? <span className="text-danger">{invalidFilterError}</span> : params.startMs || params.endMs
            ? `${params.startMs ? formatCompact(Number(params.startMs)) : "30 天前"} → ${params.endMs ? formatCompact(Number(params.endMs)) : "至今"}`
            : "默认最近 30 天 · 最多查询 90 天"}
        </span>
      </div>

      <div className="flex min-h-[460px] flex-1 flex-col">
        <Panel className="flex min-h-0 flex-1 flex-col">
          <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-3 py-2.5">
            {mode === "groups" ? (
              <>
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted" />
                  <DebouncedFilterInput aria-label="搜索错误码、记录键或异常" value={params.keyword ?? ""} delay={300} placeholder="错误码 / 记录键 / 异常" className="h-8 w-[230px] pl-8 text-[12px]" onCommit={(value) => update({ keyword: value, page: 1 })} />
                </div>
                <Select aria-label="任务" value={params.taskId ?? ""} className="h-8 w-[160px] text-[12px]" onChange={(e) => patchFilters({ taskId: e.target.value || undefined })}>
                  <option value="">全部任务</option>
                  {tasks.map((task) => <option key={task.id} value={task.id}>{task.name}</option>)}
                </Select>
                <Select aria-label="抽取源" value={params.sourceId ?? ""} className="h-8 w-[150px] text-[12px]" onChange={(e) => patchFilters({ sourceId: e.target.value || undefined })}>
                  <option value="">全部抽取源</option>
                  {sources.map((source) => <option key={source.id} value={source.id}>{source.name}</option>)}
                </Select>
                <Select aria-label="范围" value={params.scope ?? ""} className="h-8 w-[112px] text-[12px]" onChange={(e) => patchFilters({ scope: e.target.value || undefined })}>
                  <option value="">全部范围</option>
                  <option value="delivery">任务投递</option>
                  <option value="extract">数据抽取</option>
                </Select>
                <Select aria-label="恢复状态" value={params.recovery ?? ""} className="h-8 w-[136px] text-[12px]" onChange={(e) => patchFilters({ recovery: e.target.value || undefined })}>
                  <option value="">全部恢复状态</option>
                  <option value="uncorrelatable,unknown">无法关联或证据不足</option>
                  <option value="unrecovered">未恢复</option>
                  <option value="recovered">已恢复</option>
                  <option value="uncorrelatable">无法自动关联</option>
                  <option value="unknown">历史证据不足</option>
                  <option value="mixed">混合状态</option>
                </Select>
                <Select aria-label="失败阶段" value={params.stage ?? ""} className="h-8 w-[118px] text-[12px]" onChange={(e) => patchFilters({ stage: e.target.value || undefined })}>
                  <option value="">全部阶段</option>
                  {["extract", "mapping", "guard", "action", "transport", "verdict"].map((stage) => <option key={stage} value={stage}>{stageLabel(stage)}</option>)}
                </Select>
                <Button size="sm" variant={showAdvanced || advancedCount > 0 ? "soft" : "ghost"} icon={<SlidersHorizontal className="size-3.5" />} onClick={() => setShowAdvanced((v) => !v)} aria-expanded={showAdvanced}>
                  更多筛选{advancedCount > 0 ? ` (${advancedCount})` : ""}
                </Button>
                <button
                  type="button"
                  onClick={resetFilters}
                  disabled={activeFilters === 0}
                  aria-label="重置关键字与筛选条件"
                  title="重置关键字与筛选条件"
                  className="inline-flex size-8 shrink-0 items-center justify-center rounded-md border border-line bg-surface text-muted transition-colors hover:border-line-strong hover:text-ink disabled:cursor-not-allowed disabled:opacity-40"
                >
                  <RotateCcw className="size-3.5" />
                </button>
                {showAdvanced && (
                  <div className="flex basis-full flex-wrap items-center gap-2 border-t border-line/70 pt-2">
                    <DebouncedFilterInput aria-label="错误码" value={params.code ?? ""} placeholder="精确错误码" className="h-8 w-[150px] font-mono text-[11.5px]" onCommit={(value) => patchFilters({ code: value })} />
                    <Select aria-label="错误族" value={params.errorFamily ?? ""} className="h-8 w-[142px] text-[12px]" onChange={(e) => patchFilters({ errorFamily: e.target.value || undefined })}>
                      <option value="">全部错误族</option>
                      {FAMILY_OPTIONS.map((family) => <option key={family} value={family}>{familyLabel(family)}</option>)}
                    </Select>
                    <Select aria-label="失败结论" value={params.verdict ?? ""} className="h-8 w-[120px] text-[12px]" onChange={(e) => patchFilters({ verdict: e.target.value || undefined })}>
                      <option value="">全部失败结论</option>
                      <option value="fatal">fatal</option>
                      <option value="retriable">retriable</option>
                    </Select>
                    <DebouncedFilterInput aria-label="Topic" value={params.topic ?? ""} placeholder="精确 topic" className="h-8 w-[160px] font-mono text-[11.5px]" onCommit={(value) => patchFilters({ topic: value })} />
                    <DebouncedFilterInput aria-label="记录键" value={params.recordKey ?? ""} placeholder="精确记录键" className="h-8 w-[170px] font-mono text-[11.5px]" onCommit={(value) => patchFilters({ recordKey: value })} />
                    <Input aria-label="源分区" type="number" value={params.sourcePartition ?? ""} placeholder="分区" className="h-8 w-[82px] text-[11.5px]" onChange={(e) => patchFilters({ sourcePartition: e.target.value || undefined })} />
                    <DebouncedFilterInput aria-label="源 offset" type="number" value={params.sourceOffset ?? ""} placeholder="offset" className="h-8 w-[116px] text-[11.5px]" onCommit={(value) => patchFilters({ sourceOffset: value })} />
                    {rangeInputs}
                  </div>
                )}
              </>
            ) : (
              <>
                <Select aria-label="抽取源" value={params.sourceId ?? ""} className="h-8 w-[180px] text-[12px]" onChange={(e) => patchFilters({ sourceId: e.target.value || undefined })}>
                  <option value="">全部抽取源</option>
                  {sources.map((source) => <option key={source.id} value={source.id}>{source.name}</option>)}
                </Select>
                <Select aria-label="运行状态" value={runStatus} className="h-8 w-[140px] text-[12px]" onChange={(e) => patchFilters({ runStatus: e.target.value || undefined })}>
                  <option value="">全部运行状态</option>
                  <option value="failed">失败</option>
                  <option value="stalled">投递受阻</option>
                  <option value="success">成功</option>
                  <option value="skipped">跳过</option>
                  <option value="concurrent">并发拦截</option>
                </Select>
                {rangeInputs}
                <button
                  type="button"
                  onClick={resetFilters}
                  disabled={activeFilters === 0}
                  aria-label="重置关键字与筛选条件"
                  title="重置关键字与筛选条件"
                  className="inline-flex size-8 shrink-0 items-center justify-center rounded-md border border-line bg-surface text-muted transition-colors hover:border-line-strong hover:text-ink disabled:cursor-not-allowed disabled:opacity-40"
                >
                  <RotateCcw className="size-3.5" />
                </button>
                <span className="text-[11px] text-muted">每轮抽取的取数、投递计数和水位变化；不仅保留游标最后一次错误。</span>
              </>
            )}
          </div>

          {mode === "groups" ? (
            invalidFilterError || error ? (
              <div className="flex min-h-0 flex-1 items-center justify-center">
                <PanelState
                  title={invalidFilterError ? "筛选条件无效" : "错误分析加载失败"}
                  description={invalidFilterError ?? (error as Error).message}
                  action={invalidFilterError ? undefined : <Button size="sm" onClick={() => void refetch()}>重试</Button>}
                />
              </div>
            ) : (
              <SpecTable<ErrorGroup>
                pageKey="error-groups"
                minWidth={1080}
                columns={groupColumns}
                dataSource={groups}
                rowKey="id"
                loading={loading}
                onReload={() => void groupsQuery.refetch()}
                rowClassName={(group) => cn("cursor-pointer hover:bg-sunken/50", params.selected === group.id && "bg-accent-soft/40")}
                onRow={(group) => ({ onClick: () => openGroup(group) })}
                pagination={{ current: params.page, pageSize: PAGE_SIZE, total, onChange: (page) => update({ page }) }}
                locale={{ emptyText: <EmptyQueue filtered={activeFilters > 0} /> }}
              />
            )
          ) : invalidFilterError || error ? (
            <div className="flex min-h-0 flex-1 items-center justify-center">
              <PanelState
                title={invalidFilterError ? "筛选条件无效" : "抽取运行加载失败"}
                description={invalidFilterError ?? (error as Error).message}
                action={invalidFilterError ? undefined : <Button size="sm" onClick={() => void refetch()}>重试</Button>}
              />
            </div>
          ) : (
            <SpecTable<SourceRun>
              pageKey="source-runs"
              minWidth={980}
              columns={runColumns}
              dataSource={runs}
              rowKey="id"
              loading={loading}
              onReload={() => void runsQuery.refetch()}
              rowClassName={() => "cursor-pointer hover:bg-sunken/50"}
              onRow={(run) => ({ onClick: () => setSelectedRun(run) })}
              pagination={{ current: runPage, pageSize: PAGE_SIZE, total: runTotal, onChange: (page) => update({ runPage: page }) }}
              locale={{
                emptyText: (
                  <PanelState
                    title={runStatus || params.sourceId || params.startMs || params.endMs ? "没有符合筛选条件的抽取运行" : "没有抽取运行记录"}
                    description={runStatus || params.sourceId || params.startMs || params.endMs ? "可清空筛选或扩大时间范围后重试。" : "手动执行一轮数据抽取后，这里会保留每轮取数、投递和水位结果。"}
                  />
                ),
              }}
            />
          )}
        </Panel>
      </div>

      {selectedGroup && <ErrorGroupDetail group={selectedGroup} onClose={closeGroup} onOpenEvent={(event) => void openEvent(event)} />}
      <EventEvidenceDrawer event={selectedEvent} onClose={() => setSelectedEvent(null)} />
      <SourceRunDrawer run={selectedRun} onClose={() => setSelectedRun(null)} />
      {refreshingEvent && <span className="sr-only">正在补充完整事件证据</span>}
    </div>
  );
}

/**
 * 文本筛选草稿与 URL 提交值分离。
 * 外部 value 变化（重置、浏览器后退、总览卡片）会取消防抖并同步草稿，
 * 因此清空筛选后不会被尚未触发的旧输入重新写回 URL。
 */
function DebouncedFilterInput({
  value,
  onCommit,
  delay = 350,
  ...props
}: Omit<ComponentProps<typeof Input>, "value" | "onChange"> & {
  value: string;
  onCommit: (value: string | undefined) => void;
  delay?: number;
}) {
  const [draft, setDraft] = useState(value);
  const timer = useRef<number | null>(null);
  const onCommitRef = useRef(onCommit);
  onCommitRef.current = onCommit;

  useEffect(() => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
    setDraft(value);
  }, [value]);

  useEffect(() => () => {
    if (timer.current !== null) window.clearTimeout(timer.current);
  }, []);

  return (
    <Input
      {...props}
      value={draft}
      onChange={(event) => {
        const next = event.target.value;
        setDraft(next);
        if (timer.current !== null) window.clearTimeout(timer.current);
        timer.current = window.setTimeout(() => {
          timer.current = null;
          onCommitRef.current(next.trim() || undefined);
        }, delay);
      }}
      onKeyDown={(event) => {
        if (event.key === "Enter") {
          event.preventDefault();
          if (timer.current !== null) window.clearTimeout(timer.current);
          timer.current = null;
          onCommitRef.current(draft.trim() || undefined);
        }
      }}
    />
  );
}

function OverviewMetric({ label, value, hint, tone, onClick }: { label: string; value: number; hint: string; tone?: "danger" | "warn"; onClick?: () => void }) {
  return (
    <button type="button" onClick={onClick} className="rounded-xl border border-line bg-surface px-3.5 py-2.5 text-left transition-colors hover:border-line-strong hover:bg-sunken/35 focus-visible:outline-2 focus-visible:outline-accent">
      <div className="flex items-center gap-1.5 text-[10.5px] text-muted">{tone === "danger" && <AlertTriangle className="size-3 text-danger" />}{label}</div>
      <div className={cn("mt-0.5 font-mono text-[22px] font-semibold leading-7 tnum", tone === "danger" ? "text-danger" : tone === "warn" ? "text-warn" : "text-ink")}>{value}</div>
      <div className="truncate text-[10px] text-muted" title={hint}>{hint}</div>
    </button>
  );
}

function ModeTab({ active, onClick, children }: { active: boolean; onClick: () => void; children: ReactNode }) {
  return <button type="button" onClick={onClick} className={cn("relative px-3 pb-2 pt-1 text-[12px]", active ? "font-medium text-accent after:absolute after:inset-x-2 after:-bottom-px after:h-0.5 after:rounded-full after:bg-accent" : "text-muted hover:text-ink")}>{children}</button>;
}

function EmptyQueue({ filtered }: { filtered: boolean }) {
  return <PanelState icon={<ShieldQuestion className="size-8" />} title={filtered ? "没有符合筛选条件的问题" : "最近 30 天没有记录到失败"} description={filtered ? "可清空筛选或扩大时间范围；这不代表历史上从未发生。" : "同步成功/跳过不会进入问题队列。若怀疑漏记，请检查服务日志与保留期设置。"} />;
}

function RunStatusBadge({ status }: { status: string }) {
  const tone = status === "success" ? "success" : status === "failed" ? "danger" : status === "stalled" ? "warn" : "muted";
  const labels: Record<string, string> = { success: "成功", failed: "失败", stalled: "投递受阻", skipped: "跳过", concurrent: "并发拦截" };
  return <Badge tone={tone} dot>{labels[status] ?? status}</Badge>;
}

function SourceRunDrawer({ run, onClose }: { run: SourceRun | null; onClose: () => void }) {
  return <Drawer open={run !== null} onClose={onClose} width={660} title={run ? `${run.sourceName} · 抽取运行` : "抽取运行"} badge={run ? <RunStatusBadge status={run.status} /> : undefined}>
    {run && <div className="space-y-4">
      {!run.evidenceComplete && <EvidenceNotice tone="neutral" title="本轮运行证据不完整">部分水位或投递统计未采集，以下只展示实际保存值。</EvidenceNotice>}
      <EvidenceFacts>
        <EvidenceFact label="topic" value={run.topic} mono copy />
        <EvidenceFact label="运行方式" value={run.runType} />
        <EvidenceFact label="开始" value={formatCompact(run.startedMs)} />
        <EvidenceFact label="结束" value={run.finishedMs ? formatCompact(run.finishedMs) : "尚未结束或未记录"} />
        <EvidenceFact label="耗时" value={formatDuration(run.durationMs)} />
        <EvidenceFact label="读取/推进" value={`${count(run.rowsFetched)} / ${count(run.rowsAdvanced)}`} mono />
        <EvidenceFact label="成功/跳过" value={`${count(run.successCount)} / ${count(run.skipCount)}`} mono />
        <EvidenceFact label="失败/重试" value={`${count(run.fatalCount)} / ${count(run.retriableCount)}`} mono />
        <EvidenceFact label="错误码" value={run.errorCode} mono copy />
        <EvidenceFact label="错误族" value={familyLabel(run.errorFamily)} />
      </EvidenceFacts>
      <EvidenceBlock title="抽取失败或受阻详情" body={run.errorDetail} emptyText="本轮没有记录错误详情。" />
      <EvidenceBlock title="运行前水位" body={run.positionBefore} emptyText="没有运行前水位；首次运行或历史未采集时为空。" />
      <EvidenceBlock title="运行后水位" body={run.positionAfter} emptyText="没有推进后的水位；失败或受阻时保持原水位是正常保护行为。" />
    </div>}
  </Drawer>;
}
