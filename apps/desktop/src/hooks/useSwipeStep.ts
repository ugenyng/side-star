import { useEffect, type RefObject } from "react";

const STEP_PX = 70;
/** A pause this long between wheel events ends the gesture, momentum included. */
const GESTURE_GAP_MS = 180;
/** Momentum only fades; a delta this much bigger than a fading one is new fingers on the pad. */
const NEW_SWIPE_RATIO = 1.6;

/**
 * Two fingers up or down on the card flips to the next or previous chat.
 * A long card scrolls first; the flip needs a fresh swipe that starts at its top or bottom.
 */
export function useSwipeStep(ref: RefObject<HTMLElement | null>, onStep: (direction: 1 | -1) => void, enabled: boolean) {
  useEffect(() => {
    const el = ref.current;
    if (!el || !enabled) return;
    let last = 0;
    let travel = 0;
    let done = false;
    let canNext = false;
    let canPrev = false;
    let settle = 0;
    let prevAbs = 0;
    let fading = false;

    const nudge = (y: number, animate: boolean) => {
      el.style.transition = animate ? "translate 0.25s cubic-bezier(0.2, 0.9, 0.3, 1)" : "none";
      el.style.translate = y ? `0 ${y}px` : "";
    };

    const onWheel = (e: WheelEvent) => {
      if (Math.abs(e.deltaY) <= Math.abs(e.deltaX)) return;
      // Inner boxes that scroll (a long command) keep their own wheel.
      const inner = (e.target as Element | null)?.closest?.(".card__command");
      if (inner && inner.scrollHeight > inner.clientHeight) return;

      const now = performance.now();
      const abs = Math.abs(e.deltaY);
      const down = e.deltaY > 0;
      // A new swipe can start before the last one's momentum dies out: no pause, but the deltas jump back up.
      const armed = !done && (down ? canNext : canPrev);
      const fresh = !armed && fading && abs > prevAbs * NEW_SWIPE_RATIO + 3;
      fading = abs < prevAbs;
      prevAbs = abs;
      if (now - last > GESTURE_GAP_MS || fresh) {
        travel = 0;
        done = false;
        canNext = el.scrollTop + el.clientHeight >= el.scrollHeight - 4;
        canPrev = el.scrollTop <= 4;
      }
      last = now;
      if (done) {
        e.preventDefault();
        return;
      }
      // Fingers up = next chat, whatever the Mac's scroll direction setting is.
      const inverted = (e as WheelEvent & { webkitDirectionInvertedFromDevice?: boolean }).webkitDirectionInvertedFromDevice;
      const dy = inverted === false ? -e.deltaY : e.deltaY;
      if (down ? !canNext : !canPrev) return; // let the card scroll

      e.preventDefault();
      travel += dy;
      window.clearTimeout(settle);
      if (Math.abs(travel) > STEP_PX) {
        done = true;
        nudge(0, true);
        // The next chat opens at its top, not wherever the last one was scrolled to.
        el.scrollTop = 0;
        onStep(travel > 0 ? 1 : -1);
        return;
      }
      nudge(-travel * 0.18, false);
      settle = window.setTimeout(() => nudge(0, true), GESTURE_GAP_MS);
    };

    el.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      el.removeEventListener("wheel", onWheel);
      window.clearTimeout(settle);
      nudge(0, false);
    };
  }, [ref, onStep, enabled]);
}
