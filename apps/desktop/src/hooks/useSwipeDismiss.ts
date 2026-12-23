import { useEffect, useRef } from "react";
import { useSettings } from "../store/settings";

const DISMISS_PX = 90;
const SETTLE_MS = 140;

interface Options {
  /** Swipes that start inside this selector belong to something else. */
  ignore?: string;
  /** The element stays mounted after it is swiped away, so put it back once it is hidden. */
  reusable?: boolean;
}

/** A two-finger trackpad swipe toward the screen edge slides the element away, like a macOS notification. */
export function useSwipeDismiss<T extends HTMLElement>(onDismiss: () => void, options: Options = {}) {
  const { ignore, reusable = false } = options;
  const ref = useRef<T>(null);
  const dismiss = useRef(onDismiss);
  dismiss.current = onDismiss;

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    let offset = 0;
    let settle = 0;
    let gone = false;

    const place = (x: number, animate: boolean) => {
      el.style.transition = animate ? "transform 0.22s cubic-bezier(0.2, 0.9, 0.3, 1), opacity 0.22s ease" : "none";
      const sign = useSettings.getState().side === "left" ? -1 : 1;
      el.style.transform = x ? `translateX(${x * sign}px)` : "";
      el.style.opacity = x ? String(Math.max(0.2, 1 - x / 320)) : "";
    };

    const onWheel = (e: WheelEvent) => {
      if (gone || Math.abs(e.deltaX) <= Math.abs(e.deltaY)) return;
      if (ignore && (e.target as Element | null)?.closest?.(ignore)) return;
      e.preventDefault();
      // With natural scrolling the delta runs opposite to the fingers.
      const inverted = (e as WheelEvent & { webkitDirectionInvertedFromDevice?: boolean }).webkitDirectionInvertedFromDevice;
      const toRight = inverted === false ? e.deltaX : -e.deltaX;
      const fingers = useSettings.getState().side === "left" ? -toRight : toRight;
      offset = Math.max(0, offset + fingers);
      window.clearTimeout(settle);
      if (offset > DISMISS_PX) {
        gone = true;
        place(420, true);
        window.setTimeout(() => {
          dismiss.current();
          if (!reusable) return;
          window.setTimeout(() => {
            gone = false;
            offset = 0;
            place(0, false);
          }, 260);
        }, 200);
        return;
      }
      place(offset, false);
      settle = window.setTimeout(() => {
        offset = 0;
        place(0, true);
      }, SETTLE_MS);
    };

    el.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      el.removeEventListener("wheel", onWheel);
      window.clearTimeout(settle);
    };
  }, [ignore, reusable]);

  return ref;
}
