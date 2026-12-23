import type { Toast as ToastData } from "../store/appStore";
import { Star } from "./Star";
import "./Toast.css";

export function Toast({ toast, onUndo }: { toast: ToastData; onUndo: () => void }) {
  const ms = toast.until ? Math.max(0, toast.until - Date.now()) : 0;
  return (
    <div key={toast.id} className={`toast toast--${toast.tone}`} role="status" data-hit="">
      {toast.tone === "ok" ? <Star size={22} mood="done" /> : null}
      {toast.tone === "pending" ? (
        <svg className="toast__ring" width="14" height="14" viewBox="0 0 14 14" aria-hidden>
          <circle cx="7" cy="7" r="5.5" />
          <circle cx="7" cy="7" r="5.5" className="toast__ring-fill" style={{ animationDuration: `${ms}ms` }} />
        </svg>
      ) : null}
      {toast.tone === "error" ? <span className="toast__dot" /> : null}
      <span className="toast__text">
        {toast.text}
        {toast.agent ? <strong> {toast.agent}</strong> : null}
      </span>
      {toast.tone === "pending" && toast.until ? (
        <button type="button" className="toast__undo" onClick={onUndo}>
          Undo <kbd>esc</kbd>
        </button>
      ) : null}
    </div>
  );
}
