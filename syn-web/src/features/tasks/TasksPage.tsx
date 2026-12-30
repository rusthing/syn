import { useMemo, useState } from "react";
import { orderByParam } from "@/lib/table-sort";
import { useNavigate } from "react-router-dom";
import { FlaskConical, Pencil, Plus, Search, Trash2, Workflow } from "lucide-react";
import { Button, IconButton } from "@/components/ui/Button";
import { Badge } from "@/components/ui/Badge";
import { Input } from "@/components/ui/Field";
import { PanelState } from "@/components/ui/Panel";
import { ConfirmDialog } from "@/components/ui/Drawer";
import { Switch } from "@/components/ui/Switch";
import { PageHeader, StatCard, StatCardRow } from "@/components/page";
import { SpecTable, specColumnFilterParams, type SpecColumn } from "@/components/SpecTable";
import { columnValuesLoader } from "@/lib/crud-api";

const loadColumnValues = columnValuesLoader("/syn/task");
import type { ColumnFilterValues } from "@/components/crud/column-filter";
import { useToast } from "@/components/ui/Toast";
import { cn } from "@/lib/utils";
import { percent } from "@/lib/syn-utils";
import { formatRelative } from "@/lib/time";
import type { TaskQuery } from "@/lib/api";
import type { SyncTask } from "@/lib/api/types";
import { countRules, verdictRules } from "@/lib/spec/rules";
import { useAllTasks, useTaskMutations, useTasksPage } from "@/hooks/use-tasks";
import { useDebounced } from "@/lib/use-debounce";
import { TaskEditorDrawer } from "./TaskEditorDrawer";

/**
 * 排序与列筛选共用的字段口径：列 dataIndex → 实体列名。
 *
 * `hits` / `fail` / `last` 不在这里 —— 它们是 `stats` 派生的计算列，`syn_task` 没有
 * 对应列，服务端排不了也筛不了。给它们留一个「排序箭头」只能按当前页重排，
 * `total` 与翻页都会跟着错。
 */
const SORT_FIELDS: Record<string, string> = {
  name: "name",
  topic: "topic",
  order: "sort_order",
  enabled: "enabled",
};

/** 一页 25 行，切片在服务端 —— 页面不再「一次取满再本地排」 */
const PAGE_SIZE = 25;

export function TasksPage() {
  const [keyword, setKeyword] = useState("");
  const [page, setPage] = useState(1);
  const [columnFilters, setColumnFilters] = useState<ColumnFilterValues>({});
  const [editing, setEditing] = useState<SyncTask | null>(null);
  const [creating, setCreating] = useState(false);
  const [removing, setRemoving] = useState<SyncTask | null>(null);
  const [sorts, setSorts] = useState<{ field: string; dir: "asc" | "desc" }[]>([]);

  const debounced = useDebounced(keyword, 250);
  const navigate = useNavigate();
  const toast = useToast();
  const { toggle, remove } = useTaskMutations();

  /**
   * 全量任务，只给「统计卡」和 topic 候选这类要一次看全的地方用。
   *
   * 任务是人维护的配置（通常不到一百个），这份全量不是列表数据源：列表一律走
   * `search/page` 分页，翻页、排序、列筛选都由后端算。
   */
  const { data: allTasks } = useAllTasks();
  const topics = useMemo(() => {
    const set = new Set((allTasks ?? []).map((t) => t.topic));
    return [...set].sort();
  }, [allTasks]);

  /** 排序后的行：命中/失败率/最近命中这些是从 stats 里算的，取值要绕一层 */
  const columns: SpecColumn<SyncTask>[] = [
    {
      title: "任务",
      dataIndex: "name",
      width: 240,
      sortable: true,
      fixed: "left",
      filter: { required: true, placeholder: "任务名称" },
      render: (_value, task) => (
        <button
          type="button"
          className="flex min-w-0 flex-col items-start text-left"
          onClick={() => setEditing(task)}
        >
          <span className="flex items-center gap-1.5">
            <span className="truncate text-[13px] font-medium text-ink">{task.name}</span>
            <span className="shrink-0 rounded bg-ink/[0.05] px-1 font-mono text-[10px] text-muted">
              v{task.version}
            </span>
          </span>
          <span className="truncate font-mono text-[10.5px] text-muted">#{task.id}</span>
        </button>
      ),
    },
    {
      title: "topic",
      dataIndex: "topic",
      width: 150,
      sortable: true,
      // topic 是重复度很高的字符串列：按枚举给多选，比让人手打前缀好用
      filter: {
        required: true,
        dbValues: true,
        options: topics.map((item) => ({ value: item, label: item })),
      },
      render: (value) => <span className="font-mono text-[11px]">{String(value ?? "")}</span>,
    },
    {
      title: "排序",
      dataIndex: "order",
      width: 62,
      align: "center",
      sortable: true,
      filter: { type: "number", required: true },
      render: (_value, task) => <span className="font-mono">{task.sort_order}</span>,
    },
    {
      title: "目标",
      dataIndex: "target",
      width: 150,
      render: (_value, task) => (
        <>
          <span className="block text-[12px] text-ink-soft">{task.spec.target.service}</span>
          <span className="block truncate font-mono text-[10.5px] text-muted">{task.spec.target.base}</span>
        </>
      ),
    },
    {
      title: "五段",
      key: "spec",
      width: 120,
      render: (_value, task) => <StageDots task={task} />,
    },
    {
      title: "24h 命中",
      dataIndex: "hits",
      width: 92,
      align: "right",
      render: (_value, task) => <span className="font-mono">{task.stats.total.toLocaleString()}</span>,
    },
    {
      title: "失败率",
      dataIndex: "fail",
      width: 78,
      align: "right",
      render: (_value, task) => {
        if (task.stats.total === 0) return <span className="text-[11px] text-muted">—</span>;
        const bad = task.stats.fatal + task.stats.retriable;
        const badRate = percent(bad, task.stats.total || 1);
        return (
          <span
            className={cn(
              "tnum font-mono text-[11.5px]",
              badRate >= 1 ? "text-danger" : badRate > 0 ? "text-warn" : "text-muted",
            )}
          >
            {badRate.toFixed(badRate < 1 ? 1 : 0)}%
          </span>
        );
      },
    },
    {
      title: "最近命中",
      dataIndex: "last",
      width: 86,
      render: (_value, task) => (
        <span className="text-[11.5px] text-muted">
          {task.stats.last_hit_ms ? formatRelative(task.stats.last_hit_ms) : "—"}
        </span>
      ),
    },
    {
      title: "启用",
      dataIndex: "enabled",
      width: 76,
      align: "center",
      fixed: "right",
      toggle: {},
      filter: { type: "boolean", required: true },
      render: (_value, task) => (
        <Switch
          checked={task.enabled}
          size="sm"
          onText="启用"
          offText="停用"
          label={`${task.enabled ? "停用" : "启用"} ${task.name}`}
          busy={toggle.isPending}
          onChange={(next) =>
            toggle.mutate(
              { id: task.id, enabled: next },
              {
                onSuccess: () => toast.success(next ? "已启用" : "已停用", "已通知各副本刷新执行器快照"),
                onError: (err: Error) => toast.error("操作失败", err.message),
              },
            )
          }
        />
      ),
    },
    {
      title: "操作",
      key: "ops",
      width: 132,
      align: "right",
      render: (_value, task) => (
        <div className="flex items-center justify-end gap-0.5">
          <IconButton
            label="试跑这条任务"
            onClick={() => navigate(`/playground?topic=${encodeURIComponent(task.topic)}&task=${task.id}`)}
          >
            <FlaskConical className="size-3.5" />
          </IconButton>
          <IconButton label="编辑" onClick={() => setEditing(task)}>
            <Pencil className="size-3.5" />
          </IconButton>
          <IconButton label="删除" tone="danger" onClick={() => setRemoving(task)}>
            <Trash2 className="size-3.5" />
          </IconButton>
        </div>
      ),
    },
  ];

  // 列筛选与关键字随分页请求一起发给后端：`total` 是筛选后的总数，翻页才有意义。
  const query: TaskQuery = {
    _page: page,
    _size: PAGE_SIZE,
    _keyword: debounced.trim() || undefined,
    _orderBy: sorts.length > 0 ? orderByParam(sorts, "") : undefined,
    ...specColumnFilterParams(columns, columnFilters, SORT_FIELDS),
  };

  const { data, isLoading, error, refetch } = useTasksPage(query);
  const rows = data?.list ?? [];

  const stats = useMemo(() => {
    const list = allTasks ?? [];
    const on = list.filter((t) => t.enabled);
    const failing = list.filter((t) => t.enabled && t.stats.fatal + t.stats.retriable > t.stats.total * 0.01);
    const hit = list.reduce((acc, t) => acc + t.stats.total, 0);
    return { total: list.length, on: on.length, failing: failing.length, hit };
  }, [allTasks]);

  // 「启用中」卡联动启用列筛选；再点一次取消。失败率 / 命中数是派生计算列，后端不可筛，保持静态。
  const enabledFilter = columnFilters.enabled;
  const enabledActive = enabledFilter?.kind === "boolean" && enabledFilter.value === "true";
  const toggleEnabled = () => {
    setPage(1);
    setColumnFilters((prev) => {
      const next = { ...prev };
      if (enabledActive) delete next.enabled;
      else next.enabled = { kind: "boolean", value: "true" };
      return next;
    });
  };

  return (
    <>
      <PageHeader
        title="同步任务"
        subtitle="一个主题下可以有多个任务，按排序值依次匹配，命中即停；关掉「独占」会继续往下匹配。"
        actions={
          <>
            <Button
              variant="secondary"
              size="sm"
              icon={<FlaskConical className="size-3.5" />}
              onClick={() => navigate("/playground")}
            >
              新开试跑
            </Button>
            <Button variant="primary" size="sm" icon={<Plus className="size-3.5" />} onClick={() => setCreating(true)}>
              新建任务
            </Button>
          </>
        }
      />

      <StatCardRow storageKey="syn-tasks" title="任务概览">
        <StatCard
          label="任务总数"
          value={stats.total}
          suffix="个"
          icon={<Workflow className="size-4" />}
          footer={`覆盖 ${topics.length} 个 topic`}
        />
        <StatCard
          label="启用中"
          value={stats.on}
          suffix={`/ ${stats.total}`}
          accent={enabledActive ? "success" : "default"}
          active={enabledActive}
          onPress={toggleEnabled}
          footer={enabledActive ? "筛选中 · 再点一次取消" : "停用的保留配置但不参与匹配"}
        />
        <StatCard
          label="失败率偏高"
          value={stats.failing}
          suffix="个任务"
          accent={stats.failing > 0 ? "danger" : "default"}
          footer="近 24 小时失败 + 重试 > 1%"
        />
        <StatCard
          label="24h 命中"
          value={stats.hit.toLocaleString()}
          suffix="条"
          footer="所有任务合计；同一记录扇出会重复计数"
        />
      </StatCardRow>

      <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex min-h-0 flex-1 flex-col">
        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-3 py-2.5">
          <div className="relative">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted" />
            <Input
              value={keyword}
              placeholder="搜名称 / topic"
              className="h-8 w-[240px] pl-8 text-[12.5px]"
              onChange={(e) => {
                setKeyword(e.target.value);
                setPage(1);
              }}
            />
          </div>
        </div>

        {error && !isLoading && (
          <div className="mb-3 rounded-lg border border-line bg-surface p-4">
            <PanelState
              title="任务加载失败"
              description={(error as Error).message}
              action={
                <Button size="sm" variant="secondary" onClick={() => void refetch()}>
                  重试
                </Button>
              }
            />
          </div>
        )}

        <SpecTable<SyncTask>
          pageKey="tasks"
          minWidth={900}
          onReload={() => void refetch()}
          columns={columns}
          dataSource={rows}
          loading={isLoading}
          sorts={sorts}
          onSortsChange={(next) => {
            setPage(1);
            setSorts(next);
          }}
          sortFields={SORT_FIELDS}
          columnFilters={columnFilters}
          onColumnFiltersChange={(next) => {
            setPage(1);
            setColumnFilters(next);
          }}
          loadColumnValues={loadColumnValues}
          pagination={{
            current: page,
            pageSize: PAGE_SIZE,
            total: data?.total ?? 0,
            onChange: (next) => setPage(next),
          }}
          locale={{ emptyText: "没有符合条件的任务。换个筛选，或新建一个。" }}
        />
      </div>

      <p className="mt-2 shrink-0 px-1 text-[11px] leading-relaxed text-muted">
        配置改的是库里的 <code className="font-mono">syn_task</code>，执行器读的是内存快照：
        每次写库都会发刷新信号、各副本下一拍自动重载，不需要重启进程；顶栏的「重载快照」是手动兜底。
      </p>

      <TaskEditorDrawer
        open={creating || editing !== null}
        task={editing}
        onClose={() => {
          setCreating(false);
          setEditing(null);
        }}
        onSaved={() => void refetch()}
      />

      <ConfirmDialog
        open={removing !== null}
        title={`删除任务 ${removing?.name ?? ""}？`}
        description={
          <>
            任务配置会连同它的版本历史一起删除。已经发出去的数据不会回滚；
            如果只是想暂停，把「启用」关掉即可。
          </>
        }
        confirmText="删除"
        audit
        loading={remove.isPending}
        onCancel={() => setRemoving(null)}
        onConfirm={() => {
          if (!removing) return;
          remove.mutate(removing.id, {
            onSuccess: () => {
              toast.success("已删除", "已通知各副本刷新执行器快照");
              setRemoving(null);
            },
            onError: (err: Error) => toast.error("删除失败", err.message),
          });
        }}
      />
      </div>
    </>
  );
}

/**
 * 段的存在感：有内容的那段点亮，一眼看出哪条规则是空的。
 *
 * 顺序与编辑器的轨道一致（投递在动作前）；db 直写没有动作段，所以那一段不画 ——
 * 画一个恒为 0 的点，等于让读的人以为「动作没配」。
 */
function StageDots({ task }: { task: SyncTask }) {
  const spec = task.spec;
  const db = spec.target.kind === "db";
  const stages = [
    { key: "匹配", count: spec.match?.length ?? 0, tone: "bg-accent" },
    { key: "映射", count: spec.mapping.rows.length, tone: "bg-info" },
    { key: "校验", count: spec.guards?.length ?? 0, tone: "bg-violet" },
    { key: "投递", count: 1, tone: "bg-stage" },
    ...(db ? [] : [{ key: "动作", count: spec.actions?.length ?? 0, tone: "bg-warn" }]),
    { key: "判定", count: countRules(verdictRules(spec)), tone: "bg-success" },
  ];
  return (
    <div className="flex items-center gap-1" title={stages.map((s) => `${s.key} ${s.count}`).join(" · ")}>
      {stages.map((stage) => (
        <span
          key={stage.key}
          className={cn(
            "flex h-4 min-w-4 items-center justify-center rounded px-1 font-mono text-[9.5px]",
            stage.count > 0 ? `${stage.tone}/15 text-ink` : "bg-ink/[0.05] text-muted/70",
          )}
        >
          {stage.count}
        </span>
      ))}
      {!task.enabled && <Badge tone="muted">停用</Badge>}
    </div>
  );
}
