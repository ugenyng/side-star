import { useEffect } from "react";
import { setHitRegions, type HitRect } from "../lib/herdrClient";

/** Tells the native window which areas take clicks; everything else passes through. */
export function useHitRegions() {
  useEffect(() => {
    let last = "";
    const tick = () => {
      const rects: HitRect[] = [...document.querySelectorAll<HTMLElement>("[data-hit]")].map((el) => {
        const r = el.getBoundingClientRect();
        return { x: r.left, y: r.top, width: r.width, height: r.height };
      });
      const key = JSON.stringify(rects);
      if (key !== last) {
        last = key;
        void setHitRegions(rects);
      }
    };
    tick();
    const id = window.setInterval(tick, 120);
    return () => window.clearInterval(id);
  }, []);
}
