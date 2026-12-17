// BrowserAgentGateTests.swift

import Foundation
import Testing

@MainActor struct BrowserAgentGateTests {
    private static let caller = BrowserAgentCaller(agent: "Codex", appPath: nil, program: "/usr/local/bin/codex")

    @Test func allowAlwaysIsRememberedForTheAgent() async {
        let (gate, preferences, asked) = makeGate(answers: [.always])
        #expect(await gate.admits(Self.caller, pid: 100))
        #expect(await gate.admits(Self.caller, pid: 200))
        #expect(asked() == 1)
        #expect(preferences.agentApprovals.map(\.key) == [Self.caller.key])
    }

    @Test func allowOnceLastsForThatProcess() async {
        let (gate, preferences, asked) = makeGate(answers: [.once, .deny])
        #expect(await gate.admits(Self.caller, pid: 100))
        #expect(await gate.admits(Self.caller, pid: 100))
        #expect(await gate.admits(Self.caller, pid: 200) == false)
        #expect(asked() == 2)
        #expect(preferences.agentApprovals.isEmpty)
    }

    @Test func allowOnceDoesNotAdmitAnotherProcessWaitingOnTheSamePrompt() async {
        let (_, preferences, _) = makeGate(answers: [])
        var asked = 0
        let gate = BrowserAgentGate(preferences: preferences) { _ in
            asked += 1
            await Task.yield()
            return .once
        }
        let first = Task { @MainActor in await gate.admits(Self.caller, pid: 100) }
        let second = Task { @MainActor in await gate.admits(Self.caller, pid: 200) }
        let allowed = await [first.value, second.value]
        #expect(asked == 1)
        #expect(allowed.filter(\.self).count == 1)
    }

    @Test func aRefusedProcessIsNotAskedAgain() async {
        let (gate, _, asked) = makeGate(answers: [.deny])
        #expect(await gate.admits(Self.caller, pid: 100) == false)
        #expect(await gate.admits(Self.caller, pid: 100) == false)
        #expect(asked() == 1)
    }

    @Test func autoApproveNeverAsks() async {
        let (gate, preferences, asked) = makeGate(answers: [])
        preferences.agentAutoApprove = true
        #expect(await gate.admits(Self.caller, pid: 100))
        #expect(asked() == 0)
    }

    @Test func aRefusedRequestGetsAnError() async {
        let service = BrowserAgentService(models: { [] }, approveSignIn: { _, _ in false })
        service.admit = { _, _ in false }
        let line = await service.respond(toLine: #"{"id":7,"method":"status"}"#, peer: 0)
        let answer = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any]
        #expect(answer?["id"] as? Int == 7)
        #expect(answer?["error"] as? String == BrowserStrings.agentConsentRefused("A program"))
        #expect(answer?["result"] == nil)
    }

    private func makeGate(answers: [BrowserAgentGate.Answer])
    -> (BrowserAgentGate, BrowserUserPreferencesStore, () -> Int) {
        let defaults = UserDefaults(suiteName: BrowserTestDefaults.suiteName("OpenArcAgentGateTests"))!
        let preferences = BrowserUserPreferencesStore(userDefaults: defaults)
        var remaining = answers
        var asked = 0
        let gate = BrowserAgentGate(preferences: preferences) { _ in
            asked += 1
            return remaining.isEmpty ? .deny : remaining.removeFirst()
        }
        return (gate, preferences, { asked })
    }
}
