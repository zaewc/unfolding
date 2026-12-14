// Same shape as shared/api isUuid; repeated because node --test cannot resolve "@/".
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

type Query = string | string[] | undefined;

export type CreationResult = "created" | "existing" | "reactivated";

/** What the create call said. The page confirms it against GET /projects/{id} first. */
export const RESULT_COPY: Record<CreationResult, { title: string; body: string }> = {
  created: {
    title: "프로젝트를 만들었습니다",
    body: "이 저장소와 브랜치가 프로젝트로 저장되었습니다.",
  },
  existing: {
    title: "이미 있는 프로젝트입니다",
    body: "같은 저장소와 브랜치의 프로젝트가 이미 있어 새로 만들지 않고 그대로 이어갑니다.",
  },
  reactivated: {
    title: "프로젝트를 다시 연결했습니다",
    body: "이전에 연결이 멈췄던 프로젝트일 수 있습니다. 이전 분석 결과는 유효하지 않을 수 있어 다시 분석해야 합니다.",
  },
};

export function readResult(value: Query): CreationResult | null {
  return typeof value === "string" && Object.hasOwn(RESULT_COPY, value) ? (value as CreationResult) : null;
}

export function readProjectId(value: Query): string | null {
  return typeof value === "string" && UUID.test(value) ? value : null;
}
