import type { ReactNode } from "react";

/**
 * 页面级壳组件。
 * 注意：统计卡片（StatCard / StatCardRow）一律走母版 `@/components/ui/primitives`，
 * 此处只做 re-export 兼容既有 import，禁止再留第二套实现（列数、图标、收起态必须与全站一致）。
 */
export { StatCard, StatCardRow } from "@/components/ui/primitives";

export function PageHeader({
  title,
  subtitle,
  actions,
}: {
  title: string;
  subtitle?: ReactNode;
  actions?: ReactNode;
}) {
  return (
    <div className="mb-5 flex flex-wrap items-end justify-between gap-3">
      <div className="min-w-0">
        <h1 className="text-[21px] font-semibold leading-tight tracking-[-0.015em] text-ink">
          {title}
        </h1>
        {subtitle && <p className="mt-1 text-[12.5px] leading-relaxed text-muted">{subtitle}</p>}
      </div>
      {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
    </div>
  );
}
