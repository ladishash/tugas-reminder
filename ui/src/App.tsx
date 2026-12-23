import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react"
import {
  ChevronDownIcon,
  ChevronUpIcon,
  EllipsisIcon,
  EyeOffIcon,
  LinkIcon,
  MinusIcon,
  MonitorIcon,
  PlusIcon,
  PowerIcon,
  RefreshCwIcon,
  Trash2Icon,
  TriangleAlertIcon,
} from "lucide-react"

import { LmsDialog } from "@/components/lms-dialog"
import { TaskDialog } from "@/components/task-dialog"
import { TaskItem } from "@/components/task-item"
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Separator } from "@/components/ui/separator"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import type { Api, AppState, RelocateMode, Task, TaskInput } from "@/lib/api"
import { countdown, parseLocal, useNow } from "@/lib/time"

const MAX_LIST = 420 // px of list before it scrolls
const DIALOG_MIN_H = 640 // window grows while a dialog is open
const MENU_MIN_H = 400 // ... or a menu
const UNDO_MS = 8000 // how long "Undo" stays
const NOTE_MS = 5000 // ... and the result of a sync

const MODES: [RelocateMode, string][] = [
  ["focus", "Follow focus (main when active)"],
  ["maximized", "When an app is maximized/fullscreen"],
  ["fullscreen", "Only for fullscreen (games, videos)"],
  ["off", "Never"],
]

export default function App({ api }: { api: Api }) {
  const [state, setState] = useState<AppState | null>(null)
  const [editing, setEditing] = useState<{ open: boolean; task: Task | null }>({ open: false, task: null })
  const [lmsOpen, setLmsOpen] = useState(false)
  const [confirmDel, setConfirmDel] = useState<Task | null>(null)
  const [menuOpen, setMenuOpen] = useState(false)
  const [ctxOpen, setCtxOpen] = useState(0)
  const [error, setError] = useState("")
  const [note, setNote] = useState("")
  const [undoGone, setUndoGone] = useState(0) // id of the last undo that timed out
  const now = useNow()

  /** Shows the new state, or why it didn't work. */
  const run = useCallback(async (p: Promise<AppState>) => {
    try {
      setState(await p)
      setError("")
      return true
    } catch (e) {
      setError(String(e))
      return false
    }
  }, [])
  const refresh = useCallback(() => run(api.get_state()), [api, run])

  // The app pushes changes (LMS sync, extension, tray actions) here.
  useEffect(() => {
    window.__tugasPush = (s, ev) => {
      setState(s)
      if (ev?.openAdd) setEditing({ open: true, task: null })
      if (ev?.openLms) setLmsOpen(true)
    }
    refresh()
    const onDown = () => void api.note_click()
    document.addEventListener("pointerdown", onDown, { capture: true })
    return () => {
      delete window.__tugasPush
      document.removeEventListener("pointerdown", onDown, { capture: true })
    }
  }, [api, refresh])

  // ---- keep the native window exactly as tall as the content:
  // everything except the list, plus the list's full height (capped).
  const rootRef = useRef<HTMLDivElement>(null)
  const listRef = useRef<HTMLDivElement>(null)
  const lastSent = useRef(0)
  useLayoutEffect(() => {
    const measure = () => {
      const root = rootRef.current
      if (!root) return
      const list = listRef.current
      // sections other than the list (header, divider, footer) + 2px border
      let chrome = 2
      for (const el of root.children) if (el !== list) chrome += (el as HTMLElement).offsetHeight
      // the list's own content height (not its box, which fills the window)
      const content = (list?.firstElementChild as HTMLElement | null)?.offsetHeight ?? 0
      const h = Math.ceil(chrome + Math.min(content, MAX_LIST))
      if (h !== lastSent.current) {
        lastSent.current = h
        void api.set_size(h)
      }
    }
    const ro = new ResizeObserver(measure)
    if (rootRef.current) ro.observe(rootRef.current)
    if (listRef.current?.firstElementChild) ro.observe(listRef.current.firstElementChild)
    measure()
    return () => ro.disconnect()
  }, [api, state, error])

  const syncNow = async () => {
    setNote("Syncing…")
    try {
      const r = await api.lms_sync()
      setNote(r.ok ? r.message : "")
      if (await refresh()) setError(r.ok ? "" : r.message)
    } catch (e) {
      setNote("")
      setError(String(e))
    }
  }
  useEffect(() => {
    if (!note || note === "Syncing…") return
    const id = window.setTimeout(() => setNote(""), NOTE_MS)
    return () => window.clearTimeout(id)
  }, [note])

  const undoId = state?.undo?.id ?? 0
  useEffect(() => {
    if (!undoId) return
    const id = window.setTimeout(() => setUndoGone(undoId), UNDO_MS)
    return () => window.clearTimeout(id)
  }, [undoId])

  const dialogOpen = editing.open || lmsOpen || confirmDel !== null
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey || e.shiftKey || dialogOpen) return
      const key = e.key.toLowerCase()
      if (key === "n") setEditing({ open: true, task: null })
      else if (key === "z" && undoId && undoId !== undoGone) void run(api.undo())
      else return
      e.preventDefault()
    }
    window.addEventListener("keydown", onKey)
    return () => window.removeEventListener("keydown", onKey)
  }, [api, run, dialogOpen, undoId, undoGone])

  useEffect(() => {
    void api.set_min_height(dialogOpen ? DIALOG_MIN_H : menuOpen || ctxOpen > 0 ? MENU_MIN_H : 0)
  }, [api, dialogOpen, menuOpen, ctxOpen])

  const { pending, done, overdue, next } = useMemo(() => {
    const tasks = state?.tasks ?? []
    const pending = tasks.filter((t) => !t.done).sort((a, b) => a.due.localeCompare(b.due))
    const done = tasks.filter((t) => t.done).sort((a, b) => (b.done_at ?? "").localeCompare(a.done_at ?? ""))
    const overdue = pending.filter((t) => parseLocal(t.due) < now).length
    const next = pending.find((t) => parseLocal(t.due) >= now)
    return { pending, done, overdue, next }
  }, [state, now])

  if (!state) return <div className="h-screen bg-background" />
  const s = state.settings

  const subtitle = !pending.length ? (
    <span className="text-emerald-400">All caught up, nice!</span>
  ) : (
    <>
      {overdue > 0 && <span className="text-red-400">{overdue} overdue · </span>}
      {next ? (
        <>
          Next: <span className="text-foreground/90">{next.title}</span> · {countdown(parseLocal(next.due), now)}
        </>
      ) : (
        "Nothing else upcoming"
      )}
    </>
  )

  const setSetting = (name: keyof AppState["settings"], value: boolean | string) => run(api.set_setting(name, value))
  const saveTask = async (input: TaskInput, task: Task | null) => {
    if (await run(task ? api.update_task(task.id, input) : api.add_task(input))) setEditing({ open: false, task: null })
  }
  const askDelete = (t: Task) => {
    setEditing({ open: false, task: null })
    setConfirmDel(t)
  }
  const problem = error ? { text: error, action: null } : state.problem
  const undo = state.undo && state.undo.id !== undoGone ? state.undo : null
  const shown = s.show_done ? [...pending, ...done] : pending
  const item = (t: Task) => (
    <TaskItem
      key={t.id}
      task={t}
      now={now}
      onToggle={(task) => void run(api.toggle_done(task.id))}
      onEdit={(task) => setEditing({ open: true, task })}
      onDelete={setConfirmDel}
      onOpen={(task) => void api.open_in_lms(task.id)}
      onMenuOpenChange={(o) => setCtxOpen((c) => Math.max(0, c + (o ? 1 : -1)))}
    />
  )

  return (
    <div ref={rootRef} className="flex h-screen flex-col overflow-hidden border bg-background text-foreground select-none">
      {/* header: the title area drags the window */}
      <div className="flex shrink-0 items-start gap-1 px-3 pt-2.5 pb-2">
        <div data-tauri-drag-region className="min-w-0 flex-1 cursor-grab active:cursor-grabbing">
          <div className="pointer-events-none flex items-center gap-2">
            <h1 className="font-heading text-base font-semibold tracking-tight">Tugas</h1>
            <Badge variant={overdue ? "destructive" : "secondary"} className="h-5 min-w-5 px-1.5 tabular-nums">
              {pending.length}
            </Badge>
          </div>
          <p className="pointer-events-none mt-0.5 truncate text-xs text-muted-foreground">{subtitle}</p>
        </div>

        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="ghost" size="icon-sm" onClick={() => setEditing({ open: true, task: null })} aria-label="Add tugas">
              <PlusIcon />
            </Button>
          </TooltipTrigger>
          <TooltipContent>Add tugas (Ctrl+N)</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="ghost" size="icon-sm" onClick={() => setSetting("collapsed", !s.collapsed)} aria-label={s.collapsed ? "Expand" : "Collapse"}>
              {s.collapsed ? <ChevronDownIcon /> : <ChevronUpIcon />}
            </Button>
          </TooltipTrigger>
          <TooltipContent>{s.collapsed ? "Expand" : "Collapse"}</TooltipContent>
        </Tooltip>

        <DropdownMenu open={menuOpen} onOpenChange={setMenuOpen}>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="icon-sm" aria-label="Settings">
              <EllipsisIcon />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="w-60">
            <DropdownMenuLabel>LMS</DropdownMenuLabel>
            <DropdownMenuItem onSelect={() => setLmsOpen(true)}>
              <LinkIcon /> {s.lms_connected ? "LMS settings…" : "Connect LMS…"}
            </DropdownMenuItem>
            <DropdownMenuItem disabled={!s.lms_connected} onSelect={() => void syncNow()}>
              <RefreshCwIcon /> Sync now
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuLabel>Widget</DropdownMenuLabel>
            <DropdownMenuCheckboxItem checked={s.topmost} onCheckedChange={(v) => setSetting("topmost", v)}>
              Always on top
            </DropdownMenuCheckboxItem>
            <DropdownMenuCheckboxItem checked={s.show_done} onCheckedChange={(v) => setSetting("show_done", v)}>
              Show completed
            </DropdownMenuCheckboxItem>
            <DropdownMenuSub>
              <DropdownMenuSubTrigger>
                <MonitorIcon /> Monitor switching
              </DropdownMenuSubTrigger>
              <DropdownMenuSubContent className="w-64">
                <DropdownMenuRadioGroup value={s.relocate_mode} onValueChange={(v) => setSetting("relocate_mode", v)}>
                  {MODES.map(([value, label]) => (
                    <DropdownMenuRadioItem key={value} value={value}>
                      {label}
                    </DropdownMenuRadioItem>
                  ))}
                </DropdownMenuRadioGroup>
              </DropdownMenuSubContent>
            </DropdownMenuSub>
            <DropdownMenuCheckboxItem checked={s.autostart} onCheckedChange={(v) => setSetting("autostart", v)}>
              Start with Windows
            </DropdownMenuCheckboxItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem disabled={!done.length} onSelect={() => run(api.clear_completed())}>
              <Trash2Icon /> Clear completed ({done.length})
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={() => void api.hide()}>
              <EyeOffIcon /> Hide to tray
            </DropdownMenuItem>
            <DropdownMenuItem variant="destructive" onSelect={() => void api.quit()}>
              <PowerIcon /> Quit Tugas Reminder
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>

        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="ghost" size="icon-sm" onClick={() => void api.hide()} aria-label="Hide to tray">
              <MinusIcon />
            </Button>
          </TooltipTrigger>
          <TooltipContent>Hide to tray</TooltipContent>
        </Tooltip>
      </div>

      {problem && (
        <div className="flex shrink-0 items-center gap-2 border-t border-amber-500/30 bg-amber-500/10 px-3 py-1.5 text-xs text-amber-200">
          <TriangleAlertIcon className="size-3.5 shrink-0" />
          <span className="min-w-0 flex-1">{problem.text}</span>
          {problem.action === "open_lms_login" && (
            <Button variant="outline" size="xs" onClick={() => void api.open_lms_login()}>
              Log in
            </Button>
          )}
          {error && (
            <Button variant="ghost" size="xs" onClick={() => setError("")}>
              OK
            </Button>
          )}
        </div>
      )}

      {!s.collapsed && (
        <>
          <Separator />
          <div ref={listRef} className="min-h-0 flex-1 overflow-y-auto [scrollbar-color:var(--color-border)_transparent] [scrollbar-width:thin]">
            <div className="grid gap-2 p-2">
              {shown.length === 0 && (
                <div className="grid place-items-center gap-1 py-8 text-center">
                  <p className="text-sm font-medium">{done.length ? "All done!" : "No tugas yet"}</p>
                  <p className="text-xs text-muted-foreground">Click + to add an assignment.</p>
                </div>
              )}
              {pending.map(item)}
              {s.show_done && done.length > 0 && (
                <>
                  <p className="px-1 pt-2 text-[10px] font-semibold tracking-wider text-muted-foreground">COMPLETED</p>
                  {done.map(item)}
                </>
              )}
            </div>
          </div>
          <div className="relative flex shrink-0 items-center justify-between border-t px-2 py-1.5">
            {(undo || note) && (
              <div className="absolute inset-x-2 bottom-full z-10 mb-2 flex min-h-8 items-center gap-2 rounded-lg border bg-popover py-1 pr-1 pl-3 text-xs shadow-lg">
                <span className={"min-w-0 flex-1" + (note ? "" : " truncate")}>{note || undo?.label}</span>
                {!note && (
                  <Button variant="secondary" size="xs" onClick={() => void run(api.undo())}>
                    Undo
                  </Button>
                )}
              </div>
            )}
            <Button variant="ghost" size="xs" className="text-muted-foreground" disabled={!done.length} onClick={() => setSetting("show_done", !s.show_done)}>
              {s.show_done ? "Hide" : "Show"} completed ({done.length})
            </Button>
            <Button size="xs" onClick={() => setEditing({ open: true, task: null })}>
              <PlusIcon /> Add tugas
            </Button>
          </div>
        </>
      )}

      <TaskDialog
        open={editing.open}
        task={editing.task}
        courses={state.courses}
        onOpenChange={(open) => setEditing((e) => ({ ...e, open }))}
        onSave={saveTask}
        onDelete={askDelete}
      />
      <LmsDialog open={lmsOpen} api={api} settings={s} onOpenChange={setLmsOpen} onChanged={refresh} />
      <AlertDialog open={confirmDel !== null} onOpenChange={(o) => !o && setConfirmDel(null)}>
        <AlertDialogContent size="sm">
          <AlertDialogHeader>
            <AlertDialogTitle>Delete this tugas?</AlertDialogTitle>
            <AlertDialogDescription>“{confirmDel?.title}” will be removed{confirmDel?.lms ? " and won't be re-added from the LMS" : ""}.</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => {
                if (confirmDel) void run(api.delete_task(confirmDel.id))
                setConfirmDel(null)
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
