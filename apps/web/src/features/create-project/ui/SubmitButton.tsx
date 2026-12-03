"use client";

import { useFormStatus } from "react-dom";

// Disabled while the request runs so a double click sends one creation request.
export function SubmitButton() {
  const { pending } = useFormStatus();
  return (
    <button className="button primary" type="submit" disabled={pending} aria-disabled={pending}>
      {pending ? "프로젝트를 만드는 중…" : "이 저장소로 프로젝트 만들기"}
    </button>
  );
}
