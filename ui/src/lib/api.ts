// Bridge to the Rust side (Tauri commands in src-tauri/src/main.rs). Falls back
// to an in-memory mock when opened in a normal browser, so the UI can be
// previewed with `npm run dev`.

export type RelocateMode = "focus" | "maximized" | "fullscreen" | "off"

export type Task = {
  id: string
  title: string
  course: string
  due: string // local time, "YYYY-MM-DDTHH:mm"
  done: boolean
  done_by: string | null
  done_at: string | null
  notes: string
  lms: boolean
  link: string | null
  snooze_until?: string | null
  /** Left the LMS Timeline before the deadline, maybe because it's submitted. */
  lms_gone?: boolean
}

export type Settings = {
  show_done: boolean
  collapsed: boolean
  topmost: boolean
  relocate_mode: RelocateMode
  autostart: boolean
  lms_connected: boolean
  lms_last_sync: string | null
  lms_last_error: string | null
  ext_last_sync: string | null
}

export type AppState = {
  tasks: Task[]
  settings: Settings
  courses: string[]
  /** The last tick or deletion, if it can be taken back. */
  undo: { id: number; label: string } | null
  /** Something you should know about, shown at the top. */
  problem: { text: string; action: "open_lms_login" | null } | null
}
export type TaskInput = { title: string; course: string; due: string; notes: string }
export type SyncResult = { ok: boolean; message: string }
export type UiEvent = { openAdd?: boolean; openLms?: boolean }

export interface Api {
  get_state(): Promise<AppState>
  add_task(t: TaskInput): Promise<AppState>
  update_task(id: string, t: TaskInput): Promise<AppState>
  toggle_done(id: string): Promise<AppState>
  delete_task(id: string): Promise<AppState>
  clear_completed(): Promise<AppState>
  undo(): Promise<AppState>
  open_in_lms(id: string): Promise<void>
  set_setting(name: keyof Settings, value: boolean | string): Promise<AppState>
  lms_connect(url: string): Promise<SyncResult>
  lms_sync(): Promise<SyncResult>
  lms_disconnect(): Promise<AppState>
  open_lms_export_page(): Promise<void>
  open_lms_login(): Promise<void>
  hide(): Promise<void>
  quit(): Promise<void>
  set_size(height: number): Promise<void>
  set_min_height(height: number): Promise<void>
  note_click(): Promise<void>
}

type Invoke = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>

declare global {
  interface Window {
    __TAURI__?: { core: { invoke: Invoke } }
    __tugasPush?: (s: AppState, ev?: UiEvent) => void
  }
}

export function getApi(): Api {
  const invoke = window.__TAURI__?.core.invoke
  if (!invoke) return mockApi()
  return {
    get_state: () => invoke("get_state"),
    add_task: (task) => invoke("save_task", { id: null, task }),
    update_task: (id, task) => invoke("save_task", { id, task }),
    toggle_done: (id) => invoke("toggle_done", { id }),
    delete_task: (id) => invoke("delete_task", { id }),
    clear_completed: () => invoke("clear_completed"),
    undo: () => invoke("undo"),
    open_in_lms: (id) => invoke("open_in_lms", { id }),
    set_setting: (name, value) => invoke("set_setting", { name, value }),
    lms_connect: (url) => invoke("lms_connect", { url }),
    lms_sync: () => invoke("lms_sync"),
    lms_disconnect: () => invoke("lms_disconnect"),
    open_lms_export_page: () => invoke("open_lms_export_page"),
    open_lms_login: () => invoke("open_lms_login"),
    hide: () => invoke("hide"),
    quit: () => invoke("quit"),
    set_size: (height) => invoke("set_size", { height }),
    set_min_height: (height) => invoke("set_min_height", { height }),
    note_click: () => invoke("note_click"),
  }
}

// ---------------------------------------------------------------- mock
function iso(d: Date) {
  const p = (n: number) => String(n).padStart(2, "0")
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`
}

function mockApi(): Api {
  const h = (n: number) => iso(new Date(Date.now() + n * 3600_000))
  const state: AppState = {
    tasks: [
      { id: "a", title: "Laporan Praktikum Fisika", course: "Fisika Dasar", due: h(-3), done: false, done_by: null, done_at: null, notes: "", lms: false, link: null },
      { id: "b", title: "Pengumpulan PPT Proposal Tubes Revisi", course: "PEMROGRAMAN DASAR IF-01-REG-01 [ABC]", due: h(7), done: false, done_by: null, done_at: null, notes: "Upload PPT revisi, format PDF", lms: true, link: "https://lms.telkomuniversity.ac.id/" },
      { id: "c", title: "Tugas 3 Kalkulus", course: "Kalkulus I", due: h(52), done: false, done_by: null, done_at: null, notes: "", lms: false, link: null },
      { id: "d", title: "Tubes Pemrograman Dasar", course: "PEMROGRAMAN DASAR IF-01-REG-01 [ABC]", due: h(24 * 20), done: false, done_by: null, done_at: null, notes: "", lms: true, link: "https://lms.telkomuniversity.ac.id/" },
      { id: "e", title: "Quiz Basis Data", course: "Basis Data", due: h(-20), done: true, done_by: "lms", done_at: h(-22), notes: "", lms: true, link: null },
    ],
    settings: {
      show_done: false, collapsed: false, topmost: true, relocate_mode: "focus", autostart: true,
      lms_connected: true, lms_last_sync: iso(new Date()), lms_last_error: null, ext_last_sync: iso(new Date()),
    },
    courses: ["Fisika Dasar", "Kalkulus I", "Basis Data"],
    undo: null,
    problem: { text: "Log in to the LMS so your tugas stay up to date.", action: "open_lms_login" },
  }
  let before: Task[] = []
  let undoId = 0
  const canUndo = (label: string) => {
    before = structuredClone(state.tasks)
    state.undo = { id: ++undoId, label }
  }
  const snap = async () => structuredClone(state)
  const find = (id: string) => state.tasks.find((t) => t.id === id)!
  const noop = async () => {}
  return {
    get_state: snap,
    add_task: async (t) => {
      state.tasks.push({ ...t, id: crypto.randomUUID(), done: false, done_by: null, done_at: null, lms: false, link: null })
      return snap()
    },
    update_task: async (id, t) => (Object.assign(find(id), t), snap()),
    toggle_done: async (id) => {
      const t = find(id)
      canUndo(`${t.done ? "Not done" : "Done"}: ${t.title}`)
      t.done = !t.done
      t.done_by = t.done ? "you" : null
      t.done_at = t.done ? iso(new Date()) : null
      return snap()
    },
    undo: async () => ((state.tasks = before), (state.undo = null), snap()),
    delete_task: async (id) => (canUndo(`Deleted: ${find(id).title}`), (state.tasks = state.tasks.filter((t) => t.id !== id)), snap()),
    clear_completed: async () => (canUndo("Cleared completed"), (state.tasks = state.tasks.filter((t) => !t.done)), snap()),
    open_in_lms: noop,
    set_setting: async (name, value) => (((state.settings as Record<string, unknown>)[name] = value), snap()),
    lms_connect: async () => ({ ok: true, message: "Synced ✓ (preview)" }),
    lms_sync: async () => ({ ok: true, message: "Synced ✓ (preview)" }),
    lms_disconnect: async () => ((state.settings.lms_connected = false), snap()),
    open_lms_export_page: noop,
    open_lms_login: noop,
    hide: noop,
    quit: noop,
    set_size: noop,
    set_min_height: noop,
    note_click: noop,
  }
}
