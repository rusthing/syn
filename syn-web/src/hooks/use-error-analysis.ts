import { keepPreviousData, useQuery } from "@tanstack/react-query";
import {
  errorAnalysisApi,
  type ColumnQuery,
  type ErrorEventQuery,
  type ErrorGroupQuery,
  type ErrorInstanceQuery,
  type SourceRunQuery,
} from "@/lib/api/errors";

export function useErrorOverview() {
  return useQuery({
    queryKey: ["error-overview"],
    queryFn: errorAnalysisApi.overview,
    staleTime: 15_000,
    refetchInterval: 30_000,
  });
}

export function useErrorGroups(query: ErrorGroupQuery & ColumnQuery, enabled = true) {
  return useQuery({
    queryKey: ["error-groups", query],
    queryFn: () => errorAnalysisApi.groups(query),
    enabled,
    placeholderData: keepPreviousData,
    staleTime: 10_000,
    refetchInterval: 30_000,
  });
}

export function useErrorInstances(groupId: string | undefined, query: ErrorInstanceQuery & ColumnQuery) {
  return useQuery({
    queryKey: ["error-instances", groupId, query],
    queryFn: () => errorAnalysisApi.instances(groupId!, query),
    enabled: Boolean(groupId),
    placeholderData: keepPreviousData,
    staleTime: 10_000,
  });
}

export function useErrorEvents(instanceId: string | undefined, query: ErrorEventQuery & ColumnQuery) {
  return useQuery({
    queryKey: ["error-events", instanceId, query],
    queryFn: () => errorAnalysisApi.events(instanceId!, query),
    enabled: Boolean(instanceId),
    placeholderData: keepPreviousData,
    staleTime: 10_000,
  });
}

export function useSourceRuns(query: SourceRunQuery & ColumnQuery, enabled: boolean) {
  return useQuery({
    queryKey: ["source-runs", query],
    queryFn: () => errorAnalysisApi.sourceRuns(query),
    enabled,
    placeholderData: keepPreviousData,
    staleTime: 10_000,
  });
}
