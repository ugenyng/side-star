import "./AgentIcon.css";

// Colour names the bot apps use for their bots, mapped to this app's own palette.
const COLORS: Record<string, string> = {
  green: "46, 178, 116",
  cyan: "32, 176, 200",
  teal: "26, 164, 150",
  blue: "62, 130, 236",
  purple: "138, 98, 216",
  violet: "148, 100, 240",
  magenta: "232, 70, 156",
  pink: "226, 92, 148",
  red: "226, 74, 82",
  coral: "232, 106, 86",
  orange: "240, 134, 48",
  yellow: "224, 168, 40",
  brown: "150, 106, 66",
  silver: "160, 168, 178",
  chrome: "150, 162, 176",
  gray: "126, 130, 138",
  black: "74, 78, 86",
};

export const botColor = (color: string) => COLORS[color] ?? COLORS.gray;

/** A bot without a photo: a disc in its colour with its initial. */
export function BotFace({ name, color, size }: { name: string; color: string; size: number }) {
  const initial = [...name.trim()][0]?.toUpperCase() ?? "";
  return (
    <span className="bot-face" style={{ width: size, height: size, fontSize: size * 0.52, "--c": botColor(color) } as React.CSSProperties} aria-hidden>
      {initial}
    </span>
  );
}
