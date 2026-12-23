import type { AgentStatus } from "@side-star/shared";
import { useSettings, type Spinner } from "../store/settings";
import "./StatusDot.css";

export const STATUS_LABEL: Record<string, string> = {
  working: "Working",
  needs_you: "Needs you",
  blocked: "Needs you",
  done: "Done",
  idle: "Idle",
  unknown: "Idle",
};

interface StatusDotProps {
  status: AgentStatus | string;
  size?: number;
  /** Overrides the chosen activity animation (used for previews in Settings). */
  spinner?: Spinner;
  /** An "r, g, b" colour for this one dot, instead of the accent. */
  tint?: string;
}

/** How many inner layers each animation draws. */
const LAYERS: Partial<Record<Spinner, number>> = { sphere: 4, orbs: 3, pixel: 9, bars: 4, aura: 2 };

/** Accent animation while working, amber halo when it needs you, green pop when done. */
export function StatusDot({ status, size = 11, spinner, tint }: StatusDotProps) {
  const chosen = useSettings((s) => s.spinner);
  const restChosen = useSettings((s) => s.restSpinner);
  const tone = status === "blocked" ? "needs_you" : status === "unknown" ? "idle" : status;
  const resting = tone === "done" || tone === "idle";
  const style = spinner ?? (resting ? restChosen : chosen);
  return (
    <span
      className={`status-dot status-dot--${tone}`}
      style={{ width: size, height: size, fontSize: size, ...(tint ? { "--accent": tint } : {}) } as React.CSSProperties}
    >
      {resting || tone === "working" ? (
        <span key={`${tone}-${style}`} className={`spin spin--${style}${resting ? ` spin--rest spin--rest-${tone}` : ""}`}>
          {Array.from({ length: LAYERS[style] ?? 1 }, (_, i) => (
            <span key={i} style={{ "--k": i, "--d": (i % 3) + Math.floor(i / 3) } as React.CSSProperties} />
          ))}
        </span>
      ) : (
        // Keyed by tone so the pop plays whenever the status changes.
        <span key={tone} className={`status-dot__fill status-dot__fill--${tone}`} />
      )}
    </span>
  );
}
