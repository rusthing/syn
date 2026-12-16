import { useCallback, useMemo } from "react";
import { useSearchParams } from "react-router-dom";

/** 错误队列只把真正参与查询的条件放进 URL，避免刷新后出现一堆空参数。 */
export interface ErrorQueueParams {
  taskId?: string;
  sourceId?: string;
  scope?: string;
  stage?: string;
  code?: string;
  errorFamily?: string;
  verdict?: string;
  topic?: string;
  recordKey?: string;
  sourcePartition?: string;
  sourceOffset?: string;
  recovery?: string;
  keyword?: string;
  runStatus?: string;
  startMs?: string;
  endMs?: string;
  page: number;
  runPage: number;
  selected?: string;
  tab?: string;
}

const STRING_KEYS = [
  "taskId",
  "sourceId",
  "scope",
  "stage",
  "code",
  "errorFamily",
  "verdict",
  "topic",
  "recordKey",
  "sourcePartition",
  "sourceOffset",
  "recovery",
  "keyword",
  "runStatus",
  "startMs",
  "endMs",
  "selected",
  "tab",
] as const;

export const MAX_ANALYSIS_WINDOW_MS = 90 * 86_400_000;

function positivePage(value: string | null): number {
  const page = Number(value);
  return Number.isSafeInteger(page) && page > 0 ? page : 1;
}

export function readErrorQueueParams(search: URLSearchParams): ErrorQueueParams {
  const out: ErrorQueueParams = {
    page: positivePage(search.get("page")),
    runPage: positivePage(search.get("runPage")),
  };
  for (const key of STRING_KEYS) {
    const value = search.get(key)?.trim();
    if (value) out[key] = value;
  }
  return out;
}

/** 非法时间戳不直接送进后端；页面显示明确错误并保留 URL 供用户修正。 */
export function analysisRangeError(input: { startMs?: string; endMs?: string }): string | null {
  const start = input.startMs ? Number(input.startMs) : undefined;
  const end = input.endMs ? Number(input.endMs) : undefined;
  if ((start !== undefined && (!Number.isSafeInteger(start) || start < 0))
    || (end !== undefined && (!Number.isSafeInteger(end) || end < 0))) {
    return "时间范围必须是非负的毫秒时间戳";
  }
  if (start !== undefined && end !== undefined && start > end) {
    return "开始时间不能晚于结束时间";
  }
  if (start !== undefined && end !== undefined && end - start > MAX_ANALYSIS_WINDOW_MS) {
    return "单次查询时间范围不能超过 90 天，请缩小范围";
  }
  return null;
}

/** Kafka 坐标必须是非负整数；offset 保持十进制字符串，避免大整数精度丢失。 */
export function coordinateError(input: { sourcePartition?: string; sourceOffset?: string }): string | null {
  const partition = input.sourcePartition;
  if (partition !== undefined) {
    const value = Number(partition);
    if (!/^\d+$/.test(partition) || !Number.isSafeInteger(value) || value > 2_147_483_647) {
      return "源分区必须是 0 到 2147483647 之间的整数";
    }
  }
  const offset = input.sourceOffset;
  if (offset !== undefined) {
    if (!/^\d+$/.test(offset)) return "源 offset 必须是非负整数";
    try {
      if (BigInt(offset) > 9_223_372_036_854_775_807n) return "源 offset 超出支持范围";
    } catch {
      return "源 offset 必须是非负整数";
    }
  }
  return null;
}

/** datetime-local 输入按浏览器本地时区解释，URL 中仍保存绝对毫秒。 */
export function datetimeLocalValue(ms?: string): string {
  if (!ms) return "";
  const value = Number(ms);
  if (!Number.isSafeInteger(value) || value < 0) return "";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

export function msFromDatetimeLocal(value: string): string | undefined {
  if (!value) return undefined;
  const ms = new Date(value).getTime();
  return Number.isFinite(ms) ? String(ms) : undefined;
}

/** 深链目标不在当前页/被筛选排除时，必须直接按 ID 请求，而不是假装目标不存在。 */
export function shouldLoadGroupById(input: {
  selected?: string;
  mode: string;
  selectedInList?: { id: string };
  loadedGroupId?: string;
}): boolean {
  return Boolean(
    input.selected &&
      input.mode === "groups" &&
      !input.selectedInList &&
      input.loadedGroupId !== input.selected,
  );
}

export function mergeErrorQueueParams(
  current: URLSearchParams,
  patch: Partial<ErrorQueueParams>,
): URLSearchParams {
  const next = new URLSearchParams(current);
  for (const [key, value] of Object.entries(patch)) {
    if (value === undefined || value === null || value === "" || ((key === "page" || key === "runPage") && Number(value) === 1)) {
      next.delete(key);
    } else {
      next.set(key, String(value));
    }
  }
  return next;
}

export function useErrorQueueUrl() {
  const [searchParams, setSearchParams] = useSearchParams();
  const params = useMemo(() => readErrorQueueParams(searchParams), [searchParams]);

  const update = useCallback(
    (patch: Partial<ErrorQueueParams>, options: { replace?: boolean } = { replace: true }) => {
      // 连续的防抖提交可能共用同一个旧 render；函数式更新避免后一次 patch 覆盖前一次。
      setSearchParams(
        (current) => mergeErrorQueueParams(current, patch),
        { replace: options.replace ?? true },
      );
    },
    [setSearchParams],
  );

  const reset = useCallback(() => setSearchParams(new URLSearchParams(), { replace: true }), [setSearchParams]);

  return { params, update, reset };
}
