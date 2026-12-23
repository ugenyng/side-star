export type AgentStatus = "working" | "needs_you" | "blocked" | "done" | "idle" | "unknown";

export interface Agent {
  id: string;
  name: string;
  kind: string;
  project: string;
  cwd: string;
  status: AgentStatus;
  title?: string | null;
  /** What it is doing right now, in a few words. */
  activity?: string | null;
  /** When the current status began, ms since the epoch. */
  since?: number | null;
  /** A side job another bot opened, with that bot's name; absent for a chat you started. */
  openedBy?: string | null;
}

export type InboxKind = "permission" | "question" | "done";

export interface InboxItem {
  id: string;
  agentId: string;
  agentName: string;
  kind: InboxKind;
  title: string;
  project: string;
  question: string;
  rawQuestion: string;
  command?: string | null;
  options: string[];
  freeTextOption?: number | null;
  message?: string | null;
  /** An OpenMausBot form to fill in right in the card. */
  form?: OmbForm | null;
}

/** One node of an OpenMausBot widget tree (Card, Form, Checkbox, Button…). */
export type WidgetNode = { type: string; id?: string; [key: string]: unknown };

export interface OmbForm {
  botId: string;
  threadId: string;
  messageId: string;
  rev: number;
  root: WidgetNode;
}

export interface Snapshot {
  installed: boolean;
  serverRunning: boolean;
  agents: Agent[];
  inbox: InboxItem[];
  error?: string | null;
}
