import { create } from "zustand";
import { persist } from "zustand/middleware";
import { emit, listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauriRuntime } from "../lib/herdrClient";

export type Theme = "grove" | "graphite" | "midnight" | "light";
export type Accent = "lime" | "blue" | "violet" | "pink" | "green" | "orange" | "teal";
export type Spinner =
  | "pearl"
  | "aurora"
  | "eclipse"
  | "nova"
  | "sphere"
  | "orbs"
  | "aura"
  | "pixel"
  | "bars"
  | "ring"
  | "comet"
  | "orbit"
  | "pulse"
  | "breathe";
export type NotchMode = "summary" | "agents" | "single";
export type Side = "right" | "left";
export type Anchor = "top" | "middle" | "bottom";
export type Size = "small" | "medium" | "large";
export type Motion = "full" | "calm" | "off";
/** "mouse" follows the pointer, "main" is the menu-bar display, any other value names one display. */
export type Screen = string;
export type Sound = "glass" | "pop" | "hero" | "purr" | "off";
export type Notify = "all" | "questions" | "off";
export type Glow = "aurora" | "ice" | "gold" | "accent" | "off";
export type Level = "low" | "mid" | "high";
/** Where an app shows up: the folded tab and the open column, only the column, or nowhere. */
export type AppPlace = "both" | "panel" | "off";
/** How a bot's face shows it is working: the old spinning arc or a calmer light. */
export type WorkRing = "glow" | "ripple" | "breathe" | "aurora" | "halo" | "badge" | "spin";
export type InboxKey = "ctrl-alt-space" | "ctrl-alt-i" | "alt-backquote" | "off";

export interface Settings {
  theme: Theme;
  accent: Accent;
  spinner: Spinner;
  restSpinner: Spinner;
  notch: NotchMode;
  showIdle: boolean;
  side: Side;
  anchor: Anchor;
  size: Size;
  motion: Motion;
  screen: Screen;
  /** How many dots the folded tab shows before it starts counting. */
  notchMax: number;
  /** Each kind of agent gets its own colour instead of the accent. */
  agentColors: boolean;
  /** Played when an agent finishes; "off" for silence. */
  sound: Sound;
  /** macOS banners: for finished work and questions, only questions, or none. */
  notify: Notify;
  /** "Working for 4 min" next to each agent. */
  timers: boolean;
  /** The light that follows the pointer over the column. */
  glow: Glow;
  glowStrength: Level;
  glowSize: Level;
  /** How far the light trails the pointer. */
  glowTail: Level;
  /** A burst of light from the tab when an agent finishes. */
  burst: boolean;
  /** Where the tab sits after being dragged, as a share of the screen height; null uses the anchor. */
  tabY: number | null;
  /** The key that opens and closes the Inbox from anywhere. */
  inboxKey: InboxKey;
  /** Bots' own faces in a status ring; off draws a plain status dot instead. */
  facesOmb: boolean;
  facesGrok: boolean;
  facesMuse: boolean;
  placeGrok: AppPlace;
  placeMuse: AppPlace;
  /** In "Panel" mode, still show up in the folded tab while working. */
  popGrok: boolean;
  popMuse: boolean;
  /** Language of the Settings panel. */
  lang: "en" | "ru" | "uk";
  /** Claude and Codex plan limits as rings in the open column. */
  usage: boolean;
  /** The working light around bot faces. */
  workRing: WorkRing;
}

export const DEFAULTS: Settings = {
  theme: "grove",
  accent: "lime",
  spinner: "sphere",
  restSpinner: "sphere",
  notch: "summary",
  showIdle: false,
  side: "right",
  anchor: "middle",
  size: "medium",
  motion: "full",
  screen: "mouse",
  notchMax: 3,
  agentColors: false,
  sound: "glass",
  notify: "all",
  timers: true,
  glow: "accent",
  glowStrength: "mid",
  glowSize: "mid",
  glowTail: "mid",
  burst: true,
  tabY: null,
  inboxKey: "ctrl-alt-space",
  facesOmb: true,
  facesGrok: true,
  facesMuse: true,
  placeGrok: "both",
  placeMuse: "both",
  popGrok: false,
  popMuse: false,
  lang: "en",
  usage: false,
  workRing: "glow",
};

const GLOW_STRENGTH: Record<Level, number> = { low: 0.55, mid: 1, high: 1.6 };
const GLOW_SIZE: Record<Level, number> = { low: 0.7, mid: 1, high: 1.4 };
/** How quickly each tail point catches up: faster means a shorter tail. */
export const GLOW_TAIL: Record<Level, number> = { low: 0.6, mid: 0.3, high: 0.16 };

/** Centre and edge colours of the pointer light; null means "use the accent". */
const GLOWS: Record<Exclude<Glow, "off">, [string, string] | null> = {
  aurora: ["120, 200, 255", "255, 205, 100"],
  ice: ["150, 215, 255", "90, 160, 255"],
  gold: ["255, 220, 130", "255, 170, 60"],
  accent: null,
};

export const ACCENTS: Record<Accent, string> = {
  lime: "207, 252, 52",
  blue: "10, 132, 255",
  violet: "167, 119, 255",
  pink: "255, 95, 162",
  green: "48, 209, 120",
  orange: "255, 159, 10",
  teal: "64, 200, 224",
};

/** Colours for "colour by agent": OpenMausBot violet, Claude coral, Codex green. */
export const AGENT_COLORS: Record<string, string> = {
  omb: "167, 119, 255",
  claude: "222, 125, 92",
  codex: "48, 200, 150",
};

export function agentTint(agent: { id: string; kind: string }): string | undefined {
  if (!useSettings.getState().agentColors) return undefined;
  if (agent.id.startsWith("omb:")) return AGENT_COLORS.omb;
  return AGENT_COLORS[agent.kind];
}

const SCALE: Record<Size, number> = { small: 0.88, medium: 1, large: 1.14 };

interface SettingsState extends Settings {
  set: <K extends keyof Settings>(key: K, value: Settings[K]) => void;
  reset: () => void;
}

export const useSettings = create<SettingsState>()(
  persist(
    (set) => ({
      ...DEFAULTS,
      set: (key, value) => set({ [key]: value } as Partial<Settings>),
      reset: () => set(DEFAULTS),
    }),
    {
      name: "side-star.settings",
      version: 2,
      // v2 brought the new animations; move people off the old default onto the sphere.
      migrate: (saved, version) => {
        const s = saved as Partial<Settings>;
        if (version < 2 && (!s.spinner || s.spinner === "ring")) s.spinner = "sphere";
        return s as SettingsState;
      },
      merge: (saved, current) => ({ ...current, ...(saved as Partial<Settings>) }) },
  ),
);

/** Mirrors the settings onto <html> as data attributes and CSS variables. */
function apply(s: Settings) {
  const root = document.documentElement;
  root.dataset.theme = s.theme;
  root.dataset.side = s.side;
  const y = typeof s.tabY === "number" ? s.tabY : null;
  // A dragged tab lays its panels out like the nearest preset.
  root.dataset.anchor = y === null ? s.anchor : y < 0.38 ? "top" : y > 0.62 ? "bottom" : "middle";
  if (y === null) root.style.removeProperty("--tab-y");
  else root.style.setProperty("--tab-y", `${(y * 100).toFixed(2)}%`);
  root.dataset.motion = s.motion;
  root.dataset.accent = s.accent;
  root.style.setProperty("--accent", s.theme === "light" && s.accent === "lime" ? "70, 105, 0" : ACCENTS[s.accent]);
  const bright = ["lime", "green", "orange", "teal"].includes(s.accent) && !(s.theme === "light" && s.accent === "lime");
  root.style.setProperty("--on-accent", bright ? "#10170a" : "#fff");
  root.style.setProperty("--ui-scale", String(SCALE[s.size]));
  root.dataset.glow = s.glow ?? "aurora";
  const glow = s.glow && s.glow !== "off" ? GLOWS[s.glow] : null;
  const [g1, g2] = glow ?? [ACCENTS[s.accent], ACCENTS[s.accent]];
  root.style.setProperty("--g1", g1);
  root.style.setProperty("--g2", g2);
  root.style.setProperty("--glow-a", String(GLOW_STRENGTH[s.glowStrength ?? "mid"]));
  root.style.setProperty("--glow-s", String(GLOW_SIZE[s.glowSize ?? "mid"]));
}

apply(useSettings.getState());
useSettings.subscribe(apply);

// The overlay and the Settings window are separate pages: each change is passed to the other.
if (isTauriRuntime()) {
  const me = getCurrentWindow().label;
  let incoming = false;
  const data = (s: SettingsState): Settings => {
    const { set: _set, reset: _reset, ...rest } = s;
    return rest;
  };
  void listen<{ from: string; data: Settings }>("settings-sync", (e) => {
    if (e.payload.from === me) return;
    incoming = true;
    useSettings.setState(e.payload.data);
    incoming = false;
  });
  // A newly opened window asks for the current settings.
  void listen<{ from: string }>("settings-ask", (e) => {
    if (e.payload.from !== me) void emit("settings-sync", { from: me, data: data(useSettings.getState()) });
  });
  useSettings.subscribe((s) => {
    if (!incoming) void emit("settings-sync", { from: me, data: data(s) });
  });
  if (me !== "main") void emit("settings-ask", { from: me });
}
