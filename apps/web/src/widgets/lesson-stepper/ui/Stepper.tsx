"use client";

import { type ReactNode, useRef, useState } from "react";

export interface Stage {
  id: string;
  label: string;
  body: ReactNode;
}

// Five lesson stages; only the current one is shown. Changes are announced in a live region.
export function Stepper({ stages }: { stages: Stage[] }) {
  const [current, setCurrent] = useState(0);
  const heading = useRef<HTMLHeadingElement>(null);
  const stage = stages[current];
  const go = (index: number, moveFocus: boolean) => {
    setCurrent(index);
    if (moveFocus) {requestAnimationFrame(() => heading.current?.focus());}
  };

  return (
    <>
      <nav aria-label="학습 단계" className="my-6">
        <ol className="m-0 flex list-none flex-wrap gap-2 p-0">
          {stages.map((item, index) => (
            <li key={item.id}>
              <button
                type="button"
                className={`button ${index === current ? "primary" : ""}`}
                aria-current={index === current ? "step" : undefined}
                onClick={() => { go(index, false); }}
              >
                {index + 1}. {item.label}
              </button>
            </li>
          ))}
        </ol>
        <p aria-live="polite" className="mt-2 mb-0 text-sm">
          현재 단계 {current + 1}/{stages.length}: {stage.label}
        </p>
      </nav>
      <section aria-labelledby="stage-heading">
        <h2 id="stage-heading" ref={heading} tabIndex={-1}>
          {current + 1}단계 · {stage.label}
        </h2>
        {stage.body}
      </section>
      <div className="mt-8 flex flex-wrap gap-3">
        {current > 0 ? (
          <button type="button" className="button" onClick={() => { go(current - 1, true); }}>
            이전 단계: {stages[current - 1].label}
          </button>
        ) : null}
        {current < stages.length - 1 ? (
          <button type="button" className="button primary" onClick={() => { go(current + 1, true); }}>
            다음 단계: {stages[current + 1].label}
          </button>
        ) : null}
      </div>
    </>
  );
}
