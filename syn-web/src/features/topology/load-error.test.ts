import { describe, expect, it } from "vitest";
import topologyPage from "./TopologyPage.tsx?raw";
import playgroundPage from "../playground/PlaygroundPage.tsx?raw";

describe("syn 配置加载失败可见性守卫", () => {
  it("拓扑页展示三类配置错误、提供重试，且不无提示地报告刷新成功", () => {
    expect(topologyPage).toContain("error: datasourcesError");
    expect(topologyPage).toContain("error: sourcesError");
    expect(topologyPage).toContain("error: tasksError");
    expect(topologyPage).toContain("控制面板配置加载失败，当前画布可能不完整");
    expect(topologyPage).toContain("loadErrors.map");
    expect(topologyPage).toContain("onClick={() => void refreshAll()}");
    expect(topologyPage).toContain('toast.error("刷新失败"');
  });

  it("试跑页任务列表失败时禁止把空列表当成无任务", () => {
    expect(playgroundPage).toContain("error: tasksError");
    expect(playgroundPage).toContain("任务列表加载失败，无法判断 topic 与命中规则");
    expect(playgroundPage).toContain("任务列表不可用，无法统计匹配数");
    expect(playgroundPage).toContain("Boolean(tasksError)");
    expect(playgroundPage).toContain("onClick={() => void refetchTasks()}");
  });
});
