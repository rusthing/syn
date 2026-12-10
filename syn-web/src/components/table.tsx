import {
  Children,
  cloneElement,
  isValidElement,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import { ChevronDown, ChevronUp, Columns3, Maximize2, Minimize2, RotateCcw, Rows3, X } from "lucide-react";
import { cn } from "@/lib/utils";

/**
 * 表格的长相与能力统一放这里（对应 `adm-rs/doc/前端表格统一规范.md`）。
 *
 * 各页只关心「哪几列、怎么排」，不重复描边距、hover、首列固定、序号、列宽手柄 ——
 * 这些东西一旦各写一份，改一次视觉要翻五个文件。
 *
 * 能力清单：序号列、表头吸顶、列宽拖拽（双击复位）、列设置（列显隐）、密度、
 * 全屏、满高（列表页吃满容器，工具条贴表格右上角）。
 */

/* ------------------------------------------------------------ 本地偏好 */

const WIDTH_MIN = 72;
const WIDTH_MAX = 720;

function readJson<T>(key: string, fallback: T): T {
  try {
    const raw = window.localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

function writeJson(key: string, value: unknown) {
  try {
    window.localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // localStorage 不可用（隐私模式 / 配额满）：本会话内仍生效，不打断操作
  }
}

type Density = "default" | "middle" | "compact";

const DENSITY_CYCLE: Density[] = ["default", "middle", "compact"];

export interface TableColumn {
  key: string;
  label: string;
}

/* ------------------------------------------------------------ 工具条 */

function ToolButton({
  label,
  icon,
  onClick,
  active = false,
}: {
  label: string;
  icon: ReactNode;
  onClick: () => void;
  active?: boolean;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      aria-pressed={active || undefined}
      onClick={onClick}
      className={cn(
        "inline-flex size-7 items-center justify-center rounded-md border border-transparent text-muted transition-colors",
        "hover:bg-sunken hover:text-ink",
        active && "bg-sunken text-ink",
      )}
    >
      {icon}
    </button>
  );
}

/** 列设置面板：第一列（通常是主标识列）固定保留 */
function ColumnPanel({
  columns,
  hidden,
  onToggle,
  onReset,
  onClose,
}: {
  columns: TableColumn[];
  hidden: string[];
  onToggle: (key: string) => void;
  onReset: () => void;
  onClose: () => void;
}) {
  return (
    <div className="absolute right-0 top-9 z-50 w-[220px] rounded-lg border border-line bg-surface p-2 shadow-lg">
      <div className="flex items-center justify-between px-1 pb-1.5">
        <span className="text-[11px] font-medium text-ink">列设置</span>
        <div className="flex items-center gap-2">
          <button type="button" className="text-[11px] text-muted hover:text-ink" onClick={onReset}>
            重置
          </button>
          <button type="button" aria-label="关闭" className="text-muted hover:text-ink" onClick={onClose}>
            <X className="size-3.5" />
          </button>
        </div>
      </div>
      <ul className="max-h-[260px] overflow-y-auto">
        {columns.map((column, index) => {
          const checked = !hidden.includes(column.key);
          return (
            <li key={column.key}>
              <label
                className={cn(
                  "flex items-center gap-2 rounded px-1.5 py-1 text-[12px]",
                  index === 0 ? "cursor-not-allowed text-muted" : "cursor-pointer text-ink-soft hover:bg-sunken",
                )}
              >
                <input
                  type="checkbox"
                  className="size-3.5"
                  checked={checked}
                  disabled={index === 0}
                  onChange={() => onToggle(column.key)}
                />
                <span className="truncate">{column.label}</span>
              </label>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

/* ------------------------------------------------------------ 单元格 */

const HEAD_BASE =
  "whitespace-nowrap border-b border-line bg-sunken px-3 py-2 text-[11px] font-medium tracking-[0.02em] text-muted";
const CELL_BASE = "border-b border-line/70 px-3 py-2 align-middle text-ink-soft";

export function SeqTh() {
  return (
    <th
      scope="col"
      className="col-seq w-[56px] whitespace-nowrap border-b border-line px-2 py-2 text-right text-[11px] font-medium text-muted"
    >
      序号
    </th>
  );
}

export function SeqTd({ n }: { n: number }) {
  return (
    <td className="col-seq border-b border-line/70 px-2 py-2 text-right font-mono text-[11px] text-muted tnum">{n}</td>
  );
}

/* ------------------------------------------------------------ 表格 */

export function TableShell({
  children,
  className,
  minWidth = 720,
  /** 本地偏好键：列宽、列显隐按表分开存；不传则不启用列宽拖拽与列设置 */
  pageKey,
  /** 列表页默认吃满容器；弹窗、面板内的小表传 false */
  fill = true,
  /** 序号列，默认开 */
  seq = true,
  /** 共 N 条，传了才显示 */
  total,
  onRefresh,
  refreshing = false,
  columns,
  /** 工具条左侧附加内容（说明、批量操作等） */
  headLeft,
}: {
  children: ReactNode;
  className?: string;
  minWidth?: number;
  pageKey?: string;
  fill?: boolean;
  seq?: boolean;
  total?: number;
  onRefresh?: () => void;
  refreshing?: boolean;
  columns?: TableColumn[];
  headLeft?: ReactNode;
}) {
  const [widths, setWidths] = useState<Record<number, number>>(() =>
    pageKey ? readJson<Record<number, number>>(`syn.table.widths.${pageKey}`, {}) : {},
  );
  const [hidden, setHidden] = useState<string[]>(() =>
    pageKey ? readJson<string[]>(`syn.table.hidden.${pageKey}`, []) : [],
  );
  const [density, setDensity] = useState<Density>(() => readJson<Density>("syn.table.density", "default"));
  const [panel, setPanel] = useState(false);
  const [fullscreen, setFullscreen] = useState(false);
  const dragRef = useRef<{ index: number; startX: number; startWidth: number } | null>(null);

  const hiddenIndex = useMemo(() => {
    const set = new Set<number>();
    if (!columns) return set;
    columns.forEach((column, index) => {
      if (hidden.includes(column.key)) set.add(index);
    });
    return set;
  }, [columns, hidden]);

  const onPointerMove = useCallback((event: PointerEvent) => {
    const drag = dragRef.current;
    if (!drag) return;
    const next = Math.round(
      Math.min(WIDTH_MAX, Math.max(WIDTH_MIN, drag.startWidth + event.clientX - drag.startX)),
    );
    setWidths((current) => (current[drag.index] === next ? current : { ...current, [drag.index]: next }));
  }, []);

  const stopDrag = useCallback(() => {
    dragRef.current = null;
    window.removeEventListener("pointermove", onPointerMove);
    window.removeEventListener("pointerup", stopDrag);
    window.removeEventListener("pointercancel", stopDrag);
  }, [onPointerMove]);

  useEffect(() => stopDrag, [stopDrag]);

  useEffect(() => {
    if (pageKey) writeJson(`syn.table.widths.${pageKey}`, widths);
  }, [pageKey, widths]);

  useEffect(() => {
    if (pageKey) writeJson(`syn.table.hidden.${pageKey}`, hidden);
  }, [pageKey, hidden]);

  useEffect(() => {
    writeJson("syn.table.density", density);
  }, [density]);

  const beginDrag = (index: number, event: React.PointerEvent<HTMLSpanElement>) => {
    if (!pageKey) return;
    event.preventDefault();
    event.stopPropagation();
    const cell = event.currentTarget.closest("th");
    dragRef.current = {
      index,
      startX: event.clientX,
      startWidth: cell?.getBoundingClientRect().width ?? 160,
    };
    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", stopDrag);
    window.addEventListener("pointercancel", stopDrag);
  };

  /** 表头：给每列右缘挂拖拽手柄（sticky th 本身就是定位元素，不要改成 relative） */
  const decorateHead = (cell: ReactNode, index: number): ReactNode => {
    if (!isValidElement(cell) || !pageKey) return cell;
    const element = cell as ReactElement<{ children?: ReactNode }>;
    return cloneElement(element, {
      children: (
        <>
          {element.props.children}
          <span
            role="separator"
            aria-orientation="vertical"
            aria-label={`调整第 ${index + 1} 列宽度`}
            className="col-resizer"
            onPointerDown={(event) => beginDrag(index, event)}
            onDoubleClick={(event) => {
              event.stopPropagation();
              setWidths((current) => {
                const next = { ...current };
                delete next[index];
                return next;
              });
            }}
            onClick={(event) => event.stopPropagation()}
          />
        </>
      ),
    });
  };

  const wrapCells = (cells: ReactNode, header: boolean): ReactNode =>
    Children.map(cells, (cell, index) => {
      const decorated = header ? decorateHead(cell, index) : cell;
      if (!isValidElement(decorated)) return decorated;
      if (!hiddenIndex.has(index)) return decorated;
      const element = decorated as ReactElement<{ className?: string }>;
      return cloneElement(element, { className: cn(element.props.className, "hidden") });
    });

  let rowNo = 0;
  let colCount = 0;

  const body = Children.map(children, (section) => {
    if (!isValidElement(section)) return section;
    const element = section as ReactElement<{ children?: ReactNode; className?: string }>;

    if (section.type === "thead") {
      return cloneElement(element, {
        className: cn("spec-thead", element.props.className),
        children: Children.map(element.props.children, (row) => {
          if (!isValidElement(row) || row.type !== "tr") return row;
          const tr = row as ReactElement<{ children?: ReactNode }>;
          colCount = Math.max(colCount, Children.count(tr.props.children));
          const cells = wrapCells(tr.props.children, true);
          return cloneElement(tr, { children: seq ? [<SeqTh key="__seq" />, cells] : cells });
        }),
      });
    }

    if (section.type === "tbody") {
      return cloneElement(element, {
        children: Children.map(element.props.children, (row) => {
          if (!isValidElement(row) || row.type !== "tr") return row;
          const tr = row as ReactElement<{ children?: ReactNode }>;
          // 空态行（colSpan 铺满）不参与序号
          const isPlaceholder = Children.toArray(tr.props.children).some(
            (cell) => isValidElement(cell) && (cell.props as { colSpan?: number }).colSpan !== undefined,
          );
          if (isPlaceholder) return row;
          rowNo += 1;
          const cells = wrapCells(tr.props.children, false);
          return cloneElement(tr, { children: seq ? [<SeqTd key="__seq" n={rowNo} />, cells] : cells });
        }),
      });
    }

    if (section.type === "tfoot") {
      // 表尾（分页条）跨满整行：序号列多了一格，colSpan 跟着 +1 并补一个空格占位
      return cloneElement(element, {
        children: Children.map(element.props.children, (row) => {
          if (!isValidElement(row) || row.type !== "tr") return row;
          const tr = row as ReactElement<{ children?: ReactNode }>;
          const cells = Children.map(tr.props.children, (cell) => {
            if (!isValidElement(cell) || !seq) return cell;
            const props = (cell.props as { colSpan?: number });
            if (props.colSpan === undefined) return cell;
            return cloneElement(cell as ReactElement<{ colSpan?: number }>, { colSpan: props.colSpan + 1 });
          });
          return cloneElement(tr, {
            children: seq ? [<td key="__seq" className="col-seq border-t border-line bg-sunken/40" />, cells] : cells,
          });
        }),
      });
    }

    return section;
  });

  const columnsWidths = Array.from({ length: Math.max(colCount, 1) });

  return (
    <div
      className={cn(
        "relative flex min-w-0 flex-col",
        fill ? "min-h-0 flex-1" : "shrink-0",
        fullscreen && "fixed inset-0 z-[70] bg-surface p-4",
        className,
      )}
      data-spec-table="true"
      data-fill={fill ? "true" : "false"}
    >
      {(columns || total !== undefined || onRefresh) && (
        <div className="flex shrink-0 items-center gap-2 pb-2">
          {headLeft}
          <div className="relative ml-auto flex items-center gap-1">
            {total !== undefined && <span className="mr-1 text-[11.5px] text-muted tnum">共 {total} 条</span>}
            {onRefresh && (
              <ToolButton
                label="刷新"
                icon={<RotateCcw className={cn("size-3.5", refreshing && "animate-spin")} />}
                onClick={onRefresh}
              />
            )}
            <ToolButton
              label="密度"
              active={density !== "default"}
              icon={<Rows3 className="size-3.5" />}
              onClick={() =>
                setDensity(
                  DENSITY_CYCLE[(DENSITY_CYCLE.indexOf(density) + 1) % DENSITY_CYCLE.length] ?? "default",
                )
              }
            />
            {columns && (
              <>
                <ToolButton
                  label="列设置"
                  active={hidden.length > 0}
                  icon={<Columns3 className="size-3.5" />}
                  onClick={() => setPanel((current) => !current)}
                />
                {panel && (
                  <ColumnPanel
                    columns={columns}
                    hidden={hidden}
                    onToggle={(key) =>
                      setHidden((current) =>
                        current.includes(key) ? current.filter((item) => item !== key) : [...current, key],
                      )
                    }
                    onReset={() => setHidden([])}
                    onClose={() => setPanel(false)}
                  />
                )}
              </>
            )}
            <ToolButton
              label={fullscreen ? "退出全屏" : "全屏"}
              icon={fullscreen ? <Minimize2 className="size-3.5" /> : <Maximize2 className="size-3.5" />}
              onClick={() => setFullscreen((current) => !current)}
            />
          </div>
        </div>
      )}

      <div
        className={cn(
          "spec-scroll min-w-0 overflow-auto",
          fill ? "min-h-0 flex-1" : "max-h-[70vh]",
        )}
        style={seq ? ({ "--table-seq-w": "56px" } as React.CSSProperties) : undefined}
      >
        <table className="spec-table w-full text-[12.5px]" data-density={density} style={{ minWidth }}>
          {pageKey && (
            <colgroup>
              {seq && <col style={{ width: 56 }} />}
              {columnsWidths.map((_, index) => (
                <col key={index} style={widths[index] ? { width: widths[index] } : undefined} />
              ))}
            </colgroup>
          )}
          {body}
        </table>
      </div>
    </div>
  );
}

export function Th({
  children,
  className,
  align = "left",
  sticky,
  stickyRight,
  stickyRightOffset,
  /** 排序键（后端列名）：传了才显示三态箭头并接管点击 */
  sortKey,
  sort = null,
  onSort,
}: {
  children?: ReactNode;
  className?: string;
  align?: "left" | "right" | "center";
  sticky?: boolean;
  stickyRight?: boolean;
  stickyRightOffset?: number;
  sortKey?: string;
  sort?: { key: string; dir: "asc" | "desc" } | null;
  onSort?: (key: string) => void;
}) {
  const active = sortKey && sort && sort.key === sortKey ? sort.dir : null;
  return (
    <th
      scope="col"
      aria-sort={active === "asc" ? "ascending" : active === "desc" ? "descending" : sortKey ? "none" : undefined}
      onClick={sortKey && onSort ? () => onSort(sortKey) : undefined}
      className={cn(
        HEAD_BASE,
        align === "right" && "text-right",
        align === "center" && "text-center",
        align === "left" && "text-left",
        sticky && "col-sticky",
        stickyRightOffset !== undefined ? "col-sticky-right-offset" : stickyRight && "col-sticky-right",
        sortKey && "cursor-pointer select-none",
        className,
      )}
      style={stickyRightOffset !== undefined ? { right: stickyRightOffset } : undefined}
    >
      {sortKey ? (
        <span className={cn("flex items-center gap-1", align === "right" && "justify-end")}>
          <span className="min-w-0 flex-1 truncate">{children}</span>
          <span className="flex shrink-0 flex-col leading-none">
            <ChevronUp className={cn("size-2.5", active === "asc" ? "text-accent" : "text-muted opacity-40")} />
            <ChevronDown className={cn("size-2.5", active === "desc" ? "text-accent" : "text-muted opacity-40")} />
          </span>
        </span>
      ) : (
        children
      )}
    </th>
  );
}

export function Td({
  children,
  className,
  align = "left",
  mono,
  sticky,
  stickyRight,
  stickyRightOffset,
}: {
  children?: ReactNode;
  className?: string;
  align?: "left" | "right" | "center";
  mono?: boolean;
  sticky?: boolean;
  stickyRight?: boolean;
  /** 右侧固定列的偏移（px）：开关列用它让开最右侧的操作列 */
  stickyRightOffset?: number;
}) {
  return (
    <td
      className={cn(
        CELL_BASE,
        align === "right" && "text-right",
        align === "center" && "text-center",
        mono && "font-mono tnum text-[11.5px]",
        sticky && "col-sticky",
        stickyRightOffset !== undefined ? "col-sticky-right-offset" : stickyRight && "col-sticky-right",
        className,
      )}
      style={stickyRightOffset !== undefined ? { right: stickyRightOffset } : undefined}
    >
      {children}
    </td>
  );
}

export function EmptyRow({ colSpan, children }: { colSpan: number; children: ReactNode }) {
  return (
    <tr>
      <td colSpan={colSpan} className="px-3 py-12 text-center text-[12.5px] text-muted">
        {children}
      </td>
    </tr>
  );
}

export function TableFoot({ children, colSpan }: { children: ReactNode; colSpan: number }) {
  return (
    <tr>
      <td colSpan={colSpan} className="border-t border-line bg-sunken/40 px-3 py-2 text-[11.5px] text-muted">
        {children}
      </td>
    </tr>
  );
}