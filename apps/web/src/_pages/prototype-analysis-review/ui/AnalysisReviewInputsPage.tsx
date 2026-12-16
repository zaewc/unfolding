import { connection } from "next/server";
import { ContextBar, pickState, requirePrototype, Sha, StateSwitcher } from "@/shared/prototype";
import { snapshot, STATES } from "../model/inputs";
import { ReviewInputs } from "./ReviewInputs";

const BASE = "/prototype/analysis-review";

export async function AnalysisReviewInputsPage({ searchParams }: { searchParams: Promise<Record<string, string | string[] | undefined>> }) {
  await connection();
  requirePrototype();
  const state = pickState((await searchParams).state, STATES.map((s) => s.slug));
  return (
    <>
      <ContextBar>
        <span>sample-shop · 분석 결과 확인</span>
        <Sha sha={snapshot.targetSha} />
        <span>저장은 이 화면 안에서만 반영 · 서버에 보내지 않음</span>
      </ContextBar>
      <main>
        <h1>분석 결과 확인</h1>
        <p className="max-w-xl">
          분석이 저장소에서 찾은 기능과 기술이에요. 코드와 맞는지 확인해 주세요. <strong>맞다고 확인한 항목만 학습 경로에 쓰입니다.</strong>
        </p>
        <p className="note">내가 고친 내용은 코드 사실이 아닌 메모로 저장되고, 다시 분석해도 유지됩니다.</p>
        <ReviewInputs key={state ?? ""} state={state} />
        <details className="my-8">
          <summary className="cursor-pointer note">검토용 상태 전환 (오류 문구 확인)</summary>
          <StateSwitcher base={BASE} states={STATES} current={state} />
        </details>
      </main>
    </>
  );
}
