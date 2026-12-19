import { useEffect, useMemo, useRef, useState, type ComponentProps } from "react";
import { AlertTriangle, ChevronLeft, ChevronRight, RefreshCw, RotateCcw, Search, ShieldQuestion, SlidersHorizontal } from "lucide-react";
import { PageHeader } from "@/components/page";
import { Button, Input, Select } from "@/components/ui/primitives";
import { Panel, PanelState, Skeleton } from "@/components/ui/Panel";
import { Drawer } from "@/components/ui/Drawer";
import { TableFoot, TableShell, Td, Th } from "@/components/table";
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
            <TableShell pageKey="error-groups" minWidth={1080} onRefresh={() => void groupsQuery.refetch()} refreshing={groupsQuery.isFetching}
              columns={[{ key: "priority", label: "问题" }, { key: "scope", label: "来源" }, { key: "stage", label: "阶段" }, { key: "impact", label: "影响" }, { key: "recovery", label: "恢复" }, { key: "last", label: "最近发生" }, { key: "evidence", label: "证据" }, { key: "detail", label: "" }]}>
              <thead><tr>
                <Th>问题 / 错误码</Th><Th>任务 / 来源</Th><Th>阶段</Th><Th align="right">事件 / 实例</Th><Th>恢复状态</Th><Th>最近发生</Th><Th>证据</Th><Th stickyRight className="w-[86px]">详情</Th>
              </tr></thead>
              <tbody>
                {invalidFilterError || loading || error || groups.length === 0 ? (
                  <tr><td colSpan={9}>{invalidFilterError ? <PanelState title="筛选条件无效" description={invalidFilterError} /> : loading ? <LoadingRows /> : error ? <PanelState title="错误分析加载失败" description={(error as Error).message} action={<Button size="sm" onClick={() => void refetch()}>重试</Button>} /> : <EmptyQueue filtered={activeFilters > 0} />}</td></tr>
                ) : groups.map((group) => (
                  <tr key={group.id} className={cn("cursor-pointer hover:bg-sunken/50", params.selected === group.id && "bg-accent-soft/40")} onClick={() => openGroup(group)}>
                    <Td><div className="max-w-[310px]"><div className="flex items-center gap-1.5"><span className="font-mono text-[11.5px] font-medium text-ink">{group.code}</span>{group.scope === "extract" && <Badge tone="violet">抽取</Badge>}</div><div className="mt-0.5 truncate text-[10.5px] text-muted" title={group.lastDetail ?? group.normalizedReason ?? ""}>{group.lastDetail || group.normalizedReason || familyLabel(group.errorFamily)}</div></div></Td>
                    <Td><div className="max-w-[170px] truncate text-[11.5px]" title={group.taskName ?? group.sourceName ?? ""}>{group.taskName || group.sourceName || "未知来源"}</div><div className="max-w-[170px] truncate font-mono text-[10px] text-muted" title={group.topic ?? ""}>{group.topic || "—"}</div></Td>
                    <Td><StageTag stage={group.stage} /><div className="mt-0.5 text-[10px] text-muted">{familyLabel(group.errorFamily)}</div></Td>
                    <Td align="right" mono><span className="text-[12px] font-semibold text-ink">{count(group.eventCount)}</span><span className="mx-1 text-muted">/</span><span>{count(group.instanceCount)}</span></Td>
                    <Td><RecoveryBadge state={group.scope === "extract" ? "not_applicable" : group.recoveryState} /><div className="mt-0.5 text-[10px] text-muted">{group.scope === "extract" ? "按抽取轮次核查" : `${count(group.unrecoveredCount)} 未恢复 · ${count(group.uncorrelatableCount) + count(group.unknownCount)} 无法关联`}</div></Td>
                    <Td mono className="whitespace-nowrap text-[10.5px] text-muted">{formatCompact(group.lastSeenMs)}</Td>
                    <Td>{group.evidenceComplete ? <Badge tone="success">完整</Badge> : <Badge tone="warn">有缺口</Badge>}</Td>
                    <Td stickyRight><Button size="xs" variant="ghost" onClick={(e) => { e.stopPropagation(); openGroup(group); }}>分析</Button></Td>
                  </tr>
                ))}
              </tbody>
              <tfoot><TableFoot colSpan={8}><Pagination page={params.page} pages={pages} total={total} onPage={(page) => update({ page })} /></TableFoot></tfoot>
            </TableShell>
          ) : (
            <TableShell pageKey="source-runs" minWidth={980} onRefresh={() => void runsQuery.refetch()} refreshing={runsQuery.isFetching}
              columns={[{ key: "source", label: "抽取源" }, { key: "status", label: "状态" }, { key: "time", label: "开始/耗时" }, { key: "rows", label: "读取/推进" }, { key: "verdicts", label: "成功/跳过/失败/重试" }, { key: "error", label: "错误" }, { key: "detail", label: "" }]}>
              <thead><tr><Th>抽取源 / topic</Th><Th>状态</Th><Th>开始 / 耗时</Th><Th align="right">读取 / 推进</Th><Th align="right">成功 / 跳过 / 失败 / 重试</Th><Th>错误</Th><Th stickyRight className="w-[86px]">详情</Th></tr></thead>
              <tbody>
                {invalidFilterError || loading || error || runs.length === 0 ? (
                  <tr><td colSpan={8}>{invalidFilterError ? <PanelState title="筛选条件无效" description={invalidFilterError} /> : loading ? <LoadingRows /> : error ? <PanelState title="抽取运行加载失败" description={(error as Error).message} action={<Button size="sm" onClick={() => void refetch()}>重试</Button>} /> : <PanelState title={runStatus || params.sourceId || params.startMs || params.endMs ? "没有符合筛选条件的抽取运行" : "没有抽取运行记录"} description={runStatus || params.sourceId || params.startMs || params.endMs ? "可清空筛选或扩大时间范围后重试。" : "手动执行一轮数据抽取后，这里会保留每轮取数、投递和水位结果。"} />}</td></tr>
                ) : runs.map((run) => (
                  <tr key={run.id} className="cursor-pointer hover:bg-sunken/50" onClick={() => setSelectedRun(run)}>
                    <Td><div className="text-[11.5px] text-ink-soft">{run.sourceName}</div><div className="max-w-[210px] truncate font-mono text-[10px] text-muted">{run.topic}</div></Td>
                    <Td><RunStatusBadge status={run.status} /></Td>
                    <Td mono className="whitespace-nowrap text-[10.5px] text-muted">{formatCompact(run.startedMs)}<div>{formatDuration(run.durationMs)}</div></Td>
                    <Td align="right" mono>{count(run.rowsFetched)} / {count(run.rowsAdvanced)}</Td>
                    <Td align="right" mono className="text-[11px]"><span className="text-success">{count(run.successCount)}</span> / {count(run.skipCount)} / <span className="text-danger">{count(run.fatalCount)}</span> / <span className="text-warn">{count(run.retriableCount)}</span></Td>
                    <Td><div className="max-w-[280px] truncate text-[11px] text-danger" title={run.errorDetail ?? ""}>{run.errorCode || run.errorDetail || "—"}</div></Td>
                    <Td stickyRight><Button size="xs" variant="ghost" onClick={(e) => { e.stopPropagation(); setSelectedRun(run); }}>详情</Button></Td>
                  </tr>
                ))}
              </tbody>
              <tfoot><TableFoot colSpan={7}><Pagination page={runPage} pages={runPages} total={runTotal} onPage={(page) => update({ runPage: page })} /></TableFoot></tfoot>
            </TableShell>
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

function Pagination({ page, pages, total, onPage }: { page: number; pages: number; total: number; onPage: (page: number) => void }) {
  return <div className="flex w-full items-center justify-between text-[11px] text-muted"><span>第 {page} / {pages} 页 · 共 {total} 条</span><div className="flex items-center gap-1"><Button size="xs" variant="ghost" disabled={page <= 1} icon={<ChevronLeft className="size-3" />} onClick={() => onPage(Math.max(1, page - 1))}>上一页</Button><Button size="xs" variant="ghost" disabled={page >= pages} iconRight={<ChevronRight className="size-3" />} onClick={() => onPage(Math.min(pages, page + 1))}>下一页</Button></div></div>;
}

function LoadingRows() {
  return <div className="space-y-2 p-3">{Array.from({ length: 7 }).map((_, i) => <Skeleton key={i} className="h-10 w-full" />)}</div>;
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
