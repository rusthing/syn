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
import { Panel, PanelState, Skeleton } from "@/components/ui/Panel";
import { Switch } from "@/components/ui/Switch";
import { PageHeader, StatCard } from "@/components/page";
import { TableShell, Td, Th } from "@/components/table";
import { useToast } from "@/components/ui/Toast";
import { cn } from "@/lib/utils";
import { formatRelative } from "@/lib/time";
import type { DatasourceInfo } from "@/lib/api/types";
import { useDatasourceMutations, useDatasources } from "@/hooks/use-sources";
import { nextSort, sortRows, type SortState } from "@/lib/sort-rows";
import { DatasourceEditorDrawer } from "./DatasourceEditorDrawer";

/** 列设置条目：与表头一一对应 */
const COLUMNS = [
  { key: "name", label: "名称" },
  { key: "code", label: "编码 code" },
  { key: "target", label: "目标（脱敏）" },
  { key: "pool", label: "连接池上限" },
  { key: "remark", label: "备注" },
  { key: "update", label: "更新时间" },
  { key: "enabled", label: "启用" },
  { key: "ops", label: "操作", actions: true },
];

export function DatasourcesPage() {
  const { data, isLoading, error, refetch } = useDatasources();
  const { setEnabled, remove } = useDatasourceMutations();
  const toast = useToast();
  /** null 数据源 = 新建；带实体 = 编辑 */
  const [editor, setEditor] = useState<{ open: boolean; datasource: DatasourceInfo | null }>({
    open: false,
    datasource: null,
  });
  const [removing, setRemoving] = useState<DatasourceInfo | null>(null);
  /** 数据源是全量列表（没有分页参数），排序在本地做 */
  const [sort, setSort] = useState<SortState | null>(null);

  const handleSort = (key: string) => setSort((current) => nextSort(current, key));

  const list = sortRows<DatasourceInfo>(data ?? [], sort, (key, row) => {
    if (key === "update_ms") return row.update_ms ?? null;
    if (key === "maxConnections") return row.maxConnections;
    if (key === "enabled") return row.enabled;
    return (row as unknown as Record<string, unknown>)[key] ?? null;
  });
  const enabled = list.filter((d) => d.enabled).length;
  const connTotal = list.reduce((acc, d) => acc + d.maxConnections, 0);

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

      <div className="mb-4 grid gap-3 sm:grid-cols-3">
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
          accent="success"
          footer="停用后仍保留配置，不会被引用"
        />
        <StatCard
          label="连接池上限合计"
          value={error && !data ? "—" : connTotal}
          suffix="连接"
          footer="所有数据源 maxConnections 之和"
        />
      </div>

      <div className="flex min-h-0 flex-1 flex-col">
      <Panel className="flex min-h-0 flex-1 flex-col">
          <TableShell
            pageKey="datasources"
            minWidth={1040}
            total={list.length}
            onRefresh={() => void refetch()}
            columns={COLUMNS}
          >
            <thead>
              <tr>
                <Th sticky sortKey="name" sort={sort} onSort={handleSort} className="w-[150px]">
                  名称
                </Th>
                <Th sortKey="code" sort={sort} onSort={handleSort} className="w-[140px]">
                  编码 code
                </Th>
                <Th className="w-[200px]">目标（脱敏）</Th>
                <Th align="right" sortKey="maxConnections" sort={sort} onSort={handleSort} className="w-[104px]">
                  连接池上限
                </Th>
                <Th className="w-[180px]">备注</Th>
                <Th sortKey="update_ms" sort={sort} onSort={handleSort} className="w-[110px]">
                  更新时间
                </Th>
                <Th align="center" stickyRight stickyRightOffset="var(--table-actions-w, 96px)" className="w-[76px]">
                  启用
                </Th>
                <Th align="right" stickyRight className="w-[96px]">
                  操作
                </Th>
              </tr>
            </thead>
            <tbody>
              {isLoading || error || list.length === 0 ? (
                <tr>
                  <td colSpan={9} className="border-b border-line px-3 py-2">
                    <div className="flex min-h-[240px] items-center justify-center">
                      {isLoading ? (
                        <div className="w-full space-y-2 p-3">
                          {Array.from({ length: 3 }).map((_, i) => (
                            <Skeleton key={i} className="h-11 w-full" />
                          ))}
                        </div>
                      ) : error ? (
                        <PanelState
                          title="数据源加载失败"
                          description={(error as Error).message}
                          action={
                            <Button size="sm" variant="secondary" onClick={() => void refetch()}>
                              重试
                            </Button>
                          }
                        />
                      ) : (
                        <span className="text-[12px] text-muted">还没有数据源。点右上角「新增数据源」建一个。</span>
                      )}
                    </div>
                  </td>
                </tr>
              ) : list.map((d) => (
                <tr
                  key={d.id}
                  className={cn(
                    "group transition-colors hover:bg-sunken/50",
                    !d.enabled && "opacity-60",
                  )}
                >
                  <Td sticky>
                    <span className="flex items-center gap-1.5">
                      <span className="truncate text-[12.5px] font-medium text-ink">{d.name}</span>
                      <span className="shrink-0 rounded bg-ink/[0.05] px-1 font-mono text-[10px] text-muted">
                        v{d.version}
                      </span>
                    </span>
                  </Td>
                  <Td mono className="text-[11px]">
                    {d.code}
                  </Td>
                  <Td mono className="text-[11px]">
                    <span className="flex items-center gap-1.5">
                      <span className="shrink-0 rounded bg-ink/[0.05] px-1 font-mono text-[10px] text-muted">
                        {d.engine === "mysql" ? "MySQL" : d.engine === "sqlite" ? "SQLite" : "PG"}
                      </span>
                      {d.target ?? <span className="text-muted">—</span>}
                    </span>
                  </Td>
                  <Td align="right" mono>
                    {d.maxConnections}
                  </Td>
                  <Td className="max-w-[180px] truncate text-[11.5px]">
                    {d.remark ?? <span className="text-muted">—</span>}
                  </Td>
                  <Td>
                    <span className="text-[11.5px] text-muted">
                      {d.update_ms ? formatRelative(d.update_ms) : "—"}
                    </span>
                  </Td>
                  <Td align="center" stickyRight stickyRightOffset="var(--table-actions-w, 96px)">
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
                              toast.success(
                                next ? "已启用" : "已停用",
                                `${d.code} · 引用它的配置需重新保存才生效`,
                              ),
                            onError: (e: Error) => toast.error("操作失败", e.message),
                          },
                        )
                      }
                    />
                  </Td>
                  <Td align="right" stickyRight className="w-[96px]">
                    <div className="flex items-center justify-end gap-0.5">
                      <IconButton label="编辑数据源" onClick={() => setEditor({ open: true, datasource: d })}>
                        <Pencil className="size-3.5" />
                      </IconButton>
                      <IconButton label="删除数据源" tone="danger" onClick={() => setRemoving(d)}>
                        <Trash2 className="size-3.5" />
                      </IconButton>
                    </div>
                  </Td>
                </tr>
              ))}
            </tbody>
          </TableShell>
      </Panel>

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
