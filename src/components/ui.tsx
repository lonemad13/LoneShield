import type { ReactNode, InputHTMLAttributes, SelectHTMLAttributes } from "react";
import { Button as HButton, Card as HCard } from "@heroui/react";

/** Panel with an optional header row. Built on the HeroUI Card. */
export function Card({ title, actions, children, className = "" }: { title?: string; actions?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <HCard className={`border border-white/5 bg-slate-900/70 shadow-xl shadow-black/20 backdrop-blur ${className}`}>
      {(title || actions) && (
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-white/5 px-6 py-4">
          {title && <h2 className="text-sm font-semibold tracking-wide text-slate-100">{title}</h2>}
          {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
        </div>
      )}
      <div className="p-6">{children}</div>
    </HCard>
  );
}

type BtnVariant = "primary" | "secondary" | "danger" | "ghost";

/** HeroUI Button. Accepts the legacy `onClick` / `disabled` names used across the pages. */
export function Button({
  variant = "secondary",
  className = "",
  onClick,
  disabled,
  children,
  title,
  type = "button",
}: {
  variant?: BtnVariant;
  className?: string;
  onClick?: () => void;
  disabled?: boolean;
  children: ReactNode;
  title?: string;
  type?: "button" | "submit";
}) {
  return (
    <HButton variant={variant} onPress={onClick} isDisabled={disabled} className={`rounded-lg font-medium ${className}`} aria-label={title} type={type}>
      {children}
    </HButton>
  );
}

export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="flex flex-col gap-1.5">
      <span className="text-[11px] font-semibold uppercase tracking-widest text-slate-500">{label}</span>
      {children}
      {hint && <span className="text-xs text-slate-500">{hint}</span>}
    </label>
  );
}

const inputCls =
  "w-full rounded-xl border border-white/10 bg-slate-950/80 px-3.5 py-2.5 text-sm text-slate-100 placeholder:text-slate-600 transition focus:border-emerald-400/70 focus:outline-none focus:ring-2 focus:ring-emerald-400/20";

export function Input(props: InputHTMLAttributes<HTMLInputElement>) {
  return <input {...props} className={`${inputCls} ${props.className ?? ""}`} />;
}

export function Select(props: SelectHTMLAttributes<HTMLSelectElement>) {
  return <select {...props} className={`${inputCls} ${props.className ?? ""}`} />;
}

export function Textarea(props: React.TextareaHTMLAttributes<HTMLTextAreaElement>) {
  return <textarea {...props} className={`${inputCls} font-mono text-xs ${props.className ?? ""}`} />;
}

/** On/off switch. A plain button with role="switch", so it always reacts to a click. */
export function Toggle({ checked, onChange, label, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: string; disabled?: boolean }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`relative h-6 w-11 shrink-0 rounded-full transition-colors duration-200 disabled:opacity-40 ${checked ? "bg-emerald-500" : "bg-slate-700"}`}
    >
      <span
        className="absolute top-0.5 h-5 w-5 rounded-full bg-white shadow transition-transform duration-200"
        style={{ transform: `translateX(${checked ? 22 : 2}px)` }}
      />
    </button>
  );
}

const TONES = {
  green: "bg-emerald-400/10 text-emerald-300 ring-emerald-400/25",
  amber: "bg-amber-400/10 text-amber-300 ring-amber-400/25",
  red: "bg-rose-400/10 text-rose-300 ring-rose-400/25",
  slate: "bg-white/5 text-slate-300 ring-white/10",
  sky: "bg-sky-400/10 text-sky-300 ring-sky-400/25",
  violet: "bg-violet-400/10 text-violet-300 ring-violet-400/25",
} as const;

export function Badge({ tone, children }: { tone: keyof typeof TONES; children: ReactNode }) {
  return <span className={`inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-xs font-medium ring-1 ${TONES[tone]}`}>{children}</span>;
}

export function Notice({ tone, children }: { tone: "error" | "info" | "warn"; children: ReactNode }) {
  const map = {
    error: "border-rose-500/30 bg-rose-500/10 text-rose-200",
    info: "border-sky-500/30 bg-sky-500/10 text-sky-200",
    warn: "border-amber-500/30 bg-amber-500/10 text-amber-200",
  };
  return <div className={`rounded-xl border px-4 py-3 text-sm ${map[tone]}`}>{children}</div>;
}

export function formatBytes(n: number): string {
  if (!Number.isFinite(n) || n <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = n;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v >= 100 || i === 0 ? 0 : 1)} ${units[i]}`;
}

export function formatRate(n: number): string {
  return `${formatBytes(n)}/s`;
}

export function formatTime(ts: number): string {
  return new Date(ts).toLocaleTimeString();
}

export function formatDate(ts: number | null | undefined): string {
  if (!ts) return "never";
  return new Date(ts).toLocaleString();
}
