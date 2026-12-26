import { ChevronDown, ChevronRight } from "lucide-react";
import React, { useState } from "react";
import logoWatermark from "../assets/logo-watermark.png";

export function SectionLabel({
  children,
  right,
}: {
  children: React.ReactNode;
  right?: React.ReactNode;
}) {
  return (
    <div className="flex items-center justify-between mb-1">
      <span className="text-[11px] font-semibold uppercase tracking-[0.04em] text-[var(--muted)]">
        {children}
      </span>
      {right}
    </div>
  );
}

export function AccordionSection({
  title,
  defaultOpen = true,
  right,
  children,
}: {
  title: string;
  defaultOpen?: boolean;
  right?: React.ReactNode;
  children: React.ReactNode;
}) {
  const [open, setOpen] = useState(defaultOpen);
  return (
    <div className="border-b border-[var(--border)]">
      <div
        role="button"
        tabIndex={0}
        onClick={() => setOpen((v) => !v)}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            setOpen((v) => !v);
          }
        }}
        className="w-full h-[28px] px-2.5 flex items-center justify-between gap-2 bg-[var(--workbench-bg)] hover:bg-[var(--surface-hover)] cursor-pointer transition-colors"
      >
        <div className="flex items-center gap-1 min-w-0">
          {open ? (
            <ChevronDown className="w-3.5 h-3.5 text-[var(--text-secondary)] shrink-0" />
          ) : (
            <ChevronRight className="w-3.5 h-3.5 text-[var(--text-secondary)] shrink-0" />
          )}
          <span className="text-[11px] font-semibold tracking-[0.02em] text-[var(--text)] truncate">
            {title}
          </span>
        </div>
        {right && (
          <div onClick={(e) => e.stopPropagation()} className="flex items-center shrink-0">
            {right}
          </div>
        )}
      </div>
      {open && <div className="px-3 py-2.5 space-y-2.5 bg-[var(--workbench-bg)]">{children}</div>}
    </div>
  );
}

export function FieldLabel({ children }: { children: React.ReactNode }) {
  return <span className="block text-[11.5px] text-[var(--text-secondary)] mb-1">{children}</span>;
}

export type BadgeTone = "neutral" | "primary" | "success" | "warn" | "error";

export function Badge({
  children,
  tone = "neutral",
  title,
}: {
  children: React.ReactNode;
  tone?: BadgeTone;
  title?: string;
}) {
  const styles: Record<BadgeTone, string> = {
    neutral: "bg-[var(--surface-hover)] text-[var(--muted)]",
    primary: "bg-[var(--primary-soft)] text-[var(--primary)]",
    success: "bg-[var(--success-soft)] text-[var(--success)]",
    warn: "bg-[var(--warn-soft)] text-[var(--warn)]",
    error: "bg-[var(--error-soft)] text-[var(--error)]",
  };
  return (
    <span
      title={title}
      className={`inline-flex items-center px-1.5 h-[17px] rounded-[3px] text-[10.5px] font-semibold whitespace-nowrap tabular-nums ${styles[tone]}`}
    >
      {children}
    </span>
  );
}

export function StatusDot({
  tone = "neutral",
  pulse = false,
}: {
  tone?: BadgeTone;
  pulse?: boolean;
}) {
  const colorVar: Record<BadgeTone, string> = {
    neutral: "var(--muted)",
    primary: "var(--primary)",
    success: "var(--success)",
    warn: "var(--warn)",
    error: "var(--error)",
  };
  const c = colorVar[tone];
  return (
    <span
      className="relative inline-flex items-center justify-center w-2.5 h-2.5 shrink-0"
      aria-hidden="true"
    >
      {pulse && (
        <span
          className="absolute inset-0 rounded-full opacity-35 animate-ping"
          style={{ backgroundColor: c }}
        />
      )}
      <span className="relative w-1.5 h-1.5 rounded-full" style={{ backgroundColor: c }} />
    </span>
  );
}

export function ToggleRow({
  label,
  checked,
  disabled,
  onChange,
  title,
}: {
  label: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (next: boolean) => void;
  title?: string;
}) {
  return (
    <label
      title={title}
      className={`w-full flex items-center gap-2 py-0.5 text-left ${
        disabled ? "opacity-55 cursor-not-allowed" : "cursor-pointer"
      }`}
    >
      <input
        type="checkbox"
        checked={checked}
        disabled={disabled}
        onChange={(e) => onChange(e.target.checked)}
        className="w-3.5 h-3.5 rounded-[2px] accent-[var(--primary)] shrink-0 cursor-pointer disabled:cursor-not-allowed"
      />
      <span className="text-[12px] text-[var(--text)] leading-tight">{label}</span>
    </label>
  );
}

export function SegmentedControl<T extends string>({
  options,
  value,
  disabled,
  onChange,
  size = "md",
}: {
  options: readonly { value: T; label: string }[];
  value: T;
  disabled?: boolean;
  onChange: (val: T) => void;
  size?: "sm" | "md";
}) {
  const pad = size === "sm" ? "h-[24px] px-2 text-[11.5px]" : "h-[26px] px-2 text-[12px]";
  return (
    <div className="inline-flex w-full rounded-[4px] border border-[var(--input-border)] overflow-hidden bg-[var(--input-bg)] divide-x divide-[var(--border)]">
      {options.map((opt) => {
        const active = opt.value === value;
        return (
          <button
            key={opt.value}
            type="button"
            disabled={disabled}
            onClick={() => !active && onChange(opt.value)}
            className={`flex-1 inline-flex items-center justify-center whitespace-nowrap transition-colors cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed ${pad} ${
              active
                ? "bg-[var(--primary)] text-white font-medium"
                : "bg-transparent text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--text)]"
            }`}
          >
            {opt.label}
          </button>
        );
      })}
    </div>
  );
}

export function IconButton({
  children,
  onClick,
  disabled,
  active,
  title,
  variant = "ghost",
  className = "",
}: {
  children: React.ReactNode;
  onClick?: () => void;
  disabled?: boolean;
  active?: boolean;
  title?: string;
  variant?: "ghost" | "secondary" | "primary" | "danger" | "dark";
  className?: string;
}) {
  const variantClasses = {
    ghost: active
      ? "bg-[var(--surface-hover)] text-[var(--text)] border border-transparent"
      : "bg-transparent text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--text)] border border-transparent",
    secondary:
      "bg-[var(--input-bg)] text-[var(--text)] border border-[var(--input-border)] hover:bg-[var(--surface-subtle)]",
    primary:
      "bg-[var(--primary)] text-white border border-transparent hover:bg-[var(--primary-hover)] active:bg-[var(--primary-pressed)]",
    danger:
      "bg-[var(--error-soft)] text-[var(--error)] border border-[color-mix(in_srgb,var(--error)_40%,transparent)] hover:bg-[color-mix(in_srgb,var(--error)_16%,transparent)]",
    dark: active
      ? "bg-[#0078d4] text-white border border-transparent"
      : "bg-transparent text-[#d4d4d4] border border-transparent hover:bg-white/12",
  }[variant];

  return (
    <button
      type="button"
      title={title}
      disabled={disabled}
      onClick={onClick}
      className={`inline-flex items-center justify-center gap-1.5 rounded-[4px] font-normal transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed focus-visible:outline-1 focus-visible:outline-[var(--primary)] focus-visible:outline-offset-[-1px] ${variantClasses} ${className}`}
    >
      {children}
    </button>
  );
}

export interface EmptyActionRow {
  icon: React.ReactNode;
  label: string;
  keys?: string[];
  sep?: string;
  onClick?: () => void;
}

export function KeyCombo({ keys, sep = "+" }: { keys: string[]; sep?: string }) {
  return (
    <span className="inline-flex items-center shrink-0">
      {keys.map((k, idx) => (
        <React.Fragment key={`${k}-${idx}`}>
          {idx > 0 && <span className="kbd-plus">{sep}</span>}
          <kbd className="kbd">{k}</kbd>
        </React.Fragment>
      ))}
    </span>
  );
}

/** Centered monochrome tonal silhouette watermark derived from the app logo. */
function EmptyWatermark() {
  return (
    <div
      aria-hidden="true"
      className="w-[168px] h-[168px] select-none pointer-events-none bg-[var(--watermark)]"
      style={{
        WebkitMaskImage: `url(${logoWatermark})`,
        maskImage: `url(${logoWatermark})`,
        WebkitMaskRepeat: "no-repeat",
        maskRepeat: "no-repeat",
        WebkitMaskPosition: "center",
        maskPosition: "center",
        WebkitMaskSize: "contain",
        maskSize: "contain",
      }}
    />
  );
}

export function EmptyCanvasState({
  rows,
  hint,
}: {
  rows: EmptyActionRow[];
  hint?: string;
}) {
  return (
    <div className="flex flex-col items-center justify-center -mt-4">
      <EmptyWatermark />
      <div className="mt-8 w-[332px] space-y-0.5">
        {rows.map((row) => {
          const content = (
            <>
              <span className="flex items-center gap-2.5 min-w-0">
                <span className="text-[var(--muted)] flex items-center shrink-0">
                  {row.icon}
                </span>
                <span className="truncate">{row.label}</span>
              </span>
              {row.keys && row.keys.length > 0 && (
                <KeyCombo keys={row.keys} sep={row.sep} />
              )}
            </>
          );
          return row.onClick ? (
            <button
              key={row.label}
              type="button"
              onClick={row.onClick}
              className="w-full h-[31px] px-2 rounded-[4px] flex items-center justify-between gap-4 text-[13px] text-[var(--text-secondary)] hover:bg-[var(--surface-subtle)] hover:text-[var(--text)] transition-colors cursor-pointer"
            >
              {content}
            </button>
          ) : (
            <div
              key={row.label}
              className="w-full h-[31px] px-2 rounded-[4px] flex items-center justify-between gap-4 text-[13px] text-[var(--muted)]"
            >
              {content}
            </div>
          );
        })}
      </div>
      {hint && (
        <p className="mt-4 text-[11.5px] text-[var(--muted)]/80 select-none">
          {hint}
        </p>
      )}
    </div>
  );
}
