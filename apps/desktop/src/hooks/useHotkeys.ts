import { useEffect } from "react";
import { useAppStore } from "../store/appStore";

export function useHotkeys() {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const store = useAppStore.getState();
      const target = event.target as HTMLElement | null;
      const typing = target?.tagName === "INPUT" || target?.tagName === "TEXTAREA";

      if (store.talkOpen) {
        if (event.key === "Escape") {
          event.preventDefault();
          store.closeTalk();
        }
        return;
      }

      if (event.key === "Escape") {
        event.preventDefault();
        if (!store.cancelPending()) {
          if (typing) target?.blur();
          else store.closeCard();
        }
        return;
      }
      if (typing || event.metaKey || event.ctrlKey || event.altKey) return;
      if (!store.cardOpen) return;

      // Physical keys, so a Russian or any other layout works the same.
      const code = event.code;
      if (/^Digit[1-9]$/.test(code) || /^Numpad[1-9]$/.test(code)) {
        event.preventDefault();
        store.choose(Number(code.slice(-1)) - 1);
      } else if (["KeyJ", "ArrowDown", "ArrowRight"].includes(code)) {
        event.preventDefault();
        store.next();
      } else if (["KeyK", "ArrowUp", "ArrowLeft"].includes(code)) {
        event.preventDefault();
        store.prev();
      } else if (code === "KeyR") {
        event.preventDefault();
        document.querySelector<HTMLInputElement>(".card__reply input")?.focus();
      } else if (code === "KeyS") {
        const id = store.activeItem()?.agentId;
        const agent = store.snapshot?.agents.find((a) => a.id === id);
        if (agent?.status === "working" && !agent.id.startsWith("hook:") && !agent.id.startsWith("pid:") && !agent.id.startsWith("app:")) {
          event.preventDefault();
          void store.stopAgent(agent);
        }
      } else if (code === "KeyE") {
        event.preventDefault();
        store.clearActive();
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}
