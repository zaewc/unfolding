import type { ReviewItem } from "@/entities/analysis-review";

export type InputKind = "rename" | "merge" | "wrong";

export const SECTION = { feature: "기능", technology: "기술" } as const;
export const STATUS: Record<ReviewItem["status"], string> = {
  candidate: "확인 전", accepted: "맞다고 확인함", hidden: "보지 않기로 함", wrong: "아니라고 표시함",
};
export const WHY: Record<ReviewItem["evidence"], string | null> = {
  direct: null,
  partial: "코드 근거가 일부뿐이에요. 직접 확인해 주세요.",
  insufficient: "코드 근거가 거의 없어요. 정말 쓰는 것인지 확인이 필요해요.",
};
export const LABEL: Record<InputKind, string> = { rename: "이름 바꾸기", merge: "다른 항목과 합치기", wrong: "아니에요" };
export const HELP: Record<InputKind, string> = {
  rename: "화면과 학습 경로에서 쓸 이름을 바꿉니다. 분석이 붙인 이름은 기록으로 남고, 코드 근거는 그대로예요.",
  merge: "같은 것을 둘로 나눠 찾았다면 하나로 합쳐요. 합친 항목의 코드 근거는 대상 항목에 모입니다.",
  wrong: "이 항목은 코드와 맞지 않아요. 이유를 적어 두면 나중에 다시 볼 때 도움이 됩니다. 학습 경로에는 쓰이지 않아요.",
};
export const ATTENTION_ORDER = { insufficient: 0, partial: 1, direct: 2 } as const;
export const triggerId = (id: string, input: InputKind) => `open-${input}-${id}`;
export const titleId = (id: string) => `title-${id}`;
export const LINK = "cursor-pointer border-0 bg-transparent p-0 font-[inherit] text-primary underline underline-offset-2 disabled:cursor-default disabled:no-underline disabled:opacity-60";
