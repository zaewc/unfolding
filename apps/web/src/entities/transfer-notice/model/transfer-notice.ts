// TEMPORARY until #101 fixes the final wording. Source: docs/security/developer-data-privacy.md
// ("고지문 개요", "JEB 보관·학습", "프로젝트 단위 코드 전송 동의 설계 (#558)").
// Any change to TRANSFER_NOTICE needs TRANSFER_NOTICE_VERSION + 1; the test pins the pair.

/** The `notice_version` of the text below: an integer from 1. */
export const TRANSFER_NOTICE_VERSION = 4;

export const TRANSFER_NOTICE = {
  title: "외부 AI로 코드 전송 (선택)",
  items: [
    {
      id: "data",
      term: "보내는 데이터",
      text: "저장소의 파일 경로와 코드 내용, 파일 사이의 참조 관계, 코드에서 만든 요약과 기능 이름입니다. 비밀값, 이메일, 전화번호, 주민등록번호 형식은 찾아서 가리지만 빠뜨릴 수 있습니다. 사람 이름, 주소, 저장소 URL, 경로에 든 사용자 이름은 가리지 못해 그대로 전송될 수 있습니다.",
    },
    {
      id: "purpose",
      term: "목적",
      text: "저장소에서 기능과 기술을 찾는 데 씁니다. 이와 별도로 공급자가 성능 통계와 부적절 콘텐츠 감지에 사용할 수 있습니다.",
    },
    {
      id: "recipient",
      term: "받는 곳",
      text: "AI 공급자 JEB입니다. 처리 위치와 재위탁 여부는 아직 확정해 안내하지 못했습니다.",
    },
    {
      id: "retention",
      term: "보관 기간",
      text: "공급자 안내상 입력과 출력은 30일 안에 삭제됩니다. 이 기간은 unfolding이 보장하지 않습니다. 삭제 전에는 공급자의 서버 관리자가 열람할 수 있고, 더 이른 삭제는 공급자에 별도로 요청해야 합니다. unfolding은 분석 작업이 끝나면 저장소 원본을 지우지만, 작업이 비정상 종료되면 더 남을 수 있습니다. 분석 결과는 연결 해제나 프로젝트 삭제로 접근을 막은 뒤 5일 안에 지우는 것이 목표이며, 백업에는 더 오래 남을 수 있습니다.",
    },
    {
      id: "refusal",
      term: "동의하지 않을 권리",
      text: "동의하지 않아도 프로젝트를 만들 수 있습니다. 다만 외부 AI를 쓰는 분석 단계는 실행되지 않습니다.",
    },
    {
      id: "withdrawal",
      term: "철회와 그 결과",
      text: "철회하면 그 뒤에 시작하는 분석 단계부터 코드를 보내지 않습니다. 이미 시작된 단계의 전송은 끝까지 진행될 수 있고, 이미 보낸 코드를 공급자가 삭제한다고 약속할 수 없습니다. 철회는 언제든 할 수 있습니다. 설정 화면에서 철회하면 모든 프로젝트에, 프로젝트의 “코드 전송 동의” 화면에서 철회하면 그 프로젝트에만 적용됩니다.",
    },
  ],
  /** Asked per project. */
  consent: "저장소 코드를 외부 AI 공급자 JEB에 보내는 데 동의합니다",
  /** Asked once per user; code is sent only for projects that also have their own consent. */
  userConsent:
    "내가 프로젝트마다 따로 동의한 저장소의 코드를 외부 AI 공급자 JEB에 보내는 데 동의합니다",
  age: "만 14세 이상입니다",
} as const;

/** Shown only while the box is disabled, so nobody consents to it: not part of the versioned text. */
export const TRANSFER_UNAVAILABLE = {
  status:
    "준비 중입니다. 지금은 동의를 받지 않으며, 프로젝트를 만들어도 코드를 외부 AI로 보내지 않습니다. 아래는 임시 안내이고 동의를 받기 전에 바뀔 수 있습니다.",
  label: "준비 중 · 지금은 동의할 수 없습니다",
} as const;
