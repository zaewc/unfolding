"use client";
import { useEffect } from "react";

// Return target: focus the visible row of #focus-<id>. The wide axis and the narrow list render the same
// entry twice (one hidden by CSS), so a plain anchor could land on the hidden copy.
export function ReturnFocus() {
  useEffect(() => {
    const id = location.hash.startsWith("#focus-") ? location.hash.slice(7) : "";
    const rows = id ? document.querySelectorAll<HTMLElement>(`[data-entry="${CSS.escape(id)}"]`) : [];
    [...rows].find((el) => el.offsetParent !== null)?.focus();
  }, []);
  return null;
}
