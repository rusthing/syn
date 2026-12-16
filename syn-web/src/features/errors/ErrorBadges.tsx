import { Badge } from "@/components/ui/Badge";

export type RecoveryState = "open" | "recovered" | "uncorrelated" | "manual" | "discarded" | "retried";

const RECOVERY_META: Record<string, { label: string; tone: "danger" | "success" | "warn" | "muted" | "accent"; hint: string }> = {
  open: { label: "未恢复", tone: "danger", hint: "尚未关联到同一任务、同一可靠记录键的后续成功或跳过。" },
  unrecovered: { label: "未恢复", tone: "danger", hint: "尚未关联到同一任务、同一可靠记录键的后续成功或跳过。" },
  mixed: { label: "部分恢复", tone: "warn", hint: "同组内已有实例恢复，也仍有未恢复或无法判定的实例；请查看组内明细。" },
  unknown: { label: "历史证据不足", tone: "warn", hint: "历史数据缺少可靠键或恢复关联，无法判断是否恢复；这不等于仍在失败。" },
  not_applicable: { label: "按运行核查", tone: "muted", hint: "抽取问题按每轮运行记录核查；后续成功运行不用于推断某条历史数据实例已恢复。" },
  recovered: { label: "已恢复", tone: "success", hint: "已关联到同一任务、同一可靠记录键的后续成功或跳过。" },
  uncorrelatable: { label: "无法自动关联", tone: "warn", hint: "缺少可靠记录键，或历史数据没有足够坐标；不能据此判定已恢复。" },
  uncorrelated: { label: "无法自动关联", tone: "warn", hint: "缺少可靠记录键，或历史数据没有足够坐标；不能据此判定已恢复。" },
  retried: { label: "已重投 · 待核实", tone: "accent", hint: "报文已写回 topic，等待再次处理；写回成功不等于下游已成功。" },
  manual: { label: "已人工处理", tone: "muted", hint: "由处理人确认问题已在别处解决，不代表系统检测到后续成功。" },
  discarded: { label: "已废弃", tone: "muted", hint: "记录已被人为废弃，不等于数据已经恢复。" },
};

export function RecoveryBadge({ state }: { state?: string | null }) {
  const meta = RECOVERY_META[state ?? "open"] ?? {
    label: state || "状态未知",
    tone: "muted" as const,
    hint: "后端未提供可识别的恢复状态，请查看事件详情。",
  };
  return <span title={meta.hint} className="inline-flex"><Badge tone={meta.tone} dot>{meta.label}</Badge></span>;
}

export function recoveryHint(state?: string | null): string {
  return RECOVERY_META[state ?? "open"]?.hint ?? "请结合尝试记录和下游结果判断。";
}

const STAGE_LABELS: Record<string, string> = {
  extract: "抽取",
  match: "匹配",
  mapping: "映射",
  guard: "守卫",
  action: "动作",
  transport: "传输",
  verdict: "判定",
  unknown: "未知",
};

export function stageLabel(stage?: string | null): string {
  if (!stage) return "—";
  return STAGE_LABELS[stage] ?? stage;
}

export function StageTag({ stage }: { stage?: string | null }) {
  return <span className="font-mono text-[10.5px] text-muted">{stageLabel(stage)}</span>;
}

const FAMILY_LABELS: Record<string, string> = {
  // 与 error_analysis.rs 当前写入值一致，同时保留历史回填可能出现的旧名称。
  transport_timeout: "传输/超时",
  transport: "传输/超时",
  timeout: "传输/超时",
  serialization_format: "格式/序列化",
  data_format: "数据格式",
  serialization: "序列化",
  data_validation: "数据/规则校验",
  field_validation: "字段校验",
  constraint_conflict: "约束冲突",
  constraint: "约束冲突",
  connection: "连接异常",
  config_access: "配置/访问权限",
  config: "连接/配置",
  downstream_business: "下游业务",
  business: "下游业务",
  mapping: "字段映射",
  guard: "规则校验",
  extract_fetch: "数据抽取",
  extract: "数据抽取",
  unknown: "未知原因",
  legacy: "历史未细分",
};

export function familyLabel(family?: string | null): string {
  if (!family) return "未分类";
  return FAMILY_LABELS[family] ?? family;
}
