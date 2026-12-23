import body from "./star.svg";
export type Mood = "ready" | "ask" | "busy" | "done" | "rest";

export function moodFor(statuses: string[]): Mood {
  if (statuses.some(s => s === "needs_you" || s === "blocked")) return "ask";
  if (statuses.includes("working")) return "busy";
  if (statuses.includes("done")) return "done";
  return "rest";
}

export function Star({ mood = "ready", size = 42 }: { mood?: Mood; size?: number }) {
  const focus = mood === "busy";
  return (
    <span className={`star star--${mood}`} style={{width:size,height:size}} aria-hidden>
      <img src={body} alt="" draggable={false}/>
      <svg viewBox="84 88 372 372" fill="#08140d">
        <g transform={mood === "ask" ? "translate(-26 -9) rotate(-8 293 255)" : "rotate(-16 293 255)"}>
          <g className="star-eyes">
            {mood === "done" ?
              <path fill="none" stroke="#0b170e" strokeWidth="16" strokeLinecap="round" d="M247 261Q261 224 277 261 M307 261Q322 224 337 261"/> :
              mood === "rest" ?
              <path fill="none" stroke="#0b170e" strokeWidth="13" strokeLinecap="round" d="M250 254Q264 266 278 254 M306 254Q320 266 334 254"/> :
              <><ellipse cx={focus ? 282 : 270} cy="255" rx={size<30?18:15} ry={focus?17:29}/>
                <ellipse cx={focus?332:320} cy="255" rx={size<30?17:14} ry={focus?17:27}/></>}
          </g>
        </g>
        <g className="star-spark" fill={mood === "ask" ? "#ffcd71" : "#e2ff27"}>
          <path d="M403 113Q408 103 414 114C423 134 426 135 444 144Q453 150 443 155C425 163 423 166 414 185Q408 196 402 184C394 167 390 164 373 155Q363 150 373 144C390 135 394 132 403 113Z"/>
        </g>
        {mood === "done" && <path fill="#e8ff84" d="M160 132Q165 154 187 159Q165 164 160 186Q155 164 133 159Q155 154 160 132"/>}
      </svg>
    </span>
  );
}
