import { NextResponse } from "next/server";
import { addCapture, authorized } from "../../../lib/notes";

export const dynamic = "force-dynamic";

type CaptureRequest = {
  dataUrl: string;
  title?: string;
  summary?: string;
  ocrText?: string;
};

export async function POST(request: Request) {
  if (!authorized(request)) {
    return NextResponse.json({ error: "Não autorizado" }, { status: 401 });
  }

  const body = (await request.json()) as CaptureRequest;
  if (!body.dataUrl?.startsWith("data:image/")) {
    return NextResponse.json({ error: "Captura inválida" }, { status: 400 });
  }

  const now = new Date().toISOString();
  const note = {
    id: crypto.randomUUID(),
    title: body.title?.trim() || `Captura de tela - ${new Date().toLocaleString("pt-BR")}`,
    summary: body.summary?.trim() || "",
    summaryStatus: body.summary ? "" : "Texto extraído localmente pelo plugin",
    body: body.ocrText?.trim() || "",
    images: [{
      id: crypto.randomUUID(),
      name: "captura",
      dataUrl: body.dataUrl,
    }],
    createdAt: now,
    updatedAt: now,
  };

  await addCapture(note);
  return NextResponse.json({ note }, { status: 201 });
}
