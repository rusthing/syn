import type { ReactNode } from "react";
import { AlertTriangle, CheckCircle2, CircleSlash2, HelpCircle } from "lucide-react";
import { CopyButton } from "@/components/ui/primitives";
import { cn } from "@/lib/utils";

/** 详情页的一组键值事实；空值由调用方转换成明确的语义文案。 */
export function EvidenceFacts({ children }: { children: ReactNode }) {
  return <dl className="grid grid-cols-1 gap-x-5 gap-y-2.5 sm:grid-cols-2">{children}</dl>;
}

export function EvidenceFact({
  label,
  value,
  mono = false,
  copy = false,
}: {
  label: string;
  value?: ReactNode;
  mono?: boolean;
  copy?: boolean;
}) {
  const text = typeof value === "string" || typeof value === "number" ? String(value) : "";
  return (
    <div className="flex min-w-0 items-start gap-2 text-[11.5px]">
      <dt className="w-[72px] shrink-0 leading-5 text-muted">{label}</dt>
      <dd className={cn("flex min-w-0 flex-1 items-start gap-1 leading-5 text-ink-soft", mono && "font-mono")}>
        <span className="min-w-0 break-all">{value ?? "—"}</span>
        {copy && text && <CopyButton value={text} label={`复制${label}`} className="mt-0.5 shrink-0" />}
      </dd>
    </div>
  );
}

/**
 * 原始记录、请求、响应与异常全文共用的阅读区。
 * 没有内容时必须说明原因（未生成、历史未采集或传输失败），不能统一显示成空 JSON。
 */
export function EvidenceBlock({
  title,
  body,
  emptyText,
  truncated = false,
  maxHeight = 260,
  actions,
}: {
  title: string;
  body?: string | null;
  emptyText: string;
  truncated?: boolean;
  maxHeight?: number;
  actions?: ReactNode;
}) {
  const hasBody = Boolean(body && body.trim());
  return (
    <section className="min-w-0 space-y-2">
      <div className="flex min-h-6 flex-wrap items-center gap-2">
        <h4 className="text-[11.5px] font-medium text-ink-soft">{title}</h4>
        {truncated && (
          <span className="rounded border border-warn/30 bg-warn-soft px-1.5 py-0.5 text-[10.5px] text-warn">
            已截断，原始内容超过快照上限
          </span>
        )}
        <span className="ml-auto flex items-center gap-1">
          {actions}
          {hasBody && <CopyButton value={body!} label={`复制${title}`} />}
        </span>
      </div>
      {hasBody ? (
        <pre
          className="overflow-auto rounded-lg border border-line bg-sunken/60 p-3 font-mono text-[11px] leading-relaxed whitespace-pre-wrap break-all text-ink-soft"
          style={{ maxHeight }}
        >
          {body}
        </pre>
      ) : (
        <div className="rounded-lg border border-dashed border-line bg-sunken/30 px-3 py-2.5 text-[11.5px] leading-relaxed text-muted">
          {emptyText}
        </div>
      )}
    </section>
  );
}

export type EvidenceNoticeTone = "info" | "warn" | "success" | "neutral";

/** 用于恢复口径、历史证据缺失、无法关联等不能只靠颜色表达的提示。 */
export function EvidenceNotice({
  tone = "info",
  title,
  children,
}: {
  tone?: EvidenceNoticeTone;
  title: string;
  children?: ReactNode;
}) {
  const Icon = tone === "warn" ? AlertTriangle : tone === "success" ? CheckCircle2 : tone === "neutral" ? CircleSlash2 : HelpCircle;
  return (
    <div
      role={tone === "warn" ? "alert" : "status"}
      className={cn(
        "flex items-start gap-2.5 rounded-lg border px-3 py-2.5 text-[11.5px] leading-relaxed",
        tone === "warn" && "border-warn/30 bg-warn-soft text-warn",
        tone === "success" && "border-success/30 bg-success-soft text-success",
        tone === "info" && "border-accent/25 bg-accent-soft text-accent-strong",
        tone === "neutral" && "border-line bg-sunken/50 text-muted",
      )}
    >
      <Icon className="mt-0.5 size-3.5 shrink-0" />
      <div className="min-w-0">
        <div className="font-medium">{title}</div>
        {children && <div className="mt-0.5 text-ink-soft">{children}</div>}
      </div>
    </div>
  );
}

/** 把对象/字符串快照统一成可读文本；JSON 解析失败时保留原文，不静默改写。 */
export function evidenceText(value: unknown): string | null {
  if (value === null || value === undefined) return null;
  if (typeof value === "string") {
    const text = value.trim();
    if (!text) return null;
    try {
      return JSON.stringify(JSON.parse(text), null, 2);
    } catch {
      return value;
    }
  }
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}
