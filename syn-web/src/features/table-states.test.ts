import { describe, expect, it } from "vitest";
import tasksPage from "./tasks/TasksPage.tsx?raw";
import deliveriesPage from "./deliveries/DeliveriesPage.tsx?raw";
import idemPage from "./idem/IdemPage.tsx?raw";
import datasourcesPage from "./datasources/DatasourcesPage.tsx?raw";

const cases = [
  {
    name: "同步任务",
    source: tasksPage,
    condition: "isLoading || error || rows.length === 0",
    colSpan: "colSpan={11}",
    errorTitle: "任务加载失败",
  },
  {
    name: "投递记录",
    source: deliveriesPage,
    condition: "isLoading || error || (data?.list ?? []).length === 0",
    colSpan: "colSpan={11}",
    errorTitle: "投递记录加载失败",
  },
  {
    name: "幂等台账",
    source: idemPage,
    condition: "isLoading || error || list.length === 0",
    colSpan: "colSpan={7}",
    errorTitle: "幂等台账加载失败",
  },
  {
    name: "数据源",
    source: datasourcesPage,
    condition: "isLoading || error || list.length === 0",
    colSpan: "colSpan={9}",
    errorTitle: "数据源加载失败",
  },
];

describe.each(cases)("$name 三态保留表头", ({ source, condition, colSpan, errorTitle }) => {
  it("状态分支位于 tbody，TableShell 与 thead 不被整表替换", () => {
    const conditionAt = source.indexOf(condition);
    expect(conditionAt).toBeGreaterThan(source.indexOf("<tbody>"));
    expect(source.indexOf("<thead>")).toBeLessThan(conditionAt);
    expect(source).toContain(colSpan);
    expect(source).toContain(errorTitle);
    expect(source).toContain("onRefresh={() => void refetch()}");
    expect(source.slice(conditionAt).slice(0, 1600)).toContain("onClick={() => void refetch()}");
  });
});

it("投递记录在查询成功且非翻页占位数据时夹回越界页码", () => {
  expect(deliveriesPage).toContain("isSuccess, isPlaceholderData");
  expect(deliveriesPage).toContain("if (isSuccess && !isPlaceholderData && page > pages) setPage(pages)");
});
