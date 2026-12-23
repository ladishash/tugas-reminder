import { useEffect, useState } from "react"
import { CalendarIcon } from "lucide-react"

import { Button } from "@/components/ui/button"
import { Calendar } from "@/components/ui/calendar"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover"
import { Textarea } from "@/components/ui/textarea"
import type { Task, TaskInput } from "@/lib/api"
import { countdown, parseLocal, toLocalIso, urgency, urgencyStyle } from "@/lib/time"
import { cn } from "@/lib/utils"

type Props = {
  open: boolean
  task: Task | null // null = new tugas
  courses: string[]
  onOpenChange: (open: boolean) => void
  onSave: (input: TaskInput, task: Task | null) => void
  onDelete: (t: Task) => void
}

const QUICK: [string, number][] = [
  ["Today", 0],
  ["Tomorrow", 1],
  ["+3 days", 3],
  ["+1 week", 7],
  ["+2 weeks", 14],
]

function defaultDue() {
  const d = new Date()
  d.setDate(d.getDate() + 1)
  d.setHours(23, 59, 0, 0)
  return d
}

export function TaskDialog({ open, task, courses, onOpenChange, onSave, onDelete }: Props) {
  const [title, setTitle] = useState("")
  const [course, setCourse] = useState("")
  const [date, setDate] = useState<Date>(defaultDue)
  const [time, setTime] = useState("23:59")
  const [notes, setNotes] = useState("")
  const [error, setError] = useState("")
  const [pickerOpen, setPickerOpen] = useState(false)

  useEffect(() => {
    if (!open) return
    const due = task ? parseLocal(task.due) : defaultDue()
    setTitle(task?.title ?? "")
    setCourse(task?.course ?? "")
    setDate(due)
    setTime(toLocalIso(due).slice(11, 16))
    setNotes(task?.notes ?? "")
    setError("")
  }, [open, task])

  const due = (() => {
    const [hh, mm] = time.split(":").map(Number)
    const d = new Date(date)
    d.setHours(hh || 0, mm || 0, 0, 0)
    return d
  })()
  const now = new Date()
  const u = urgency(due, now)

  function quick(days: number) {
    const d = new Date()
    d.setDate(d.getDate() + days)
    setDate(d)
  }

  function save() {
    if (!title.trim()) return setError("Give the tugas a name first.")
    if (!/^\d{2}:\d{2}$/.test(time)) return setError("Pick a time for the deadline.")
    onSave({ title: title.trim(), course: course.trim(), due: toLocalIso(due), notes: notes.trim() }, task)
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        className="max-h-[calc(100vh-1.5rem)] overflow-y-auto sm:max-w-[400px]"
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.ctrlKey || (e.target as HTMLElement).tagName === "INPUT")) {
            e.preventDefault()
            save()
          }
        }}
      >
        <DialogHeader>
          <DialogTitle>{task ? "Edit tugas" : "New tugas"}</DialogTitle>
          <DialogDescription>You'll get reminders 3 days, 1 day, 3 hours and 1 hour before.</DialogDescription>
        </DialogHeader>

        <div className="grid gap-4">
          <div className="grid gap-1.5">
            <Label htmlFor="t-title">Tugas</Label>
            <Input id="t-title" value={title} onChange={(e) => setTitle(e.target.value)} placeholder="e.g. Laporan Praktikum 3" autoFocus />
          </div>

          <div className="grid gap-1.5">
            <Label htmlFor="t-course">Mata kuliah / course</Label>
            <Input id="t-course" value={course} onChange={(e) => setCourse(e.target.value)} placeholder="e.g. Kalkulus I" />
            {courses.length > 0 && (
              <div className="flex flex-wrap gap-1">
                {courses.slice(0, 5).map((c) => (
                  <Button key={c} type="button" variant="secondary" size="xs" className="max-w-[10rem] truncate" title={c} onClick={() => setCourse(c)}>
                    <span className="truncate">{c}</span>
                  </Button>
                ))}
              </div>
            )}
          </div>

          <div className="grid gap-1.5">
            <Label>Deadline</Label>
            <div className="flex gap-2">
              <Popover open={pickerOpen} onOpenChange={setPickerOpen}>
                <PopoverTrigger asChild>
                  <Button variant="outline" className="flex-1 justify-start font-normal">
                    <CalendarIcon className="text-muted-foreground" />
                    {date.toLocaleDateString("en-GB", { weekday: "short", day: "numeric", month: "short", year: "numeric" })}
                  </Button>
                </PopoverTrigger>
                <PopoverContent className="w-auto p-0" align="start">
                  <Calendar
                    mode="single"
                    selected={date}
                    defaultMonth={date}
                    weekStartsOn={1}
                    onSelect={(d) => {
                      if (d) setDate(d)
                      setPickerOpen(false)
                    }}
                  />
                </PopoverContent>
              </Popover>
              <Input type="time" value={time} onChange={(e) => setTime(e.target.value)} className="w-[7.75rem] [color-scheme:dark]" aria-label="Time" />
            </div>
            <div className="flex flex-wrap gap-1">
              {QUICK.map(([label, days]) => (
                <Button key={label} type="button" variant="secondary" size="xs" onClick={() => quick(days)}>
                  {label}
                </Button>
              ))}
            </div>
            <p className={cn("text-xs font-medium", urgencyStyle[u].text)}>
              {due.toLocaleString("en-GB", { weekday: "long", day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" })} · {countdown(due, now)}
            </p>
          </div>

          <div className="grid gap-1.5">
            <Label htmlFor="t-notes">Notes (optional)</Label>
            <Textarea id="t-notes" value={notes} onChange={(e) => setNotes(e.target.value)} rows={2} className="resize-none" />
          </div>

          {error && <p className="text-sm text-destructive">{error}</p>}
        </div>

        <DialogFooter className="flex-row items-center justify-end gap-2">
          {task && (
            <Button variant="ghost" className="mr-auto text-destructive hover:text-destructive" onClick={() => onDelete(task)}>
              Delete
            </Button>
          )}
          <div className="flex gap-2">
            <Button variant="outline" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button onClick={save}>Save</Button>
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
