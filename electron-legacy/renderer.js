const DB_NAME = "notas-printscreen";
const DB_VERSION = 1;
const DB_STORE = "app-data";
const $ = (selector) => document.querySelector(selector);
const ui = {
  newNote: $("#new-note"), emptyNewNote: $("#empty-new-note"), list: $("#note-list"), count: $("#note-count"), search: $("#search"),
  title: $("#note-title"), summary: $("#note-summary"), summaryStatus: $("#summary-status"), body: $("#note-body"), date: $("#note-date"), breadcrumb: $("#breadcrumb-title"),
  status: $("#save-status"), statusLabel: $("#save-label"), delete: $("#delete-note"), editor: $("#editor-view"), empty: $("#empty-view"),
  screenshotsSection: $("#screenshots-section"), screenshots: $("#screenshots"), screenshotCount: $("#screenshot-count"), words: $("#word-count"),
  dialog: $("#image-dialog"), dialogImage: $("#dialog-image"), closeImage: $("#close-image"), toast: $("#toast")
};
let db;
let dbReady = false;
let notes = [];
let activeId = null;
let saveTimer;
let toastTimer;
let saveQueue = Promise.resolve();
const pendingScreenshots = [];

function openDatabase() {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(DB_NAME, DB_VERSION);
    request.onupgradeneeded = () => request.result.createObjectStore(DB_STORE);
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}
function readNotes() {
  return new Promise((resolve, reject) => {
    const request = db.transaction(DB_STORE, "readonly").objectStore(DB_STORE).get("notes");
    request.onsuccess = () => resolve(Array.isArray(request.result) ? request.result : []);
    request.onerror = () => reject(request.error);
  });
}
function persistNotes() {
  const snapshot = structuredClone(notes);
  saveQueue = saveQueue.then(() => new Promise((resolve, reject) => {
    const transaction = db.transaction(DB_STORE, "readwrite");
    transaction.objectStore(DB_STORE).put(snapshot, "notes");
    transaction.oncomplete = resolve;
    transaction.onerror = () => reject(transaction.error);
    transaction.onabort = () => reject(transaction.error || new Error("A gravação foi cancelada."));
  })).then(() => {
    ui.status.classList.remove("saving", "error");
    ui.statusLabel.textContent = "Salvo";
  }).catch((error) => {
    console.error("Não foi possível salvar as notas.", error);
    ui.status.classList.remove("saving");
    ui.status.classList.add("error");
    ui.statusLabel.textContent = "Erro ao salvar";
  });
  return saveQueue;
}
function newNoteData() {
  const now = new Date().toISOString();
  return { id: crypto.randomUUID(), title: "", summary: "", summaryStatus: "", body: "", images: [], createdAt: now, updatedAt: now };
}
function currentNote() { return notes.find((note) => note.id === activeId) || null; }
function displayTitle(note) { return note.title.trim() || "Sem título"; }
function formatDate(value) {
  return new Intl.DateTimeFormat("pt-BR", { day: "numeric", month: "short", year: "numeric" }).format(new Date(value));
}
function renderList() {
  const query = ui.search.value.trim().toLocaleLowerCase("pt-BR");
  const visible = [...notes].sort((a, b) => b.updatedAt.localeCompare(a.updatedAt)).filter((note) =>
    `${note.title} ${note.summary || ""} ${note.body}`.toLocaleLowerCase("pt-BR").includes(query));
  ui.count.textContent = String(notes.length);
  ui.list.replaceChildren();
  for (const note of visible) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = `note-card${note.id === activeId ? " active" : ""}`;
    const title = document.createElement("div");
    title.className = "note-card-title";
    title.textContent = displayTitle(note);
    const preview = document.createElement("div");
    preview.className = "note-card-preview";
    preview.textContent = note.summary?.trim() || note.body.trim() || (note.images.length ? "Captura de tela" : "Nota vazia");
    const meta = document.createElement("div");
    meta.className = "note-card-meta";
    meta.textContent = formatDate(note.updatedAt) + (note.images.length ? ` · ${note.images.length} captura(s)` : "");
    button.append(title, preview, meta);
    button.addEventListener("click", () => selectNote(note.id));
    ui.list.append(button);
  }
}
function updateWordCount(text) {
  const count = text.trim() ? text.trim().split(/\s+/).length : 0;
  ui.words.textContent = `${count} ${count === 1 ? "palavra" : "palavras"}`;
}
function renderImages(note) {
  ui.screenshots.replaceChildren();
  ui.screenshotsSection.hidden = note.images.length === 0;
  ui.screenshotCount.textContent = String(note.images.length);
  for (const image of note.images) {
    const card = document.createElement("div");
    card.className = "screenshot-card";
    const preview = document.createElement("button");
    preview.type = "button";
    preview.className = "screenshot-preview";
    preview.setAttribute("aria-label", `Ampliar captura ${image.name}`);
    const img = document.createElement("img");
    img.src = image.data;
    img.alt = image.name;
    preview.append(img);
    preview.addEventListener("click", () => { ui.dialogImage.src = image.data; ui.dialog.showModal(); });
    const remove = document.createElement("button");
    remove.type = "button";
    remove.className = "remove-screenshot";
    remove.textContent = "×";
    remove.setAttribute("aria-label", `Remover ${image.name}`);
    remove.addEventListener("click", () => {
      const current = currentNote();
      if (!current) return;
      current.images = current.images.filter((item) => item.id !== image.id);
      persistNotes(); renderEditor(); renderList();
    });
    card.append(preview, remove);
    ui.screenshots.append(card);
  }
}
function renderEditor() {
  const note = currentNote();
  ui.editor.hidden = !note;
  ui.empty.hidden = Boolean(note);
  ui.delete.disabled = !note;
  if (!note) { ui.breadcrumb.textContent = "Nenhuma nota"; return; }
  ui.title.value = note.title;
  ui.summary.value = note.summary || "";
  ui.summaryStatus.textContent = note.summaryStatus || "";
  ui.body.value = note.body;
  ui.date.textContent = `Criada em ${formatDate(note.createdAt)}`;
  ui.breadcrumb.textContent = displayTitle(note);
  renderImages(note);
  updateWordCount(note.body);
}
function selectNote(id) { activeId = id; renderList(); renderEditor(); }
function addNote() {
  if (!dbReady) return;
  const note = newNoteData();
  notes.unshift(note);
  activeId = note.id;
  persistNotes(); renderList(); renderEditor(); ui.title.focus();
}
function markChanged(field) {
  const note = currentNote();
  if (!note) return;
  note.title = ui.title.value;
  note.summary = ui.summary.value;
  note.body = ui.body.value;
  if (field === "summary") note.summaryStatus = "Resumo editado";
  note.updatedAt = new Date().toISOString();
  ui.breadcrumb.textContent = displayTitle(note);
  ui.summaryStatus.textContent = note.summaryStatus || "";
  updateWordCount(note.body);
  renderList();
  ui.status.classList.add("saving");
  ui.status.classList.remove("error");
  ui.statusLabel.textContent = "Salvando...";
  clearTimeout(saveTimer);
  saveTimer = setTimeout(persistNotes, 250);
}
function deleteNote() {
  const note = currentNote();
  if (!note || !window.confirm(`Excluir “${displayTitle(note)}”? Esta ação não pode ser desfeita.`)) return;
  notes = notes.filter((item) => item.id !== note.id);
  activeId = [...notes].sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))[0]?.id || null;
  persistNotes(); renderList(); renderEditor();
}
function showToast(message) {
  ui.toast.textContent = message;
  ui.toast.classList.add("visible");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => ui.toast.classList.remove("visible"), 3200);
}
async function analyzeScreenshotForNote(noteId, data) {
  try {
    const text = await window.notesDesktop.analyzeScreenshot(data);
    const note = notes.find((item) => item.id === noteId);
    if (!note) return;
    const result = summarizeOcrText(text);
    if (result.title && (!note.title.trim() || note.title.startsWith("Captura de tela -"))) note.title = result.title;
    const userEditedSummary = note.summaryStatus === "Resumo editado";
    const summaryWasPending = note.summaryStatus === "Lendo texto do print localmente…";
    if (!userEditedSummary && (summaryWasPending || !note.summary?.trim())) note.summary = result.summary;
    note.summaryStatus = userEditedSummary
      ? "Resumo editado"
      : summaryWasPending || !note.summary?.trim()
        ? result.recognized ? "Gerado localmente a partir do texto reconhecido" : "Imagem salva sem texto legível"
        : note.summaryStatus;
    note.updatedAt = new Date().toISOString();
    persistNotes(); renderList();
    if (activeId === noteId) renderEditor();
    showToast(result.recognized ? "Título e resumo atualizados pelo print" : "Print salvo; não havia texto legível para resumir");
  } catch (error) {
    console.error("Não foi possível extrair texto da captura.", error);
    const note = notes.find((item) => item.id === noteId);
    if (!note) return;
    const userEditedSummary = note.summaryStatus === "Resumo editado";
    if (!note.summary?.trim() && !userEditedSummary) note.summary = "Não foi possível ler o texto do print. A imagem continua salva e o resumo pode ser escrito manualmente.";
    if (!userEditedSummary) note.summaryStatus = "Falha na leitura local do print";
    persistNotes(); renderList();
    if (activeId === noteId) renderEditor();
    showToast("Print salvo; não foi possível ler o texto");
  }
}function addCapturedScreenshot(data) {
  if (notes.some((note) => note.images.some((image) => image.data === data))) return;
  const note = newNoteData();
  const time = new Intl.DateTimeFormat("pt-BR", { day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit" }).format(new Date());
  note.title = `Captura de tela - ${time}`;
  note.summaryStatus = "Lendo texto do print localmente…";
  note.images.push({ id: crypto.randomUUID(), name: `captura-${time}`, data });
  notes.unshift(note);
  activeId = note.id;
  persistNotes(); renderList(); renderEditor();
  showToast("Print salvo; preparando título e resumo");
  analyzeScreenshotForNote(note.id, data);
}
function receiveScreenshot(data) {
  if (typeof data !== "string" || !data.startsWith("data:image/")) return;
  if (!dbReady) { pendingScreenshots.push(data); return; }
  addCapturedScreenshot(data);
}
function addScreenshot(file) {
  const noteId = activeId;
  if (!noteId || !file.type.startsWith("image/")) return;
  const reader = new FileReader();
  reader.onerror = () => console.error("Não foi possível ler a imagem colada.", reader.error);
  reader.onload = () => {
    if (typeof reader.result !== "string") return;
    if (notes.some((item) => item.images.some((image) => image.data === reader.result))) return;
    const note = notes.find((item) => item.id === noteId);
    if (!note) return;
    note.images.push({ id: crypto.randomUUID(), name: file.name || `captura-${note.images.length + 1}`, data: reader.result });
    if (!note.summary?.trim()) note.summaryStatus = "Lendo texto do print localmente…";
    note.updatedAt = new Date().toISOString();
    persistNotes(); renderList();
    if (activeId === noteId) renderEditor();
    analyzeScreenshotForNote(noteId, reader.result);
  };
  reader.readAsDataURL(file);
}

window.notesDesktop?.onScreenshotCaptured(receiveScreenshot);
ui.newNote.addEventListener("click", addNote);
ui.emptyNewNote.addEventListener("click", addNote);
ui.delete.addEventListener("click", deleteNote);
ui.title.addEventListener("input", () => markChanged("title"));
ui.summary.addEventListener("input", () => markChanged("summary"));
ui.body.addEventListener("input", () => markChanged("body"));
ui.search.addEventListener("input", renderList);
ui.closeImage.addEventListener("click", () => ui.dialog.close());
ui.dialog.addEventListener("click", (event) => { if (event.target === ui.dialog) ui.dialog.close(); });
document.addEventListener("paste", (event) => {
  const item = [...(event.clipboardData?.items || [])].find((entry) => entry.type.startsWith("image/"));
  if (!item) return;
  const file = item.getAsFile();
  if (!file) return;
  event.preventDefault();
  addScreenshot(file);
});
document.addEventListener("keydown", (event) => {
  if (!(event.ctrlKey || event.metaKey)) return;
  const key = event.key.toLowerCase();
  if (key === "n") { event.preventDefault(); addNote(); }
  if (key === "k") { event.preventDefault(); ui.search.focus(); }
  if (key === "s") { event.preventDefault(); clearTimeout(saveTimer); persistNotes(); }
});
async function initialize() {
  try {
    db = await openDatabase();
    notes = await readNotes();
    dbReady = true;
    ui.newNote.disabled = false;
    ui.emptyNewNote.disabled = false;
    activeId = [...notes].sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))[0]?.id || null;
    renderList(); renderEditor();
    for (const data of pendingScreenshots.splice(0)) addCapturedScreenshot(data);
  } catch (error) {
    console.error("Não foi possível abrir o armazenamento local.", error);
    ui.status.classList.add("error");
    ui.statusLabel.textContent = "Erro ao abrir notas";
  }
}
initialize();


