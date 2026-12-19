"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { type Override, type ReviewItem, type ReviewScreen, applyOverrides, validateOverride } from "@/entities/analysis-review";
import { ATTENTION_ORDER, type InputKind, SECTION, titleId, triggerId } from "../model/copy";
import { InputForm } from "./InputForm";
import { type QuickCommand, ReviewRow } from "./ReviewRow";

const SCREEN_COPY = {
  loading: { title: "분석 결과를 불러오는 중", body: "로그인 상태와 분석 결과를 확인하고 있습니다." },
  "not-connected": { title: "아직 게시된 분석 결과가 없습니다", body: "저장소는 연결되어 있습니다. 분석이 끝나 결과가 게시되면 기능·기술 후보가 여기에 나타납니다. 후보가 없다는 뜻은 아닙니다." },
  error: { title: "분석 결과를 불러오지 못했습니다", body: "로그인 상태 또는 분석 결과를 확인하지 못했습니다. 잠시 뒤 다시 시도해 주세요." },
} as const;

export type CommandResult = "saved" | "invalid" | "error";

const FAILED: Record<Exclude<CommandResult, "saved">, string> = {
  invalid: "저장하지 않았습니다. 이 항목은 현재 분석 결과에서 판정할 수 없습니다. 새로고침한 뒤 다시 확인해 주세요.",
  error: "판정을 저장하지 못했습니다. 잠시 뒤 다시 시도해 주세요.",
};

const QUICK_MESSAGE: Record<QuickCommand, (name: string) => string> = {
  accept: (name) => `'${name}' 항목을 맞다고 확인했어요.`,
  hide: (name) => `'${name}' 항목을 목록에서 보지 않기로 했어요.`,
  restore: (name) => `'${name}' 항목을 확인 전으로 되돌렸어요.`,
};

export function AnalysisReview({ screen, retry, onCommand }: {
  screen: ReviewScreen;
  retry?: () => void;
  onCommand?: (override: Override) => Promise<CommandResult>;
}) {
  const router = useRouter();
  const [pending, startTransition] = useTransition();
  const [open, setOpen] = useState<{ id: string; input: InputKind } | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [refused, setRefused] = useState(false);
  // Rows already hidden or wrong when the page loaded go last. Fixed at load so a press never moves a row.
  const [settledAtLoad] = useState(() => new Set(
    screen.kind === "review"
      ? applyOverrides(screen.snapshot, screen.overrides).items.filter((i) => i.status === "hidden" || i.status === "wrong").map((i) => i.id)
      : [],
  ));

  if (screen.kind !== "review") {
    const copy = SCREEN_COPY[screen.kind];
    return (
      <main>
        <h1>분석 결과 확인</h1>
        <p>기능 · 기술 후보와 코드 근거</p>
        <section
          role={screen.kind === "error" ? "alert" : "status"}
          aria-labelledby="review-status"
          aria-busy={screen.kind === "loading" || pending}
          className="my-8 border-y border-border bg-surface px-4 py-6"
        >
          <h2 id="review-status">{copy.title}</h2>
          <p>{copy.body}</p>
          {screen.kind === "error" && (
            <button className="button" disabled={pending} onClick={() => {
              startTransition(() => {
                if (retry) {
                  retry();
                } else {
                  router.refresh();
                }
              });
            }}>
              {pending ? "다시 확인하는 중" : "다시 시도"}
            </button>
          )}
        </section>
        <Link className="button" href="/">홈으로</Link>
      </main>
    );
  }

  const { snapshot, overrides } = screen;
  const { items, orphaned } = applyOverrides(snapshot, overrides);
  const reviewed = items.filter((i) => i.status !== "candidate").length;
  const accepted = items.filter((i) => i.status === "accepted" && i.usableForPath).length;
  const toCheck = items.filter((i) => i.status === "candidate" && i.evidence !== "direct").length;

  const run = (override: Override, message: string, focusId: string, fromForm: boolean) => {
    if (!onCommand) {return;}
    startTransition(async () => {
      // A network failure rejects the action call; show it like any other failure.
      const result = await onCommand(override).catch((): CommandResult => "error");
      if (result === "saved") {
        setSaved(message);
        setFailed(null);
        setRefused(false);
        setOpen(null);
        router.refresh();
        // The pressed button may be gone after the refresh; land on the row that changed, not the page top.
        requestAnimationFrame(() => { document.getElementById(titleId(focusId))?.focus(); });
      } else if (result === "invalid" && fromForm) {
        setRefused(true);
      } else {
        setFailed(FAILED[result]);
      }
    });
  };
  const quick = (item: ReviewItem, kind: QuickCommand) => {
    const next: Override = { targetId: item.id, seenName: item.analysisName, kind };
    // Pre-check only: the API validates again against the snapshot it holds.
    if (validateOverride(snapshot, overrides, next) !== null) {
      setFailed(FAILED.invalid);
      return;
    }
    setSaved(null);
    run(next, QUICK_MESSAGE[kind](item.displayName), item.id, false);
  };
  const toggle = (item: ReviewItem, input: InputKind | null) => {
    setSaved(null);
    setFailed(null);
    setRefused(false);
    setOpen(input ? { id: item.id, input } : null);
  };
  const submitInput = (item: ReviewItem, override: Override) => {
    const target = override.kind === "merge" ? items.find((i) => i.id === override.intoId) : undefined;
    const message = override.kind === "merge"
      ? `'${item.displayName}' 항목을 '${target?.displayName ?? ""}' 항목에 합쳤어요.`
      : `'${item.displayName}' 항목의 ${override.kind === "rename" ? "새 이름을" : "'아니에요' 표시를"} 저장했어요.`;
    run(override, message, override.kind === "merge" ? override.intoId : item.id, true);
  };
  const closeForm = (item: ReviewItem, input: InputKind) => {
    setOpen(null);
    setRefused(false);
    requestAnimationFrame(() => { (document.getElementById(triggerId(item.id, input)) ?? document.getElementById(titleId(item.id)))?.focus(); });
  };

  return (
    <main>
      <h1>분석 결과 확인</h1>
      <p className="max-w-xl">
        분석이 저장소에서 찾은 기능과 기술이에요. 코드와 맞는지 확인해 주세요. <strong>맞다고 확인한 항목만 학습 경로에 쓰입니다.</strong>
      </p>
      <p className="note">commit {snapshot.targetSha.slice(0, 12)} 기준 · 내가 고친 내용은 코드 사실이 아닌 메모로 저장되고, 다시 분석해도 유지됩니다.</p>
      <section aria-labelledby="review-progress" className="mb-2 mt-6 border-y border-border bg-surface px-4 py-4">
        <h2 id="review-progress" className="m-0">{items.length}개 중 {reviewed}개 확인했어요</h2>
        <progress className="my-2 block h-2 w-full max-w-md" max={Math.max(items.length, 1)} value={reviewed} aria-labelledby="review-progress" />
        <p className="note m-0">
          {toCheck > 0 ? `근거가 약해 먼저 확인이 필요한 항목이 ${toCheck}개 있어요. 목록 위쪽에 모았습니다. ` : ""}
          맞다고 확인한 {accepted}개가 학습 경로에 쓰입니다.
        </p>
      </section>
      {orphaned.length > 0 && (
        <section role="status" aria-labelledby="orphaned" className="my-4 border-y border-border bg-surface px-4 py-4">
          <h2 id="orphaned">재분석에서 찾지 못한 항목 {orphaned.length}개</h2>
          <p>내 수정은 지우지 않고 보관했습니다. 같은 항목이 다시 발견되면 다시 적용합니다.</p>
        </section>
      )}
      <p role="status" className="note m-0 min-h-6 py-1 font-semibold">{saved ?? ""}</p>
      {failed && <p role="alert" className="problem">{failed}</p>}
      {(["feature", "technology"] as const).map((kind) => {
        const list = items.filter((i) => i.kind === kind).sort((a, b) =>
          Number(settledAtLoad.has(a.id)) - Number(settledAtLoad.has(b.id)) || ATTENTION_ORDER[a.evidence] - ATTENTION_ORDER[b.evidence]);
        return (
          <section key={kind} aria-labelledby={`review-${kind}`} className="mb-8 mt-4">
            <h2 id={`review-${kind}`}>{SECTION[kind]} 후보 {list.length}개</h2>
            {list.length === 0 ? <p className="note">확인된 {SECTION[kind]} 후보가 없습니다.</p> : (
              <ul className="m-0 grid list-none gap-4 p-0">
                {list.map((item) => {
                  const here = open?.id === item.id ? open.input : null;
                  return (
                    <ReviewRow key={item.id} item={item} pending={pending} openInput={here} onQuick={quick} onToggle={toggle}>
                      {here && (
                        <InputForm
                          key={here} item={item} input={here} items={items} snapshot={snapshot} overrides={overrides}
                          pending={pending} refused={refused}
                          onClose={() => { closeForm(item, here); }}
                          onSubmit={(override) => { submitInput(item, override); }}
                        />
                      )}
                    </ReviewRow>
                  );
                })}
              </ul>
            )}
          </section>
        );
      })}
    </main>
  );
}

export function ReviewLoading() {
  return <AnalysisReview screen={{ kind: "loading" }} />;
}

export function ReviewError({ retry }: { retry: () => void }) {
  return <AnalysisReview screen={{ kind: "error" }} retry={retry} />;
}
