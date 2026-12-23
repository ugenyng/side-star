import { memo, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { agentTint, GLOW_TAIL, useSettings, type NotchMode } from "../store/settings";
import { onPointerInside } from "../lib/herdrClient";
import { statusTime, useNow } from "../lib/time";
import { statusSince, useAppStore } from "../store/appStore";
import type { Agent } from "@side-star/shared";
import { StatusDot, STATUS_LABEL } from "./StatusDot";
import { AppFaceIcon, appFaces, useFinishedApps, useGrokHeads, type AppFace } from "./GrokHeads";
import { isOmbMain, OmbFaceIcon, useOmbLooks, type OmbLook } from "./OmbFace";
import { CameraIcon, DotsIcon, StopIcon } from "./icons";
import { useSwipeDismiss } from "../hooks/useSwipeDismiss";
import "./Toolbar.css";
import { UsagePill } from "./Usage";
import { Star, moodFor } from "./Star";

const COLLAPSE_MS = 650;
/** After a panel closes, the column waits this long for the pointer to reach it. */
const AFTER_PANEL_MS = 2200;

interface ToolbarProps {
  agents: Agent[];
  inboxCount: number;
  pinned: boolean;
  cardOpen: boolean;
  talkOpen: boolean;
  onInbox: () => void;
  onAgent: (agent: Agent) => void;
  onTalk: () => void;
  onShot: () => void;
  onOpenTerminal: () => void;
  onNewAgent: (kind: string) => void;
  onSettings: () => void;
  /** Closes every panel, for a swipe on the column itself. */
  onCollapse: () => void;
  onStop: (agent: Agent) => void;
  /** The agent whose chat is open in the card. */
  selectedId: string | null;
  settingsOpen: boolean;
  children?: ReactNode;
}

export function Toolbar(props: ToolbarProps) {
  const { agents, inboxCount, pinned, cardOpen, talkOpen, children } = props;
  useSettings((s) => s.agentColors); // re-render when per-agent colours are switched
  const max = useSettings((s) => s.notchMax);
  const showIdle = useSettings((s) => s.showIdle);
  const timers = useSettings((s) => s.timers);
  const [allAgents, setAllAgents] = useState(false);
  const [hover, setHover] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const [tipId, setTipId] = useState<string | null>(null);
  const timer = useRef(0);

  const expanded = hover || pinned || menuOpen;
  const now = useNow(expanded && timers);

  // The open column follows the same limit as the folded tab: most urgent first, then the latest activity.
  const placeGrok = useSettings((s) => s.placeGrok);
  const placeMuse = useSettings((s) => s.placeMuse);
  const usageOn = useSettings((s) => s.usage);
  const popGrok = useSettings((s) => s.popGrok);
  const popMuse = useSettings((s) => s.popMuse);
  const place = (a: Agent) => (a.kind === "grok-bot" ? placeGrok : placeMuse);
  const inTab = (a: Agent) =>
    place(a) === "both" || (place(a) === "panel" && a.status === "working" && (a.kind === "grok-bot" ? popGrok : popMuse));
  const appAgents = agents.filter((a) => a.id.startsWith("app:") && place(a) !== "off");
  const grokHeads = useGrokHeads(appAgents.some((a) => a.kind === "grok-bot"));
  const [finished, clearFinished] = useFinishedApps(appAgents);
  const { faces, more } = appFaces(appAgents, grokHeads, finished);
  // Apps set to "panel only" stay out of the folded tab, unless they pop up while working.
  const tab = appFaces(appAgents.filter(inTab), grokHeads, finished);
  const faceOn = useFacesOn();
  const ombLooks = useOmbLooks(faceOn.omb && agents.some(isOmbMain));
  const looks = faceOn.omb ? ombLooks : NO_LOOKS;
  const listed = [...agents].filter((a) => !a.id.startsWith("app:") && (showIdle || group(a.status) !== "idle")).sort(byUrgency);
  const room = Math.max(1, max);
  let shown = allAgents || listed.length <= room ? listed : listed.slice(0, room);
  // The agent on the card always has its dot in view.
  const picked = listed.find((a) => a.id === props.selectedId);
  if (picked && !shown.includes(picked)) shown = [...shown.slice(0, -1), picked];
  const mood = moodFor([...listed, ...faces].map(a => a.status));
  const hiddenCount = listed.length - shown.length;

  const enter = () => {
    window.clearTimeout(timer.current);
    graceUntil.current = 0;
    setHover(true);
  };
  const graceUntil = useRef(0);
  const leave = (ms = COLLAPSE_MS) => {
    window.clearTimeout(timer.current);
    ms = Math.max(ms, graceUntil.current - Date.now());
    timer.current = window.setTimeout(() => {
      setHover(false);
      setMenuOpen(false);
      setAllAgents(false);
    }, ms);
  };
  useEffect(() => () => window.clearTimeout(timer.current), []);

  // When a panel closes, the column stays open a while so the pointer can get to it.
  const wasPinned = useRef(pinned);
  const foldAll = useRef(false);
  useEffect(() => {
    if (wasPinned.current && !pinned && !foldAll.current) {
      setHover(true);
      graceUntil.current = Date.now() + AFTER_PANEL_MS;
      leave();
    }
    wasPinned.current = pinned;
    foldAll.current = false;
  }, [pinned]);

  // Swiping the column (not a panel) toward the edge folds everything away.
  const swipe = useSwipeDismiss<HTMLDivElement>(
    () => {
      window.clearTimeout(timer.current);
      foldAll.current = true;
      props.onCollapse();
      setHover(false);
      setMenuOpen(false);
      setAllAgents(false);
    },
    { ignore: ".toolbar__panels", reusable: true },
  );
  useGlow(swipe);
  useSwipeOpen(swipe, (id) => {
    const agent = agents.find((a) => a.id === id);
    if (agent) props.onAgent(agent);
  });
  useEffect(() => onPointerInside((inside) => (inside ? enter() : leave())), []);

  const bar = useRef<HTMLDivElement>(null);
  useDragTab(bar, swipe);
  const panels = useRef<HTMLDivElement>(null);
  const tabY = useSettings(s => s.tabY);
  const scale = useSettings(s => s.size);
  const anchor = useSettings(s => s.anchor);
  // Keep the whole reply field visible, even near the bottom of a small screen.
  useLayoutEffect(() => {
    const el = panels.current;
    if (!el || !(cardOpen || talkOpen)) return;
    const fit = () => {
      el.style.translate = "";
      const r = el.getBoundingClientRect();
      if (!r.height) return;
      const zoom = r.height / (el.offsetHeight || 1);
      const shift = Math.max(12 - r.top, Math.min(0, window.innerHeight - r.bottom - 12));
      el.style.translate = "0 " + shift / zoom + "px";
    };
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(el);
    window.addEventListener("resize", fit);
    return () => {
      observer.disconnect();
      el.style.translate = "";
      window.removeEventListener("resize", fit);
    };
  }, [cardOpen, talkOpen, tabY, scale, anchor]);

  // A finished Muse run counts as seen once the open column folds again.
  const wasExpanded = useRef(expanded);
  useEffect(() => {
    if (wasExpanded.current && !expanded) clearFinished();
    wasExpanded.current = expanded;
  }, [expanded]);

  return (
    <div ref={bar} className={`toolbar ${expanded ? "is-expanded" : ""}`}>
      <Notch agents={agents} faces={tab.faces} more={tab.more} looks={looks} hidden={expanded} onEnter={enter} />
      <Burst bar={bar} />

      <div ref={swipe} className="toolbar__column" data-hit={expanded ? "" : undefined} onMouseEnter={enter} onMouseLeave={() => leave()}>
        <button
          type="button"
          className={`tb-round ${cardOpen ? "is-on" : ""}`}
          style={{ "--i": 0 } as CSSProperties}
          aria-label={`Inbox, ${inboxCount} waiting`}
          onClick={props.onInbox}
        >
          <Star size={24} mood={mood} />
          {inboxCount > 0 ? <span className="tb-badge">{inboxCount > 9 ? "9+" : inboxCount}</span> : null}
        </button>

        <UsagePill enabled={usageOn} index={1} />

        {faces.length > 0 ? (
          <div className="tb-pill tb-pill--apps" style={{ "--i": 1 } as CSSProperties}>
            {faces.map((face) => (
              <button
                key={face.key}
                type="button"
                className={`tb-agent ${faceOn[face.agent.kind === "grok-bot" ? "grok" : "muse"] ? "has-face" : ""}`}
                data-agent={face.agent.id}
                aria-label={`${face.name}: ${STATUS_LABEL[face.status] ?? face.status}`}
                onClick={() => props.onAgent(face.agent)}
              >
                <AppFaceIcon face={face} size={20} dot={11} />
                <span className="tb-tip tb-tip--agent">
                  <strong>{face.head ? face.name : face.agent.name}</strong>
                  <span className="tb-tip__role">{face.head ? face.agent.name : "Click to open"}</span>
                  <span className={`tb-tip__state tb-tip__state--${face.status}`}>{APP_LABEL[face.status] ?? face.status}</span>
                  {face.detail ? <span className="tb-tip__doing">{face.detail}</span> : null}
                </span>
              </button>
            ))}
            {more > 0 ? (
              <button type="button" className="tb-agent tb-app-more" aria-label={`${more} more busy in ${"Grok Bot"}`} onClick={() => props.onAgent(faces[0].agent)}>
                +{more > 9 ? "9" : more}
              </button>
            ) : null}
          </div>
        ) : null}

        {listed.length > 0 ? (
          <div className="tb-pill tb-pill--agents" style={{ "--i": 2 } as CSSProperties}>
            {shown.map((agent) => (
              <button
                key={agent.id}
                type="button"
                className={`tb-agent ${cardOpen && agent.id === props.selectedId ? "is-selected" : ""} ${agent.openedBy ? "is-side" : ""} ${isOmbMain(agent) && looks[agent.name] ? "has-face" : ""}`}
                data-agent={agent.id}
                aria-label={`${agent.name}: ${STATUS_LABEL[agent.status] ?? agent.status}`}
                onClick={() => props.onAgent(agent)}
                onMouseEnter={() => setTipId(agent.id)}
                onMouseLeave={() => setTipId((id) => (id === agent.id ? null : id))}
              >
                {isOmbMain(agent) && looks[agent.name] ? (
                  <OmbFaceIcon agent={agent} look={looks[agent.name]} size={20} tint={agentTint(agent)} />
                ) : (
                  <StatusDot status={agent.status} size={11} tint={agentTint(agent)} />
                )}
                <span
                  className={`tb-tip tb-tip--agent ${stoppable(agent) ? "tb-tip--live" : ""}`}
                  data-hit={stoppable(agent) && tipId === agent.id ? "" : undefined}
                >
                  <strong>{agent.name}</strong>
                  <span className={`tb-tip__state tb-tip__state--${agent.status}`}>
                    {(timers && statusTime(agent, statusSince(agent), now)) || STATUS_LABEL[agent.status] || agent.status}
                  </span>
                  {agent.activity ? <span className="tb-tip__doing">{agent.activity}</span> : null}
                  <span>{agent.title ?? agent.project}</span>
                  {agent.id.startsWith("omb:") ? (
                    <span className="tb-tip__role">{agent.openedBy ? `Side job · opened by ${agent.openedBy}` : "Main chat"}</span>
                  ) : null}
                  {stoppable(agent) ? (
                    <span
                      role="button"
                      tabIndex={-1}
                      className="tb-stop"
                      onClick={(e) => {
                        e.stopPropagation();
                        props.onStop(agent);
                      }}
                    >
                      <StopIcon size={9} />
                      Stop
                    </span>
                  ) : null}
                </span>
              </button>
            ))}
            {hiddenCount > 0 || allAgents ? (
              <button
                type="button"
                className="tb-agent tb-agent--more"
                aria-label={allAgents ? "Show fewer" : `${hiddenCount} more agent${hiddenCount === 1 ? "" : "s"}`}
                onClick={() => setAllAgents((v) => !v)}
              >
                {allAgents ? "−" : `+${hiddenCount}`}
              </button>
            ) : null}
          </div>
        ) : null}

        <div className="tb-pill tb-pill--tools" style={{ "--i": 3 } as CSSProperties}>
          <button type="button" className={`tb-tool ${talkOpen ? "is-on" : ""}`} aria-label="Talk" onClick={props.onTalk}>
            <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinejoin="round" strokeLinecap="round" aria-hidden><path d="M8 18l-5 3 1-5a9 8 0 1 1 4 2Z"/><path d="M8 10h8m-8 4h4"/></svg>
            <span className="tb-tip">
              <strong>Talk</strong>
              <span>Double-tap ⌥ Option</span>
            </span>
          </button>
          <button type="button" className="tb-tool" aria-label="Point at it" onClick={props.onShot}>
            <CameraIcon size={17} />
            <span className="tb-tip">
              <strong>Point at it</strong>
              <span>Drag over your screen</span>
            </span>
          </button>
        </div>

        <div className="tb-more" style={{ "--i": 4 } as CSSProperties}>
          <button
            type="button"
            className={`tb-round ${menuOpen || props.settingsOpen ? "is-on" : ""}`}
            aria-label="More"
            onClick={() => setMenuOpen((v) => !v)}
          >
            <DotsIcon size={18} />
          </button>
          {menuOpen ? (
            <div className="tb-menu" data-hit="">
              <button type="button" onClick={() => { setMenuOpen(false); props.onNewAgent("claude"); }}>
                New Claude Code agent
              </button>
              <button type="button" onClick={() => { setMenuOpen(false); props.onNewAgent("codex"); }}>
                New Codex agent
              </button>
              <div className="tb-menu__sep" />
              <button type="button" onClick={() => { setMenuOpen(false); props.onSettings(); }}>
                Settings…
              </button>
              <button type="button" onClick={() => { setMenuOpen(false); props.onOpenTerminal(); }}>
                Open agents terminal
              </button>
            </div>
          ) : null}
        </div>

        <div ref={panels} className="toolbar__panels">{children}</div>
      </div>
    </div>
  );
}

const NO_LOOKS: Record<string, OmbLook> = {};

/** Which bots are drawn with their faces (Settings › Agents › Avatars). */
function useFacesOn() {
  const omb = useSettings((s) => s.facesOmb);
  const grok = useSettings((s) => s.facesGrok);
  const muse = useSettings((s) => s.facesMuse);
  return { omb, grok, muse };
}

const TAIL = 6;
/** Spark directions, fanned out from the edge into the screen. */
const SPARKS = [-75, -52, -30, -10, 10, 30, 52, 75];

/** True for a moment after an agent finishes, while the burst plays. */
function useBursting() {
  const burst = useAppStore((s) => s.burst);
  const burstOn = useSettings((s) => s.burst);
  const [bursting, setBursting] = useState(false);
  useEffect(() => {
    if (!burst || !burstOn || Date.now() - burst.at > 1500) return;
    setBursting(true);
    const t = window.setTimeout(() => setBursting(false), 1300);
    return () => window.clearTimeout(t);
  }, [burst, burstOn]);
  return bursting;
}

/** The finish burst: a ring and sparks thrown into the screen from the agent that finished
 *  (its dot when the column is open, the notch when it is folded). Drawn over everything. */
function Burst({ bar }: { bar: React.RefObject<HTMLDivElement | null> }) {
  const burst = useAppStore((s) => s.burst);
  const bursting = useBursting();
  const [at, setAt] = useState<{ top: number; side: number } | null>(null);
  useLayoutEffect(() => {
    const root = bar.current;
    if (!bursting || !burst || !root) return;
    const visible = (el: Element | null) => el && (el as HTMLElement).offsetParent && el.getBoundingClientRect().height > 0 ? el : null;
    const expanded = root.classList.contains("is-expanded");
    const from =
      (expanded &&
        ((burst.agentId && visible(root.querySelector(`[data-agent="${CSS.escape(burst.agentId)}"]`))) ||
          visible(root.querySelector(".tb-pill--agents")))) ||
      visible(root.querySelector(".notch__dots")) ||
      visible(root.querySelector(".notch"));
    if (!from) return setAt(null);
    const r = from.getBoundingClientRect();
    const box = root.getBoundingClientRect();
    const left = document.documentElement.dataset.side === "left";
    setAt({
      top: r.top + r.height / 2 - box.top,
      side: left ? r.left + r.width / 2 - box.left : box.right - (r.left + r.width / 2),
    });
  }, [bursting, burst, bar]);
  if (!bursting || !burst) return null;
  return (
    <span key={burst.at} className="tb-burst" style={{ "--burst": burst.tint, ...(at && { top: at.top, "--burst-x": `${at.side}px` }) } as CSSProperties}>
      {SPARKS.map((a, i) => (
        <i key={i} style={{ "--a": `${a}deg`, "--r": `${60 + (i % 3) * 18}px`, "--d": `${(i % 4) * 25}ms` } as CSSProperties} />
      ))}
    </span>
  );
}

/** Press and drag the open column up or down the edge; a plain click still clicks. */
function useDragTab(bar: React.RefObject<HTMLDivElement | null>, column: React.RefObject<HTMLDivElement | null>) {
  useEffect(() => {
    const el = column.current;
    const toolbar = bar.current;
    if (!el || !toolbar) return;
    let start: { y: number; center: number; id: number } | null = null;
    let dragging = false;
    let y = 0;
    const clamp = (v: number) => Math.min(0.92, Math.max(0.08, v));

    const down = (e: PointerEvent) => {
      if (e.button !== 0 || (e.target as Element).closest(".toolbar__panels, .tb-menu, .tb-tip")) return;
      const r = toolbar.getBoundingClientRect();
      start = { y: e.clientY, center: r.top + r.height / 2, id: e.pointerId };
      dragging = false;
    };
    const move = (e: PointerEvent) => {
      if (!start || e.pointerId !== start.id) return;
      const dy = e.clientY - start.y;
      if (!dragging) {
        if (Math.abs(dy) < 6) return;
        dragging = true;
        el.setPointerCapture(e.pointerId);
        toolbar.classList.add("is-dragging");
      }
      y = clamp((start.center + dy) / window.innerHeight);
      toolbar.style.top = `${y * 100}%`;
    };
    const up = () => {
      if (dragging) {
        useSettings.getState().set("tabY", y);
        toolbar.style.top = "";
        toolbar.classList.remove("is-dragging");
        // The release would also count as a click on whatever is under it.
        const eat = (ev: MouseEvent) => {
          ev.stopPropagation();
          ev.preventDefault();
        };
        window.addEventListener("click", eat, { capture: true, once: true });
        window.setTimeout(() => window.removeEventListener("click", eat, { capture: true }), 50);
      }
      start = null;
      dragging = false;
    };
    el.addEventListener("pointerdown", down);
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
    return () => {
      el.removeEventListener("pointerdown", down);
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
    };
  }, [bar, column]);
}

/** A small glowing orb follows the pointer over the column, a fading tail behind it like a comet. */
const OPEN_PX = 45;
const OPEN_GAP_MS = 180;

/** Two fingers away from the edge over an agent's dot opens its card, as a click does. */
function useSwipeOpen(column: React.RefObject<HTMLDivElement | null>, onOpen: (agentId: string) => void) {
  const open = useRef(onOpen);
  open.current = onOpen;
  useEffect(() => {
    const el = column.current;
    if (!el) return;
    let last = 0;
    let travel = 0;
    let done = false;
    let dot: HTMLElement | null = null;
    let settle = 0;

    const nudge = (x: number, animate: boolean) => {
      if (!dot) return;
      dot.style.transition = animate ? "translate 0.25s cubic-bezier(0.2, 0.9, 0.3, 1)" : "none";
      dot.style.translate = x ? `${x}px 0` : "";
    };

    const onWheel = (e: WheelEvent) => {
      if (Math.abs(e.deltaX) <= Math.abs(e.deltaY)) return;
      const now = performance.now();
      if (now - last > OPEN_GAP_MS) {
        nudge(0, false);
        travel = 0;
        done = false;
        dot = (e.target as Element | null)?.closest?.<HTMLElement>(".tb-agent[data-agent]") ?? null;
      }
      last = now;
      if (!dot) return;
      // Finger direction, and "inward" means away from the screen edge the tab sits on.
      const inverted = (e as WheelEvent & { webkitDirectionInvertedFromDevice?: boolean }).webkitDirectionInvertedFromDevice;
      const toRight = inverted === false ? e.deltaX : -e.deltaX;
      const left = useSettings.getState().side === "left";
      const inward = left ? toRight : -toRight;
      if (done) return;
      travel = Math.max(0, travel + inward);
      if (travel === 0) return;
      window.clearTimeout(settle);
      if (travel > OPEN_PX) {
        done = true;
        nudge(0, true);
        open.current(dot.dataset.agent!);
        return;
      }
      nudge((left ? 1 : -1) * Math.min(10, travel * 0.25), false);
      settle = window.setTimeout(() => nudge(0, true), OPEN_GAP_MS);
    };

    el.addEventListener("wheel", onWheel, { passive: true });
    return () => {
      el.removeEventListener("wheel", onWheel);
      window.clearTimeout(settle);
    };
  }, [column]);
}

function useGlow(column: React.RefObject<HTMLDivElement | null>) {
  useEffect(() => {
    const el = column.current;
    if (!el) return;
    let frame = 0;
    let x = 0;
    let y = 0;
    // Each point chases the one before it, so a quick move stretches into a tail.
    const pts = Array.from({ length: TAIL }, () => ({ x: 0, y: 0 }));
    let fresh = true;
    const paint = () => {
      let tx = x;
      let ty = y;
      let moving = 0;
      const pull = GLOW_TAIL[useSettings.getState().glowTail ?? "mid"];
      for (const p of pts) {
        p.x += (tx - p.x) * pull;
        p.y += (ty - p.y) * pull;
        moving += Math.abs(tx - p.x) + Math.abs(ty - p.y);
        tx = p.x;
        ty = p.y;
      }
      for (const part of el.querySelectorAll<HTMLElement>(".tb-round, .tb-pill")) {
        const r = part.getBoundingClientRect();
        pts.forEach((p, i) => {
          part.style.setProperty(`--x${i}`, `${p.x - r.left}px`);
          part.style.setProperty(`--y${i}`, `${p.y - r.top}px`);
        });
      }
      frame = moving > 0.5 ? requestAnimationFrame(paint) : 0;
    };
    const move = (e: PointerEvent) => {
      x = e.clientX;
      y = e.clientY;
      if (fresh) {
        for (const p of pts) Object.assign(p, { x, y });
        fresh = false;
      }
      el.classList.add("is-lit");
      if (!frame) frame = requestAnimationFrame(paint);
    };
    const out = () => {
      el.classList.remove("is-lit");
      fresh = true;
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerleave", out);
    return () => {
      cancelAnimationFrame(frame);
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerleave", out);
    };
  }, [column]);
}

/** Working agents Side Star can interrupt: OpenMausBot chats and herdr panes, not other apps. */
function stoppable(agent: Agent) {
  return agent.status === "working" && !agent.id.startsWith("hook:") && !agent.id.startsWith("pid:") && !agent.id.startsWith("app:");
}

/** The tab that hugs the screen edge while the toolbar is folded away. */
const Notch = memo(function Notch({ agents, faces, more, looks, hidden, onEnter }: { agents: Agent[]; faces: AppFace[]; more: number; looks: Record<string, OmbLook>; hidden: boolean; onEnter: () => void }) {
  const mode = useSettings((s) => s.notch);
  const showIdle = useSettings((s) => s.showIdle);
  const max = useSettings((s) => s.notchMax);
  useSettings((s) => s.agentColors);
  const marks = notchMarks(agents.filter((a) => !a.id.startsWith("app:")), mode, showIdle, max);
  const dots = useRef<HTMLSpanElement>(null);
  const [middle, setMiddle] = useState(60);
  const bursting = useBursting();
  const shownFaces = useLeaving(faces, (f) => f.key);

  // The middle grows with its content; CSS animates the height, so the tab never jumps.
  useLayoutEffect(() => {
    const el = dots.current;
    if (!el) return;
    const measure = () => setMiddle(Math.max(60, Math.ceil(el.scrollHeight) + 26));
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  return (
    <div
      className={`notch ${hidden ? "is-hidden" : ""} ${bursting ? "is-burst" : ""}`}
      style={{ "--mid": `${middle}px` } as CSSProperties}
      data-hit=""
      onMouseEnter={onEnter}
      onClick={onEnter}
    >
      <svg className="notch__cap" width="25" height="22" viewBox="0 0 25 22" aria-hidden>
        <path d="M25 0C25 18.7 0 3.3 0 22L25 22Z" />
      </svg>
      <span className="notch__mid" />
      <svg className="notch__cap" width="25" height="22" viewBox="0 0 25 22" aria-hidden>
        <path d="M0 0C0 18.7 25 3.3 25 22L25 0Z" />
      </svg>
      <span ref={dots} className="notch__dots">
        <Star size={19} mood={moodFor([...agents.filter(a => !a.id.startsWith("app:")), ...faces].map(a => a.status))} />
        {shownFaces.map(({ item: f, leaving }) => (
          <span key={f.key} className={`notch__mark ${leaving ? "is-leaving" : ""}`} title={f.head ? `${f.agent.name} · ${f.name}` : f.name}>
            <AppFaceIcon face={f} size={18} dot={13} />
          </span>
        ))}
        {more > 0 ? <span className="notch__mark notch__more">+{more > 9 ? "9" : more}</span> : null}
        {marks.filter(m => m.key !== "none").map((m) => (
          <span key={m.key} className="notch__mark">
            {m.agent && isOmbMain(m.agent) && looks[m.agent.name] ? (
              <OmbFaceIcon agent={m.agent} look={looks[m.agent.name]} size={18} tint={m.tint} />
            ) : (
              <StatusDot status={m.status} size={13} tint={m.tint} />
            )}
            {m.count > 1 ? <span className="notch__count">{m.count > 99 ? "99" : m.count}</span> : null}
          </span>
        ))}
      </span>
    </div>
  );
}, (a, b) => a.hidden === b.hidden && a.more === b.more && a.looks === b.looks && sameFaces(a.faces, b.faces) && sameAgents(a.agents, b.agents));

const LEAVE_MS = 300;

/** Keeps items that just left for a moment, marked leaving, so they can animate out. */
function useLeaving<T>(items: T[], key: (item: T) => string) {
  const [gone, setGone] = useState<Map<string, { item: T; at: number }>>(new Map());
  const last = useRef<T[]>(items);
  useLayoutEffect(() => {
    const now = new Set(items.map(key));
    const left = last.current.filter((i) => !now.has(key(i)));
    last.current = items;
    if (left.length === 0 && ![...gone.keys()].some((k) => now.has(k))) return;
    setGone((prev) => {
      const next = new Map([...prev].filter(([k]) => !now.has(k)));
      for (const i of left) next.set(key(i), { item: i, at: Date.now() });
      return next;
    });
  }, [items]);
  useEffect(() => {
    if (gone.size === 0) return;
    const t = window.setTimeout(() => {
      setGone((prev) => new Map([...prev].filter(([, v]) => Date.now() - v.at < LEAVE_MS)));
    }, LEAVE_MS);
    return () => window.clearTimeout(t);
  }, [gone]);
  const out = items.map((item) => ({ item, leaving: false }));
  for (const { item } of gone.values()) out.push({ item, leaving: true });
  return out;
}

const faceKey = (f: AppFace) => `${f.key}|${f.status}|${f.head?.photo ?? ""}|${f.head?.color ?? ""}`;
const sameFaces = (a: AppFace[], b: AppFace[]) => a.length === b.length && a.every((f, i) => faceKey(f) === faceKey(b[i]));

/** Grok Bot's words for its states: "done" there means a reply you have not read. */
const APP_LABEL: Record<string, string> = { ...STATUS_LABEL, done: "New reply", idle: "Quiet" };

const ORDER = ["needs_you", "blocked", "working", "done", "idle", "unknown"];
const rank = (status: string) => {
  const i = ORDER.indexOf(status);
  return i < 0 ? ORDER.length : i;
};
const byUrgency = (a: Agent, b: Agent) => rank(a.status) - rank(b.status) || (b.since ?? 0) - (a.since ?? 0);
const group = (status: string) => (status === "blocked" ? "needs_you" : status === "unknown" ? "idle" : status);

interface Mark {
  key: string;
  status: string;
  count: number;
  tint?: string;
  /** The single agent behind this mark, when it stands for a single chat. */
  agent?: Agent;
}

/** What the folded tab shows: one mark per status, one per agent, or just the most urgent. */
function notchMarks(agents: Agent[], mode: NotchMode, showIdle: boolean, max: number): Mark[] {
  const live = agents.filter((a) => showIdle || group(a.status) !== "idle");
  if (live.length === 0) return [{ key: "none", status: "idle", count: 0 }];
  const sorted = [...live].sort(byUrgency);
  if (mode === "single") {
    return [{ key: "single", status: group(sorted[0].status), count: live.length }];
  }
  if (mode === "agents") {
    const shown = sorted.slice(0, live.length > max ? max - 1 : max);
    const marks: Mark[] = shown.map((a) => ({ key: a.id, status: a.status, count: 0, tint: agentTint(a), agent: a }));
    if (live.length > shown.length) {
      const rest = sorted.slice(shown.length);
      marks.push({ key: "rest", status: group(rest[0].status), count: rest.length });
    }
    return marks;
  }
  // Summary: questions and resting agents fold into one counted dot each,
  // but every working agent gets its own dot so you can see how many are busy.
  const needs = sorted.filter((a) => group(a.status) === "needs_you");
  const working = sorted.filter((a) => a.status === "working");
  const resting = sorted.filter((a) => group(a.status) !== "needs_you" && a.status !== "working");
  const marks: Mark[] = [];
  if (needs.length) marks.push({ key: "needs_you", status: "needs_you", count: needs.length });
  const room = Math.max(2, max); // "dots before counting" is about busy agents
  const solo = working.length > room ? working.slice(0, room - 1) : working;
  for (const a of solo) marks.push({ key: a.id, status: "working", count: 0, tint: agentTint(a), agent: a });
  if (working.length > solo.length) {
    marks.push({ key: "working+", status: "working", count: working.length - solo.length });
  }
  if (resting.length) marks.push({ key: "resting", status: "done", count: resting.length });
  return marks;
}

function sameAgents(a: Agent[], b: Agent[]) {
  return a.length === b.length && a.every((x, i) => x.id === b[i].id && x.status === b[i].status);
}
