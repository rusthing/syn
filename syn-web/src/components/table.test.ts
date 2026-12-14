import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Th, visibleColSpan } from "./table";

describe("TableShell 隐藏列后的跨行跨度", () => {
  it("占位行原始 colSpan 含序号列，只减去范围内隐藏的业务列", () => {
    // 10 个业务列 + 序号列：隐藏第 2 列和第 10 列。
    const hidden = new Set([1, 9]);
    expect(visibleColSpan(11, hidden, true)).toBe(9);
    expect(visibleColSpan(11, new Set(), true)).toBe(11);
  });

  it("隐藏序号之外的所有业务列时仍至少保留一个状态单元格跨度", () => {
    const hidden = new Set(Array.from({ length: 10 }, (_, index) => index));
    expect(visibleColSpan(11, hidden, true)).toBe(1);
  });

  it("原生表尾的 colSpan 不含序号列，避免重复补偿", () => {
    const hidden = new Set([2, 5]);
    expect(visibleColSpan(10, hidden, false)).toBe(8);
    expect(visibleColSpan(10, new Set(), false)).toBe(10);
  });

  it("TableFoot 按是否启用序号决定原始跨度口径", () => {
    expect(visibleColSpan(11, new Set([2, 5]), true)).toBe(9);
    expect(visibleColSpan(10, new Set([2, 5]), false)).toBe(8);
  });

  it("跨度范围外的隐藏列不影响较小的占位表", () => {
    expect(visibleColSpan(7, new Set([8, 9]), true)).toBe(7);
    expect(visibleColSpan(6, new Set([8, 9]), false)).toBe(6);
  });
});

describe("可排序表头键盘语义", () => {
  it("可排序列进入 Tab 顺序并暴露当前排序方向", () => {
    const html = renderToStaticMarkup(createElement(Th, {
      sortKey: "latency_ms",
      sort: { key: "latency_ms", dir: "desc" },
      onSort: () => undefined,
    }, "耗时"));
    expect(html).toContain('tabindex="0"');
    expect(html).toContain('aria-sort="descending"');
  });

  it("没有排序处理器的静态列不可聚焦", () => {
    const html = renderToStaticMarkup(createElement(Th, null, "详情"));
    expect(html).not.toContain("tabindex");
    expect(html).not.toContain("aria-sort");
  });
});
