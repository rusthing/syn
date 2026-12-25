import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { X } from "lucide-react";
import { overlayPortalTarget } from "@/components/ui/portal";
import { useBodyScrollLock } from "@/hooks/use-body-scroll-lock";
import { cn } from "@/lib/utils";
import { IconButton } from "./Button";
import { AuditPasswordField, verifyAuditPassword } from "@/components/ui/audit-password";

/** 窗体尺寸在 localStorage 的键；拖拽结果跨会话保留 */
const SIZE_KEY = "syn.modal-size";

interface StoredSize {
  width: number;
  height: number;
}

function readStoredSize(): StoredSize | null {
  try {
    const raw = localStorage.getItem(SIZE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as StoredSize;
    if (
      typeof parsed.width === "number" &&
      typeof parsed.height === "number" &&
      Number.isFinite(parsed.width) &&
      Number.isFinite(parsed.height)
    ) {
      return parsed;
    }
  } catch {
    /* localStorage 被禁或损坏：回落默认尺寸 */
  }
  return null;
}

function writeStoredSize(size: StoredSize) {
  try {
    localStorage.setItem(SIZE_KEY, JSON.stringify(size));
  } catch {
    /* ignore */
  }
}

/**
 * 居中窗体右下角拖拽调宽高。
 *
 * 只拖右下一角：宽高两个方向同时可调，比四条边各画一个手柄简单，
 * 也不会和内容区的滚动条抢事件。尺寸约束在视口内，松手后写回 localStorage。
 */
function useResize(defaultWidth: number, defaultHeight: number | undefined) {
  const stored = readStoredSize();
  const [size, setSize] = useState<StoredSize | null>(
    stored ?? (defaultHeight ? { width: defaultWidth, height: defaultHeight } : null),
  );
  const drag = useRef<{ startX: number; startY: number; startW: number; startH: number } | null>(null);

  const onPointerDown = (event: React.PointerEvent<HTMLDivElement>) => {
    event.preventDefault();
    const startW = size?.width ?? defaultWidth;
    const startH = size?.height ?? defaultHeight ?? 480;
    drag.current = { startX: event.clientX, startY: event.clientY, startW, startH };
    const target = event.currentTarget;
    target.setPointerCapture(event.pointerId);
  };

  const onPointerMove = (event: React.PointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    if (!start) return;
    const minW = 560;
    const minH = 380;
    const maxW = window.innerWidth - 32;
    const maxH = window.innerHeight - 32;
    const nextW = Math.min(maxW, Math.max(minW, start.startW + event.clientX - start.startX));
    const nextH = Math.min(maxH, Math.max(minH, start.startH + event.clientY - start.startY));
    setSize({ width: nextW, height: nextH });
  };

  const onPointerUp = (event: React.PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    drag.current = null;
    event.currentTarget.releasePointerCapture(event.pointerId);
    if (size) writeStoredSize(size);
  };

  return { size, onPointerDown, onPointerMove, onPointerUp };
}

const FOCUSABLE =
  'a[href],button:not([disabled]),input:not([disabled]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])';

/**
 * 弹层打开时把 Tab 圈在弹层内，关闭后把焦点还给触发元素。
 * 不这样做的话键盘用户会 Tab 到遮罩背后的页面，抽屉「看起来打开了」实际焦点已经跑走。
 */
function useDialogFocus(open: boolean) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const node = ref.current;
    const focusables = () =>
      node ? Array.from(node.querySelectorAll<HTMLElement>(FOCUSABLE)) : [];

    (focusables()[0] ?? node)?.focus();

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Tab" || !node) return;
      const items = focusables();
      if (items.length === 0) {
        event.preventDefault();
        node.focus();
        return;
      }
      const first = items[0];
      const last = items[items.length - 1];
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };

    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      previous?.focus();
    };
  }, [open]);

  return ref;
}

export interface DrawerProps {
  open: boolean;
  onClose: () => void;
  title: ReactNode;
  subtitle?: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  /** 右侧抽屉用固定宽度；居中窗体用最大宽度。默认 580 */
  width?: number;
  /** `right` = 右侧抽屉（默认），`center` = 居中弹出窗体 */
  placement?: "right" | "center";
  /** 标题区的额外内容（如状态徽标） */
  badge?: ReactNode;
  /**
   * 居中窗体的固定高度（px）。编辑类窗体用它把「头部 / 内容 / 底部」钉死，
   * 长表单只在内容区滚动，标题和保存按钮不会跟着跑；不传仍按内容撑开。
   */
  height?: number;
  /**
   * 内容区是否由弹层自己滚动（默认 true）。传 false 时内容区是 `flex flex-col`
   * 且不滚 —— 让窗体内部自己分栏滚（如编辑窗体的左右两列）。
   */
  scroll?: boolean;
}

export function Drawer({
  open,
  onClose,
  title,
  subtitle,
  children,
  footer,
  width = 580,
  placement = "right",
  badge,
  height,
  scroll = true,
}: DrawerProps) {
  const centered = placement === "center";
  useBodyScrollLock(open);
  const dialogRef = useDialogFocus(open);
  const resize = useResize(width, height ?? 720);

  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  const boxStyle = centered
    ? {
        maxWidth: resize.size?.width ?? width,
        width: resize.size?.width,
        height: resize.size?.height ?? height,
      }
    : { width };

  return createPortal(
    <div
      className={cn(
        "fixed inset-0 z-50 flex",
        centered ? "items-center justify-center p-5" : "justify-end",
      )}
    >
      {/*
        遮罩**不要**加 `backdrop-blur`：一层覆盖整个视口的 backdrop-filter 会让浏览器每帧
        重新模糊遮罩下的整页（实测抽屉内滚动 55fps → 30fps，Retina 上按物理像素再翻 4 倍）。
        纯半透明色同样能拉开层次，成本为零。
      */}
      {/* 架构规范 §6.1：弹出窗体点外不关闭，遮罩不绑定关闭回调 */}
      <div className="absolute inset-0 animate-fade bg-scrim" aria-hidden />
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label={typeof title === "string" ? title : undefined}
        tabIndex={-1}
        className={cn(
          "relative flex min-h-0 flex-col border-line bg-surface shadow-float focus:outline-none",
          centered
            ? "max-h-[calc(100vh-40px)] w-full animate-rise rounded-[14px] border"
            : "h-full max-w-full animate-slide-left border-l",
        )}
        style={boxStyle}
      >
        <header className="flex items-start justify-between gap-3 border-b border-line px-5 py-3.5">
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <h2 className="truncate text-[15px] font-semibold text-ink">{title}</h2>
              {badge}
            </div>
            {subtitle && <div className="mt-1 text-[12px] text-muted">{subtitle}</div>}
          </div>
          <IconButton label="关闭" onClick={onClose}>
            <X className="size-4" />
          </IconButton>
        </header>

        <div
          className={cn(
            "min-h-0 flex-1 px-5 py-4",
            scroll ? "overflow-y-auto" : "flex flex-col overflow-hidden",
          )}
        >
          {children}
        </div>

        {footer && (
          <footer className="border-t border-line bg-sunken/70 px-5 py-3">{footer}</footer>
        )}

        {centered && (
          <div
            role="separator"
            aria-label="拖拽调整窗体大小"
            onPointerDown={resize.onPointerDown}
            onPointerMove={resize.onPointerMove}
            onPointerUp={resize.onPointerUp}
            className="absolute bottom-0 right-0 h-5 w-5 cursor-nwse-resize touch-none"
          >
            <svg
              viewBox="0 0 20 20"
              className="size-full p-1 text-muted/70"
              aria-hidden
            >
              <path
                d="M16 6 L6 16 M16 11 L11 16"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.5"
                strokeLinecap="round"
              />
            </svg>
          </div>
        )}
      </div>
    </div>,
    overlayPortalTarget(),
  );
}

/**
 * 新增 / 编辑用的居中弹出窗体。
 *
 * 与 `Drawer` 共用遮罩、焦点圈定、ESC 与 body 滚动锁，只是位置和尺寸不同 ——
 * 复制一套弹层逻辑迟早会在焦点或 ESC 上出现两份不一致的行为。编辑页签多、
 * 表单宽，居中窗体比贴右抽屉更容易看清整行，也不会把画布完全盖住。
 */
export function Modal(props: Omit<DrawerProps, "placement">) {
  return <Drawer {...props} placement="center" />;
}

export interface ConfirmDialogProps {
  open: boolean;
  title: string;
  description?: ReactNode;
  confirmText?: string;
  tone?: "danger" | "primary";
  loading?: boolean;
  /** 高危删除：先校验审核口令，通过后才执行 onConfirm。 */
  audit?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

export function ConfirmDialog({
  open,
  title,
  description,
  confirmText = "确认",
  tone = "danger",
  loading,
  audit = false,
  onConfirm,
  onCancel,
}: ConfirmDialogProps) {
  useBodyScrollLock(open);
  const dialogRef = useDialogFocus(open);
  const [password, setPassword] = useState("");
  const [auditError, setAuditError] = useState<string | null>(null);
  const [verifying, setVerifying] = useState(false);
  const openRef = useRef(open);
  openRef.current = open;
  const sessionRef = useRef(0);

  useEffect(() => {
    // 每次打开/关闭都开启新会话；旧审核请求即使晚到，也不能作用于重新打开的另一条记录。
    sessionRef.current += 1;
    if (open) {
      setPassword("");
      setAuditError(null);
      setVerifying(false);
    }
    return () => {
      // 路由切换可能直接卸载整个页面，open 不会再渲染成 false；卸载同样使旧请求失效。
      sessionRef.current += 1;
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      // 审核/删除请求进行中不能关闭：否则异步校验成功后仍可能对已关闭的弹窗执行删除。
      if (event.key === "Escape" && !verifying && !loading) onCancel();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [open, onCancel, verifying, loading]);

  if (!open) return null;

  const cancel = () => {
    if (!verifying && !loading) onCancel();
  };

  const submit = async () => {
    if (loading || verifying) return;
    if (!audit) {
      onConfirm();
      return;
    }
    const session = sessionRef.current;
    setVerifying(true);
    setAuditError(null);
    try {
      await verifyAuditPassword(password);
      // 父级可能在校验途中关闭或切换到另一条记录；过期结果不能继续执行删除。
      if (!openRef.current || session !== sessionRef.current) return;
      onConfirm();
    } catch (error) {
      if (openRef.current && session === sessionRef.current) {
        setAuditError(error instanceof Error ? error.message : "审核口令校验失败");
      }
    } finally {
      if (openRef.current && session === sessionRef.current) setVerifying(false);
    }
  };

  return createPortal(
    <div className="fixed inset-0 z-[60] flex items-center justify-center p-6">
      {/* 架构规范 §6.1：弹出窗体点外不关闭，遮罩不绑定关闭回调 */}
      <div className="absolute inset-0 animate-fade bg-scrim" aria-hidden />
      <div
        ref={dialogRef}
        role="alertdialog"
        aria-modal="true"
        aria-label={title}
        tabIndex={-1}
        className="relative w-full max-w-[400px] animate-rise rounded-[14px] border border-line bg-surface p-5 shadow-float focus:outline-none"
      >
        <h2 className="text-[14.5px] font-semibold text-ink">{title}</h2>
        {description && (
          <div className="mt-1.5 text-[12.5px] leading-relaxed text-ink-soft">{description}</div>
        )}
        {audit ? (
          <div className="mt-4">
            <AuditPasswordField
              value={password}
              onChange={(value) => {
                setPassword(value);
                if (auditError) setAuditError(null);
              }}
              error={auditError ?? undefined}
              disabled={verifying || loading}
              autoFocus
            />
          </div>
        ) : null}
        <div className="mt-5 flex justify-end gap-2">
          <button
            type="button"
            onClick={cancel}
            disabled={verifying || loading}
            className="h-9 rounded-lg border border-line px-3 text-[13px] font-medium text-ink-soft hover:bg-sunken disabled:cursor-not-allowed disabled:opacity-50"
          >
            取消
          </button>
          <button
            type="button"
            disabled={loading || verifying || (audit && !password.trim())}
            onClick={() => void submit()}
            className={cn(
              "h-9 rounded-lg px-3 text-[13px] font-medium text-on-accent disabled:opacity-50",
              tone === "danger" ? "bg-danger hover:brightness-95" : "bg-accent hover:bg-accent-strong",
            )}
          >
            {verifying ? "校验中…" : loading ? "处理中…" : confirmText}
          </button>
        </div>
      </div>
    </div>,
    overlayPortalTarget(),
  );
}
