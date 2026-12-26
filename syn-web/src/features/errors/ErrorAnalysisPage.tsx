import { useEffect, useRef, useState, type ComponentProps } from "react";
import { AlertTriangle, RefreshCw, Search, ShieldQuestion } from "lucide-react";
import { PageHeader } from "@/components/page";
import { Button, Input, ResetFiltersButton } from "@/components/ui/primitives";
import { Panel, PanelState } from "@/components/ui/Panel";
import { Drawer } from "@/components/ui/Drawer";
import { SpecTable, specColumnFilterParams, type SpecColumn, type SpecSort } from "@/components/SpecTable";
import { orderByParam } from "@/lib/table-sort";
import type { ColumnFilterValues } from "@/components/crud/column-filter";
import { Badge } from "@/components/ui/Badge";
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

  shouldLoadGroupById,
  useErrorQueueUrl,
} from "./error-url";
import { RecoveryBadge, StageTag, familyLabel, stageLabel } from "./ErrorBadges";
import { EventEvidenceDrawer, ErrorGroupDetail } from "./ErrorGroupDetail";
import { EvidenceBlock, EvidenceFact, EvidenceFacts, EvidenceNotice } from "./ErrorEvidence";

const PAGE_SIZE = 20;

/**
 * 排序字段映射：表头排序键 → 后端白名单列名。
 * 后端对未知列直接报错，这里只登记白名单里真实存在的列。
 */
const GROUP_SORT_FIELDS: Record<string, string> = {
  problem: "code",
  stage: "stage",
  counts: "event_count",
  recovery: "recovery_state",
  last: "last_seen_ms",
};
const RUN_SORT_FIELDS: Record<string, string> = {
  source: "source_name",
  status: "status",
  time: "started_ms",
  rows: "rows_fetched",
};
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

const FAMILY_FILTER_OPTIONS = FAMILY_OPTIONS.map((family) => ({ value: family, label: familyLabel(family) }));
const STAGE_OPTIONS = ["extract", "mapping", "guard", "action", "transport", "verdict"].map((stage) => ({
  value: stage,
  label: stageLabel(stage),
}));
const RECOVERY_OPTIONS = [
  { value: "unrecovered", label: "未恢复" },
  { value: "recovered", label: "已恢复" },
  { value: "uncorrelatable", label: "无法自动关联" },
  { value: "unknown", label: "历史证据不足" },
  { value: "mixed", label: "混合状态" },
];
const RUN_STATUS_OPTIONS = [
  { value: "failed", label: "失败" },
  { value: "stalled", label: "投递受阻" },
  { value: "success", label: "成功" },
  { value: "skipped", label: "跳过" },
  { value: "concurrent", label: "并发拦截" },
];

function daysAgo(days: number): string {
  return String(Date.now() - days * 86_400_000);
}

export function ErrorAnalysisPage() {
  const { params, update } = useErrorQueueUrl();
  const [mode, setMode] = useState<"groups" | "runs">(params.tab === "runs" ? "runs" : "groups");
  const [selectedGroup, setSelectedGroup] = useState<ErrorGroup | null>(null);
  const [selectedEvent, setSelectedEvent] = useState<ErrorEvent | null>(null);
  const [selectedRun, setSelectedRun] = useState<SourceRun | null>(null);
  /** 表头列筛选：与分页、排序一起下发，页面不再对一页数据做本地过滤。 */
  const [groupFilters, setGroupFilters] = useState<ColumnFilterValues>({});
  const [runFilters, setRunFilters] = useState<ColumnFilterValues>({});
  const [groupSorts, setGroupSorts] = useState<SpecSort[]>([]);
  const [runSorts, setRunSorts] = useState<SpecSort[]>([]);
  const [refreshingEvent, setRefreshingEvent] = useState(false);
  const runPage = params.runPage;
  const rangeError = analysisRangeError(params);
  const invalidFilterError = rangeError;

  const overview = useErrorOverview();

  useEffect(() => setMode(params.tab === "runs" ? "runs" : "groups"), [params.tab]);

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
      dataIndex: "problem",
      title: "错误码 / 问题",
      sortable: true,
      // 后端问题组排序白名单只有 code，没有 normalized_reason；显式保留按错误码排序，
      // 筛选仍按展示顺序同时支持「错误码」与「问题」。
      sortFields: ["code"],
      filter: {
        fields: [
          { label: "错误码", field: "code", type: "text", required: true, placeholder: "错误码" },
          { label: "问题", field: "normalized_reason", type: "text", required: false, placeholder: "问题包含" },
        ],
      },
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
      key: "task",
      title: "任务",
      width: 170,
      filter: { field: "task_name", type: "text", placeholder: "任务名" },
      render: (_value, group) => (
        <div className="max-w-[170px] truncate text-[11.5px]" title={group.taskName ?? group.sourceName ?? ""}>{group.taskName || group.sourceName || "未知来源"}</div>
      ),
    },
    {
      key: "topic",
      title: "Topic",
      width: 170,
      filter: { field: "topic", type: "text", placeholder: "topic" },
      render: (_value, group) => (
        <div className="max-w-[170px] truncate font-mono text-[10.5px] text-muted" title={group.topic ?? ""}>{group.topic || "—"}</div>
      ),
    },
    {
      key: "stage",
      dataIndex: "stage",
      title: "阶段",
      sortable: true,
      filter: { field: "stage", type: "text", required: true, options: STAGE_OPTIONS },
      render: (_value, group) => <StageTag stage={group.stage} />,
    },
    {
      key: "family",
      title: "错误族",
      filter: { field: "error_family", type: "text", required: true, options: FAMILY_FILTER_OPTIONS },
      render: (_value, group) => <span className="text-[10.5px] text-muted">{familyLabel(group.errorFamily)}</span>,
    },
    {
      key: "counts",
      dataIndex: "counts",
      title: "事件 / 实例",
      width: 130,
      align: "right",
      className: "font-mono",
      sortable: true,
      filter: {
        fields: [
          { label: "事件", field: "event_count", type: "number", required: true, placeholder: "事件数" },
          { label: "实例", field: "instance_count", type: "number", required: true, placeholder: "实例数" },
        ],
      },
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
      dataIndex: "recovery",
      title: "恢复状态",
      sortable: true,
      filter: { field: "recovery_state", type: "text", required: true, options: RECOVERY_OPTIONS },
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
      dataIndex: "last",
      title: "最近发生",
      width: 150,
      className: "whitespace-nowrap font-mono text-[10.5px] text-muted",
      sortable: true,
      filter: { field: "last_seen_ms", type: "datetime", precision: "datetime", required: true },
      render: (_value, group) => formatCompact(group.lastSeenMs),
    },
    {
      key: "evidence",
      title: "证据",
      filter: { field: "evidence_complete", type: "boolean", required: true },
      render: (_value, group) => (group.evidenceComplete ? <Badge tone="success">完整</Badge> : <Badge tone="warn">有缺口</Badge>),
    },
    {
      key: "actions",
      title: "操作",
      width: 86,
      render: (_value, group) => (
        <Button size="xs" variant="ghost" onClick={(event) => { event.stopPropagation(); openGroup(group); }}>分析</Button>
      ),
    },
  ];

  const runColumns: SpecColumn<SourceRun>[] = [
    {
      key: "source",
      dataIndex: "source",
      title: "抽取源",
      sortable: true,
      filter: { field: "source_name", type: "text", required: true, placeholder: "抽取源" },
      render: (_value, run) => (
        <div className="max-w-[180px] truncate text-[11.5px] text-ink-soft" title={run.sourceName}>{run.sourceName}</div>
      ),
    },
    {
      key: "topic",
      title: "Topic",
      filter: { field: "topic", type: "text", required: true, placeholder: "topic" },
      render: (_value, run) => (
        <div className="max-w-[210px] truncate font-mono text-[10px] text-muted" title={run.topic}>{run.topic}</div>
      ),
    },
    {
      key: "status",
      dataIndex: "status",
      title: "状态",
      sortable: true,
      filter: { field: "status", type: "text", required: true, options: RUN_STATUS_OPTIONS },
      render: (_value, run) => <RunStatusBadge status={run.status} />,
    },
    {
      key: "time",
      dataIndex: "time",
      title: "开始 / 耗时",
      className: "whitespace-nowrap font-mono text-[10.5px] text-muted",
      sortable: true,
      filter: {
        fields: [
          { label: "开始时间", field: "started_ms", type: "datetime", precision: "datetime", required: true },
          { label: "耗时", field: "duration_ms", type: "number", required: true, placeholder: "耗时毫秒" },
        ],
      },
      render: (_value, run) => (<>{formatCompact(run.startedMs)}<div>{formatDuration(run.durationMs)}</div></>),
    },
    {
      key: "rows",
      dataIndex: "rows",
      title: "读取 / 推进",
      align: "right",
      className: "font-mono",
      sortable: true,
      filter: {
        fields: [
          { label: "读取", field: "rows_fetched", type: "number", required: true, placeholder: "读取行数" },
          { label: "推进", field: "rows_advanced", type: "number", required: true, placeholder: "推进行数" },
        ],
      },
      render: (_value, run) => <>{count(run.rowsFetched)} / {count(run.rowsAdvanced)}</>,
    },
    {
      key: "verdicts",
      title: "成功 / 跳过 / 失败 / 重试",
      align: "right",
      className: "font-mono text-[11px]",
      // 后端抽取运行排序白名单不含四个判定计数，显式关闭表头排序，避免请求被拒；
      // 四个计数字段仍按展示顺序提供多字段筛选。
      sortable: false,
      filter: {
        fields: [
          { label: "成功", field: "success_count", type: "number", required: true },
          { label: "跳过", field: "skip_count", type: "number", required: true },
          { label: "失败", field: "fatal_count", type: "number", required: true },
          { label: "重试", field: "retriable_count", type: "number", required: true },
        ],
      },
      render: (_value, run) => (
        <>
          <span className="text-success">{count(run.successCount)}</span> / {count(run.skipCount)} / <span className="text-danger">{count(run.fatalCount)}</span> / <span className="text-warn">{count(run.retriableCount)}</span>
        </>
      ),
    },
    {
      key: "error",
      title: "错误",
      filter: { field: "error_code", type: "text", placeholder: "错误码" },
      render: (_value, run) => (
        <div className="max-w-[280px] truncate text-[11px] text-danger" title={run.errorDetail ?? ""}>{run.errorCode || run.errorDetail || "—"}</div>
      ),
    },
    {
      key: "actions",
      title: "操作",
      width: 86,
      render: (_value, run) => (
        <Button size="xs" variant="ghost" onClick={(event) => { event.stopPropagation(); setSelectedRun(run); }}>详情</Button>
      ),
    },
  ];

  // 分页、排序、关键字与列筛选一起发给后端：`total` 是筛选后的总数，翻页才有意义。
  const groupsQuery = useErrorGroups({
    keyword: params.keyword,
    startMs: params.startMs,
    endMs: params.endMs,
    pageNum: params.page,
    pageSize: PAGE_SIZE,
    _orderBy: groupSorts.length > 0 ? orderByParam(groupSorts, "") : undefined,
    ...specColumnFilterParams(groupColumns, groupFilters, GROUP_SORT_FIELDS),
  }, mode === "groups" && !invalidFilterError);

  const runsQuery = useSourceRuns({
    keyword: params.keyword,
    startMs: params.startMs,
    endMs: params.endMs,
    pageNum: runPage,
    pageSize: PAGE_SIZE,
    _orderBy: runSorts.length > 0 ? orderByParam(runSorts, "") : undefined,
    ...specColumnFilterParams(runColumns, runFilters, RUN_SORT_FIELDS),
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

  const groupColumnCount = Object.keys(specColumnFilterParams(groupColumns, groupFilters, GROUP_SORT_FIELDS)).length;
  const runColumnCount = Object.keys(specColumnFilterParams(runColumns, runFilters, RUN_SORT_FIELDS)).length;
  const activeGroupFilters = groupColumnCount + (params.keyword ? 1 : 0) + (params.startMs || params.endMs ? 1 : 0);
  const activeRunFilters = runColumnCount + (params.keyword ? 1 : 0) + (params.startMs || params.endMs ? 1 : 0);
  const activeFilters = mode === "groups" ? activeGroupFilters : activeRunFilters;

  const resetFilters = () => {
    setGroupFilters({});
    setRunFilters({});
    setGroupSorts([]);
    setRunSorts([]);
    update({ keyword: undefined, startMs: undefined, endMs: undefined, page: 1, runPage: 1 });
  };
  const patchFilters = (patch: Partial<ErrorQueueParams>) => update({ ...patch, page: 1, runPage: 1 });
  const switchMode = (
    next: "groups" | "runs",
    patch: Partial<ErrorQueueParams> = {},
    filters: { group?: ColumnFilterValues; run?: ColumnFilterValues } = {},
  ) => {
    setMode(next);
    if (filters.group) setGroupFilters(filters.group);
    if (filters.run) setRunFilters(filters.run);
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
        <OverviewMetric label="未恢复问题组" value={count(overview.data?.unrecoveredGroups)} hint="当前仍有未恢复实例关系" tone="danger" onClick={() => switchMode("groups", { page: 1 }, { group: { recovery_state: { kind: "enum", values: ["unrecovered"] } } })} />
        <OverviewMetric label="24h 失败事件" value={count(overview.data?.failureEvents24h)} hint="每次失败各计一次" onClick={() => switchMode("groups", { startMs: daysAgo(1), endMs: undefined, page: 1 })} />
        <OverviewMetric label="24h 受影响实例" value={count(overview.data?.affectedInstances24h)} hint="同一实例可产生多次事件" onClick={() => switchMode("groups", { startMs: daysAgo(1), endMs: undefined, page: 1 })} />
        <OverviewMetric label="无法关联或证据不足" value={count(overview.data?.uncorrelatableInstances) + count(overview.data?.unknownInstances)} hint="缺少可靠键，或历史恢复状态未知" tone="warn" onClick={() => switchMode("groups", { page: 1 }, { group: { recovery_state: { kind: "enum", values: ["uncorrelatable", "unknown"] } } })} />
        <OverviewMetric label="24h 抽取失败" value={count(overview.data?.sourceFailures24h)} hint="取数失败或投递受阻轮次" onClick={() => switchMode("runs", { startMs: daysAgo(1), endMs: undefined, runPage: 1 }, { run: { status: { kind: "enum", values: ["failed"] } } })} />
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
          {/*
            筛选行只留「跨列关键字」和查询窗口：任务、topic、阶段、恢复状态、计数、
            证据完整度、抽取源、运行状态这些都能对应到具体列，一律走表头列筛选，
            避免同一字段在筛选行和列筛选里各声明一次。
          */}
          <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-3 py-2.5">
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted" />
              <DebouncedFilterInput
                aria-label={mode === "groups" ? "搜索错误码、记录键或异常" : "搜索抽取源、topic 或错误摘要"}
                value={params.keyword ?? ""}
                delay={300}
                placeholder={mode === "groups" ? "错误码 / 记录键 / 异常" : "抽取源 / topic / 错误摘要"}
                className="h-8 w-[250px] pl-8 text-[12px]"
                onCommit={(value) => update({ keyword: value, page: 1, runPage: 1 })}
              />
            </div>
            {rangeInputs}
            <ResetFiltersButton
              onReset={resetFilters}
              disabled={activeFilters === 0}
              label="重置关键字、时间范围与列筛选"
            />
            <span className="text-[11px] text-muted">
              {mode === "groups"
                ? "每列表头的漏斗可筛选该列；枚举列支持多选、全选与取消，空值用下拉承载。"
                : "每轮抽取的取数、投递计数和水位变化；不仅保留游标最后一次错误。"}
            </span>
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
                minWidth={1180}
                columns={groupColumns}
                dataSource={groups}
                rowKey="id"
                loading={loading}
                onReload={() => void groupsQuery.refetch()}
                rowClassName={(group) => cn("cursor-pointer hover:bg-sunken/50", params.selected === group.id && "bg-accent-soft/40")}
                onRow={(group) => ({ onClick: () => openGroup(group) })}
                sortFields={GROUP_SORT_FIELDS}
                sorts={groupSorts}
                onSortsChange={(next) => {
                  update({ page: 1 });
                  setGroupSorts(next);
                }}
                columnFilters={groupFilters}
                onColumnFiltersChange={(next) => {
                  update({ page: 1 });
                  setGroupFilters(next);
                }}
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
              minWidth={1080}
              columns={runColumns}
              dataSource={runs}
              rowKey="id"
              loading={loading}
              onReload={() => void runsQuery.refetch()}
              rowClassName={() => "cursor-pointer hover:bg-sunken/50"}
              onRow={(run) => ({ onClick: () => setSelectedRun(run) })}
              sortFields={RUN_SORT_FIELDS}
              sorts={runSorts}
              onSortsChange={(next) => {
                update({ runPage: 1 });
                setRunSorts(next);
              }}
              columnFilters={runFilters}
              onColumnFiltersChange={(next) => {
                update({ runPage: 1 });
                setRunFilters(next);
              }}
              pagination={{ current: runPage, pageSize: PAGE_SIZE, total: runTotal, onChange: (page) => update({ runPage: page }) }}
              locale={{
                emptyText: (
                  <PanelState
                    title={activeRunFilters > 0 ? "没有符合筛选条件的抽取运行" : "没有抽取运行记录"}
                    description={activeRunFilters > 0 ? "可清空列筛选或扩大时间范围后重试。" : "手动执行一轮数据抽取后，这里会保留每轮取数、投递和水位结果。"}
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
