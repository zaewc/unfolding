"use client";

import { useFormStatus } from "react-dom";

// Disabled while the request runs so a double click sends one request.
export function SubmitButton({ label, busy, primary = false }: { label: string; busy: string; primary?: boolean }) {
  const { pending } = useFormStatus();
  return (
    <button className={primary ? "button primary" : "button"} type="submit" disabled={pending}>
      {pending ? busy : label}
    </button>
  );
}
