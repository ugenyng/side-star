import { useEffect, useState, type ReactNode } from "react";
import { emit } from "@tauri-apps/api/event";
import { isTauriRuntime, listDisplays, ombUnpair, playSound } from "../lib/herdrClient";
import { useAppStore } from "../store/appStore";
import { OmbPair } from "./OmbForm";
import { ACCENTS, useSettings, type AppPlace, type Level, type Settings as SettingsData, type Spinner, type WorkRing } from "../store/settings";
import "./FaceRing.css";
import { StatusDot } from "./StatusDot";
import { AgentIcon } from "./AgentIcon";
import { BotFace } from "./BotFace";
import { Star } from "./Star";
import { useT } from "../lib/i18n";
import "./Settings.css";

const SPINNERS: { value: Spinner; label: string }[] = [
  { value: "sphere", label: "Sphere" },
  { value: "pearl", label: "Pearl" },
  { value: "aurora", label: "Aurora" },
  { value: "eclipse", label: "Eclipse" },
  { value: "nova", label: "Nova" },
  { value: "orbs", label: "Orbs" },
  { value: "aura", label: "Aura" },
  { value: "pixel", label: "Pixel" },
  { value: "bars", label: "Bars" },
  { value: "ring", label: "Ring" },
  { value: "comet", label: "Comet" },
  { value: "orbit", label: "Orbit" },
  { value: "pulse", label: "Pulse" },
  { value: "breathe", label: "Breathe" },
];

const THEMES = [
  { value: "grove", label: "Grove", swatch: "#085541" },
  { value: "graphite", label: "Graphite", swatch: "#2a2a2d" },
  { value: "midnight", label: "Midnight", swatch: "#050506" },
  { value: "light", label: "Light", swatch: "#f1f1f3" },
] as const;

/** Hooks in the agents' own settings: added only when the person asks for it here. */
function HooksLink() {
  const on = useAppStore((s) => s.hooksOn);
  const setHooks = useAppStore((s) => s.setHooks);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const t = useT();
  const press = async () => {
    setBusy(true);
    setError(await setHooks(!on));
    setBusy(false);
  };
  return (
    <>
      <Row label="Claude Code and Codex" hint="Adds hooks to ~/.claude/settings.json and ~/.codex/hooks.json, so questions land here">
        <button type="button" className={on ? "set__link" : "of-button of-button--main"} disabled={on === null || busy} onClick={() => void press()}>
          {t(on ? "Connected · Disconnect" : "Connect")}
        </button>
      </Row>
      {error ? <p className="set__error">{error}</p> : null}
    </>
  );
}

/** Whether answers to OpenMausBot go straight back from the cards. */
function OmbLink() {
  const paired = useAppStore((s) => s.ombPaired);
  const t = useT();
  if (paired === false) return <OmbPair />;
  return (
    <Row label="OpenMausBot" hint="Answers from the cards go straight to its chats">
      <button
        type="button"
        className="set__link"
        onClick={async () => {
          await ombUnpair();
          useAppStore.setState({ ombPaired: false });
        }}
      >
        {t("Connected · Disconnect")}
      </button>
    </Row>
  );
}

function Row({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  const t = useT();
  return (
    <div className="set__row">
      <span className="set__label">
        {t(label)}
        {hint ? <small>{t(hint)}</small> : null}
      </span>
      {children}
    </div>
  );
}

const LEVELS: { value: Level; label: string }[] = [
  { value: "low", label: "Low" },
  { value: "mid", label: "Medium" },
  { value: "high", label: "High" },
];

function Segmented<K extends keyof SettingsData>({
  name,
  options,
}: {
  name: K;
  options: { value: SettingsData[K]; label: string }[];
}) {
  const value = useSettings((s) => s[name]);
  const set = useSettings((s) => s.set);
  const t = useT();
  const idx = Math.max(0, options.findIndex((o) => o.value === value));
  return (
    <div className="set__seg" style={{ "--n": options.length, "--at": idx } as React.CSSProperties}>
      <span className="set__seg-thumb" />
      {options.map((o) => (
        <button
          key={String(o.value)}
          type="button"
          className={o.value === value ? "is-on" : ""}
          onClick={() => set(name, o.value)}
        >
          {t(o.label)}
        </button>
      ))}
    </div>
  );
}

function Switch({ name }: { name: "showIdle" | "agentColors" | "timers" | "burst" | "popGrok" | "popMuse" | "usage" }) {
  const on = useSettings((s) => s[name]);
  const set = useSettings((s) => s.set);
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      className={`set__switch ${on ? "is-on" : ""}`}
      onClick={() => set(name, !on)}
    >
      <span />
    </button>
  );
}

function Stepper({ value, min, max, onChange }: { value: number; min: number; max: number; onChange: (v: number) => void }) {
  return (
    <div className="set__stepper">
      <button type="button" aria-label="Fewer" disabled={value <= min} onClick={() => onChange(value - 1)}>
        −
      </button>
      <span className="set__dots" aria-label={`${value} dots`}>
        {Array.from({ length: max }, (_, i) => (
          <i key={i} className={i < value ? "is-on" : ""} />
        ))}
      </span>
      <button type="button" aria-label="More" disabled={value >= max} onClick={() => onChange(value + 1)}>
        +
      </button>
    </div>
  );
}

/** Follow the pointer, stay on the main display, or stay on one chosen display. */
function ScreenPicker() {
  const screen = useSettings((s) => s.screen);
  const set = useSettings((s) => s.set);
  const [displays, setDisplays] = useState<string[]>([]);
  const t = useT();

  useEffect(() => {
    let alive = true;
    const load = () => void listDisplays().then((d) => alive && setDisplays(d));
    load();
    const t = window.setInterval(load, 3000); // monitors come and go while this is open
    return () => {
      alive = false;
      window.clearInterval(t);
    };
  }, []);

  const pinned = screen !== "mouse" && screen !== "main";
  const options = [
    { value: "mouse", label: t("Follow mouse"), note: t("Moves to the display you are working on") },
    { value: "main", label: t("Main display"), note: displays[0] ? `${t("With the menu bar")} · ${displays[0]}` : t("With the menu bar") },
    ...displays.map((name) => ({ value: name, label: name, note: t("Always here") })),
    ...(pinned && !displays.includes(screen)
      ? [{ value: screen, label: screen, note: t("Not connected · on the main display for now") }]
      : []),
  ];

  return (
    <div className="set__screens">
      <span className="set__label">{t("Screen")}</span>
      <div className="set__screen-list">
        {options.map((o) => (
          <button
            key={o.value}
            type="button"
            className={`set__screen ${screen === o.value ? "is-on" : ""}`}
            onClick={() => set("screen", o.value)}
          >
            <span className={`set__screen-icon set__screen-icon--${o.value === "mouse" ? "mouse" : "display"}`} />
            <span className="set__screen-text">
              {o.label}
              <small>{o.note}</small>
            </span>
            <span className="set__radio" />
          </button>
        ))}
      </div>
    </div>
  );
}

const PLACES: { value: AppPlace; label: string }[] = [
  { value: "both", label: "Tab + panel" },
  { value: "panel", label: "Panel" },
  { value: "off", label: "Off" },
];
const PLACE_HINT: Record<string, string> = {
  both: "Always in view",
  panel: "Only in the open column",
  off: "Removed everywhere: no faces, cards, sounds or banners",
};

const FACES = [
  { key: "facesOmb", label: "OpenMausBot", face: <BotFace name="O" color="violet" size={18} /> },
  { key: "facesGrok", label: "Grok Bot", face: <AgentIcon kind="grok-bot" size={18} /> },
  { key: "facesMuse", label: "Muse", face: <AgentIcon kind="muse" size={18} /> },
] as const;

/** Each bot source shows its faces or, switched off, the plain status dots. Each chip previews its choice. */
function FacePicker() {
  const s = useSettings();
  const t = useT();
  return (
    <div className="set__faces">
      <span className="set__label">
        {t("Avatars")}
        <small>{t("Bots' faces in a status ring · off shows a dot")}</small>
      </span>
      <div className="set__face-list">
        {FACES.map((f) => (
          <button
            key={f.key}
            type="button"
            role="switch"
            aria-checked={s[f.key]}
            className={`set__face ${s[f.key] ? "is-on" : ""}`}
            onClick={() => s.set(f.key, !s[f.key])}
          >
            <span className="set__face-icon">{s[f.key] ? f.face : <StatusDot status="working" size={11} />}</span>
            {f.label}
          </button>
        ))}
      </div>
    </div>
  );
}

const RINGS: { value: WorkRing; label: string }[] = [
  { value: "glow", label: "Glow" },
  { value: "ripple", label: "Ripple" },
  { value: "breathe", label: "Breathe" },
  { value: "aurora", label: "Aurora" },
  { value: "halo", label: "Halo" },
  { value: "badge", label: "Dots" },
  { value: "spin", label: "Spin" },
];

/** How a working bot's face is lit; every chip is a live preview on a real face. */
function RingPicker() {
  const s = useSettings();
  const t = useT();
  return (
    <div className="set__faces">
      <span className="set__label">
        {t("Working light")}
        <small>{t("Around a bot's face while it works")}</small>
      </span>
      <div className="set__rings">
        {RINGS.map((r) => (
          <button
            key={r.value}
            type="button"
            aria-pressed={s.workRing === r.value}
            className={`set__spinner ${s.workRing === r.value ? "is-on" : ""}`}
            onClick={() => s.set("workRing", r.value)}
          >
            <span className={`app-face app-face--working ring-${r.value}`} style={{ width: 22, height: 22 }}>
              <BotFace name="N" color="blue" size={22} />
            </span>
            <span>{t(r.label)}</span>
          </button>
        ))}
      </div>
    </div>
  );
}

const SOUNDS: { value: SettingsData["sound"]; label: string }[] = [
  { value: "glass", label: "Glass" },
  { value: "pop", label: "Pop" },
  { value: "hero", label: "Hero" },
  { value: "purr", label: "Purr" },
  { value: "off", label: "Off" },
];

function SoundPicker() {
  const sound = useSettings((s) => s.sound);
  const set = useSettings((s) => s.set);
  const t = useT();
  const idx = Math.max(0, SOUNDS.findIndex((o) => o.value === sound));
  return (
    <div className="set__seg" style={{ "--n": SOUNDS.length, "--at": idx } as React.CSSProperties}>
      <span className="set__seg-thumb" />
      {SOUNDS.map((o) => (
        <button
          key={o.value}
          type="button"
          className={o.value === sound ? "is-on" : ""}
          onClick={() => {
            set("sound", o.value);
            void playSound(o.value);
          }}
        >
          {t(o.label)}
        </button>
      ))}
    </div>
  );
}

type Tab = "look" | "agents" | "tab";
const TABS: { value: Tab; label: string; icon: ReactNode }[] = [
  {
    value: "look",
    label: "Look",
    icon: (
      <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.6">
        <circle cx="10" cy="10" r="7" />
        <path d="M10 3a7 7 0 0 0 0 14Z" fill="currentColor" />
      </svg>
    ),
  },
  {
    value: "agents",
    label: "Agents",
    icon: (
      <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round">
        <path d="M10 2.5l1.8 4.7 4.7 1.8-4.7 1.8L10 15.5l-1.8-4.7L3.5 9l4.7-1.8Z" />
      </svg>
    ),
  },
  {
    value: "tab",
    label: "Edge tab",
    icon: (
      <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.6">
        <rect x="3" y="3.5" width="14" height="13" rx="3" />
        <path d="M13.5 7v6" strokeLinecap="round" />
      </svg>
    ),
  },
];

function Section({ title, children }: { title: string; children: ReactNode }) {
  const t = useT();
  return (
    <section className="setwin__section">
      <h2>{t(title)}</h2>
      <div className="setwin__card">{children}</div>
    </section>
  );
}

/** The very first time, start where the agents get connected. */
function firstTab(): Tab {
  if (localStorage.getItem("side-star.welcomed") || !isTauriRuntime()) return "look";
  return "agents";
}

/** The full Settings window: sections on the left, roomy pages on the right. */
export function SettingsWindow() {
  const s = useSettings();
  const t = useT();
  const [tab, setTab] = useState<Tab>(firstTab);
  const [rest, setRest] = useState(false);
  const spinnerKey = rest ? "restSpinner" : "spinner";
  const current = TABS.find((x) => x.value === tab) ?? TABS[0];

  useEffect(() => {
    localStorage.setItem("side-star.welcomed", "1");
    void useAppStore.getState().checkOmb();
    void useAppStore.getState().checkHooks();
    // Pairing happens here, but the overlay is the one that answers OpenMausBot.
    return useAppStore.subscribe((st, prev) => {
      if (prev.ombPaired !== null && st.ombPaired !== prev.ombPaired) void emit("omb-changed");
      if (prev.hooksOn !== null && st.hooksOn !== prev.hooksOn) void emit("hooks-changed");
    });
  }, []);

  return (
    <div className="setwin">
      <aside className="setwin__side" data-tauri-drag-region>
        <div className="setwin__brand" data-tauri-drag-region>
          <Star size={22} /> Side Star
        </div>
        <nav className="setwin__nav">
          {TABS.map((x) => (
            <button key={x.value} type="button" className={x.value === tab ? "is-on" : ""} onClick={() => setTab(x.value)}>
              {x.icon}
              {t(x.label)}
            </button>
          ))}
        </nav>
        <button type="button" className="setwin__reset" onClick={s.reset}>
          {t("Reset to defaults")}
        </button>
      </aside>

      <main className="setwin__main">
        <header className="setwin__head" data-tauri-drag-region>
          <h1 data-tauri-drag-region>{t(current.label)}</h1>
        </header>
        <div key={tab} className="setwin__page">
          {tab === "look" ? (
            <>
              <Section title="General">
                <Row label="Language">
                  <Segmented
                    name="lang"
                    options={[
                      { value: "en", label: "English" },
                      { value: "ru", label: "Русский" },
                      { value: "uk", label: "Українська" },
                    ]}
                  />
                </Row>
                <Row label="Theme">
                  <div className="set__themes">
                    {THEMES.map((x) => (
                      <button
                        key={x.value}
                        type="button"
                        className={`set__theme ${s.theme === x.value ? "is-on" : ""}`}
                        onClick={() => s.set("theme", x.value)}
                      >
                        <span style={{ background: x.swatch }} />
                        {t(x.label)}
                      </button>
                    ))}
                  </div>
                </Row>
                <Row label="Accent">
                  <div className="set__accents">
                    {Object.entries(ACCENTS).map(([name, rgb]) => (
                      <button
                        key={name}
                        type="button"
                        aria-label={name}
                        className={s.accent === name ? "is-on" : ""}
                        style={{ "--c": rgb } as React.CSSProperties}
                        onClick={() => s.set("accent", name as SettingsData["accent"])}
                      />
                    ))}
                  </div>
                </Row>
                <Row label="Size">
                  <Segmented
                    name="size"
                    options={[
                      { value: "small", label: "S" },
                      { value: "medium", label: "M" },
                      { value: "large", label: "L" },
                    ]}
                  />
                </Row>
                <Row label="Motion">
                  <Segmented
                    name="motion"
                    options={[
                      { value: "full", label: "Full" },
                      { value: "calm", label: "Calm" },
                      { value: "off", label: "Off" },
                    ]}
                  />
                </Row>
              </Section>
              <Section title="Glow">
                <Row label="Glow">
                  <Segmented
                    name="glow"
                    options={[
                      { value: "aurora", label: "Aurora" },
                      { value: "ice", label: "Ice" },
                      { value: "gold", label: "Gold" },
                      { value: "accent", label: "Accent" },
                      { value: "off", label: "Off" },
                    ]}
                  />
                </Row>
                {s.glow !== "off" ? (
                  <>
                    <Row label="Glow strength">
                      <Segmented name="glowStrength" options={LEVELS} />
                    </Row>
                    <Row label="Glow size">
                      <Segmented name="glowSize" options={LEVELS} />
                    </Row>
                    <Row label="Glow tail">
                      <Segmented
                        name="glowTail"
                        options={[
                          { value: "low", label: "Short" },
                          { value: "mid", label: "Medium" },
                          { value: "high", label: "Long" },
                        ]}
                      />
                    </Row>
                  </>
                ) : null}
              </Section>
            </>
          ) : null}

          {tab === "agents" ? (
            <>
              <Section title="Connections">
                <HooksLink />
              </Section>
              <Section title="Animation">
                <div className="set__row">
                  <span className="set__label">
                    {t("Animation")}
                    <small>{t(rest ? "Finished or resting agents" : "Agents that are working")}</small>
                  </span>
                  <div className="set__seg" style={{ "--n": 2, "--at": rest ? 1 : 0 } as React.CSSProperties}>
                    <span className="set__seg-thumb" />
                    <button type="button" className={!rest ? "is-on" : ""} onClick={() => setRest(false)}>
                      {t("Working")}
                    </button>
                    <button type="button" className={rest ? "is-on" : ""} onClick={() => setRest(true)}>
                      {t("Resting")}
                    </button>
                  </div>
                </div>
                <div key={spinnerKey} className="set__spinners">
                  {SPINNERS.map((sp) => (
                    <button
                      key={sp.value}
                      type="button"
                      aria-pressed={s[spinnerKey] === sp.value}
                      className={`set__spinner ${s[spinnerKey] === sp.value ? "is-on" : ""}`}
                      onClick={() => s.set(spinnerKey, sp.value)}
                    >
                      <StatusDot status={rest ? "idle" : "working"} size={22} spinner={sp.value} />
                      <span>{sp.label}</span>
                    </button>
                  ))}
                </div>
              </Section>
              <Section title="Bots">
                <FacePicker />
                <RingPicker />
                <Row label="Grok Bot" hint={PLACE_HINT[s.placeGrok]}>
                  <Segmented name="placeGrok" options={PLACES} />
                </Row>
                {s.placeGrok === "panel" ? (
                  <Row label="Show while working" hint="Grok Bot pops into the tab only while it works">
                    <Switch name="popGrok" />
                  </Row>
                ) : null}
                <Row label="Muse" hint={PLACE_HINT[s.placeMuse]}>
                  <Segmented name="placeMuse" options={PLACES} />
                </Row>
                {s.placeMuse === "panel" ? (
                  <Row label="Show while working" hint="Muse pops into the tab only while it works">
                    <Switch name="popMuse" />
                  </Row>
                ) : null}
                <Row label="Colour by agent" hint="OpenMausBot violet, Claude coral, Codex green">
                  <Switch name="agentColors" />
                </Row>
                <Row label="Time on agents" hint="“Working for 4 min”, “Finished 2 min ago”">
                  <Switch name="timers" />
                </Row>
              </Section>
              <Section title="When done">
                <Row label="Burst when done" hint="The tab flashes and throws sparks">
                  <span className="set__inline">
                    <button type="button" className="card__action" onClick={() => void emit("burst-try")}>
                      {t("Try")}
                    </button>
                    <Switch name="burst" />
                  </span>
                </Row>
                <Row label="Sound when done" hint="Click one to hear it">
                  <SoundPicker />
                </Row>
                <Row label="Notifications" hint={NOTIFY_HINT[s.notify]}>
                  <Segmented
                    name="notify"
                    options={[
                      { value: "all", label: "All" },
                      { value: "questions", label: "Questions" },
                      { value: "off", label: "Off" },
                    ]}
                  />
                </Row>
              </Section>
              <Section title="OpenMausBot">
                <OmbLink />
              </Section>
            </>
          ) : null}

          {tab === "tab" ? (
            <>
              <Section title="What it shows">
                <Row label="Usage limits" hint="Claude and Codex limits as rings · uses your Claude Code sign-in to ask Anthropic">
                  <Switch name="usage" />
                </Row>
                <Row label="Shows" hint={NOTCH_HINT[s.notch]}>
                  <Segmented
                    name="notch"
                    options={[
                      { value: "summary", label: "Summary" },
                      { value: "agents", label: "Agents" },
                      { value: "single", label: "One" },
                    ]}
                  />
                </Row>
                <Row
                  label="Dots before counting"
                  hint={s.notch === "single" ? "Only used by Summary and Agents" : "Agents shown one by one before a number"}
                >
                  <Stepper value={s.notchMax} min={1} max={8} onChange={(v) => s.set("notchMax", v)} />
                </Row>
                <Row label="Idle agents" hint="Agents that are not doing anything">
                  <Switch name="showIdle" />
                </Row>
              </Section>
              <Section title="Position">
                <Row label="Side">
                  <Segmented
                    name="side"
                    options={[
                      { value: "left", label: "Left" },
                      { value: "right", label: "Right" },
                    ]}
                  />
                </Row>
                <Row label="Height" hint={s.tabY === null ? "Or drag the open tab along the edge" : "Dragged by hand · pick one to reset"}>
                  <div onClickCapture={() => s.tabY !== null && s.set("tabY", null)}>
                    <Segmented
                      name="anchor"
                      options={[
                        { value: "top", label: "Top" },
                        { value: "middle", label: "Middle" },
                        { value: "bottom", label: "Bottom" },
                      ]}
                    />
                  </div>
                </Row>
                <ScreenPicker />
              </Section>
              <Section title="Keyboard">
                <Row label="Inbox key" hint="In the card: 1–9 answer · ←→ switch · R reply · S stop · E clear · Esc close">
                  <Segmented
                    name="inboxKey"
                    options={[
                      { value: "ctrl-alt-space", label: "⌃⌥Space" },
                      { value: "ctrl-alt-i", label: "⌃⌥I" },
                      { value: "alt-backquote", label: "⌥`" },
                      { value: "off", label: "Off" },
                    ]}
                  />
                </Row>
              </Section>
            </>
          ) : null}
        </div>
      </main>
    </div>
  );
}

const NOTIFY_HINT: Record<SettingsData["notify"], string> = {
  all: "When an agent finishes or asks",
  questions: "Only when an agent asks you",
  off: "No banners",
};

const NOTCH_HINT: Record<SettingsData["notch"], string> = {
  summary: "One dot per status, with a count",
  agents: "A dot for each agent",
  single: "Only the most urgent status",
};
