export async function load() {
  const m = await import("./lib/format");
  return m.fmt;
}
