import { NextRequest, NextResponse } from "next/server";

export async function GET(req: NextRequest, ctx: { params: Promise<{ id: string }> }) {
  const { id } = await ctx.params;
  return NextResponse.json({ id });
}

export async function DELETE(req: NextRequest, ctx: { params: Promise<{ id: string }> }) {
  return new NextResponse(null, { status: 204 });
}
