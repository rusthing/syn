import type { AdmMenuContract } from "@/lib/adm-contract";

/** 仅开发/演示数据模式且 adm 不可达时使用；生产不启用。 */
export const BUILTIN_MENUS: AdmMenuContract[] = [
  ["001", "overview", "同步总览", "/"],
  ["002001", "tasks", "同步任务", "/tasks"],
  ["002002", "sources", "数据抽取", "/sources"],
  ["002003", "datasources", "数据源", "/datasources"],
  ["003001", "deliveries", "投递记录", "/deliveries"],
  ["003002", "idem", "幂等台账", "/idem"],
  ["003003", "error-analysis", "错误分析", "/errors"],
  ["004001", "topology", "控制面板", "/topology"],
  ["004002", "playground", "试跑", "/playground"],
].map(([treeCode, code, name, path]) => ({
  id: `builtin-${code}`,
  appId: "syn",
  treeCode,
  code,
  name,
  path,
  component: code,
  linkType: 1,
  icon: "gauge",
  keepAlive: false,
  visible: true,
  enabled: true,
}));

export const BUILTIN_PERM_URNS = [
  "GET:/syn/overview", "GET:/syn/task", "GET:/syn/source", "GET:/syn/datasource",
  "GET:/syn/delivery", "GET:/syn/delivery/error-overview", "GET:/syn/error-group/page",
  "GET:/syn/error-group", "GET:/syn/error-instance", "GET:/syn/delivery/log",
  "GET:/syn/source-run/page", "GET:/syn/idem",
];
