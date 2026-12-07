"use client";

import { useSearchParams } from "next/navigation";
import { useEffect, useRef } from "react";

// Same-page replace navigation can unmount the control that had focus (start/end trace, step links
// at the ends); the browser then drops focus to <body>. Move it to a stable target instead.
// Only a query change triggers it, so focus is never taken on arrival.
export function FocusRescue({ target }: { target: string }) {
  const query = useSearchParams().toString();
  const last = useRef(query);
  useEffect(() => {
    if (last.current === query) {return;}
    last.current = query;
    if (!document.activeElement || document.activeElement === document.body) {document.getElementById(target)?.focus();}
  }, [query, target]);
  return null;
}
