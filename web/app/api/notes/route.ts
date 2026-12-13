import { NextResponse } from "next/server";
import { loadNotes, saveNotes, type Note } from "../../../lib/notes";

export const dynamic = "force-dynamic";

export async function GET(request: Request) {
  return NextResponse.json(await loadNotes());
}

export async function PUT(request: Request) {
  const notes = (await request.json()) as Note[];
  if (!Array.isArray(notes)) {
    return NextResponse.json({ error: "Formato inválido" }, { status: 400 });
  }
  await saveNotes(notes);
  return NextResponse.json({ ok: true });
}
