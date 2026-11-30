import localFont from "next/font/local";

export const suit = localFont({
  src: [
    { path: "../../../../fonts/SUIT-Thin.otf", weight: "100", style: "normal" },
    { path: "../../../../fonts/SUIT-ExtraLight.otf", weight: "200", style: "normal" },
    { path: "../../../../fonts/SUIT-Light.otf", weight: "300", style: "normal" },
    { path: "../../../../fonts/SUIT-Regular.otf", weight: "400", style: "normal" },
    { path: "../../../../fonts/SUIT-Medium.otf", weight: "500", style: "normal" },
    { path: "../../../../fonts/SUIT-SemiBold.otf", weight: "600", style: "normal" },
    { path: "../../../../fonts/SUIT-Bold.otf", weight: "700", style: "normal" },
    { path: "../../../../fonts/SUIT-ExtraBold.otf", weight: "800", style: "normal" },
    { path: "../../../../fonts/SUIT-Heavy.otf", weight: "900", style: "normal" },
  ],
  variable: "--font-suit",
  display: "swap",
  preload: false,
  fallback: ["system-ui", "sans-serif"],
});
