import { useMemo, useState, type ReactNode } from "react";
import type { OmbForm as Form, WidgetNode } from "@side-star/shared";
import { openUrl } from "@tauri-apps/plugin-opener";
import { CheckIcon } from "./icons";
import type { Press } from "../store/appStore";
import { useAppStore } from "../store/appStore";
import "./OmbForm.css";

type Values = Record<string, string | boolean>;

const FIELDS = new Set(["Checkbox", "Select", "RadioGroup", "Input", "Textarea", "DatePicker", "TimePicker", "DayPicker"]);
const DAYS: [string, string][] = [
  ["mon", "Mo"],
  ["tue", "Tu"],
  ["wed", "We"],
  ["thu", "Th"],
  ["fri", "Fr"],
  ["sat", "Sa"],
  ["sun", "Su"],
];

const str = (node: WidgetNode, key: string) => (typeof node[key] === "string" ? (node[key] as string) : "");
const kids = (node: WidgetNode) => (Array.isArray(node.children) ? (node.children as WidgetNode[]) : []);
const options = (node: WidgetNode) =>
  Array.isArray(node.options) ? (node.options as { label: string; value: string }[]) : [];
const takesOther = (node: WidgetNode) => node.allowOther !== false && node.disabled !== true;

function walk(node: WidgetNode, visit: (n: WidgetNode) => void) {
  visit(node);
  for (const child of kids(node)) walk(child, visit);
}

/** What the form starts with: each field's default. */
function initial(root: WidgetNode): Values {
  const values: Values = {};
  walk(root, (n) => {
    if (typeof n.name !== "string" || !(FIELDS.has(n.type) || n.type === "ListView")) return;
    values[n.name] = n.type === "Checkbox" ? n.defaultChecked === true : str(n, "defaultValue");
  });
  return values;
}

/** The text of a row or block, for list items and labels. */
function textOf(node: WidgetNode): string {
  const own = str(node, "value") || str(node, "label") || str(node, "title");
  if (own) return own;
  return kids(node).map(textOf).filter(Boolean).join(" · ");
}

interface Props {
  form: Form;
  sending: boolean;
  onPress: (press: Press) => void;
}

/** An OpenMausBot form, drawn with real controls and sent back with its own buttons. */
export function OmbForm({ form, sending, onPress }: Props) {
  const start = useMemo(() => initial(form.root), [form.root]);
  const [values, setValues] = useState<Values>(start);
  const [other, setOther] = useState<Record<string, string>>({});
  const set = (name: string, value: string | boolean) => setValues((v) => ({ ...v, [name]: value }));
  const say = (name: string, text: string) =>
    setOther((o) => {
      const next = { ...o };
      if (text) next[name] = text;
      else delete next[name];
      return next;
    });

  const press = (ref: string) => {
    if (sending) return;
    const typed: Record<string, string> = {};
    const filled: Values = { ...values };
    for (const [name, text] of Object.entries(other)) {
      if (!text.trim()) continue;
      typed[name] = text.trim();
      filled[name] = ""; // their own answer replaces a picked option
    }
    onPress({ ref, values: filled, other: typed });
  };

  const field = (n: WidgetNode, key: string): ReactNode => {
    const name = str(n, "name");
    const label = str(n, "label");
    const disabled = sending || n.disabled === true;
    switch (n.type) {
      case "Checkbox": {
        const on = values[name] === true;
        return (
          <button
            key={key}
            type="button"
            role="checkbox"
            aria-checked={on}
            className={`of-check ${on ? "is-on" : ""}`}
            disabled={disabled}
            onClick={() => set(name, !on)}
          >
            <span className="of-check__box">{on ? <CheckIcon size={9} /> : null}</span>
            <span className="of-check__label">{label}</span>
          </button>
        );
      }
      case "Select":
      case "RadioGroup": {
        const picked = values[name];
        return (
          <div key={key} className="of-field">
            {label ? <span className="of-field__label">{label}</span> : null}
            <div className="of-radios" role="radiogroup" aria-label={label}>
              {options(n).map((o) => {
                const on = picked === o.value && !other[name];
                return (
                  <button
                    key={o.value}
                    type="button"
                    role="radio"
                    aria-checked={on}
                    className={`of-radio ${on ? "is-on" : ""}`}
                    disabled={disabled}
                    onClick={() => {
                      set(name, on ? "" : o.value);
                      say(name, "");
                    }}
                  >
                    <span className="of-radio__dot" />
                    {o.label}
                  </button>
                );
              })}
            </div>
            {takesOther(n) ? (
              <input
                className="of-input of-input--other"
                placeholder="Or your own answer…"
                value={other[name] ?? ""}
                disabled={disabled}
                onChange={(e) => say(name, e.target.value)}
              />
            ) : null}
          </div>
        );
      }
      case "Input":
      case "Textarea":
      case "DatePicker":
      case "TimePicker": {
        const value = String(values[name] ?? "");
        const common = {
          className: `of-input ${n.type === "Textarea" ? "of-input--area" : ""}`,
          value,
          disabled,
          placeholder: str(n, "placeholder") || (n.type === "Textarea" || n.type === "Input" ? "Type here…" : undefined),
          onChange: (e: { target: { value: string } }) => set(name, e.target.value),
          "aria-label": label || name,
        };
        return (
          <label key={key} className="of-field">
            {label ? <span className="of-field__label">{label}</span> : null}
            {n.type === "Textarea" ? (
              <textarea rows={2} {...common} />
            ) : (
              <input
                type={n.type === "DatePicker" ? "date" : n.type === "TimePicker" ? "time" : "text"}
                min={str(n, "min") || undefined}
                max={str(n, "max") || undefined}
                {...common}
              />
            )}
          </label>
        );
      }
      case "DayPicker": {
        const days = String(values[name] ?? "").split(",").filter(Boolean);
        const flip = (d: string) => {
          const next = days.includes(d) ? days.filter((x) => x !== d) : [...days, d];
          set(name, DAYS.map(([k]) => k).filter((k) => next.includes(k)).join(","));
        };
        return (
          <div key={key} className="of-field">
            {label ? <span className="of-field__label">{label}</span> : null}
            <div className="of-days">
              {DAYS.map(([k, short]) => (
                <button
                  key={k}
                  type="button"
                  className={`of-day ${days.includes(k) ? "is-on" : ""}`}
                  disabled={disabled}
                  onClick={() => flip(k)}
                >
                  {short}
                </button>
              ))}
            </div>
          </div>
        );
      }
      default:
        return null;
    }
  };

  const draw = (n: WidgetNode, key: string, inForm = false): ReactNode => {
    if (FIELDS.has(n.type)) return field(n, key);
    const children = () => kids(n).map((c, i) => draw(c, `${key}.${i}`, inForm || n.type === "Form"));
    switch (n.type) {
      case "Card":
      case "Col":
      case "Box":
      case "Form":
        return (
          <div key={key} className="of-stack">
            {children()}
          </div>
        );
      case "Row":
        return (
          <div key={key} className="of-row">
            {children()}
          </div>
        );
      case "Title":
        return (
          <p key={key} className="of-title">
            {textOf(n)}
          </p>
        );
      case "Text":
      case "Markdown":
        return (
          <p key={key} className="of-text">
            {textOf(n)}
          </p>
        );
      case "Caption":
        return (
          <p key={key} className="of-caption">
            {textOf(n)}
          </p>
        );
      case "Badge":
        return (
          <span key={key} className="of-badge">
            {str(n, "label")}
          </span>
        );
      case "Divider":
        return <hr key={key} className="of-divider" />;
      case "Progress": {
        const max = typeof n.max === "number" ? n.max : 1;
        const value = typeof n.value === "number" ? n.value : 0;
        return (
          <span key={key} className="of-progress">
            <span style={{ width: `${Math.min(100, (value / (max || 1)) * 100)}%` }} />
          </span>
        );
      }
      case "Button": {
        const action = n.onClickAction as { type?: string; payload?: { url?: string } } | undefined;
        const submits = n.submit === true && inForm;
        if (!action && !submits) return null;
        if (action?.type === "open_url") {
          return (
            <button
              key={key}
              type="button"
              className="of-button"
              onClick={() => action.payload?.url && void openUrl(action.payload.url)}
            >
              {str(n, "label")}
            </button>
          );
        }
        return (
          <button
            key={key}
            type="button"
            className={`of-button ${submits ? "of-button--main" : ""}`}
            disabled={sending || n.disabled === true}
            onClick={() => press(n.id ?? "")}
          >
            {str(n, "label")}
          </button>
        );
      }
      case "ListView": {
        const name = str(n, "name");
        const rows = kids(n);
        return (
          <div key={key} className="of-field">
            {str(n, "title") ? <span className="of-field__label">{str(n, "title")}</span> : null}
            <div className="of-list">
              {rows.map((row, i) => {
                const value = String(row.value ?? "");
                const clicks = typeof row.onClickAction === "object" && row.onClickAction !== null;
                const on = name !== "" && values[name] === value;
                return (
                  <button
                    key={i}
                    type="button"
                    className={`of-list__row ${on ? "is-on" : ""}`}
                    disabled={sending || (!name && !clicks)}
                    onClick={() => (name ? set(name, on ? "" : value) : press(row.id ?? ""))}
                  >
                    {name ? <span className="of-radio__dot" /> : null}
                    <span>{textOf(row)}</span>
                  </button>
                );
              })}
            </div>
          </div>
        );
      }
      default:
        return null;
    }
  };

  const confirm = form.root.confirm as { label?: string } | undefined;
  const cancel = form.root.cancel as { label?: string } | undefined;

  return (
    <div
      className="of"
      onKeyDown={(e) => {
        if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && confirm) {
          e.preventDefault();
          press("confirm");
        }
      }}
    >
      <div className="of-stack">{kids(form.root).map((c, i) => draw(c, String(i)))}</div>
      {confirm || cancel ? (
        <div className="of-foot">
          {cancel ? (
            <button type="button" className="of-button" disabled={sending} onClick={() => press("cancel")}>
              {cancel.label || "Cancel"}
            </button>
          ) : null}
          {confirm ? (
            <button type="button" className="of-button of-button--main" disabled={sending} onClick={() => press("confirm")}>
              {sending ? "Sending…" : confirm.label || "Send"} <kbd>⌘↵</kbd>
            </button>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

/** One-time link with OpenMausBot, so answers go straight back to its chats. */
export function OmbPair() {
  const pairOmb = useAppStore((s) => s.pairOmb);
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  return (
    <form
      className="of-pair"
      onSubmit={async (e) => {
        e.preventDefault();
        if (!code.trim() || busy) return;
        setBusy(true);
        if (await pairOmb(code)) setCode("");
        setBusy(false);
      }}
    >
      <span className="of-pair__title">Answer OpenMausBot from here</span>
      <span className="of-pair__hint">
        One time: in OpenMausBot open <b>Pair a device</b>, then pairing details, and paste the code.
      </span>
      <span className="of-pair__row">
        <input
          className="of-input"
          value={code}
          onChange={(e) => setCode(e.target.value)}
          placeholder="Pairing code"
          spellCheck={false}
          autoComplete="off"
          disabled={busy}
        />
        <button type="submit" className="of-button of-button--main" disabled={!code.trim() || busy}>
          {busy ? "Connecting…" : "Connect"}
        </button>
      </span>
    </form>
  );
}
