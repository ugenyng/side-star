import { create } from "zustand";
import type { Agent, InboxItem, Snapshot } from "@side-star/shared";
import {
  answerOption,
  answerText,
  focusWindow,
  hooksConnected,
  newAgent,
  notify,
  ombPair,
  ombPaired,
  ombPress,
  playSound,
  poll,
  returnFocus,
  setHooks,
  stopAgent,
} from "../lib/herdrClient";
import { agentTint, useSettings } from "./settings";

const UNDO_MS = 2000;

const clip = (text: string) => {
  const line = text.replace(/\s+/g, " ").trim();
  return line.length > 140 ? `${line.slice(0, 139)}…` : line;
};

/** When each agent entered its current status, for sources that do not report it. */
const seenSince = new Map<string, { status: string; at: number }>();

function trackSince(agents: Agent[]) {
  const now = Date.now();
  for (const a of agents) {
    const known = seenSince.get(a.id);
    if (!known || known.status !== a.status) seenSince.set(a.id, { status: a.status, at: now });
  }
}

/** Ms since the epoch when the agent's current status began. */
export function statusSince(agent: Agent): number | undefined {
  return agent.since ?? seenSince.get(agent.id)?.at;
}
const ANSWERED_HIDE_MS = 5000;

/** A button pressed on an OpenMausBot form, with what was filled in. */
export interface Press {
  ref: string;
  values: Record<string, string | boolean>;
  other: Record<string, string>;
}

const NOT_PAIRED = "omb:not-paired";

interface Pending {
  item: InboxItem;
  option: number | null;
  text: string | null;
  press?: Press;
  sendAt: number;
  timer: number;
}

export interface Toast {
  id: number;
  text: string;
  agent?: string;
  tone: "pending" | "ok" | "error";
  until?: number;
}

/** Where a Talk request goes: an agent's pane id, or a new agent of that kind. */
export type TalkTarget = { agentId: string } | { newKind: string };

interface AppState {
  snapshot: Snapshot | null;
  cardOpen: boolean;
  activeId: string | null;
  direction: 1 | -1;
  pending: Pending | null;
  toast: Toast | null;
  /** The last time agents finished, for the tab's burst. */
  burst: { at: number; tint: string; agentId?: string } | null;
  draft: string;
  dismissed: Set<string>;
  answeredAt: Map<string, number>;
  seen: Set<string>;
  talkOpen: boolean;
  settingsOpen: boolean;
  talkText: string;
  talkTarget: TalkTarget | null;
  talkShot: string | null;
  lastAgentId: string | null;
  /** Side Star is paired with OpenMausBot; null until checked. */
  ombPaired: boolean | null;
  /** Claude Code or Codex report here through hooks; null until checked. */
  hooksOn: boolean | null;

  refresh: () => Promise<void>;
  visibleInbox: () => InboxItem[];
  activeItem: () => InboxItem | null;
  openCard: (agentId?: string) => void;
  closeCard: () => void;
  next: () => void;
  prev: () => void;
  choose: (option: number) => void;
  sendDraft: () => void;
  pressForm: (press: Press) => void;
  checkOmb: () => Promise<void>;
  checkHooks: () => Promise<void>;
  /** Adds or removes the hooks; returns what went wrong, if anything. */
  setHooks: (on: boolean) => Promise<string | null>;
  pairOmb: (code: string) => Promise<boolean>;
  stopAgent: (agent: Agent) => Promise<void>;
  cancelPending: () => boolean;
  clearActive: () => void;
  setDraft: (value: string) => void;
  openTalk: (shot?: string | null) => void;
  closeTalk: () => void;
  setTalkText: (value: string) => void;
  setTalkTarget: (target: TalkTarget) => void;
  sendTalk: () => Promise<void>;
  toggleSettings: (open?: boolean) => void;
}

function sameSet<T>(a: Set<T>, b: Set<T>) {
  return a.size === b.size && [...a].every((x) => b.has(x));
}

function sameMap<K, V>(a: Map<K, V>, b: Map<K, V>) {
  return a.size === b.size && [...a].every(([k, v]) => b.get(k) === v);
}

/** Cleared cards stay cleared after Side Star restarts. */
const DISMISSED_KEY = "side-star.dismissed";
function loadDismissed(): Set<string> {
  try {
    return new Set(JSON.parse(localStorage.getItem(DISMISSED_KEY) ?? "[]") as string[]);
  } catch {
    return new Set();
  }
}

let toastTimer = 0;
let toastSeq = 0;

export function showToast(toast: Omit<Toast, "id">, ms?: number) {
  window.clearTimeout(toastTimer);
  useAppStore.setState({ toast: { ...toast, id: ++toastSeq } });
  if (ms) toastTimer = window.setTimeout(() => useAppStore.setState({ toast: null }), ms);
}

/** Open cards, the chat with the latest activity first. */
export function visible(state: Pick<AppState, "snapshot" | "dismissed" | "answeredAt">): InboxItem[] {
  const since = new Map((state.snapshot?.agents ?? []).map((a) => [a.id, a.since ?? 0]));
  return (state.snapshot?.inbox ?? [])
    .filter((i) => !state.dismissed.has(i.id) && !state.answeredAt.has(i.id))
    .sort((a, b) => (since.get(b.agentId) ?? 0) - (since.get(a.agentId) ?? 0));
}

/** The agent Talk should default to: the one you last dealt with, else one that is free. */
function defaultTarget(agents: Agent[], last: string | null): TalkTarget | null {
  const lastAgent = agents.find((a) => a.id === last);
  if (lastAgent) return { agentId: lastAgent.id };
  const free = agents.find((a) => a.status === "idle" || a.status === "done") ?? agents[0];
  return free ? { agentId: free.id } : { newKind: "claude" };
}

export const useAppStore = create<AppState>((set, get) => ({
  snapshot: null,
  cardOpen: false,
  activeId: null,
  direction: 1,
  pending: null,
  toast: null,
  burst: null,
  draft: "",
  dismissed: loadDismissed(),
  answeredAt: new Map(),
  seen: new Set(),
  talkOpen: false,
  settingsOpen: false,
  talkText: "",
  talkTarget: null,
  talkShot: null,
  lastAgentId: null,
  ombPaired: null,
  hooksOn: null,

  refresh: async () => {
    let snapshot: Snapshot;
    try {
      snapshot = await poll();
    } catch (err) {
      console.error(err);
      return;
    }
    snapshot = withoutOffApps(snapshot);
    const ids = new Set(snapshot.inbox.map((i) => i.id));
    const now = Date.now();
    const { dismissed, answeredAt, seen, pending, draft, talkOpen } = get();

    const nextDismissed = dismissed.size > 500 ? new Set([...dismissed].slice(-500)) : dismissed;
    const nextAnswered = new Map(
      [...answeredAt].filter(([id, at]) => ids.has(id) && now - at < ANSWERED_HIDE_MS),
    );
    const list = visible({ snapshot, dismissed: nextDismissed, answeredAt: nextAnswered });
    // Questions pop the card open; finished work just waits in the Inbox.
    const fresh = list.find((i) => !seen.has(i.id) && i.kind !== "done");
    const nextSeen = new Set([...seen].filter((id) => ids.has(id)));
    list.forEach((i) => nextSeen.add(i.id));

    // Keep the same objects when nothing changed, so a quiet poll re-renders nothing.
    const prev = get().snapshot;
    // A chime when an agent goes from working to finished.
    trackSince(snapshot.agents);
    if (prev) {
      const was = new Map(prev.agents.map((a) => [a.id, a.status]));
      const finished = snapshot.agents.filter((a) => a.status === "done" && was.get(a.id) === "working");
      const asking = snapshot.agents.filter((a) => a.status === "needs_you" && was.get(a.id) !== "needs_you");
      const { sound, notify: banners } = useSettings.getState();
      if (finished.length) {
        void playSound(sound);
        const one = finished.length === 1 ? agentTint(finished[0]) : undefined;
        useAppStore.setState({
          burst: { at: Date.now(), tint: one ?? "52, 199, 89", agentId: finished.length === 1 ? finished[0].id : undefined },
        });
      }
      const itemOf = (a: Agent) => snapshot.inbox.find((i) => i.agentId === a.id);
      if (banners !== "off") {
        for (const a of asking) {
          const item = itemOf(a);
          void notify(`${a.name} needs you`, clip(item?.question || item?.command || a.title || "Waiting for your answer"));
        }
      }
      if (banners === "all") {
        for (const a of finished) {
          const item = itemOf(a);
          void notify(`${a.name} finished`, clip(item?.message || a.title || "Done"));
        }
      }
    }
    const patch: Partial<AppState> = {};
    if (!prev || JSON.stringify(prev) !== JSON.stringify(snapshot)) patch.snapshot = snapshot;
    if (!sameSet(dismissed, nextDismissed)) patch.dismissed = nextDismissed;
    if (!sameMap(answeredAt, nextAnswered)) patch.answeredAt = nextAnswered;
    if (!sameSet(seen, nextSeen)) patch.seen = nextSeen;
    const busy = pending !== null || draft.trim() !== "" || talkOpen || get().settingsOpen;
    // A question on screen stays put: swapping it could send the next keypress to another agent.
    const { cardOpen, activeId } = get();
    const reading = cardOpen && !pending ? (get().activeItem()?.id ?? activeId) : null;
    const read = list.find((i) => i.id === reading);
    if (read && read.kind !== "done") {
      patch.activeId = read.id;
    } else if (fresh && !busy) {
      patch.cardOpen = true;
      patch.activeId = fresh.id;
    } else if (read) {
      patch.activeId = read.id;
    }
    if (patch.activeId === activeId) delete patch.activeId;
    if (list.length === 0 && !pending && get().cardOpen && get().visibleInbox().length > 0) patch.cardOpen = false;
    if (Object.keys(patch).length) set(patch);
  },

  visibleInbox: () => visible(get()),

  activeItem: () => {
    const { activeId, pending } = get();
    if (pending) return pending.item;
    const list = get().visibleInbox();
    return list.find((i) => i.id === activeId) ?? list[0] ?? null;
  },

  openCard: (agentId) => {
    const list = get().visibleInbox();
    let target = agentId ? list.find((i) => i.agentId === agentId) : list[0];
    let dismissed = get().dismissed;
    // A cleared card comes back when you click its agent.
    const cleared = agentId && !target ? get().snapshot?.inbox.find((i) => i.agentId === agentId && dismissed.has(i.id)) : undefined;
    if (cleared) {
      dismissed = new Set(dismissed);
      dismissed.delete(cleared.id);
      target = cleared;
    }
    set({ cardOpen: true, talkOpen: false, settingsOpen: false, dismissed, activeId: target?.id ?? get().activeId });
  },

  closeCard: () => {
    set({ cardOpen: false, draft: "" });
    void returnFocus();
  },

  next: () => step(1),
  prev: () => step(-1),

  choose: (option) => {
    const item = get().activeItem();
    if (!item || get().pending || option >= item.options.length) return;
    if (option === item.freeTextOption && !get().draft.trim()) {
      document.querySelector<HTMLInputElement>(".card__reply input")?.focus();
      return;
    }
    schedule(item, option, option === item.freeTextOption ? get().draft.trim() : null);
  },

  sendDraft: () => {
    const item = get().activeItem();
    const text = get().draft.trim();
    if (!item || !text || get().pending) return;
    schedule(item, null, text);
  },

  pressForm: (press) => {
    const item = get().activeItem();
    if (!item?.form || get().pending) return;
    schedule(item, null, null, press);
  },

  checkOmb: async () => {
    set({ ombPaired: await ombPaired().catch(() => false) });
  },

  checkHooks: async () => {
    set({ hooksOn: await hooksConnected().catch(() => false) });
  },

  setHooks: async (on) => {
    const error = await setHooks(on).then(() => null, String);
    await get().checkHooks();
    return error;
  },

  stopAgent: async (agent) => {
    showToast({ text: "Stopping…", agent: agent.name, tone: "pending" });
    try {
      await stopAgent(agent.id);
      showToast({ text: "Stopped", agent: agent.name, tone: "ok" }, 1800);
    } catch (err) {
      if (String(err) === NOT_PAIRED) set({ ombPaired: false });
      showToast({ text: String(err) === NOT_PAIRED ? "Connect OpenMausBot in Settings → Agents" : String(err), tone: "error" }, 4000);
    }
  },

  pairOmb: async (code) => {
    try {
      await ombPair(code);
      set({ ombPaired: true });
      showToast({ text: "Connected to OpenMausBot", tone: "ok" }, 1800);
      return true;
    } catch (err) {
      showToast({ text: String(err), tone: "error" }, 4000);
      return false;
    }
  },

  cancelPending: () => {
    const { pending } = get();
    if (!pending) return false;
    // Already on its way: too late to take back.
    if (Date.now() >= pending.sendAt) return true;
    window.clearTimeout(pending.timer);
    set({ pending: null });
    showToast({ text: "Not sent", tone: "ok" }, 1200);
    return true;
  },

  clearActive: () => {
    const item = get().activeItem();
    if (!item || get().pending) return;
    const dismissed = new Set(get().dismissed);
    dismissed.add(item.id);
    set({ dismissed, draft: "", direction: 1 });
    if (get().visibleInbox().length === 0) get().closeCard();
  },

  setDraft: (value) => set({ draft: value }),

  openTalk: (shot = null) => {
    const { snapshot, lastAgentId, talkTarget } = get();
    const agents = snapshot?.agents ?? [];
    const stillThere =
      talkTarget && ("newKind" in talkTarget || agents.some((a) => a.id === talkTarget.agentId));
    set({
      talkOpen: true,
      cardOpen: false,
      settingsOpen: false,
      talkShot: shot ?? get().talkShot,
      talkTarget: stillThere ? talkTarget : defaultTarget(agents, lastAgentId),
    });
    void focusWindow();
  },

  closeTalk: () => {
    set({ talkOpen: false, talkText: "", talkShot: null });
    void returnFocus();
  },

  setTalkText: (value) => set({ talkText: value }),
  setTalkTarget: (target) => set({ talkTarget: target }),

  sendTalk: async () => {
    const { talkText, talkTarget, talkShot, snapshot } = get();
    const words = talkText.trim();
    if ((!words && !talkShot) || !talkTarget) return;
    const text = talkShot ? `${words}\n\n[Screenshot: ${talkShot}]`.trim() : words;
    set({ talkOpen: false, talkText: "", talkShot: null });
    void returnFocus();

    if ("newKind" in talkTarget) {
      const near = snapshot?.agents.find((a) => a.id === get().lastAgentId) ?? snapshot?.agents[0];
      showToast({ text: "Starting a new", agent: talkTarget.newKind, tone: "pending" });
      try {
        const name = await newAgent(talkTarget.newKind, near?.cwd ?? "", text);
        showToast({ text: "Sent to", agent: name, tone: "ok" }, 2200);
      } catch (err) {
        showToast({ text: String(err), tone: "error" }, 4500);
      }
      return;
    }

    const agent = snapshot?.agents.find((a) => a.id === talkTarget.agentId);
    set({ lastAgentId: talkTarget.agentId });
    try {
      await answerText(talkTarget.agentId, null, text);
      showToast({ text: "Sent to", agent: agent?.name, tone: "ok" }, 2200);
    } catch (err) {
      if (String(err) === NOT_PAIRED) set({ ombPaired: false });
      showToast({ text: String(err) === NOT_PAIRED ? "Connect OpenMausBot in Settings → Agents" : String(err), tone: "error" }, 4500);
    }
    void get().refresh();
  },

  toggleSettings: (open) => {
    const next = open ?? !get().settingsOpen;
    set(next ? { settingsOpen: true, cardOpen: false, talkOpen: false } : { settingsOpen: false });
  },
}));

/** Grok Bot or Muse switched off in Settings is gone everywhere: no faces, cards, chimes or banners. */
function withoutOffApps(snapshot: Snapshot): Snapshot {
  const { placeGrok, placeMuse } = useSettings.getState();
  if (placeGrok !== "off" && placeMuse !== "off") return snapshot;
  const off = (a: Agent) => a.id.startsWith("app:") && (a.kind === "grok-bot" ? placeGrok : placeMuse) === "off";
  const gone = new Set(snapshot.agents.filter(off).map((a) => a.id));
  if (!gone.size) return snapshot;
  return { ...snapshot, agents: snapshot.agents.filter((a) => !gone.has(a.id)), inbox: snapshot.inbox.filter((i) => !gone.has(i.agentId)) };
}

function step(direction: 1 | -1) {
  const { visibleInbox, activeItem, pending } = useAppStore.getState();
  const list = visibleInbox();
  const current = activeItem();
  if (list.length < 2 || !current || pending) return;
  const idx = list.findIndex((i) => i.id === current.id);
  const next = list[(idx + direction + list.length) % list.length];
  useAppStore.setState({ activeId: next.id, draft: "", direction });
}

function schedule(item: InboxItem, option: number | null, text: string | null, press?: Press) {
  if (item.agentId.startsWith("omb:") && useAppStore.getState().ombPaired === false) {
    showToast({ text: "Connect OpenMausBot first — enter the code in the card", tone: "error" }, 3500);
    return;
  }
  const timer = window.setTimeout(() => void deliver(), UNDO_MS);
  const sendAt = Date.now() + UNDO_MS;
  useAppStore.setState({
    pending: { item, option, text, press, sendAt, timer },
    lastAgentId: item.agentId,
  });
  showToast({ text: "Sending to", agent: item.agentName, tone: "pending", until: sendAt });
}

async function deliver() {
  const { pending } = useAppStore.getState();
  if (!pending) return;
  const { item, option, text, press } = pending;
  const set = useAppStore.setState;
  // The two seconds are over, so the toast stops offering Undo.
  set({ pending: { ...pending, sendAt: Math.min(pending.sendAt, Date.now()) } });
  showToast({ text: "Sending to", agent: item.agentName, tone: "pending" });
  try {
    if (press && item.form) {
      await ombPress(item.form, press.ref, press.values, press.other);
    } else if (text !== null) {
      await answerText(item.agentId, item.rawQuestion || null, text);
    } else if (option !== null) {
      await answerOption(item.agentId, item.rawQuestion, option);
    }
    const answeredAt = new Map(useAppStore.getState().answeredAt);
    answeredAt.set(item.id, Date.now());
    set({ pending: null, draft: "", answeredAt, direction: 1 });
    showToast({ text: "Sent to", agent: item.agentName, tone: "ok" }, 1800);
    const left = useAppStore.getState().visibleInbox();
    if (left.length === 0) {
      useAppStore.getState().closeCard();
    } else {
      set({ activeId: left[0].id });
    }
    void useAppStore.getState().refresh();
  } catch (err) {
    set({ pending: null });
    if (String(err) === NOT_PAIRED) {
      set({ ombPaired: false });
      showToast({ text: "Connect OpenMausBot to answer from here", tone: "error" }, 3500);
    } else {
      showToast({ text: String(err), tone: "error" }, 4000);
    }
  }
}

useAppStore.subscribe((state, prev) => {
  if (state.dismissed === prev.dismissed) return;
  try {
    localStorage.setItem(DISMISSED_KEY, JSON.stringify([...state.dismissed]));
  } catch {
    // Storage off: clearing still works until restart.
  }
});
