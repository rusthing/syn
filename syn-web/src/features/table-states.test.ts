import { describe, expect, it } from "vitest";
import tasksPage from "./tasks/TasksPage.tsx?raw";
import deliveriesPage from "./deliveries/DeliveriesPage.tsx?raw";
import idemPage from "./idem/IdemPage.tsx?raw";
import datasourcesPage from "./datasources/DatasourcesPage.tsx?raw";

/** 已迁到 SpecTable 的页面：三态块在表格上方，表头由 SpecTable 统一渲染 */
const specCases = [
  { name: "同步任务", source: tasksPage, errorTitle: "任务加载失败" },
  { name: "幂等台账", source: idemPage, errorTitle: "幂等台账加载失败" },
  { name: "数据源", source: datasourcesPage, errorTitle: "数据源加载失败" },
  { name: "投递记录", source: deliveriesPage, errorTitle: "投递记录加载失败" },
];

describe.each(specCases)("$name 三态不整表替换", ({ source, errorTitle }) => {
  it("使用 SpecTable，状态块位于表格上方且可重试", () => {
    const tableAt = source.indexOf("<SpecTable");
    expect(tableAt).toBeGreaterThan(-1);
    const stateAt = source.indexOf(errorTitle);
    expect(stateAt).toBeGreaterThan(-1);
    expect(stateAt).toBeLessThan(tableAt);
    expect(source).toContain("onReload={() => void refetch()}");
    expect(source.slice(stateAt).slice(0, 900)).toContain("onClick={() => void refetch()}");
    expect(source).not.toContain("TableShell");
  });
});

it("投递记录在查询成功且非翻页占位数据时夹回越界页码", () => {
  expect(deliveriesPage).toContain("isSuccess, isPlaceholderData");
  expect(deliveriesPage).toContain("if (isSuccess && !isPlaceholderData && page > pages) setPage(pages)");
});
