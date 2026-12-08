// OpenArc's chat runs pi with this extension (docs/chat.md). It connects the browser's tools and asks the person
// before the agent runs a command, changes a file, or reads one outside the folders the chat may read freely.
//
// OpenArc passes, in the environment:
//   OPENARC_CHAT_TOOL         the `openarc` command inside the app
//   OPENARC_AGENT_SOCKET      the chat's own socket into the browser
//   OPENARC_SESSION           the chat, so the browser keeps its tabs apart from other agents'
//   OPENARC_CHAT_READ_ROOTS   folders read without asking, separated by ":"
//   OPENARC_CHAT_FAST_FILE    present while the person has Fast on: requests to OpenAI ask for the priority tier

import { existsSync } from "node:fs";
import { resolve, sep } from "node:path";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

const ALLOW = "Allow";
const ALLOW_IN_CHAT = "Allow in This Chat";
const DENY = "Don't Allow";

function readRoots(): string[] {
	return (process.env.OPENARC_CHAT_READ_ROOTS ?? "")
		.split(":")
		.filter((root) => root.length > 0)
		.map((root) => resolve(root));
}

function isInside(path: string, roots: string[]): boolean {
	const absolute = resolve(path);
	return roots.some((root) => absolute === root || absolute.startsWith(root + sep));
}

/** The question for a call that needs the person's answer, or undefined when it runs without asking. */
function question(toolName: string, input: Record<string, unknown>, roots: string[]) {
	const path = typeof input.path === "string" ? input.path : "";
	switch (toolName) {
		case "bash":
			return { kind: "command", title: "Run a command on this Mac?", detail: String(input.command ?? "") };
		case "write":
			return { kind: "write", title: "Create or replace a file?", detail: path };
		case "edit":
			return { kind: "write", title: "Change a file?", detail: path };
		case "read":
			return isInside(path, roots) ? undefined : { kind: "read", title: "Read a file on this Mac?", detail: path };
		default:
			return undefined;
	}
}

export default function (pi: ExtensionAPI) {
	const tool = process.env.OPENARC_CHAT_TOOL;
	if (tool) {
		pi.registerMcpServer("openarc", {
			command: tool,
			args: ["mcp"],
			env: {
				OPENARC_AGENT_SOCKET: process.env.OPENARC_AGENT_SOCKET ?? "",
				OPENARC_SESSION: process.env.OPENARC_SESSION ?? "",
			},
			exposure: "direct",
			description: "The person's OpenArc browser: tabs, pages, history, notes, downloads.",
			timeout: 120,
		});
	}

	// Fast is read before every request, so the switch applies to the next one.
	const fastFile = process.env.OPENARC_CHAT_FAST_FILE;
	pi.on("before_provider_request", (event) => {
		const payload = event.payload as Record<string, unknown> | undefined;
		if (!fastFile || !payload || typeof payload !== "object" || typeof payload.model !== "string") return;
		// Only OpenAI's Responses API has service tiers; its requests carry `input`.
		if (!("input" in payload) || !existsSync(fastFile)) return;
		return { ...payload, service_tier: "priority" };
	});

	const roots = readRoots();
	// Kinds of call the person allowed for the rest of this chat.
	const allowed = new Set<string>();

	pi.on("tool_call", async (event, ctx) => {
		const ask = question(event.toolName, event.input as Record<string, unknown>, roots);
		if (!ask || allowed.has(ask.kind)) return;
		const choice = await ctx.ui.select(`${ask.title}\n${ask.detail}`, [ALLOW, ALLOW_IN_CHAT, DENY]);
		if (choice === ALLOW_IN_CHAT) {
			allowed.add(ask.kind);
			return;
		}
		if (choice === ALLOW) return;
		return { block: true, reason: "The person did not allow this. Ask them how to go on instead of trying again." };
	});
}
