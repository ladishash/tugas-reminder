import { ExternalLinkIcon, PencilIcon, Trash2Icon, CheckIcon, RotateCcwIcon } from "lucide-react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
} from "@/components/ui/context-menu"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import type { Task } from "@/lib/api"
import { countdown, fmtDue, parseLocal, urgency, urgencyStyle } from "@/lib/time"
import { cn } from "@/lib/utils"

const DONE_LABEL: Record<string, string> = {
  lms: "Submitted on LMS",
  lms_closed: "Closed on LMS",
}

type Props = {
  task: Task
  now: Date
  onToggle: (t: Task) => void
  onEdit: (t: Task) => void
  onDelete: (t: Task) => void
  onOpen: (t: Task) => void
  onMenuOpenChange?: (open: boolean) => void
}

export function TaskItem({ task: t, now, onToggle, onEdit, onDelete, onOpen, onMenuOpenChange }: Props) {
  const due = parseLocal(t.due)
  const u = urgency(due, now, t.done)
  const style = urgencyStyle[u]
  const info = t.done
    ? `${DONE_LABEL[t.done_by ?? ""] ?? "Done"}${t.done_at ? ` · ${fmtDue(parseLocal(t.done_at), now)}` : ""}`
    : `${fmtDue(due, now)} · ${countdown(due, now)}`
  const snoozed = !t.done && t.snooze_until ? ` · reminder ${fmtDue(parseLocal(t.snooze_until), now)}` : ""
  const note = !t.done && t.notes ? t.notes.split("\n")[0] : ""

  return (
    <ContextMenu onOpenChange={onMenuOpenChange}>
      <ContextMenuTrigger asChild>
        <div
          onDoubleClick={() => onEdit(t)}
          className={cn(
            "group relative flex gap-3 overflow-hidden rounded-lg border bg-card py-2.5 pr-2 pl-3.5 transition-colors hover:bg-accent/50",
            t.done && "opacity-70"
          )}
        >
          <span className={cn("absolute inset-y-0 left-0 w-1", style.bar)} />
          <Checkbox
            checked={t.done}
            onCheckedChange={() => onToggle(t)}
            aria-label={t.done ? "Mark not done" : "Mark done"}
            className={cn("mt-0.5 size-[18px] rounded-full border-2", style.ring)}
          />
          <div className="min-w-0 flex-1">
            <p
              className={cn(
                "text-sm leading-snug font-medium break-words",
                t.done && "font-normal text-muted-foreground line-through"
              )}
            >
              {t.title}
            </p>
            {(t.course || t.lms) && (
              <div className="mt-0.5 flex min-w-0 items-center gap-1.5">
                {t.lms && (
                  <Badge variant="outline" className="h-4 shrink-0 px-1 text-[10px] font-medium">
                    LMS
                  </Badge>
                )}
                <span className="truncate text-xs text-muted-foreground" title={t.course}>
                  {t.course}
                </span>
              </div>
            )}
            <p className={cn("mt-1 text-xs font-medium tabular-nums", style.text)}>
              {info}
              {snoozed && <span className="text-muted-foreground">{snoozed}</span>}
            </p>
            {!t.done && t.lms_gone && (
              <p className="mt-0.5 text-xs text-muted-foreground">Not on your LMS Timeline anymore. Submitted it?</p>
            )}
            {note && <p className="mt-0.5 truncate text-xs text-muted-foreground italic">{note}</p>}
          </div>
          {t.link && (
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon-xs"
                  className="text-muted-foreground opacity-60 group-hover:opacity-100"
                  onClick={() => onOpen(t)}
                  aria-label="Open in LMS"
                >
                  <ExternalLinkIcon />
                </Button>
              </TooltipTrigger>
              <TooltipContent side="left">Open in LMS</TooltipContent>
            </Tooltip>
          )}
        </div>
      </ContextMenuTrigger>
      <ContextMenuContent className="w-44">
        {t.link && (
          <ContextMenuItem onSelect={() => onOpen(t)}>
            <ExternalLinkIcon /> Open in LMS
          </ContextMenuItem>
        )}
        <ContextMenuItem onSelect={() => onEdit(t)}>
          <PencilIcon /> Edit…
        </ContextMenuItem>
        <ContextMenuItem onSelect={() => onToggle(t)}>
          {t.done ? <RotateCcwIcon /> : <CheckIcon />}
          {t.done ? "Mark not done" : "Mark done"}
        </ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem variant="destructive" onSelect={() => onDelete(t)}>
          <Trash2Icon /> Delete
        </ContextMenuItem>
      </ContextMenuContent>
    </ContextMenu>
  )
}
