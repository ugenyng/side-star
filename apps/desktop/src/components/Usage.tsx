import { useEffect, useState, type CSSProperties } from "react";
import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "../lib/herdrClient";
import { useT } from "../lib/i18n";
import { AgentIcon } from "./AgentIcon";

/** One plan limit window (see `usage::Window` in src-tauri/src/usage.rs). */
interface Window {
  minutes: number;
  used: number;
  resets: string | number | null;
}
interface Limits {
  source: "claude" | "codex" | "grok";
  windows: Window[];
}

const NAMES: Record<Limits["source"], string> = { claude: "Claude", codex: "Codex", grok: "Grok" };

/** Asks for the limits once a minute while the block is on. */
function useLimits(enabled: boolean) {
  const [limits, setLimits] = useState<Limits[]>([]);
  useEffect(() => {
    if (!enabled || !isTauriRuntime()) return;
    let alive = true;
    const tick = () =>
      invoke<Limits[]>("usage_limits")
        .then((l) => alive && setLimits(l))
        .catch(() => {});
    tick();
    const t = window.setInterval(tick, 60_000);
    return () => {
      alive = false;
      window.clearInterval(t);
    };
  }, [enabled]);
  return limits;
}

const resetAt = (w: Window) => (w.resets == null ? null : new Date(typeof w.resets === "number" ? w.resets * 1000 : w.resets).getTime());

/** A window whose reset time has passed is back to zero, even if the log is older. */
const usedNow = (w: Window, now: number) => {
  const at = resetAt(w);
  return at !== null && at <= now ? 0 : Math.max(0, Math.min(100, w.used));
};

const tone = (used: number) => (used >= 90 ? "high" : used >= 70 ? "mid" : "low");

function Ring({ r, used }: { r: number; used: number }) {
  const c = 2 * Math.PI * r;
  return (
    <>
      <circle className="usage-ring__track" cx="14" cy="14" r={r} />
      <circle
        className={`usage-ring__arc usage-ring__arc--${tone(used)}`}
        cx="14"
        cy="14"
        r={r}
        strokeDasharray={c}
        strokeDashoffset={c * (1 - used / 100)}
      />
    </>
  );
}

/** The shorter window on the outside, the longer one inside, around the provider's logo. */
function UsageRing({ limits, now }: { limits: Limits; now: number }) {
  const [outer, inner] = [...limits.windows].sort((a, b) => a.minutes - b.minutes);
  return (
    <span className="usage-ring">
      <svg viewBox="0 0 28 28" width="28" height="28" aria-hidden>
        <Ring r={12.6} used={usedNow(outer, now)} />
        {inner ? <Ring r={9.4} used={usedNow(inner, now)} /> : null}
      </svg>
      <span className="usage-ring__logo">
        <AgentIcon kind={limits.source} size={inner ? 11 : 14} />
      </span>
    </span>
  );
}

function windowLabel(minutes: number, t: (s: string) => string) {
  if (minutes === 300) return t("5 hours");
  if (minutes === 10080) return t("Week");
  if (minutes === 43200) return t("Month");
  if (minutes % 1440 === 0) return `${minutes / 1440} ${t("d")}`;
  if (minutes % 60 === 0) return `${minutes / 60} ${t("h")}`;
  return `${minutes} ${t("min")}`;
}

function untilLabel(at: number | null, now: number, t: (s: string) => string) {
  if (at === null || at <= now) return "";
  const mins = Math.ceil((at - now) / 60_000);
  const d = Math.floor(mins / 1440);
  const h = Math.floor((mins % 1440) / 60);
  const m = mins % 60;
  if (d > 0) return `${d} ${t("d")} ${h} ${t("h")}`;
  if (h > 0) return `${h} ${t("h")} ${m} ${t("min")}`;
  return `${m} ${t("min")}`;
}

/** Plan limits as rings in the column; hover shows the bars and when each resets. */
export function UsagePill({ enabled, index }: { enabled: boolean; index: number }) {
  const limits = useLimits(enabled);
  const t = useT();
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(id);
  }, []);
  if (!enabled || limits.length === 0) return null;

  return (
    <div className="tb-pill tb-pill--usage" style={{ "--i": index } as CSSProperties}>
      {limits.map((l) => (
        <UsageRing key={l.source} limits={l} now={now} />
      ))}
      <span className="tb-tip usage-tip">
        <span className="usage-tip__title">
          <svg viewBox="0 0 20 20" width="15" height="15" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round">
            <path d="M3.5 14a7 7 0 1 1 13 0" />
            <path d="M10 11.5l3-4" />
          </svg>
          {t("Usage")}
        </span>
        {limits.map((l) => (
          <span key={l.source} className="usage-tip__source">
            <span className="usage-tip__name">
              <AgentIcon kind={l.source} size={14} />
              {NAMES[l.source]}
            </span>
            {[...l.windows]
              .sort((a, b) => a.minutes - b.minutes)
              .map((w) => {
                const used = usedNow(w, now);
                return (
                  <span key={w.minutes} className="usage-tip__row">
                    <span className="usage-tip__label">{windowLabel(w.minutes, t)}</span>
                    <span className="usage-tip__bar">
                      <i className={`usage-tip__fill--${tone(used)}`} style={{ width: `${used}%` }} />
                    </span>
                    <span className="usage-tip__pct">{Math.round(used)} %</span>
                    <span className="usage-tip__reset">{untilLabel(resetAt(w), now, t)}</span>
                  </span>
                );
              })}
          </span>
        ))}
      </span>
    </div>
  );
}
