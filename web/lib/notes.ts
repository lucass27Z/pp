export type NoteImage = {
  id: string;
  name: string;
  dataUrl: string;
};

export type Note = {
  id: string;
  title: string;
  summary: string;
  summaryStatus: string;
  body: string;
  images: NoteImage[];
  createdAt: string;
  updatedAt: string;
};

const memoryNotes = new Map<string, Note>();

function authHeader(request: Request): boolean {
  const token = process.env.NOTAS_API_TOKEN;
  if (!token) return true;
  const header = request.headers.get("authorization") ?? "";
  return header === `Bearer ${token}`;
}

export function authorized(request: Request): boolean {
  return authHeader(request);
}

async function redisGet(): Promise<Note[] | null> {
  const url = process.env.KV_REST_API_URL;
  const token = process.env.KV_REST_API_TOKEN;
  if (!url || !token) return null;

  const response = await fetch(`${url}/get/notas:notes`, {
    headers: { Authorization: `Bearer ${token}` },
    cache: "no-store",
  });
  if (!response.ok) throw new Error(`Storage error: ${response.status}`);
  const data = (await response.json()) as { result?: string | null };
  if (!data.result) return [];
  return JSON.parse(data.result) as Note[];
}

async function redisSet(notes: Note[]): Promise<boolean> {
  const url = process.env.KV_REST_API_URL;
  const token = process.env.KV_REST_API_TOKEN;
  if (!url || !token) return false;

  const response = await fetch(`${url}/set/notas:notes/${encodeURIComponent(JSON.stringify(notes))}`, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${token}`,
      "Content-Type": "application/json",
    },
  });
  if (!response.ok) throw new Error(`Storage error: ${response.status}`);
  return true;
}

export async function loadNotes(): Promise<Note[]> {
  const notes = await redisGet();
  if (notes) return notes;
  return [...memoryNotes.values()].sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
}

export async function saveNotes(notes: Note[]): Promise<void> {
  const saved = await redisSet(notes);
  if (saved) return;
  memoryNotes.clear();
  for (const note of notes) memoryNotes.set(note.id, note);
}

export async function addCapture(note: Note): Promise<Note[]> {
  const notes = await loadNotes();
  notes.unshift(note);
  await saveNotes(notes);
  return notes;
}
