import { Children, isValidElement, useState, type ReactNode } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { cn } from "@/lib/utils";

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

export function StatCard({
  label,
  value,
  suffix,
  icon,
  footer,
  accent,
  className,
  onPress,
  active = false,
}: {
  label: string;
  value: ReactNode;
  suffix?: ReactNode;
  icon?: ReactNode;
  footer?: ReactNode;
  accent?: "default" | "success" | "warn" | "danger";
  className?: string;
  /** 传入即成为可点快捷筛选卡：点击触发，再点一次由调用侧取消；选中态见 active。 */
  onPress?: () => void;
  /** 选中（筛选中）态：强调色描边 + 底色，aria-pressed 同步。 */
  active?: boolean;
}) {
  const valueTone = {
    default: "text-ink",
    success: "text-success",
    warn: "text-warn",
    danger: "text-danger",
  }[accent ?? "default"];
  const clickable = typeof onPress === "function";
  const cardClass = cn(
    "flex flex-col justify-between rounded-[14px] border px-4 py-3.5 shadow-panel text-left",
    active ? "border-accent/60 bg-accent-soft" : "border-line bg-surface",
    clickable && !active && "cursor-pointer hover:border-accent/40 hover:bg-sunken",
    clickable && "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent/50",
    className,
  );
  const body = (
    <>
      <div className="flex items-start justify-between gap-2">
        <span className="text-[11.5px] font-medium tracking-[0.01em] text-muted">{label}</span>
        {icon && <span className="text-muted/70">{icon}</span>}
      </div>

      <div className="mt-2.5 flex items-baseline gap-1.5">
        <span className={cn("tnum text-[27px] font-semibold leading-none tracking-[-0.02em]", valueTone)}>
          {value}
        </span>
        {suffix && <span className="text-[11.5px] text-muted">{suffix}</span>}
      </div>

      {footer && <div className="mt-3 text-[11px] text-muted">{footer}</div>}
    </>
  );
  if (!clickable) return <section className={cardClass}>{body}</section>;
  return (
    <button type="button" aria-pressed={active} onClick={onPress} className={cardClass}>
      {body}
    </button>
  );
}

/**
 * 表格上方的统计卡片行（规范 4.2.1）：整体可收起，收起状态按 storageKey 落 localStorage，
 * 刷新 / 重进沿用；收起态压缩成一行文字摘要，点击展开。
 */
const STATS_COLLAPSE_PREFIX = "spec.stats.";

function readCollapsed(key: string, fallback: boolean): boolean {
  try {
    const raw = localStorage.getItem(STATS_COLLAPSE_PREFIX + key);
    return raw === null ? fallback : raw === "1";
  } catch {
    return fallback;
  }
}

export function StatCardRow({
  storageKey,
  title = "统计概览",
  cols = "sm:grid-cols-2 xl:grid-cols-4",
  defaultCollapsed = false,
  children,
}: {
  storageKey: string;
  title?: string;
  cols?: string;
  defaultCollapsed?: boolean;
  children: ReactNode;
}) {
  const [collapsed, setCollapsed] = useState(() => readCollapsed(storageKey, defaultCollapsed));
  const toggle = () => {
    setCollapsed((prev) => {
      const next = !prev;
      try {
        localStorage.setItem(STATS_COLLAPSE_PREFIX + storageKey, next ? "1" : "0");
      } catch {
        /* 偏好失败不影响列表 */
      }
      return next;
    });
  };

  const summary = Children.toArray(children)
    .filter(isValidElement)
    .map((el) => {
      const p = el.props as { label?: ReactNode; title?: ReactNode; value?: ReactNode; suffix?: ReactNode; active?: boolean };
      return { label: p.label ?? p.title, value: p.value, suffix: p.suffix, active: Boolean(p.active) };
    });

  if (collapsed) {
    return (
      <button
        type="button"
        onClick={toggle}
        aria-expanded={false}
        title="展开统计卡片"
        className="mb-3 flex h-9 w-full shrink-0 items-center gap-2 rounded-[14px] border border-line bg-surface px-3 text-left shadow-panel transition-colors hover:border-accent/40"
      >
        <ChevronRight className="size-3.5 shrink-0 text-muted" />
        <span className="truncate text-[11.5px] text-muted">
          <span className="mr-2 text-muted/70">{title}</span>
          {summary.map((item, index) => (
            <span key={index} className="inline-flex items-baseline whitespace-nowrap">
              {index > 0 && <span className="mx-2 text-line-strong">·</span>}
              <span>{item.label}</span>
              <span className={cn("tnum ml-1 font-medium", item.active ? "text-accent" : "text-ink")}>
                {item.value}
              </span>
              {item.suffix ? <span className="ml-0.5 text-muted">{item.suffix}</span> : null}
            </span>
          ))}
        </span>
      </button>
    );
  }

  return (
    <div className="mb-4 shrink-0">
      <div className="mb-2 flex items-center justify-end">
        <button
          type="button"
          onClick={toggle}
          aria-expanded={true}
          className="inline-flex items-center gap-1 rounded-md px-1.5 py-1 text-[11.5px] text-muted transition-colors hover:text-ink"
        >
          <ChevronDown className="size-3.5" />
          <span>收起</span>
        </button>
      </div>
      <div className={cn("grid gap-3", cols)}>{children}</div>
    </div>
  );
}
