import type { Metadata } from "next";
import type { ReactNode } from "react";
import { suit } from "./fonts";
import "./globals.css";

export const metadata: Metadata = {
  title: "unfolding",
  description: "내 코드로 배우는 개발 학습 환경",
};

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="ko" className={suit.variable}>
      <body>{children}</body>
    </html>
  );
}
