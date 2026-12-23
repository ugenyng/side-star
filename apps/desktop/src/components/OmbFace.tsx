import { useEffect, useState, type CSSProperties } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Agent } from "@side-star/shared";
import { isTauriRuntime } from "../lib/herdrClient";
import { useSettings } from "../store/settings";
import { BotFace } from "./BotFace";
import "./FaceRing.css";

/** How an OpenMausBot bot looks there (see `omb::looks` in src-tauri/src/omb.rs). */
export interface OmbLook {
  name: string;
  color: string;
  photo: string | null;
}

/** Main OpenMausBot chats get their bot's face; side jobs (opened by another bot) stay dots. */
export const isOmbMain = (agent: Agent) => agent.id.startsWith("omb:") && !agent.openedBy;

/** Polls the bots' looks now and then: they change only when someone edits a bot. */
export function useOmbLooks(enabled: boolean): Record<string, OmbLook> {
  const [looks, setLooks] = useState<Record<string, OmbLook>>({});
  useEffect(() => {
    if (!enabled || !isTauriRuntime()) return;
    let alive = true;
    let last = "";
    const tick = () =>
      invoke<OmbLook[]>("omb_looks")
        .then((list) => {
          const text = JSON.stringify(list);
          if (!alive || text === last) return;
          last = text;
          setLooks(Object.fromEntries(list.map((l) => [l.name, l])));
        })
        .catch(() => {});
    tick();
    const t = window.setInterval(tick, 30_000);
    return () => {
      alive = false;
      window.clearInterval(t);
    };
  }, [enabled]);
  return looks;
}

/** A main chat's face in its status ring, tinted like the chat's dot. */
export function OmbFaceIcon({ agent, look, size, tint }: { agent: Agent; look: OmbLook; size: number; tint?: string }) {
  const tone = agent.status === "blocked" ? "needs_you" : agent.status === "unknown" ? "idle" : agent.status;
  const ring = useSettings((s) => s.workRing);
  return (
    <span className={`app-face app-face--${tone} ring-${ring}`} style={{ width: size, height: size, ...(tint ? { "--accent": tint } : {}) } as CSSProperties}>
      {look.photo ? (
        <img className="omb-face" src={look.photo} width={size} height={size} alt="" draggable={false} />
      ) : (
        <BotFace name={look.name} color={look.color} size={size} />
      )}
    </span>
  );
}
