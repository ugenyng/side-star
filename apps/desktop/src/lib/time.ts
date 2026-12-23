import { useEffect, useState } from "react";
import type { Agent } from "@side-star/shared";

/** "just now", "4 min", "1 h 12 min", "2 d". */
export function span(ms: number): string {
  const min = Math.floor(ms / 60000);
  if (min < 1) return "less than a minute";
  if (min < 60) return `${min} min`;
  const h = Math.floor(min / 60);
  if (h < 24) return min % 60 ? `${h} h ${min % 60} min` : `${h} h`;
  return `${Math.floor(h / 24)} d`;
}

/** How the agent's current status reads with its time: "Working for 4 min", "Finished 2 min ago". */
export function statusTime(agent: Agent, since: number | undefined, now: number): string | null {
  if (!since) return null;
  const d = Math.max(0, now - since);
  if (agent.status === "done") return d < 60000 ? "Finished just now" : `Finished ${span(d)} ago`;
  if (agent.status === "working") return `Working for ${span(d)}`;
  if (agent.status === "needs_you" || agent.status === "blocked") return `Waiting for you for ${span(d)}`;
  return `Idle for ${span(d)}`;
}

/** The current time, refreshed every `every` ms while `on`. */
export function useNow(on: boolean, every = 15000): number {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!on) return;
    setNow(Date.now());
    const t = window.setInterval(() => setNow(Date.now()), every);
    return () => window.clearInterval(t);
  }, [on, every]);
  return now;
}
