import { StrictMode } from "react"
import { createRoot } from "react-dom/client"

import "./index.css"
import App from "./App.tsx"
import { TooltipProvider } from "@/components/ui/tooltip"
import { getApi } from "@/lib/api"

document.documentElement.classList.add("dark")

// It's an app, not a web page: no browser menu, reload, print or search.
if (window.__TAURI__) {
  const typing = (e: Event) => (e.target as HTMLElement).closest?.("input, textarea")
  window.addEventListener("contextmenu", (e) => typing(e) || e.preventDefault())
  window.addEventListener("keydown", (e) => {
    const k = e.key.toLowerCase()
    if (["f3", "f5", "f7"].includes(k) || (e.ctrlKey && ["f", "g", "j", "p", "r", "s", "u"].includes(k))) e.preventDefault()
  })
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <TooltipProvider delayDuration={400}>
      <App api={getApi()} />
    </TooltipProvider>
  </StrictMode>
)
