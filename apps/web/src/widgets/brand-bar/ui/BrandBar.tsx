import Link from "next/link";
import type { ReactNode } from "react";

export function BrandBar({ children }: { children?: ReactNode }) {
  return (
    <header className="brandbar">
      <div className="brandbar-inner">
        <Link className="brand" href="/">
          <picture>
            <source media="(prefers-color-scheme: dark)" srcSet="/logo-wordmark.png" />
            <img src="/logo-wordmark-dark.png" width={136} height={30} alt="unfolding" />
          </picture>
        </Link>
        {children}
      </div>
    </header>
  );
}
