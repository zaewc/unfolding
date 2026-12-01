"use client";

import { useRouter } from "next/navigation";

// Trace step-through. Buttons stay mounted (aria-disabled at the ends) so keyboard focus is never lost,
// and the live region announces the new position ("3/4") after each replace navigation.
export function TraceNav({ prev, next, announce, end }: { prev?: string; next?: string; announce: string; end?: string }) {
  const router = useRouter();
  const go = (href?: string) => {
    if (href) {router.replace(href, { scroll: false });}
  };
  return (
    <div className="mt-4">
      <div aria-live="polite" className="text-sm font-semibold text-text">
        {announce}
      </div>
      {end ? <div className="mt-1 text-sm text-text">{end}</div> : null}
      <div className="mt-2 flex flex-wrap gap-2">
        <button type="button" className="button aria-disabled:cursor-not-allowed aria-disabled:opacity-60" aria-disabled={!prev} onClick={() => { go(prev); }}>
          이전 추적 단계
        </button>
        <button type="button" className="button primary aria-disabled:cursor-not-allowed aria-disabled:opacity-60" aria-disabled={!next} onClick={() => { go(next); }}>
          다음 추적 단계
        </button>
      </div>
    </div>
  );
}
