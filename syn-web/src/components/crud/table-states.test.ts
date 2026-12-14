import { describe, expect, it } from "vitest";
import crudPage from "./CrudPage.tsx?raw";

describe("CrudPage 三态保留表头", () => {
  it("加载、错误、空数据只替换 tbody 状态行，不卸载 table/thead", () => {
    expect(crudPage).toContain("query.isLoading || query.isError || rows.length === 0");
    expect(crudPage).toContain("<thead>");
    expect(crudPage).toContain("colSpan={Number(showSortColumn) + dataColumns.length + toggleColumns.length + Number(showActions)}");
    expect(crudPage).toContain('title="列表加载失败"');
    expect(crudPage).toContain('onRetry={() => void query.refetch()}');
    expect(crudPage).toContain("onRefresh={() => void refreshTable()}");
    expect(crudPage).not.toContain(") : rows.length === 0 ? (");
  });
});
