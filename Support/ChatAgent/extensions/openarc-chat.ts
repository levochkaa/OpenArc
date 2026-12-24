// OpenArc's chat runs pi with this extension (docs/chat.md). It connects the browser's tools and, when installed, Cua
// Driver for the machine's other apps. It asks the person before the agent runs a command, changes a file, reads one
// outside the folders the chat may read freely, or sees and controls an app.
//
// OpenArc passes, in the environment:
//   OPENARC_CHAT_TOOL         the `openarc` command inside the app
//   OPENARC_AGENT_SOCKET      the chat's own socket into the browser
//   OPENARC_SESSION           the chat, so the browser keeps its tabs apart from other agents'
//   OPENARC_CHAT_READ_ROOTS   folders read without asking, separated by ":" (";" on Windows)
//   OPENARC_CHAT_FAST_FILE    present while the person has Fast on: requests to OpenAI ask for the priority tier
//   OPENARC_CHAT_MACHINE      what the questions call the machine: "Mac", or "computer" elsewhere
//   OPENARC_CHAT_COMPUTER     Cua Driver's executable, when installed

import { existsSync } from "node:fs";
import { delimiter, resolve, sep } from "node:path";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";
import { Type } from "typebox";

const ALLOW = "Allow";
const ALLOW_IN_CHAT = "Allow in This Chat";
const DENY = "Don't Allow";

function readRoots(): string[] {
	return (process.env.OPENARC_CHAT_READ_ROOTS ?? "")
		.split(delimiter)
		.filter((root) => root.length > 0)
		.map((root) => resolve(root));
}

function isInside(path: string, roots: string[]): boolean {
	const absolute = resolve(path);
	return roots.some((root) => absolute === root || absolute.startsWith(root + sep));
}

const MACHINE = process.env.OPENARC_CHAT_MACHINE || "Mac";

// Cua Driver's tools the model can load with tool_search. The rest stay hidden: the driver's own browser tools (the
// browser's tools reach pages signed in), updates, installs, recordings, cursor styles, sessions, the clipboard, and
// tools that bring an app to the front or end it. `run_steps` and `run_script` can still run any driver action, so
// the question below, not this list, keeps the apps safe.
const COMPUTER = "mcp__computer__";
const COMPUTER_TOOLS = [
	"list_apps",
	"list_windows",
	"get_accessibility_tree",
	"get_window_state",
	"get_desktop_state",
	"zoom",
	"verify_state",
	"launch_app",
	"set_window_frame",
	"invoke_menu",
	"click",
	"double_click",
	"right_click",
	"drag",
	"scroll",
	"type_text",
	"set_value",
	"press_key",
	"hotkey",
	"run_steps",
	"run_script",
	"check_permissions",
	"get_guide",
];

/** A driver call as the question shows it: the tool and its arguments, cut short. */
function computerDetail(toolName: string, input: Record<string, unknown>): string {
	const text = `${toolName.slice(COMPUTER.length)} ${JSON.stringify(input)}`;
	return text.length > 240 ? `${text.slice(0, 239)}…` : text;
}

/** The question for a call that needs the person's answer, or undefined when it runs without asking. */
function question(toolName: string, input: Record<string, unknown>, roots: string[]) {
	const path = typeof input.path === "string" ? input.path : "";
	switch (toolName) {
		case "bash":
		case "powershell":
			return { kind: "command", title: `Run a command on this ${MACHINE}?`, detail: String(input.command ?? "") };
		case "write":
			return { kind: "write", title: "Create or replace a file?", detail: path };
		case "edit":
			return { kind: "write", title: "Change a file?", detail: path };
		case "read":
			return isInside(path, roots)
				? undefined
				: { kind: "read", title: `Read a file on this ${MACHINE}?`, detail: path };
		default:
			// The guide only reads the driver's own documentation.
			if (!toolName.startsWith(COMPUTER) || toolName === `${COMPUTER}get_guide`) return undefined;
			return {
				kind: "computer",
				title: `See and control apps on this ${MACHINE}?`,
				detail: computerDetail(toolName, input),
			};
	}
}

export default function (pi: ExtensionAPI) {
	const tool = process.env.OPENARC_CHAT_TOOL;
	const socket = process.env.OPENARC_AGENT_SOCKET;
	if (tool && socket) {
		pi.registerMcpServer("openarc", {
			command: tool,
			args: ["mcp"],
			env: {
				OPENARC_AGENT_SOCKET: socket,
				OPENARC_SESSION: process.env.OPENARC_SESSION ?? "",
			},
			exposure: "direct",
			// It would write to itself.
			toolExposure: { browser_chat: "hidden" },
			description: "The person's OpenArc browser: tabs, pages, history, notes, downloads.",
			timeout: 120,
		});
	}

	// The driver answers with its own macOS permissions (Accessibility, Screen Recording), not the browser's.
	const computer = process.env.OPENARC_CHAT_COMPUTER;
	if (computer) {
		pi.registerMcpServer("computer", {
			command: computer,
			args: ["mcp"],
			// Exact names win over the pattern, so only the listed tools can load.
			exposure: "deferred",
			toolExposure: { ...Object.fromEntries(COMPUTER_TOOLS.map((name) => [name, "deferred"])), "*": "hidden" },
			description: `Cua Driver: see and control the other apps on this ${MACHINE}: windows, buttons, menus, text.`,
			timeout: 120,
		});
	}

	// pi finishes and exits when its input closes, but not while a question waits for its answer and an MCP server
	// such as Cua Driver's is connected, nor on SIGTERM while a question waits: then it outlives the browser that
	// started it. Give it 3 s, then end it; its MCP servers end with their own input.
	const exitSoon = (code: number) => () => setTimeout(() => process.exit(code), 3000).unref();
	process.stdin.once("end", exitSoon(0));
	process.once("SIGTERM", exitSoon(143));

	// Fast is read before every request, so the switch applies to the next one.
	const fastFile = process.env.OPENARC_CHAT_FAST_FILE;
	pi.on("before_provider_request", (event) => {
		const payload = event.payload as Record<string, unknown> | undefined;
		if (!fastFile || !payload || typeof payload !== "object" || typeof payload.model !== "string") return;
		// Only OpenAI's Responses API has service tiers; its requests carry `input`.
		if (!("input" in payload) || !existsSync(fastFile)) return;
		return { ...payload, service_tier: "priority" };
	});

	// The chat shows the call's HTML inline, in an isolated web view (docs/chat.md); the tool only answers the model.
	pi.registerTool({
		name: "show_html",
		label: "Show",
		description:
			"Show the person something visual right in the chat: a chart, a table, a diagram, a small interactive " +
			"page. Pass one complete HTML document. It renders inline, as wide as the chat, as tall as its content.",
		promptSnippet: "show_html: show a chart, table, diagram or small app inline in the chat",
		promptGuidelines: [
			"Use show_html when a chart, a table, a diagram or a small interactive page explains better than text; " +
				"say in words what it shows too.",
			"HTML for show_html has no network, except scripts, styles and fonts from cdn.jsdelivr.net, unpkg.com, " +
				"cdnjs.cloudflare.com and Google Fonts, and images over https. It cannot fetch data: put the data in it.",
			"HTML for show_html should fit any width from 300 px, keep a transparent background, and use colors " +
				"that read in light and dark (prefers-color-scheme).",
		],
		parameters: Type.Object({
			title: Type.Optional(Type.String({ description: "A short title over it" })),
			html: Type.String({ description: "A complete HTML document" }),
		}),
		async execute(_toolCallId, params) {
			return {
				content: [{ type: "text", text: "Shown to the person in the chat." }],
				details: { title: params.title ?? "" },
			};
		},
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
