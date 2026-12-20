import { request } from "./http";
import type { QueryValue } from "../api-types";
import type { Page } from "./types";

/**
 * 列筛选参数：`字段-op` / `字段-0` 这类键不属于业务 DTO，只能随查询一起下发。
 * 列表接口一律走 `search/page`，业务字段与列筛选在同一份扁平查询里。
 */
export type ColumnQuery = Record<string, QueryValue>;

/** 后端 U64/时间戳均为字符串；普通计数在 VO 中是 number 或字符串，统一由展示层转换。 */
export interface ErrorGroup {
  id: string;
  scope: "delivery" | "extract" | string;
  taskId?: string | null;
  taskName?: string | null;
  sourceId?: string | null;
  sourceName?: string | null;
  topic?: string | null;
  stage: string;
  code: string;
  errorFamily: string;
  normalizedReason?: string | null;
  fingerprint: string;
  firstSeenMs: string;
  lastSeenMs: string;
  lastSuccessMs?: string | null;
  eventCount: number | string;
  instanceCount: number | string;
  recoveredCount: number | string;
  unrecoveredCount: number | string;
  uncorrelatableCount: number | string;
  unknownCount: number | string;
  recoveryState: string;
  lastDetail?: string | null;
  severity: string;
  lastLogId?: string | null;
  lastSourceRunId?: string | null;
  evidenceComplete: boolean;
}

export interface ErrorInstance {
  id: string;
  groupId?: string | null;
  taskId: string;
  taskName: string;
  instanceKey: string;
  recordKey?: string | null;
  topic?: string | null;
  sourceId?: string | null;
  correlatable: boolean;
  recoveryState: string;
  firstFailureMs: string;
  lastFailureMs: string;
  failureCount: number | string;
  groupFailureCount?: number | string | null;
  recoveredMs?: string | null;
  recoveryIdemId?: string | null;
  recoveryVerdict?: string | null;
  recoveryCode?: string | null;
  evidenceComplete: boolean;
}

export interface ErrorEvent {
  id: string;
  groupId?: string | null;
  instanceId?: string | null;
  taskId: string;
  taskName: string;
  taskVersion?: number | null;
  topic?: string | null;
  recordKey?: string | null;
  sourceType?: string | null;
  sourceId?: string | null;
  sourceRunId?: string | null;
  sourcePartition?: number | null;
  sourceOffset?: number | string | null;
  kafkaTimestampMs?: string | null;
  sourceCursor?: string | null;
  eventKind: "failure" | "recovery" | string;
  verdict: string;
  code: string;
  stage: string;
  errorFamily: string;
  op?: string | null;
  httpStatus?: number | null;
  latencyMs: number | string;
  detail?: string | null;
  rawRecord?: string | null;
  requestMethod?: string | null;
  requestUrl?: string | null;
  requestBody?: string | null;
  responseBody?: string | null;
  rawRecordTruncated: boolean;
  requestTruncated: boolean;
  responseTruncated: boolean;
  detailTruncated: boolean;
  idemId?: string | null;
  evidenceComplete: boolean;
  createMs: string;
}

export interface SourceRun {
  id: string;
  sourceId: string;
  sourceName: string;
  topic: string;
  runType: string;
  status: string;
  startedMs: string;
  finishedMs?: string | null;
  durationMs: number | string;
  rowsFetched: number | string;
  rowsAdvanced: number | string;
  successCount: number | string;
  skipCount: number | string;
  fatalCount: number | string;
  retriableCount: number | string;
  positionBefore?: string | null;
  positionAfter?: string | null;
  errorCode?: string | null;
  errorFamily?: string | null;
  errorDetail?: string | null;
  groupId?: string | null;
  evidenceComplete: boolean;
  createMs: string;
}

export interface ErrorOverview {
  unrecoveredGroups: number | string;
  failureEvents24h: number | string;
  affectedInstances24h: number | string;
  unrecoveredInstances: number | string;
  recoveredInstances: number | string;
  uncorrelatableInstances: number | string;
  unknownInstances: number | string;
  sourceFailures24h: number | string;
  incompleteEvidenceGroups: number | string;
  topGroups: ErrorGroup[];
  generatedMs: string;
}

export interface ErrorGroupQuery {
  startMs?: number | string;
  endMs?: number | string;
  scope?: string;
  taskId?: string;
  sourceId?: string;
  topic?: string;
  stage?: string;
  code?: string;
  errorFamily?: string;
  recoveryState?: string;
  verdict?: string;
  keyword?: string;
  evidenceComplete?: boolean;
  recordKey?: string;
  sourcePartition?: number;
  sourceOffset?: number | string;
  pageNum?: number;
  pageSize?: number;
  _orderBy?: string;
}

export interface ErrorInstanceQuery extends Omit<ErrorGroupQuery, "recoveryState"> {
  groupId?: string;
  recoveryState?: string;
  correlatable?: boolean;
}

export interface ErrorEventQuery {
  startMs?: number | string;
  endMs?: number | string;
  eventKind?: string;
  verdict?: string;
  pageNum?: number;
  pageSize?: number;
  _orderBy?: string;
}

export interface SourceRunQuery {
  startMs?: number | string;
  endMs?: number | string;
  sourceId?: string;
  topic?: string;
  status?: string;
  errorCode?: string;
  errorFamily?: string;
  keyword?: string;
  pageNum?: number;
  pageSize?: number;
  _orderBy?: string;
}

export const errorAnalysisApi = {
  overview: (): Promise<ErrorOverview> => request("/syn/delivery/error-overview"),
  groups: (query: ErrorGroupQuery & ColumnQuery): Promise<Page<ErrorGroup>> =>
    request("/syn/error-group/search/page", { query: { ...query } }),
  group: (id: string): Promise<ErrorGroup> => request(`/syn/error-group/${encodeURIComponent(id)}`),
  instances: (id: string, query: ErrorInstanceQuery & ColumnQuery): Promise<Page<ErrorInstance>> =>
    request(`/syn/error-group/search/${encodeURIComponent(id)}/instance/page`, { query: { ...query } }),
  instance: (id: string): Promise<ErrorInstance> =>
    request(`/syn/error-instance/${encodeURIComponent(id)}`),
  events: (id: string, query: ErrorEventQuery & ColumnQuery): Promise<Page<ErrorEvent>> =>
    request(`/syn/error-instance/search/${encodeURIComponent(id)}/event/page`, { query: { ...query } }),
  event: (id: string): Promise<ErrorEvent> => request(`/syn/delivery/log/${encodeURIComponent(id)}`),
  sourceRuns: (query: SourceRunQuery & ColumnQuery): Promise<Page<SourceRun>> =>
    request("/syn/source-run/search/page", { query: { ...query } }),
};

export function count(value: number | string | null | undefined): number {
  if (typeof value === "number") return Number.isFinite(value) ? value : 0;
  if (typeof value === "string" && /^\d+$/.test(value)) return Number(value);
  return 0;
}
