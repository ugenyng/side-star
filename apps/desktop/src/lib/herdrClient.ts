import { invoke } from "@tauri-apps/api/core";
import type { OmbForm, Snapshot } from "@side-star/shared";
import { previewAnswer, previewSnapshot } from "../demo/mockData";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function poll(): Promise<Snapshot> {
  if (!isTauriRuntime()) return previewSnapshot();
  return invoke<Snapshot>("herdr_poll");
}

export async function answerOption(
  agentId: string,
  rawQuestion: string,
  option: number,
): Promise<void> {
  if (!isTauriRuntime()) return previewAnswer(agentId);
  await invoke("herdr_answer_option", { agentId, rawQuestion, option });
}

export async function answerText(
  agentId: string,
  rawQuestion: string | null,
  text: string,
): Promise<void> {
  if (!isTauriRuntime()) return previewAnswer(agentId);
  await invoke("herdr_answer_text", { agentId, rawQuestion, text });
}

export async function newAgent(kind: string, cwd: string, text: string): Promise<string> {
  if (!isTauriRuntime()) return `${kind}-9`;
  return invoke<string>("herdr_new_agent", { kind, cwd, text });
}

export async function captureRegion(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke<string | null>("capture_region");
}

export async function focusWindow(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("focus_window");
}

export async function openAgent(agentId?: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("open_agent", { agentId: agentId ?? null });
}

export async function setInboxKey(key: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("set_inbox_key", { key });
}

export async function stopAgent(agentId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("stop_agent", { agentId });
}

export async function returnFocus(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("return_focus");
}

export interface HitRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export async function setHitRegions(rects: HitRect[]): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("set_hit_regions", { rects });
}

/** Native hover signal for the overlay; returns an unsubscribe function. */
export function onPointerInside(handler: (inside: boolean) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let off: (() => void) | null = null;
  let gone = false;
  import("@tauri-apps/api/event").then(({ listen }) =>
    listen<boolean>("pointer-inside", (e) => handler(e.payload)).then((un) => {
      if (gone) un();
      else off = un;
    }),
  );
  return () => {
    gone = true;
    off?.();
  };
}

/** Tells the app whether a panel is open and which display the tab should live on. */
export async function setOverlay(pinned: boolean, screen: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("set_overlay", { pinned, screen });
}

/** Names of the connected displays, the one with the menu bar first. */
export async function listDisplays(): Promise<string[]> {
  if (!isTauriRuntime()) return ["Built-in Retina Display", "External Display"];
  return invoke<string[]>("list_displays");
}

/** A short system chime; quiet enough not to startle. */
export async function playSound(name: string): Promise<void> {
  if (!isTauriRuntime() || name === "off") return;
  await invoke("play_sound", { name });
}

export async function notify(title: string, body: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("notify", { title, body });
}

/** Whether Claude Code and Codex report to this app through their hooks. */
export async function hooksConnected(): Promise<boolean> {
  if (!isTauriRuntime()) return true;
  return invoke<boolean>("hooks_connected");
}

export async function setHooks(on: boolean): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("set_hooks", { on });
}

/** Whether Side Star holds a session with OpenMausBot, so answers can go straight back. */
export async function ombPaired(): Promise<boolean> {
  if (!isTauriRuntime()) return true;
  return invoke<boolean>("omb_paired");
}

export async function ombPair(code: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("omb_pair", { code });
}

export async function ombUnpair(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("omb_unpair");
}

export async function ombPress(
  form: OmbForm,
  reference: string,
  values: Record<string, string | boolean>,
  other: Record<string, string>,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("omb_press", { form, reference, values, other });
}

export async function openSettings(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("open_settings");
}
