/**
 * 数据源管理页：列出已配置的 DB 连接，支持新增 / 编辑 / 启停 / 删除。
 *
 * 连接串明文只在编辑窗体的写入口出现，列表里永远只有脱敏后的 target —— 页面
 * 拿到的是适配层转好的 `DatasourceInfo`，不碰 wire 形状、也不碰 /syn/registry。
 */

import { useState } from "react";
import { DatabaseZap, Pencil, Plus, ShieldCheck, Trash2 } from "lucide-react";
import { Button, IconButton } from "@/components/ui/Button";
import { ConfirmDialog } from "@/components/ui/Drawer";
import { PanelState } from "@/components/ui/Panel";
import { Switch } from "@/components/ui/Switch";
import { PageHeader, StatCard, StatCardRow } from "@/components/page";
import { SpecTable, filterSpecRows, type SpecColumn } from "@/components/SpecTable";
import type { ColumnFilterValues } from "@/components/crud/column-filter";
import { useToast } from "@/components/ui/Toast";
import { formatRelative } from "@/lib/time";
import type { DatasourceInfo } from "@/lib/api/types";
import { useDatasourceMutations, useDatasources } from "@/hooks/use-sources";
import { sortRows, type SortState } from "@/lib/table-sort";
import { DatasourceEditorDrawer } from "./DatasourceEditorDrawer";
import { listImportConfig } from "@/lib/list-import";

/** 本地排序：SpecTable 的排序字段与页面 sort.key 一一对应 */
const SORT_FIELDS: Record<string, string> = {
  name: "name",
  code: "code",
  maxConnections: "maxConnections",
  update_ms: "update_ms",
  enabled: "enabled",
};

/** 列表导入：经 adm 代理走 IEH，逐行调用 `POST /syn/datasource`。 */
const importConfig = listImportConfig({
  prefix: "/syn/datasource",
  title: "数据源",
  columns: [
    { label: "编码", field: "code", required: true },
    { label: "名称", field: "name", required: true },
    { label: "数据库引擎", field: "engine" },
    { label: "连接串", field: "url", required: true },
    { label: "连接池上限", field: "maxConnections", kind: 1, required: true },
    { label: "启用", field: "enabled", kind: 3 },
    { label: "备注", field: "remark" },
  ],
});

export function DatasourcesPage() {
  const { data, isLoading, error, refetch } = useDatasources();
  const { setEnabled, remove } = useDatasourceMutations();
  const toast = useToast();
  /** 表头列筛选（规范 4a）：条件都在列上，页面不再单开一行搜索条。 */
  const [columnFilters, setColumnFilters] = useState<ColumnFilterValues>({});
  /** null 数据源 = 新建；带实体 = 编辑 */
  const [editor, setEditor] = useState<{ open: boolean; datasource: DatasourceInfo | null }>({
    open: false,
    datasource: null,
  });
  const [removing, setRemoving] = useState<DatasourceInfo | null>(null);
  /** 数据源是全量列表（没有分页参数），排序在本地做 */
  const [sorts, setSorts] = useState<SortState[]>([]);

  const list = sortRows<DatasourceInfo>(data ?? [], sorts, (field, row) => {
    if (field === "update_ms") return row.update_ms ?? null;
    if (field === "maxConnections") return row.maxConnections;
    if (field === "enabled") return row.enabled;
    return (row as unknown as Record<string, unknown>)[field] ?? null;
  });
  const columns: SpecColumn<DatasourceInfo>[] = [
    {
      title: "名称",
      dataIndex: "name",
      width: 150,
      sortable: true,
      fixed: "left",
      render: (_value, d) => (
        <span className="flex items-center gap-1.5">
          <span className="truncate text-[12.5px] font-medium text-ink">{d.name}</span>
          <span className="shrink-0 rounded bg-ink/[0.05] px-1 font-mono text-[10px] text-muted">v{d.version}</span>
        </span>
      ),
    },
    {
      title: "编码 code",
      dataIndex: "code",
      width: 140,
      sortable: true,
      filter: { field: "code", placeholder: "编码包含…" },
      render: (value) => <span className="font-mono text-[11px]">{String(value ?? "")}</span>,
    },
    {
      title: "目标（脱敏）",
      dataIndex: "target",
      width: 200,
      filter: {
        field: "engine",
        options: [
          { value: "pg", label: "PG" },
          { value: "mysql", label: "MySQL" },
          { value: "sqlite", label: "SQLite" },
        ],
      },
      render: (_value, d) => (
        <span className="flex items-center gap-1.5">
          <span className="shrink-0 rounded bg-ink/[0.05] px-1 font-mono text-[10px] text-muted">
            {d.engine === "mysql" ? "MySQL" : d.engine === "sqlite" ? "SQLite" : "PG"}
          </span>
          {d.target ?? <span className="text-muted">—</span>}
        </span>
      ),
    },
    {
      title: "连接池上限",
      dataIndex: "maxConnections",
      width: 104,
      align: "right",
      sortable: true,
      render: (value) => <span className="font-mono">{String(value ?? "")}</span>,
    },
    {
      title: "备注",
      dataIndex: "remark",
      width: 180,
      ellipsis: true,
      filter: { field: "remark", placeholder: "备注包含…", required: false },
      render: (value) => (value == null ? <span className="text-muted">—</span> : String(value)),
    },
    {
      title: "更新时间",
      dataIndex: "update_ms",
      width: 110,
      sortable: true,
      render: (value) => (
        <span className="text-[11.5px] text-muted">
          {typeof value === "number" ? formatRelative(value) : "—"}
        </span>
      ),
    },
    {
      title: "启用",
      dataIndex: "enabled",
      align: "center",
      fixed: "right",
      toggle: true,
      filter: {
        field: "enabled",
        options: [
          { value: "true", label: "启用" },
          { value: "false", label: "停用" },
        ],
      },
      render: (_value, d) => (
        <Switch
          checked={d.enabled}
          size="sm"
          onText="启用"
          offText="停用"
          label={`${d.enabled ? "停用" : "启用"} ${d.name}`}
          busy={setEnabled.isPending && setEnabled.variables?.id === d.id}
          onChange={(next) =>
            setEnabled.mutate(
              { id: d.id, enabled: next },
              {
                onSuccess: () =>
                  toast.success(next ? "已启用" : "已停用", `${d.code} · 引用它的配置需重新保存才生效`),
                onError: (e: Error) => toast.error("操作失败", e.message),
              },
            )
          }
        />
      ),
    },
    {
      title: "操作",
      key: "ops",
      width: 96,
      align: "right",
      render: (_value, d) => (
        <div className="flex items-center justify-end gap-0.5">
          <IconButton label="编辑数据源" onClick={() => setEditor({ open: true, datasource: d })}>
            <Pencil className="size-3.5" />
          </IconButton>
          <IconButton label="删除数据源" tone="danger" onClick={() => setRemoving(d)}>
            <Trash2 className="size-3.5" />
          </IconButton>
        </div>
      ),
    },
  ];

  const enabled = list.filter((d) => d.enabled).length;
  const connTotal = list.reduce((acc, d) => acc + d.maxConnections, 0);

  // 「启用中」卡联动启用列筛选；再点一次取消。
  const enabledFilter = columnFilters.enabled;
  const enabledActive = enabledFilter?.kind === "boolean" && enabledFilter.value === "true";
  const toggleEnabled = () => {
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
        title="数据源"
        subtitle="已配置的数据库连接。连接串只在保存时提交，列表只显示脱敏后的目标。"
        actions={
          <Button
            variant="primary"
            size="sm"
            icon={<Plus className="size-3.5" />}
            onClick={() => setEditor({ open: true, datasource: null })}
          >
            新增数据源
          </Button>
        }
      />

      <StatCardRow storageKey="syn-datasources" title="数据源概览">
        <StatCard
          label="数据源总数"
          value={error && !data ? "—" : list.length}
          suffix={error && !data ? "加载失败" : `/ ${enabled} 启用`}
          icon={<DatabaseZap className="size-4" />}
          footer="数据抽取与 db 投递都按 code 引用"
        />
        <StatCard
          label="启用中"
          value={error && !data ? "—" : enabled}
          suffix="个"
          accent={enabledActive ? "success" : "default"}
          active={enabledActive}
          onPress={toggleEnabled}
          footer={enabledActive ? "筛选中 · 再点一次取消" : "停用后仍保留配置，不会被引用"}
        />
        <StatCard
          label="连接池上限合计"
          value={error && !data ? "—" : connTotal}
          suffix="连接"
          footer="所有数据源 maxConnections 之和"
        />
      </StatCardRow>

      <div className="flex min-h-0 flex-1 flex-col">
      {error && !isLoading && (
        <div className="mb-3 rounded-lg border border-line bg-surface p-4">
          <PanelState
            title="数据源加载失败"
            description={(error as Error).message}
            action={
              <Button size="sm" variant="secondary" onClick={() => void refetch()}>
                重试
              </Button>
            }
          />
        </div>
      )}

      <SpecTable<DatasourceInfo>
        pageKey="datasources"
        importConfig={importConfig}
        minWidth={1040}
        onReload={() => void refetch()}
        columns={columns}
        columnFilters={columnFilters}
        onColumnFiltersChange={setColumnFilters}
        dataSource={filterSpecRows(list, columns, columnFilters, (row, key) => {
          if (key === "engine") return row.engine;
          if (key === "enabled") return String(row.enabled);
          return (row as unknown as Record<string, unknown>)[key];
        })}
        loading={isLoading}
        sorts={sorts}
        onSortsChange={setSorts}
        sortFields={SORT_FIELDS}
        locale={{ emptyText: "还没有数据源。点右上角「新增数据源」建一个。" }}
      />

      <p className="mt-2 flex shrink-0 items-start gap-1.5 px-1 text-[11px] leading-relaxed text-muted">
        <ShieldCheck className="mt-0.5 size-3.5 shrink-0 text-success" />
        连接串含账号密码，服务端读接口一律返回脱敏后的
        <code className="font-mono"> target </code>（host:port/db），绝不回显明文；编辑时留空连接串即表示不修改。
      </p>

      <DatasourceEditorDrawer
        open={editor.open}
        datasource={editor.datasource}
        onClose={() => setEditor({ open: false, datasource: null })}
        onSaved={() => void refetch()}
      />

      <ConfirmDialog
        open={removing !== null}
        title={`删除数据源 ${removing?.code ?? ""}？`}
        description="会连同连接配置一起删除。引用它的数据抽取和任务需要另行修改；只想暂停请关掉「启用」。"
        confirmText="删除"
        audit
        loading={remove.isPending}
        onCancel={() => setRemoving(null)}
        onConfirm={() => {
          if (!removing) return;
          remove.mutate(removing.id, {
            onSuccess: () => {
              toast.success("数据源已删除", `${removing.code} 的连接配置已清除`);
              setRemoving(null);
            },
            onError: (e: Error) => toast.error("删除失败", e.message),
          });
        }}
      />
      </div>
    </>
  );
}
