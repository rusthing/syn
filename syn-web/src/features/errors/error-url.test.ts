import { describe, expect, it } from "vitest";
import {
  analysisRangeError,
  coordinateError,
  datetimeLocalValue,
  mergeErrorQueueParams,
  msFromDatetimeLocal,
  readErrorQueueParams,
  shouldLoadGroupById,
} from "./error-url";

describe("错误队列 URL 状态", () => {
  it("只读取有效筛选并保留完整字符串 ID", () => {
    const id = "1931234567890123456";
    const params = readErrorQueueParams(
      new URLSearchParams(`taskId=${id}&stage=mapping&code=&keyword=%20db%20&page=3`),
    );
    expect(params.taskId).toBe(id);
    expect(params.stage).toBe("mapping");
    expect(params.keyword).toBe("db");
    expect(params.code).toBeUndefined();
    expect(params.page).toBe(3);
  });

  it("非法、负数和零页码回到第一页", () => {
    for (const page of ["0", "-2", "1.5", "abc", "999999999999999999999"]) {
      expect(readErrorQueueParams(new URLSearchParams({ page })).page).toBe(1);
    }
  });

  it("没有参数时保持最小状态", () => {
    expect(readErrorQueueParams(new URLSearchParams())).toEqual({ page: 1, runPage: 1 });
  });

  it("读取高级筛选与抽取运行分页", () => {
    const params = readErrorQueueParams(new URLSearchParams(
      "code=WKB_INVALID&errorFamily=serialization_format&verdict=fatal&topic=adm.person&recordKey=k1&sourcePartition=0&sourceOffset=8821&runStatus=failed&runPage=4",
    ));
    expect(params).toMatchObject({
      code: "WKB_INVALID",
      errorFamily: "serialization_format",
      verdict: "fatal",
      topic: "adm.person",
      recordKey: "k1",
      sourcePartition: "0",
      sourceOffset: "8821",
      runStatus: "failed",
      runPage: 4,
    });
  });

  it("时间窗校验拒绝负数、反向和超过 90 天的显式范围", () => {
    expect(analysisRangeError({})).toBeNull();
    expect(analysisRangeError({ startMs: "0" })).toBeNull();
    expect(analysisRangeError({ endMs: "1000" })).toBeNull();
    expect(analysisRangeError({ startMs: "-1" })).toMatch(/非负/);
    expect(analysisRangeError({ startMs: "200", endMs: "100" })).toMatch(/晚于/);
    expect(analysisRangeError({ startMs: "0", endMs: String(91 * 86_400_000) })).toMatch(/90 天/);
    expect(analysisRangeError({ startMs: "0", endMs: String(90 * 86_400_000) })).toBeNull();
  });

  it("Kafka 坐标拒绝负数、非数字和超出数据库整数范围的值", () => {
    expect(coordinateError({ sourcePartition: "0", sourceOffset: "8821" })).toBeNull();
    expect(coordinateError({ sourcePartition: "-1" })).toMatch(/分区/);
    expect(coordinateError({ sourcePartition: "2147483648" })).toMatch(/分区/);
    expect(coordinateError({ sourceOffset: "1.5" })).toMatch(/offset/);
    expect(coordinateError({ sourceOffset: "9223372036854775808" })).toMatch(/offset/);
  });

  it("datetime-local 与毫秒互相转换", () => {
    const ms = "1765800000000";
    const local = datetimeLocalValue(ms);
    expect(local).toMatch(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}$/);
    expect(msFromDatetimeLocal(local)).toBe(String(new Date(local).getTime()));
    expect(datetimeLocalValue("not-a-number")).toBe("");
    expect(msFromDatetimeLocal("")).toBeUndefined();
  });

  it("合并连续筛选更新时保留其他字段，重置第一页删除 page", () => {
    const current = new URLSearchParams("taskId=t1&code=OLD&page=4&runPage=3");
    const once = mergeErrorQueueParams(current, { code: "WKB_INVALID", page: 1 });
    const twice = mergeErrorQueueParams(once, { errorFamily: "serialization_format", runPage: 1 });
    expect(twice.get("taskId")).toBe("t1");
    expect(twice.get("code")).toBe("WKB_INVALID");
    expect(twice.get("errorFamily")).toBe("serialization_format");
    expect(twice.has("page")).toBe(false);
    expect(twice.has("runPage")).toBe(false);
    const cleared = mergeErrorQueueParams(twice, { code: undefined });
    expect(cleared.has("code")).toBe(false);
  });

  it("深链目标不在当前列表时直接按 ID 加载", () => {
    expect(shouldLoadGroupById({ selected: "g1", mode: "groups", selectedInList: undefined })).toBe(true);
    expect(shouldLoadGroupById({ selected: "g1", mode: "groups", selectedInList: { id: "g1" } })).toBe(false);
    expect(shouldLoadGroupById({ selected: "g1", mode: "groups", loadedGroupId: "g1" })).toBe(false);
    expect(shouldLoadGroupById({ selected: "g1", mode: "runs" })).toBe(false);
    expect(shouldLoadGroupById({ mode: "groups" })).toBe(false);
  });
});
