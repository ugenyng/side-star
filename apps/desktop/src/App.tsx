import { useCallback, useEffect, useMemo } from "react";
import { listen } from "@tauri-apps/api/event";
import { Toolbar } from "./components/Toolbar";
import { InboxCard } from "./components/InboxCard";
import { Talk } from "./components/Talk";
import { Toast } from "./components/Toast";
import { useHotkeys } from "./hooks/useHotkeys";
import { useHitRegions } from "./hooks/useHitRegions";
import { showToast, useAppStore, visible } from "./store/appStore";
import { captureRegion, focusWindow, isTauriRuntime, openAgent, openSettings, setInboxKey, setOverlay } from "./lib/herdrClient";
import { useSettings } from "./store/settings";
import "./App.css";

const POLL_MS = 1000;

async function pointAtIt() {
  const shot = await captureRegion();
  if (shot || useAppStore.getState().talkOpen) useAppStore.getState().openTalk(shot);
}

export default function App() {
  useHotkeys();
  useHitRegions();

  const s = useAppStore();
  const stepCard = useCallback((d: 1 | -1) => (d > 0 ? useAppStore.getState().next() : useAppStore.getState().prev()), []);

  const inbox = useMemo(
    () => visible({ snapshot: s.snapshot, dismissed: s.dismissed, answeredAt: s.answeredAt }),
    [s.snapshot, s.dismissed, s.answeredAt],
  );
  const active = s.pending?.item ?? inbox.find((i) => i.id === s.activeId) ?? inbox[0] ?? null;
  const agents = s.snapshot?.agents ?? [];
  const activeAgent = agents.find((a) => a.id === active?.agentId);
  const pinned = s.cardOpen || s.talkOpen || s.settingsOpen || s.toast !== null;
  const screen = useSettings((st) => st.screen);

  useEffect(() => {
    void setOverlay(pinned, screen);
  }, [pinned, screen]);

  useEffect(() => {
    let stopped = false;
    void useAppStore.getState().checkOmb();
    void useAppStore.getState().checkHooks();
    const applyKey = (key: string) =>
      setInboxKey(key).catch((err) => showToast({ text: String(err), tone: "error" }, 3500));
    void applyKey(useSettings.getState().inboxKey);
    const offKey = useSettings.subscribe((now, before) => {
      if (now.inboxKey !== before.inboxKey) void applyKey(now.inboxKey);
    });
    const loop = async () => {
      while (!stopped) {
        await useAppStore.getState().refresh();
        await new Promise((r) => setTimeout(r, POLL_MS));
      }
    };
    void loop();
    return () => {
      stopped = true;
      offKey();
    };
  }, []);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    const offs = [
      listen("show-inbox", () => {
        const st = useAppStore.getState();
        if (st.cardOpen) st.closeCard();
        else st.openCard();
      }),
      listen("talk", () => {
        const st = useAppStore.getState();
        if (st.talkOpen) st.closeTalk();
        else st.openTalk();
      }),
      listen("settings", () => void openSettings()),
      // The Settings window connected or disconnected OpenMausBot.
      listen("omb-changed", () => void useAppStore.getState().checkOmb()),
      listen("hooks-changed", () => void useAppStore.getState().checkHooks()),
      listen("burst-try", () => useAppStore.setState({ burst: { at: Date.now(), tint: "52, 199, 89" } })),
    ];
    return () => offs.forEach((p) => void p.then((off) => off()));
  }, []);

  return (
    <div className="screen">
      <Toolbar
        agents={agents}
        inboxCount={inbox.length}
        pinned={pinned}
        cardOpen={s.cardOpen}
        talkOpen={s.talkOpen}
        settingsOpen={s.settingsOpen}
        onSettings={() => void openSettings()}
        selectedId={active?.agentId ?? null}
        onStop={(agent) => void s.stopAgent(agent)}
        onCollapse={() => {
          if (s.cardOpen) s.closeCard();
          if (s.talkOpen) s.closeTalk();
          if (s.settingsOpen) s.toggleSettings(false);
        }}
        onInbox={() => (s.cardOpen ? s.closeCard() : s.openCard())}
        onAgent={(agent) => {
          const has = (s.snapshot?.inbox ?? []).some((i) => i.agentId === agent.id && !s.answeredAt.has(i.id));
          if (has) s.openCard(agent.id);
          else {
            showToast({ text: `Opening ${agent.name}…`, tone: "ok" }, 1800);
            void openAgent(agent.id);
          }
        }}
        onTalk={() => (s.talkOpen ? s.closeTalk() : s.openTalk())}
        onShot={() => void pointAtIt()}
        onOpenTerminal={() => void openAgent()}
        onNewAgent={(kind) => {
          s.openTalk();
          s.setTalkTarget({ newKind: kind });
        }}
      >
        {s.talkOpen ? (
          <Talk
            agents={agents}
            text={s.talkText}
            target={s.talkTarget}
            shot={s.talkShot}
            onText={s.setTalkText}
            onTarget={s.setTalkTarget}
            onSend={() => void s.sendTalk()}
            onShot={() => void pointAtIt()}
            onDropShot={() => useAppStore.setState({ talkShot: null })}
            onClose={s.closeTalk}
          />
        ) : s.cardOpen ? (
          <InboxCard
            item={active}
            kind={activeAgent?.kind ?? "agent"}
            position={Math.max(0, inbox.findIndex((i) => i.id === active?.id))}
            total={inbox.length}
            direction={s.direction}
            snapshot={s.snapshot}
            pendingOption={s.pending ? (s.pending.option ?? active?.freeTextOption ?? null) : null}
            sending={s.pending !== null}
            draft={s.draft}
            onChoose={s.choose}
            onDraft={s.setDraft}
            onSend={s.sendDraft}
            onPress={s.pressForm}
            onClose={s.closeCard}
            onClear={s.clearActive}
            onStep={stepCard}
            onOpenTerminal={() => void openAgent(active?.agentId)}
            onFocus={() => void focusWindow()}
          />
        ) : null}
        {s.toast ? <Toast toast={s.toast} onUndo={() => s.cancelPending()} /> : null}
      </Toolbar>
    </div>
  );
}
