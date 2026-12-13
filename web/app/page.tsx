"use client";

import { useEffect, useState } from "react";
import "./globals.css";

type NoteImage = { id: string; name: string; dataUrl: string };
type Note = {
  id: string;
  title: string;
  summary: string;
  summaryStatus: string;
  body: string;
  images: NoteImage[];
  createdAt: string;
  updatedAt: string;
};

export default function Page() {
  const [notes, setNotes] = useState<Note[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [navOpen, setNavOpen] = useState(false);
  const [modalOpen, setModalOpen] = useState(false);
  const [toast, setToast] = useState("");

  const active = notes.find((note) => note.id === activeId) ?? null;
  const filtered = notes.filter((note) =>
    `${note.title} ${note.summary} ${note.body}`.toLowerCase().includes(search.toLowerCase()),
  );

  async function loadNotes() {
    const response = await fetch("/api/notes", { cache: "no-store" });
    if (!response.ok) throw new Error("Não foi possível carregar as notas");
    setNotes(await response.json());
  }

  async function saveNotes(next: Note[]) {
    setNotes(next);
    await fetch("/api/notes", {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(next),
    }).catch(() => showToast("Erro ao salvar"));
  }

  function showToast(message: string) {
    setToast(message);
    window.setTimeout(() => setToast(""), 2200);
  }

  function createNote() {
    const now = new Date().toISOString();
    const note: Note = {
      id: crypto.randomUUID(),
      title: "",
      summary: "",
      summaryStatus: "",
      body: "",
      images: [],
      createdAt: now,
      updatedAt: now,
    };
    const next = [note, ...notes];
    setActiveId(note.id);
    setModalOpen(true);
    void saveNotes(next);
  }

  function updateActive(key: "title" | "summary" | "body", value: string) {
    if (!active) return;
    const next = notes.map((note) =>
      note.id === active.id
        ? { ...note, [key]: value, updatedAt: new Date().toISOString() }
        : note,
    );
    void saveNotes(next);
  }

  function deleteActive() {
    if (!active || !window.confirm("Excluir esta nota?")) return;
    const next = notes.filter((note) => note.id !== active.id);
    setModalOpen(false);
    setActiveId(null);
    void saveNotes(next);
  }

  useEffect(() => {
    void loadNotes().catch((error) => showToast(error.message));
    const timer = window.setInterval(() => {
      void loadNotes().catch(() => undefined);
    }, 1500);
    return () => window.clearInterval(timer);
  }, []);

  return (
    <>
      <header className="topbar">
        <button className="menu" onClick={() => setNavOpen((open) => !open)}>☰</button>
        <div className="brand"><div className="brand-mark">N</div><span>Notas</span></div>
        <div className="search">
          <span>⌕</span>
          <input value={search} onChange={(event) => setSearch(event.target.value)} placeholder="Pesquisar" />
        </div>
        <div />
        <button className="avatar" title="Conta" />
      </header>

      <nav className={`nav ${navOpen ? "open" : ""}`}>
        <button className="nav-item active" onClick={() => setSearch("")}>
          <span className="nav-icon">◉</span><span>Notas</span>
        </button>
        <button className="nav-item" onClick={createNote}>
          <span className="nav-icon">＋</span><span>Nova nota</span>
        </button>
      </nav>

      <main className="content">
        <div className="composer" onClick={createNote}>Criar uma nota…</div>
        {filtered.length === 0 ? (
          <div className="empty">
            <div style={{ fontSize: 96, opacity: 0.45 }}>▣</div>
            <div>As notas que você adicionar aparecerão aqui</div>
          </div>
        ) : (
          <div className="cards">
            {filtered.map((note) => (
              <article
                className="card"
                key={note.id}
                onClick={() => {
                  setActiveId(note.id);
                  setModalOpen(true);
                }}
              >
                {note.images[0] && (
                  // eslint-disable-next-line @next/next/no-img-element
                  <img className="card-image" src={note.images[0].dataUrl} alt="" />
                )}
                <div className="card-content">
                  {note.title && <div className="card-title">{note.title}</div>}
                  {note.summaryStatus && <div className="card-text">{note.summaryStatus}</div>}
                  {note.summary && <div className="card-text">{note.summary}</div>}
                  {note.body && <div className="card-text">{note.body}</div>}
                </div>
              </article>
            ))}
          </div>
        )}
      </main>

      {modalOpen && active && (
        <div className="overlay open" onMouseDown={(event) => {
          if (event.target === event.currentTarget) setModalOpen(false);
        }}>
          <div className="modal">
            <input
              className="modal-title"
              value={active.title}
              placeholder="Título"
              onChange={(event) => updateActive("title", event.target.value)}
            />
            <textarea
              className="modal-summary"
              value={active.summary}
              placeholder="Resumo"
              onChange={(event) => updateActive("summary", event.target.value)}
            />
            <textarea
              className="modal-body"
              value={active.body}
              placeholder="Criar uma nota…"
              onChange={(event) => updateActive("body", event.target.value)}
            />
            {active.images.map((image) => (
              // eslint-disable-next-line @next/next/no-img-element
              <img className="modal-image" key={image.id} src={image.dataUrl} alt="" />
            ))}
            <div className="modal-actions">
              <button className="delete" onClick={deleteActive}>Excluir</button>
              <button onClick={() => setModalOpen(false)}>Fechar</button>
            </div>
          </div>
        </div>
      )}
      <div className={`toast ${toast ? "show" : ""}`}>{toast}</div>
    </>
  );
}
