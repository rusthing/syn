/**
 * # 组件栏
 *
 * 参照 dbz 控制面板：画布左边一列可添加的组件，点一下就在本页开窗体新建，
 * 不用先跑到数据源 / 数据抽取 / 任务的维护页。保存成功后节点按默认位置上图
 * （坐标落在本类列的第一个空位，之后可拖）。
 *
 */

import { Database, MousePointerClick, Radio, Workflow } from "lucide-react";
import { cn } from "@/lib/utils";

/** 可新建的三类；颜色与卡片 tone 一致（info / violet / accent） */
const ADDABLE = [
  {
    kind: "datasource" as const,
    label: "数据源",
    icon: Database,
    accent: "text-info",
    hint: "连接配置：类型、连接串、账号。连接串会脱敏保存，系统不会显示明文。",
  },
  {
    kind: "source" as const,
    label: "数据抽取",
    icon: Radio,
    accent: "text-violet",
    hint: "按周期从业务库取数的抽取定义：选数据源、表与游标字段。变更捕获类来源在数据抽取页登记。",
  },
  {
    kind: "task" as const,
    label: "任务",
    icon: Workflow,
    accent: "text-accent",
    hint: "同步流水线：取数 → 校验 → 转换 → 判定 → 落库 → 投递，六段都在窗体里配。",
  },
];

export type AddableKind = (typeof ADDABLE)[number]["kind"];

export function TopologyPalette({
  onAdd,
  className,
}: {
  onAdd: (kind: AddableKind) => void;
  className?: string;
}) {
  return (
    <aside
      className={cn(
        "flex w-[76px] shrink-0 flex-col gap-1.5 rounded-[14px] border border-line bg-surface p-2 xl:w-[88px]",
        className,
      )}
    >
      <p className="flex items-center gap-1 whitespace-nowrap px-1 text-[11.5px] font-medium text-muted">
        <MousePointerClick className="size-3" />
        组件栏
      </p>
      {ADDABLE.map((item) => (
        <button
          key={item.kind}
          type="button"
          onClick={() => onAdd(item.kind)}
          title={item.hint}
          aria-label={`新建${item.label}`}
          className="flex flex-col items-center gap-1 rounded-lg border border-line bg-canvas px-1 py-2.5 text-[11.5px] text-ink-soft transition hover:border-accent hover:bg-accent-soft hover:text-ink"
        >
          <item.icon className={cn("size-4", item.accent)} />
          {item.label}
        </button>
      ))}
      {/* 窄窗口下组件栏只有 76px，这行说明硬塞会把字拆得七零八落 */}
      <p className="mt-auto hidden px-1 pt-1 text-[11px] leading-relaxed text-muted xl:block">
        点选新建 · 保存即上图
      </p>
    </aside>
  );
}
