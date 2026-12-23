import { useEffect, useState } from "react"
import { CheckCircle2Icon, ExternalLinkIcon, LoaderCircleIcon, TriangleAlertIcon } from "lucide-react"

import { Button } from "@/components/ui/button"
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
import type { Api, Settings, SyncResult } from "@/lib/api"

type Props = {
  open: boolean
  api: Api
  settings: Settings
  onOpenChange: (open: boolean) => void
  onChanged: () => void
}

export function LmsDialog({ open, api, settings, onOpenChange, onChanged }: Props) {
  const [url, setUrl] = useState("")
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<SyncResult | null>(null)

  useEffect(() => {
    if (open) {
      setUrl("")
      setResult(null)
    }
  }, [open])

  async function connect() {
    const u = url.trim()
    if (!u.startsWith("http") || !u.includes("authtoken")) {
      setResult({ ok: false, message: "That doesn't look like the calendar URL. It should contain “export_execute.php” and “authtoken”." })
      return
    }
    setBusy(true)
    try {
      setResult(await api.lms_connect(u))
      onChanged()
    } finally {
      setBusy(false)
    }
  }

  async function syncNow() {
    setBusy(true)
    try {
      setResult(await api.lms_sync())
      onChanged()
    } finally {
      setBusy(false)
    }
  }

  async function disconnect() {
    await api.lms_disconnect()
    onChanged()
    onOpenChange(false)
  }

  const status =
    result ??
    (settings.lms_connected
      ? settings.lms_last_error
        ? { ok: false, message: `Last sync failed: ${settings.lms_last_error}` }
        : {
            ok: true,
            message: settings.lms_last_sync
              ? `Connected. Last synced ${new Date(settings.lms_last_sync).toLocaleString("en-GB", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })} · syncs every 30 minutes.`
              : "Connected.",
          }
      : null)

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[calc(100vh-1.5rem)] overflow-y-auto sm:max-w-[400px]">
        <DialogHeader>
          <DialogTitle>Connect your LMS</DialogTitle>
          <DialogDescription>Deadlines from CeLOE are added as tugas automatically.</DialogDescription>
        </DialogHeader>

        <ol className="grid list-decimal gap-1 pl-5 text-sm text-muted-foreground">
          <li>Open the LMS export page (log in if asked).</li>
          <li>
            Choose <span className="text-foreground">All events</span> and{" "}
            <span className="text-foreground">Recent and next 60 days</span>.
          </li>
          <li>
            Click <span className="text-foreground">Get calendar URL</span> and copy the link.
          </li>
          <li>Paste it below and connect.</li>
        </ol>

        <Button variant="outline" className="justify-self-start" onClick={() => api.open_lms_export_page()}>
          Open LMS export page <ExternalLinkIcon />
        </Button>

        <div className="grid gap-1.5">
          <Label htmlFor="lms-url">Calendar URL</Label>
          <Input
            id="lms-url"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && connect()}
            placeholder={settings.lms_connected ? "Paste a new link to replace the current one" : "https://lms.telkomuniversity.ac.id/calendar/export_execute.php?…"}
          />
          <p className="text-xs text-muted-foreground">This link is private to your account. Don't share it.</p>
        </div>

        {status && (
          <div
            className={
              "flex gap-2 rounded-lg border p-3 text-sm " +
              (status.ok ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300" : "border-destructive/40 bg-destructive/10 text-red-300")
            }
          >
            {status.ok ? <CheckCircle2Icon className="mt-0.5 size-4 shrink-0" /> : <TriangleAlertIcon className="mt-0.5 size-4 shrink-0" />}
            <span>{status.message}</span>
          </div>
        )}

        <DialogFooter className="flex-row items-center justify-end gap-2">
          {settings.lms_connected && (
            <Button variant="ghost" className="mr-auto text-destructive hover:text-destructive" onClick={disconnect} disabled={busy}>
              Disconnect
            </Button>
          )}
          <div className="flex gap-2">
            {settings.lms_connected && !url && (
              <Button variant="outline" onClick={syncNow} disabled={busy}>
                Sync now
              </Button>
            )}
            <Button onClick={connect} disabled={busy || !url.trim()}>
              {busy && <LoaderCircleIcon className="animate-spin" />}
              {settings.lms_connected ? "Update link" : "Connect & sync"}
            </Button>
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
