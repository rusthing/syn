import type { ComponentType } from "react";
import { OverviewPage } from "@/features/overview/OverviewPage";
import { TasksPage } from "@/features/tasks/TasksPage";
import { SourcesPage } from "@/features/sources/SourcesPage";
import { DatasourcesPage } from "@/features/datasources/DatasourcesPage";
import { PlaygroundPage } from "@/features/playground/PlaygroundPage";
import { ErrorAnalysisPage } from "@/features/errors/ErrorAnalysisPage";
import { DeliveriesPage } from "@/features/deliveries/DeliveriesPage";
import { IdemPage } from "@/features/idem/IdemPage";
import { TopologyPage } from "@/features/topology/TopologyPage";

/** key 与 syn/data/menu.jsonl 的 cp 一致；path 仍由后端菜单提供。 */
export const PAGE_COMPONENTS: Record<string, ComponentType> = {
  overview: OverviewPage,
  tasks: TasksPage,
  sources: SourcesPage,
  datasources: DatasourcesPage,
  playground: PlaygroundPage,
  "error-analysis": ErrorAnalysisPage,
  deliveries: DeliveriesPage,
  idem: IdemPage,
  topology: TopologyPage,
};

/** 有唯一资源查询的页面启用界面兜底；聚合/专用页使用显式例外。 */
export const PAGE_PERMS: Record<string, string> = {
  tasks: "GET:/syn/task/page",
  sources: "GET:/syn/source/page",
  datasources: "GET:/syn/datasource/page",
  "error-analysis": "GET:/syn/delivery/error-overview",
  deliveries: "GET:/syn/delivery/page",
  idem: "GET:/syn/idem/page",
  overview: "GET:/syn/overview",
};

export const PAGE_PERM_EXCEPTIONS: Record<string, string> = {
  playground: "试跑为跨 source/task 的专用操作页，无唯一列表 URN",
  topology: "控制面板由任务/数据源/抽取聚合，无单一资源查询 URN",
};

export function isRegisteredComponent(component: string | undefined): boolean {
  return Boolean(component && PAGE_COMPONENTS[component]);
}
