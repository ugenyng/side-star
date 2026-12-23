import type { CSSProperties } from "react";
import "./AgentIcon.css";

/** Each agent as a small tile with two letters, like an element in the periodic table. */
const TILES: Record<string, [letters: string, color: string]> = {
  claude: ["Cl", "222, 125, 92"],
  codex: ["Cx", "48, 200, 150"],
  opencode: ["Oc", "148, 160, 178"],
  pi: ["Pi", "92, 160, 255"],
  omp: ["Om", "240, 160, 64"],
  grok: ["Gk", "176, 182, 194"],
  amp: ["Am", "236, 98, 98"],
  "grok-bot": ["Gb", "110, 146, 246"],
  muse: ["Mu", "186, 124, 246"],
};

export function AgentIcon({ kind, size = 18 }: { kind: string; size?: number }) {
  const [letters, color] = TILES[kind] ?? [kind.slice(0, 1).toUpperCase() + kind.slice(1, 2), "150, 158, 170"];
  // Two letters do not fit legibly in the tiniest tiles.
  const text = size < 14 ? letters[0] : letters;
  return (
    <span className="agent-icon" style={{ width: size, height: size, fontSize: size * (text.length > 1 ? 0.52 : 0.72), "--c": color } as CSSProperties} aria-hidden>
      {text}
    </span>
  );
}
