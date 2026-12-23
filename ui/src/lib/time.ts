import { useEffect, useState } from "react"

/** Current time, refreshed every 30 s (countdowns update without redraws). */
export function useNow(intervalMs = 30_000) {
  const [now, setNow] = useState(() => new Date())
  useEffect(() => {
    const id = window.setInterval(() => setNow(new Date()), intervalMs)
    return () => window.clearInterval(id)
  }, [intervalMs])
  return now
}

export const parseLocal = (s: string) => new Date(s)

export function toLocalIso(d: Date) {
  const p = (n: number) => String(n).padStart(2, "0")
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`
}

export function humanDelta(ms: number) {
  const s = Math.abs(Math.floor(ms / 1000))
  const d = Math.floor(s / 86400)
  const h = Math.floor((s % 86400) / 3600)
  const m = Math.floor((s % 3600) / 60)
  if (d) return `${d}d ${h}h`
  if (h) return `${h}h ${m}m`
  return `${Math.max(m, 1)}m`
}

export function countdown(due: Date, now: Date) {
  const ms = due.getTime() - now.getTime()
  return ms >= 0 ? `${humanDelta(ms)} left` : `overdue ${humanDelta(ms)}`
}

const dayStart = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()

export function fmtDue(due: Date, now: Date) {
  const days = Math.round((dayStart(due) - dayStart(now)) / 86400000)
  const t = due.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" })
  if (days === 0) return `Today ${t}`
  if (days === 1) return `Tomorrow ${t}`
  if (days === -1) return `Yesterday ${t}`
  if (days > 1 && days < 7) return `${due.toLocaleDateString("en-GB", { weekday: "short" })} ${t}`
  const sameYear = due.getFullYear() === now.getFullYear()
  return `${due.toLocaleDateString("en-GB", { day: "2-digit", month: "short", ...(sameYear ? {} : { year: "numeric" }) })} ${t}`
}

export type Urgency = "overdue" | "urgent" | "soon" | "later" | "done"

export function urgency(due: Date, now: Date, done = false): Urgency {
  if (done) return "done"
  const ms = due.getTime() - now.getTime()
  if (ms < 0) return "overdue"
  if (ms < 86400_000) return "urgent"
  if (ms < 3 * 86400_000) return "soon"
  return "later"
}

/** Tailwind colour classes per urgency (text / bar / checkbox border). */
export const urgencyStyle: Record<Urgency, { text: string; bar: string; ring: string }> = {
  overdue: { text: "text-red-400", bar: "bg-red-500", ring: "border-red-500/80" },
  urgent: { text: "text-orange-400", bar: "bg-orange-400", ring: "border-orange-400/80" },
  soon: { text: "text-amber-300", bar: "bg-amber-300", ring: "border-amber-300/80" },
  later: { text: "text-emerald-400", bar: "bg-emerald-400", ring: "border-emerald-400/80" },
  done: { text: "text-muted-foreground", bar: "bg-muted-foreground/40", ring: "border-muted-foreground/50" },
}
