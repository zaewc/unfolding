export function GET() {
  return new Response("unfolding\n", {
    headers: { "Content-Type": "text/plain; charset=utf-8" },
  });
}
