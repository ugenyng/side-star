import { useEffect, useRef } from "react";
import type { Agent } from "@side-star/shared";
import type { TalkTarget } from "../store/appStore";
import { AgentIcon } from "./AgentIcon";
import { StatusDot } from "./StatusDot";
import { Star } from "./Star";
import { CameraIcon, SendIcon, XIcon } from "./icons";
import { useSwipeDismiss } from "../hooks/useSwipeDismiss";
import "./Talk.css";

interface TalkProps {
  agents: Agent[];
  text: string;
  target: TalkTarget | null;
  shot: string | null;
  onText: (value: string) => void;
  onTarget: (target: TalkTarget) => void;
  onSend: () => void;
  onShot: () => void;
  onDropShot: () => void;
  onClose: () => void;
}

const NEW_KINDS = [
  { kind: "claude", label: "New Claude" },
  { kind: "codex", label: "New Codex" },
];

function same(a: TalkTarget | null, b: TalkTarget) {
  if (!a) return false;
  if ("agentId" in a && "agentId" in b) return a.agentId === b.agentId;
  if ("newKind" in a && "newKind" in b) return a.newKind === b.newKind;
  return false;
}

export function Talk(props: TalkProps) {
  const { agents, text, target, shot } = props;
  const input = useRef<HTMLTextAreaElement>(null);
  const swipe = useSwipeDismiss<HTMLElement>(props.onClose);
  const targets: TalkTarget[] = [
    ...agents.map((a) => ({ agentId: a.id })),
    ...NEW_KINDS.map((n) => ({ newKind: n.kind })),
  ];

  useEffect(() => {
    input.current?.focus();
  }, []);

  const cycle = (delta: number) => {
    const idx = Math.max(0, targets.findIndex((t) => same(target, t)));
    props.onTarget(targets[(idx + delta + targets.length) % targets.length]);
  };

  const selectedName =
    target && "agentId" in target
      ? agents.find((a) => a.id === target.agentId)?.name
      : target
        ? `a new ${target.newKind} agent`
        : null;

  return (
    <section ref={swipe} className="talk" data-hit="" onPointerEnter={() => input.current?.focus()}>
      <div className="talk__head">
        <span className="talk__title">
          <Star size={38} mood={text.trim() ? "busy" : "ready"} /> <span className="star-heading"><small>Side Star</small>Talk</span>
        </span>
        <span className="talk__hint">
          <kbd>Tab</kbd> agent · <kbd>↵</kbd> send · <kbd>esc</kbd>
        </span>
        <button type="button" className="card__close" aria-label="Close" onClick={props.onClose}>
          <XIcon size={13} />
        </button>
      </div>

      <div className="talk__field">
        <textarea
          ref={input}
          rows={2}
          aria-label="Message"
          value={text}
          placeholder={selectedName ? `Tell ${selectedName} what you need…` : "What do you need?"}
          spellCheck={false}
          onChange={(e) => props.onText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              props.onSend();
            } else if (e.key === "Tab") {
              e.preventDefault();
              cycle(e.shiftKey ? -1 : 1);
            } else if (e.key === "Escape") {
              e.preventDefault();
              e.stopPropagation();
              props.onClose();
            }
          }}
        />
        <div className="talk__field-bar">
          {shot ? (
            <span className="talk__shot">
              <CameraIcon size={12} /> Screenshot attached
              <button type="button" aria-label="Remove screenshot" onClick={props.onDropShot}>
                <XIcon size={9} />
              </button>
            </span>
          ) : (
            <button type="button" className="talk__icon" aria-label="Point at it" title="Drag over your screen" onClick={props.onShot}>
              <CameraIcon size={14} />
            </button>
          )}
          <button
            type="button"
            className="talk__send"
            aria-label="Send"
            disabled={(!text.trim() && !shot) || !target}
            onClick={props.onSend}
          >
            <SendIcon size={13} />
          </button>
        </div>
      </div>

      <div className="talk__targets">
        {agents.map((a) => {
          const t = { agentId: a.id };
          return (
            <button
              key={a.id}
              type="button"
              className={`talk__tile ${same(target, t) ? "is-on" : ""}`}
              onClick={() => props.onTarget(t)}
            >
              <span className="talk__tile-icon">
                <AgentIcon kind={a.kind} size={26} />
                <span className="talk__tile-status">
                  <StatusDot status={a.status} size={8} />
                </span>
              </span>
              <span className="talk__tile-name">{a.name}</span>
              <span className="talk__tile-sub">{a.project}</span>
            </button>
          );
        })}
        {NEW_KINDS.map((n) => {
          const t = { newKind: n.kind };
          return (
            <button
              key={n.kind}
              type="button"
              className={`talk__tile talk__tile--new ${same(target, t) ? "is-on" : ""}`}
              onClick={() => props.onTarget(t)}
            >
              <span className="talk__tile-icon">
                <AgentIcon kind={n.kind} size={26} />
                <span className="talk__tile-plus">+</span>
              </span>
              <span className="talk__tile-name">{n.label}</span>
              <span className="talk__tile-sub">new agent</span>
            </button>
          );
        })}
      </div>
    </section>
  );
}
