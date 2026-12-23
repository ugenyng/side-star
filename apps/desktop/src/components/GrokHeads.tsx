import { useEffect, useRef, useState, type CSSProperties } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Agent } from "@side-star/shared";
import { isTauriRuntime } from "../lib/herdrClient";
import { useSettings } from "../store/settings";
import { AgentIcon } from "./AgentIcon";
import { BotFace } from "./BotFace";
import { StatusDot } from "./StatusDot";
import "./FaceRing.css";

/** One Grok Bot bot and what it is doing, read from the Grok Bot app's local cache (see src-tauri/src/grokbot.rs). */
export interface GrokHead {
  id: string;
  name: string;
  color: string;
  photo: string | null;
  /** `needs_you`, `working`, `done` (an unread reply) or `idle`. */
  status: string;
  since: number;
  preview: string | null;
  selected: boolean;
  unread: number;
  /** For a group chat, a few members' colours. */
  members: string[];
}

/** One face in the apps pill or the folded tab. */
export interface AppFace {
  key: string;
  agent: Agent;
  head?: GrokHead;
  status: string;
  name: string;
  detail: string | null;
}

/** Faces shown per app before the rest fold into "+N". */
export const MAX_FACES = 3;

/** Polls Grok Bot's bots while the app runs. */
export function useGrokHeads(running: boolean): GrokHead[] {
  const [heads, setHeads] = useState<GrokHead[]>([]);
  useEffect(() => {
    if (!running || !isTauriRuntime()) {
      setHeads([]);
      return;
    }
    let alive = true;
    const tick = () =>
      invoke<GrokHead[]>("grok_bot_heads")
        .then((h) => alive && setHeads((old) => (JSON.stringify(old) === JSON.stringify(h) ? old : h)))
        .catch(() => {});
    tick();
    const t = window.setInterval(tick, 2000);
    return () => {
      alive = false;
      window.clearInterval(t);
    };
  }, [running]);
  return heads;
}

/**
 * Muse has a single chat and only a CPU signal: remember that a run finished
 * until the toolbar is opened, so "done" survives a glance away.
 */
export function useFinishedApps(apps: Agent[]): [Record<string, true>, () => void] {
  const prev = useRef<Record<string, string>>({});
  const [done, setDone] = useState<Record<string, true>>({});
  useEffect(() => {
    const next: Record<string, true> = {};
    for (const a of apps) {
      if (prev.current[a.id] === "working" && a.status !== "working") next[a.id] = true;
      prev.current[a.id] = a.status;
    }
    if (Object.keys(next).length) setDone((d) => ({ ...d, ...next }));
  });
  return [done, () => setDone((d) => (Object.keys(d).length ? {} : d))];
}

/**
 * The faces to draw for the running apps: Grok Bot's busy bots (needs you, working,
 * unread) up to MAX_FACES, or the open chat when all are quiet; Muse as one face.
 */
export function appFaces(apps: Agent[], heads: GrokHead[], finished: Record<string, true>): { faces: AppFace[]; more: number } {
  const faces: AppFace[] = [];
  let more = 0;
  for (const agent of apps) {
    if (agent.kind === "grok-bot" && heads.length) {
      const busy = heads.filter((h) => h.status !== "idle");
      const pick = busy.length ? busy.slice(0, MAX_FACES) : [heads.find((h) => h.selected) ?? heads[0]];
      more += Math.max(0, busy.length - pick.length);
      for (const head of pick) {
        faces.push({ key: `${agent.id}:${head.id}`, agent, head, status: head.status, name: head.name, detail: head.preview });
      }
    } else {
      const status = agent.status === "working" ? "working" : finished[agent.id] ? "done" : "idle";
      faces.push({ key: agent.id, agent, status, name: agent.name, detail: null });
    }
  }
  return { faces, more };
}

/** A bot's face: its photo, a group's members, or a disc in its colour. */
function GrokFace({ head, size }: { head?: GrokHead; size: number }) {
  if (!head) return <AgentIcon kind="grok-bot" size={size} />;
  if (head.photo) return <img className="grok-face" src={head.photo} width={size} height={size} alt="" draggable={false} />;
  if (head.members.length) {
    const small = Math.round(size * 0.62);
    return (
      <span className={`grok-group grok-group--${Math.min(head.members.length, 3)}`} style={{ width: size, height: size }} aria-hidden>
        {head.members.slice(0, 3).map((color, i) => (
          <BotFace key={i} name="" color={color} size={small} />
        ))}
      </span>
    );
  }
  return <BotFace name={head.name} color={head.color} size={size} />;
}

/** A face in its status ring: pulsing while working, amber when it needs you, a dot for an unread reply.
 *  With faces switched off in Settings it is a plain status dot of `dot` size. */
export function AppFaceIcon({ face, size, dot }: { face: AppFace; size: number; dot: number }) {
  const on = useSettings((s) => (face.agent.kind === "grok-bot" ? s.facesGrok : s.facesMuse));
  const ring = useSettings((s) => s.workRing);
  if (!on) return <StatusDot status={face.status} size={dot} />;
  return (
    <span className={`app-face app-face--${face.status} ring-${ring}`} style={{ width: size, height: size } as CSSProperties}>
      {face.agent.kind === "grok-bot" ? <GrokFace head={face.head} size={size} /> : <AgentIcon kind={face.agent.kind} size={size} />}
    </span>
  );
}
