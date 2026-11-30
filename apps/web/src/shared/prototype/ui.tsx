import Link from "next/link";
import type { ReactNode } from "react";

export function Sha({ sha }: { sha: string }) {
  return (
    <span>
      target SHA <code>{sha.slice(0, 7)}</code>
    </span>
  );
}

// Fixed context bar: the persistent fixture label (D3) plus project / SHA / location.
export function ContextBar({ children, sticky = false }: { children?: ReactNode; sticky?: boolean }) {
  return (
    <header className={`${sticky ? "sticky top-0 z-10 " : ""}border-b border-border bg-surface px-4 py-2 text-sm`}>
      <p role="note" className="m-0 font-semibold text-text">
        합성 fixture — 실제 저장소 데이터 아님
      </p>
      {children ? <div className="mt-1 flex flex-wrap items-center gap-x-4 gap-y-1">{children}</div> : null}
    </header>
  );
}

// The eight system states every screen can show for review (?state=<slug>). Each carries a symbol and a
// text label so status is never colour alone. Blocking states replace the screen body.
export const SYSTEM_STATES = ["loading", "empty", "error", "partial", "stale", "limit", "revoked", "deleting"] as const;
export type SystemState = (typeof SYSTEM_STATES)[number];
export const BLOCKING: readonly string[] = ["loading", "empty", "revoked", "deleting"];
export const STATE_LABEL: Record<SystemState, { symbol: string; label: string }> = {
  loading: { symbol: "◌", label: "불러오는 중" },
  empty: { symbol: "∅", label: "비어 있음" },
  error: { symbol: "✕", label: "오류" },
  partial: { symbol: "◐", label: "일부만 확인" },
  stale: { symbol: "◷", label: "오래됨" },
  limit: { symbol: "⏸", label: "한도 대기" },
  revoked: { symbol: "⊘", label: "권한 회수" },
  deleting: { symbol: "⌫", label: "삭제 진행" },
};

// Uses <div> rather than <p>: globals.css styles bare p/h2 outside any @layer, so Tailwind utilities on
// them lose (see the !important workarounds in the dashboard). Shared fix: wrap those rules in @layer base.
// Likewise body { font-size: 16px } ignores the reader's text-size setting, so each prototype <main> sets
// text-[1rem]; shared fix: body { font-size: 1rem }.
export function StateNotice({ state, title, body, children }: { state: SystemState; title: string; body: string; children?: ReactNode }) {
  const { symbol, label } = STATE_LABEL[state];
  return (
    <section
      role={state === "error" || state === "revoked" ? "alert" : "status"}
      aria-busy={state === "loading" || state === "deleting" ? true : undefined}
      className={`my-4 rounded border-2 border-muted bg-surface p-4 text-text ${state === "partial" || state === "stale" || state === "limit" ? "border-dashed" : "border-solid"}`}
    >
      <div className="text-sm font-semibold">
        <span aria-hidden="true">{symbol} </span>상태: {label}
      </div>
      <div className="mt-1 text-lg font-semibold">{title}</div>
      <div className="mt-1 text-muted">{body}</div>
      {children}
    </section>
  );
}

// Review-only state switcher shown at the bottom of each screen.
export function StateSwitcher({ base, states, current }: { base: string; states: readonly { slug: string; label: string }[]; current: string | null }) {
  const join = base.includes("?") ? "&" : "?";
  return (
    <nav aria-label="검토용 상태" className="mt-10 border-t border-border pt-4 text-sm">
      <div className="mb-2">검토용 상태 전환:</div>
      <ul className="m-0 flex list-none flex-wrap gap-2 p-0">
        {[{ slug: "", label: "기본" }, ...states].map(({ slug, label }) => (
          <li key={slug}>
            <Link
              className="inline-flex min-h-11 items-center rounded px-2 text-primary underline"
              href={slug ? `${base}${join}state=${slug}` : base}
              replace
              aria-current={(current ?? "") === slug ? "page" : undefined}
            >
              {label}
            </Link>
          </li>
        ))}
      </ul>
    </nav>
  );
}

export const systemSwitch = SYSTEM_STATES.map((slug) => ({ slug, label: STATE_LABEL[slug].label }));
