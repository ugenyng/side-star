import type { Agent, InboxItem, Snapshot } from "@side-star/shared";
import { AgentIcon } from "./AgentIcon";
import { openSettings } from "../lib/herdrClient";
import { ArrowUpRightIcon, CheckIcon, SendIcon, XIcon } from "./icons";
import { useSwipeDismiss } from "../hooks/useSwipeDismiss";
import { useSwipeStep } from "../hooks/useSwipeStep";
import { span, useNow } from "../lib/time";
import { statusSince, useAppStore, type Press } from "../store/appStore";
import { OmbForm, OmbPair } from "./OmbForm";
import { useSettings } from "../store/settings";
import "./InboxCard.css";
import { Star, type Mood } from "./Star";

interface InboxCardProps {
  item: InboxItem | null;
  kind: string;
  position: number;
  total: number;
  direction: 1 | -1;
  snapshot: Snapshot | null;
  pendingOption: number | null;
  sending: boolean;
  draft: string;
  onChoose: (option: number) => void;
  onDraft: (value: string) => void;
  onSend: () => void;
  onPress: (press: Press) => void;
  onClose: () => void;
  onClear: () => void;
  onOpenTerminal: () => void;
  onFocus: () => void;
  /** Two-finger swipe up or down: next or previous chat. */
  onStep: (direction: 1 | -1) => void;
}

const RECOMMENDED = /\s*\(recommended\)\s*$/i;

export function InboxCard(props: InboxCardProps) {
  const { item } = props;
  const swipe = useSwipeDismiss<HTMLElement>(props.onClose);
  useSwipeStep(swipe, props.onStep, props.total > 1);
  return (
    <section ref={swipe} className="card" data-hit="" aria-live="polite" onPointerEnter={props.onFocus}>
      {item ? <ItemView {...props} item={item} /> : <EmptyView {...props} />}
    </section>
  );
}

function Header({ title, position, total, onClose, mood, label }: { mood: Mood; label: string; title: string; position: number; total: number; onClose: () => void }) {
  return (
    <div className="card__head">
      <Star mood={mood} size={total ? 46 : 56} />
      <span className="star-heading"><small>{label}</small><span className="card__title" title={title}>{title}</span></span>
      <span className="card__head-right">
        {total > 1 ? (
          <span className="card__pager" title="J / K to switch" aria-label={`${position + 1} of ${total}`}>
            {Array.from({ length: Math.min(total, 7) }, (_, i) => (
              <span key={i} className={i === Math.min(position, 6) ? "is-current" : ""} />
            ))}
          </span>
        ) : null}
        <button type="button" className="card__close" aria-label="Close" onClick={onClose}>
          <XIcon size={13} />
        </button>
      </span>
    </div>
  );
}

function ItemView({
  item,
  snapshot,
  kind,
  position,
  total,
  direction,
  pendingOption,
  sending,
  draft,
  onChoose,
  onDraft,
  onSend,
  onPress,
  onClose,
  onClear,
  onOpenTerminal,
}: InboxCardProps & { item: InboxItem }) {
  const done = item.kind === "done";
  const unpaired = useAppStore((s) => s.ombPaired === false) && item.agentId.startsWith("omb:") && !done;
  const timers = useSettings((s) => s.timers);
  const now = useNow(timers, 30000);
  const agent = snapshot?.agents.find((a) => a.id === item.agentId);
  const since = agent && timers ? statusSince(agent) : undefined;
  const ago = since ? span(Math.max(0, now - since)) : null;
  const status = done
    ? !ago
      ? "Finished"
      : ago.startsWith("less")
        ? "Finished just now"
        : `Finished ${ago} ago`
    : sending
      ? "Sending…"
      : ago
        ? `Waiting ${ago}`
        : "Waiting for your answer";

  return (
    <>
      <Header mood={done ? "done" : sending ? "busy" : "ask"} label={done ? "Task complete" : sending ? "Sending reply" : item.kind === "permission" ? "Permission requested" : "Needs your input"} title={item.title} position={position} total={total} onClose={onClose} />
      <div key={item.id} className={`card__body card__body--${direction > 0 ? "next" : "prev"}`}>
        <button type="button" className="card__agent" title="Open in terminal" onClick={onOpenTerminal}>
          <span className="card__agent-icon">
            <AgentIcon kind={kind} size={18} />
            <span className={`card__agent-badge ${done ? "is-done" : ""}`} />
          </span>
          <span className="card__agent-text">
            <span className="card__agent-name">
              {item.agentName}
              {item.agentId.startsWith("omb:") ? (
                <span className={`card__role ${agent?.openedBy ? "is-side" : "is-main"}`}>{agent?.openedBy ? "Side job" : "Main"}</span>
              ) : null}
            </span>
            <span className="card__agent-status">
              {status} · {agent?.openedBy ? `opened by ${agent.openedBy}` : item.project}
            </span>
          </span>
        </button>

        <Running agent={agent} agents={snapshot?.agents ?? []} />

        {!done ? <p className="card__question">{item.question}</p> : null}
        {item.command ? <pre className="card__command">{item.command}</pre> : null}
        {item.message ? <p className="card__message">{plain(item.message)}</p> : null}

        {unpaired ? <OmbPair /> : null}
        {item.form ? <OmbForm key={item.id} form={item.form} sending={sending} onPress={onPress} /> : null}

        {item.options.length > 0 ? (
          <div className="card__options">
            {item.options.slice(0, 9).map((raw, idx) => {
              const selected = pendingOption === idx;
              const recommended = RECOMMENDED.test(raw);
              const label = raw.replace(RECOMMENDED, "");
              return (
                <button
                  key={idx}
                  type="button"
                  className={`card__option ${selected ? "is-selected" : ""} ${sending && !selected ? "is-muted" : ""}`}
                  disabled={sending}
                  onClick={() => onChoose(idx)}
                >
                  <span className="card__key">{selected ? <CheckIcon size={9} /> : idx + 1}</span>
                  <span className="card__label">{label}</span>
                  {recommended ? <span className="card__tag">Recommended</span> : null}
                </button>
              );
            })}
          </div>
        ) : null}

        {done || (item.options.length === 0 && !item.form) ? (
          <div className="card__actions">
            <button type="button" className="card__action" onClick={onOpenTerminal}>
              Open <ArrowUpRightIcon size={10} />
            </button>
            {done ? (
              <button type="button" className="card__action" onClick={onClear}>
                Clear <kbd>E</kbd>
              </button>
            ) : null}
          </div>
        ) : null}

        <form
          className="card__reply"
          onSubmit={(e) => {
            e.preventDefault();
            onSend();
          }}
        >
          <input
            value={draft}
            onChange={(e) => onDraft(e.target.value)}
            placeholder={`Reply to ${item.agentName}…`}
            aria-label={`Reply to ${item.agentName}`}
            disabled={sending}
            spellCheck={false}
          />
          <button type="submit" className="card__send" aria-label="Send" disabled={!draft.trim() || sending}>
            <SendIcon size={13} />
          </button>
        </form>
      </div>
    </>
  );
}

function EmptyView({ snapshot, onClose, onOpenTerminal }: InboxCardProps) {
  const working = snapshot?.agents.filter(a => a.status === "working") ?? [];
  const waiting = snapshot?.agents.filter(a => a.status === "needs_you" || a.status === "blocked") ?? [];
  const unhooked = useAppStore((s) => s.hooksOn === false) && !snapshot?.agents.length;
  let title = "All caught up";
  let body = "No agent is waiting for you right now.";
  if (!snapshot) {
    title = "Connecting…";
    body = "Looking for your agents.";
  } else if (unhooked) {
    title = "Connect your agents";
    body = "Turn on Claude Code and Codex in Settings, and their questions will land here.";
  } else if (snapshot.agents.length === 0) {
    title = "No agents yet";
    body = snapshot.installed
      ? "Double-tap ⌥ Option to start a Claude Code or Codex agent."
      : "Start Claude Code or Codex in any terminal and it shows up here.";
  } else if (waiting.length) {
    title = waiting.length === 1 ? "An agent needs you" : "Agents need you";
    body = "Check " + waiting.map(a => a.name).join(", ") + " for details.";
  } else if (working.length) {
    title = working.length === 1 ? "1 agent working" : working.length + " agents working";
    body = working.slice(0, 4).map(a => [a.name, a.activity || a.title || a.project].filter(Boolean).join(" · ")).join("\n");
  }

  return (
    <>
      <Header mood={waiting.length ? "ask" : working.length || !snapshot ? "busy" : snapshot.agents.length ? "rest" : "ready"} label="Side Star" title={title} position={0} total={0} onClose={onClose} />
      <div className="card__body">
        <p className="card__message">{body}</p>
        {unhooked ? (
          <div className="card__actions">
            <button type="button" className="card__action" onClick={() => void openSettings()}>
              Open Settings <ArrowUpRightIcon size={10} />
            </button>
          </div>
        ) : snapshot?.installed ? (
          <div className="card__actions">
            <button type="button" className="card__action" onClick={onOpenTerminal}>
              Open agents terminal <ArrowUpRightIcon size={10} />
            </button>
          </div>
        ) : null}
      </div>
    </>
  );
}

/** Agents write Markdown; the card is plain text, so drop the marks around bold, code and headings. */
const plain = (text: string) => text.replace(/\*\*(.+?)\*\*/g, "$1").replace(/`([^`\n]+)`/g, "$1").replace(/^#{1,6}\s+/gm, "");

/** What this bot is doing right now: this chat's step, then its other chats that are still working. */
function Running({ agent, agents }: { agent?: Agent; agents: Agent[] }) {
  if (!agent) return null;
  const others = agent.id.startsWith("omb:")
    ? agents.filter((a) => a.id !== agent.id && a.name === agent.name && a.id.startsWith("omb:") && a.status === "working")
    : [];
  const here = agent.status === "working" ? agent.activity || "Working…" : null;
  if (!here && others.length === 0) return null;
  return (
    <div className="card__running">
      {here ? (
        <span className="card__run">
          <i />
          <span className="card__run-text">{here}</span>
        </span>
      ) : null}
      {others.length ? <span className="card__run-head">Also running</span> : null}
      {others.slice(0, 3).map((a) => (
        <span key={a.id} className="card__run is-other">
          <i />
          <span className="card__run-title">{a.title ?? a.name}</span>
          {a.activity ? <span className="card__run-text">{a.activity}</span> : null}
        </span>
      ))}
      {others.length > 3 ? <span className="card__run-more">+{others.length - 3} more running</span> : null}
    </div>
  );
}
