// BrowserMobileUsageMarksTests.swift

import Foundation
import Testing

@MainActor struct BrowserMobileUsageMarksTests {
    private final class Server {
        var bodies = [[String: Any]]()
        var isTaking = true
        var now = Date(timeIntervalSince1970: 1_799_236_800) // 2027-01-06 12:00 UTC

        func take(_ body: Data) -> Bool {
            bodies.append((try? JSONSerialization.jsonObject(with: body) as? [String: Any]) ?? [:])
            return isTaking
        }
    }

    private let server = Server()
    private let defaults: UserDefaults

    init() throws {
        let name = "BrowserMobileUsageMarksTests.\(UUID().uuidString)"
        self.defaults = try #require(UserDefaults(suiteName: name))
    }

    @Test func `a day gets one mark, which says nothing of the device`() async {
        let marks = marks()
        await marks.sendIfDue()?.value
        await marks.sendIfDue()?.value
        #expect(server.bodies.count == 1)
        #expect(Set(server.bodies[0].keys) == [
            "platform", "version", "day", "installWeek", "isNew", "isFirstOfWeek", "isFirstOfMonth",
        ])
        #expect(server.bodies[0]["day"] as? String == "2027-01-06")
        #expect(server.bodies[0]["isNew"] as? Bool == true)

        server.now += 86400
        // Another launch reads what the last one stored.
        await self.marks().sendIfDue()?.value
        #expect(server.bodies.count == 2)
        #expect(server.bodies[1]["isNew"] as? Bool == false)
        #expect(server.bodies[1]["isFirstOfWeek"] as? Bool == false)
    }

    @Test func `a mark the server did not take goes again later`() async {
        server.isTaking = false
        let marks = marks()
        await marks.sendIfDue()?.value
        server.isTaking = true
        await marks.sendIfDue()?.value
        #expect(server.bodies.count == 1)
        server.now += coreUsageMarkRetrySeconds()
        await marks.sendIfDue()?.value
        #expect(server.bodies.count == 2)
        #expect(server.bodies[1]["isNew"] as? Bool == true)
    }

    @Test func `nothing goes while the setting is off`() async {
        defaults.set(false, forKey: BrowserMobileUsageMarks.enabledKey)
        await marks().sendIfDue()?.value
        #expect(server.bodies.isEmpty)
        #expect(BrowserMobileSettingsBackup.keeps(BrowserMobileUsageMarks.enabledKey))
        #expect(!BrowserMobileSettingsBackup.keeps(BrowserMobileUsageMarks.stateKey))
    }

    private func marks() -> BrowserMobileUsageMarks {
        let server = server
        return BrowserMobileUsageMarks(
            defaults: defaults, version: "0.6.20", platform: "ios", installedAt: server.now, now: { server.now },
            send: { body in await MainActor.run { server.take(body) } },
        )
    }
}
