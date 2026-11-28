import { fmt } from "./lib/format";
import { lib } from "./lib";
import React from "react";
export function main() {
  return fmt(lib) + React.version;
}
