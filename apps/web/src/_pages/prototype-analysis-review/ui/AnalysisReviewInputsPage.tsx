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
        <p className="note">내 수정은 코드 사실이 아닌 주석으로 저장되고 재분석 후에도 유지됩니다.</p>
        <ReviewInputs key={state ?? ""} state={state} />
        <StateSwitcher base={BASE} states={STATES} current={state} />
      </main>
    </>
  );
}
