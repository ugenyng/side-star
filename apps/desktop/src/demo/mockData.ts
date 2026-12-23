import type { Agent, InboxItem, Snapshot } from "@side-star/shared";

const agents: Agent[] = [
  { id: "w1:p1", name: "claude-7", kind: "claude", project: "web", cwd: "~/shop/web", status: "needs_you", title: "Pricing page" },
  { id: "w2:p1", name: "codex-12", kind: "codex", project: "api", cwd: "~/shop/api", status: "needs_you", title: "Stripe checkout" },
  { id: "w3:p1", name: "claude-3", kind: "claude", project: "mobile", cwd: "~/shop/mobile", status: "working", title: null },
  { id: "w4:p1", name: "opencode-3", kind: "opencode", project: "docs", cwd: "~/shop/docs", status: "done", title: "Docs refresh" },
  { id: "omb:main", name: "Nova", kind: "claude", project: "OpenMausBot", cwd: "", status: "done", title: "Weekly report" },
  { id: "omb:side", name: "Nova", kind: "claude", project: "OpenMausBot", cwd: "", status: "working", title: "QA: checkout", activity: "Running npm test", openedBy: "Nova" },
];

const inbox: InboxItem[] = [
  {
    id: "w2:p1:stripe",
    agentId: "w2:p1",
    agentName: "codex-12",
    kind: "permission",
    title: "Stripe checkout",
    project: "api",
    question: "Allow this command?",
    rawQuestion: "Would you like to run the following command?",
    command: "npm install stripe",
    options: [
      "Yes",
      "Yes, and don't ask again for this command",
      "No, and tell Codex what to do differently",
    ],
    freeTextOption: 2,
  },
  {
    id: "w1:p1:layout",
    agentId: "w1:p1",
    agentName: "claude-7",
    kind: "question",
    title: "Pricing page",
    project: "web",
    question: "Which layout for the pricing page?",
    rawQuestion: "Which layout for the pricing page?",
    options: ["Three tiers with a yearly toggle (Recommended)", "A single plan and price", "A comparison table"],
    freeTextOption: null,
  },
];

inbox.push({
  id: "w4:p1:done:1",
  agentId: "w4:p1",
  agentName: "opencode-3",
  kind: "done",
  title: "Docs refresh",
  project: "docs",
  question: "Finished",
  rawQuestion: "",
  options: [],
  message: "Updated the README and the setup guide. All links checked, nothing else changed.",
});

inbox.push({
  id: "omb:main:done",
  agentId: "omb:main",
  agentName: "Nova",
  kind: "done",
  title: "Weekly report",
  project: "OpenMausBot",
  question: "Finished",
  rawQuestion: "",
  options: [],
  message: "The weekly report is ready: 12 fixes shipped, 3 still in review.",
});

const answered = new Set<string>();

/** Browser-only stand-in so the UI can be worked on without the Mac app. */
export function previewSnapshot(): Snapshot {
  return {
    installed: true,
    serverRunning: true,
    agents: agents.map((a) => (answered.has(a.id) ? { ...a, status: "working" } : a)),
    inbox: inbox.filter((i) => !answered.has(i.agentId)),
  };
}

export async function previewAnswer(agentId: string): Promise<void> {
  answered.add(agentId);
}
