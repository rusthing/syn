/**
 * 列表页本地排序。
 *
 * 服务端分页的列表走后端 `_orderBy`；**全量拉取的列表**（数据源、任务这类配置表）
 * 没有分页参数，就在这里排。口径与 dtw/adm 一致：
 * - 空值恒沉底（升序降序都一样，不让空值决定顺序）
 * - 数字按数值比，字符串按中文 + 数字感知比，时间统一按毫秒数比
 */

export type SortDir = "asc" | "desc";
export interface SortState {
  key: string;
  dir: SortDir;
}

type Row = Record<string, unknown>;

function isEmpty(value: unknown): boolean {
  return value === null || value === undefined || value === "";
}

function compare(a: unknown, b: unknown): number {
  if (typeof a === "number" && typeof b === "number") return a - b;
  if (typeof a === "boolean" && typeof b === "boolean") return Number(a) - Number(b);
  return String(a).localeCompare(String(b), "zh-CN", { numeric: true });
}

/** 按 `sort` 排一份新数组；`sort` 为空时原样返回 */
export function sortRows<T>(rows: readonly T[], sort: SortState | null, getter?: (key: string, row: T) => unknown): T[] {
  if (!sort) return [...rows];
  const pick = getter ?? ((key: string, row: T) => (row as Row)[key]);
  return [...rows].sort((left, right) => {
    const a = pick(sort.key, left);
    const b = pick(sort.key, right);
    const aEmpty = isEmpty(a);
    const bEmpty = isEmpty(b);
    if (aEmpty && bEmpty) return 0;
    if (aEmpty) return 1;
    if (bEmpty) return -1;
    const result = compare(a, b);
    return sort.dir === "asc" ? result : -result;
  });
}

/** 三态循环：未激活 → 升序 → 降序 → 未激活 */
export function nextSort(current: SortState | null, key: string): SortState | null {
  if (current?.key !== key) return { key, dir: "asc" };
  return current.dir === "asc" ? { key, dir: "desc" } : null;
}