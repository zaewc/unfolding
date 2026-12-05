"use client";

import { useRouter } from "next/navigation";

// Buttons stay mounted (aria-disabled at the ends) so keyboard focus is not lost on replace navigation;
// the live region announces the new trace position.
export function TraceNav({ prev, next, announce, end }: { prev?: string; next?: string; announce: string; end?: string }) {
  const router = useRouter();
  const go = (href?: string) => {
    if (href) {router.replace(href, { scroll: false });}
  };
  return (
    <div className="mt-2">
      <p aria-live="polite" className="m-0 text-sm font-semibold">{announce}</p>
      {end ? <p className="m-0 mt-1 text-sm">{end}</p> : null}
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
