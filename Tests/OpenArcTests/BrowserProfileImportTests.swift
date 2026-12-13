// BrowserProfileImportTests.swift

import CommonCrypto
import Foundation
import GRDB
import Testing

private func seal(_ text: Data, key: Data) -> Data {
    var output = Data(count: text.count + kCCBlockSizeAES128)
    var length = 0
    let capacity = output.count
    let iv = [UInt8](repeating: 0x20, count: kCCBlockSizeAES128)
    _ = output.withUnsafeMutableBytes { out in
        text.withUnsafeBytes { input in
            key.withUnsafeBytes { keyBytes in
                CCCrypt(
                    CCOperation(kCCEncrypt), CCAlgorithm(kCCAlgorithmAES), CCOptions(kCCOptionPKCS7Padding),
                    keyBytes.baseAddress, key.count, iv, input.baseAddress, text.count,
                    out.baseAddress, capacity, &length,
                )
            }
        }
    }
    return Data("v10".utf8) + output.prefix(length)
}

private func withProfile(_ body: (BrowserProfileImporter, Data) throws -> Void) throws {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent("ImportTest-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: directory) }
    try body(
        BrowserProfileImporter(source: .chrome, profileDirectory: directory),
        BrowserProfileImporter.derivedKey(fromKeychainPassword: Data("secret".utf8)),
    )
}

@Test func theKeyMatchesChromiumsDerivation() {
    // PBKDF2-HMAC-SHA1 of "peanuts", the password Chromium uses without a keychain.
    let key = BrowserProfileImporter.derivedKey(fromKeychainPassword: Data("peanuts".utf8))
    #expect(key.map { String(format: "%02x", $0) }.joined().count == 32)
    #expect(BrowserProfileImporter.derivedKey(fromKeychainPassword: Data("peanuts".utf8)) == key)
    #expect(BrowserProfileImporter.derivedKey(fromKeychainPassword: Data("other".utf8)) != key)
}

@Test func anEncryptedValueOpensAndAPlainOneStaysAsItIs() {
    let key = BrowserProfileImporter.derivedKey(fromKeychainPassword: Data("secret".utf8))
    let opened = BrowserProfileImporter.decrypt(seal(Data("hunter2".utf8), key: key), key: key)
    #expect(opened == Data("hunter2".utf8))
    #expect(BrowserProfileImporter.decrypt(Data("plain".utf8), key: key) == Data("plain".utf8))
    let wrongKey = BrowserProfileImporter.derivedKey(fromKeychainPassword: Data("wrong".utf8))
    #expect(BrowserProfileImporter.decrypt(seal(Data("hunter2".utf8), key: key), key: wrongKey) != Data("hunter2".utf8))
}

@Test func loginsComeOutDecryptedAndNeverSaveSitesAreSkipped() throws {
    try withProfile { profile, key in
        let queue = try DatabaseQueue(path: profile.profileDirectory.appendingPathComponent("Login Data").path)
        try queue.write { db in
            try db
                .execute(
                    sql: "CREATE TABLE logins (origin_url TEXT, username_value TEXT, password_value BLOB, blacklisted_by_user INTEGER)",
                )
            try db.execute(
                sql: "INSERT INTO logins VALUES (?, ?, ?, 0)",
                arguments: ["https://example.com/login", "me", seal(Data("hunter2".utf8), key: key)],
            )
            try db.execute(
                sql: "INSERT INTO logins VALUES (?, ?, ?, 1)",
                arguments: ["https://never.example/", "", Data()],
            )
        }
        try queue.close()
        let logins = profile.logins(key: key)
        #expect(logins.count == 1)
        #expect(logins.first?.login == BrowserSavedLogin(origin: "https://example.com", username: "me"))
        #expect(logins.first?.password == "hunter2")
    }
}

@Test func cookiesLoseTheirHostHashAndExpiredOnesAreLeftBehind() throws {
    try withProfile { profile, key in
        let queue = try DatabaseQueue(path: profile.profileDirectory.appendingPathComponent("Cookies").path)
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let future = Int64((now.timeIntervalSince1970 + 11_644_473_600 + 1000) * 1_000_000)
        try queue.write { db in
            try db.execute(sql: "CREATE TABLE meta (key TEXT, value TEXT)")
            try db.execute(sql: "INSERT INTO meta VALUES ('version', '24')")
            try db
                .execute(
                    sql: "CREATE TABLE cookies (host_key TEXT, name TEXT, value TEXT, encrypted_value BLOB, path TEXT, expires_utc INTEGER, is_secure INTEGER, is_httponly INTEGER, samesite INTEGER)",
                )
            let sealed = seal(Data(repeating: 7, count: 32) + Data("token".utf8), key: key)
            try db.execute(
                sql: "INSERT INTO cookies VALUES ('.example.com', 'sid', '', ?, '/', ?, 1, 1, 1)",
                arguments: [sealed, future],
            )
            try db.execute(sql: "INSERT INTO cookies VALUES ('old.example', 'gone', 'x', x'', '/', 5, 0, 0, 0)")
        }
        try queue.close()
        let cookies = profile.cookies(key: key, now: now)
        #expect(cookies.map(\.value) == ["token"])
        #expect(cookies.first?.urlString == "https://example.com/")
        #expect(cookies.first?.isHTTPOnly == true)
    }
}

/// A host-only cookie set with a domain would become a domain cookie, and
/// Chromium refuses a `__Host-` cookie with one; a partitioned cookie set as an
/// ordinary one would shadow the site's own.
@Test func hostOnlyCookiesStayHostOnlyAndPartitionedOnesAreLeftBehind() throws {
    try withProfile { profile, key in
        let queue = try DatabaseQueue(path: profile.profileDirectory.appendingPathComponent("Cookies").path)
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let future = Int64((now.timeIntervalSince1970 + 11_644_473_600 + 1000) * 1_000_000)
        try queue.write { db in
            try db.execute(sql: "CREATE TABLE meta (key TEXT, value TEXT)")
            try db.execute(sql: "INSERT INTO meta VALUES ('version', '24')")
            try db
                .execute(
                    sql: "CREATE TABLE cookies (host_key TEXT, top_frame_site_key TEXT, name TEXT, value TEXT, encrypted_value BLOB, path TEXT, expires_utc INTEGER, is_secure INTEGER, is_httponly INTEGER, samesite INTEGER)",
                )
            for (host, site, name) in [
                ("accounts.google.com", "", "__Host-GAPS"),
                (".google.com", "", "__Secure-1PSID"),
                ("accounts.google.com", "https://example.com", "__Host-3PLSID"),
            ] {
                try db.execute(
                    sql: "INSERT INTO cookies VALUES (?, ?, ?, 'v', x'', '/', ?, 1, 1, 0)",
                    arguments: [host, site, name, future],
                )
            }
        }
        try queue.close()
        let cookies = profile.cookies(key: key, now: now)
        #expect(cookies.map(\.name) == ["__Host-GAPS", "__Secure-1PSID"])
        #expect(cookies.map(\.domainAttribute) == [nil, ".google.com"])
        #expect(cookies.map(\.urlString) == ["https://accounts.google.com/", "https://google.com/"])
    }
}

@Test func onlyRealExtensionIDsBecomeStorePages() throws {
    try withProfile { profile, _ in
        let extensions = profile.profileDirectory.appendingPathComponent("Extensions")
        for name in ["cjpalhdlnbpafiamejdnhcphjbkeiagm", "Temp", "notanid"] {
            try FileManager.default.createDirectory(
                at: extensions.appendingPathComponent(name),
                withIntermediateDirectories: true,
            )
        }
        #expect(profile.extensionStoreURLs().map(\.lastPathComponent) == ["cjpalhdlnbpafiamejdnhcphjbkeiagm"])
    }
}

#if DEBUG
private final class ImportPasswordStore: BrowserPasswordStoring {
    var items = [BrowserSavedLogin: String]()

    func allLogins() -> [BrowserSavedLogin] { Array(items.keys) }
    func password(for login: BrowserSavedLogin) -> String? { items[login] }
    func save(_ password: String, for login: BrowserSavedLogin) -> Bool {
        items[login] = password
        return true
    }

    func delete(_ login: BrowserSavedLogin) { items[login] = nil }
}

private func makeImportProfile(_ directory: URL, key: Data, name: String) throws {
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    try Data("{}".utf8).write(to: directory.appendingPathComponent("Preferences"))
    let passwords = try DatabaseQueue(path: directory.appendingPathComponent("Login Data").path)
    try passwords.write { db in
        try db
            .execute(
                sql: "CREATE TABLE logins (origin_url TEXT, username_value TEXT, password_value BLOB, blacklisted_by_user INTEGER)",
            )
        try db.execute(
            sql: "INSERT INTO logins VALUES ('https://example.test/', ?, ?, 0)",
            arguments: [name, seal(Data("sample".utf8), key: key)],
        )
    }
    try passwords.close()
    let cookies = try DatabaseQueue(path: directory.appendingPathComponent("Cookies").path)
    try cookies.write { db in
        try db.execute(sql: "CREATE TABLE meta (key TEXT, value TEXT)")
        try db.execute(sql: "INSERT INTO meta VALUES ('version', '23')")
        try db.execute(sql: """
        CREATE TABLE cookies (host_key TEXT, name TEXT, value TEXT, encrypted_value BLOB, path TEXT,
                              expires_utc INTEGER, is_secure INTEGER, is_httponly INTEGER, samesite INTEGER)
        """)
        try db.execute(
            sql: "INSERT INTO cookies VALUES ('example.test', 'session', '', ?, '/', 15746918400000000, 1, 1, 1)",
            arguments: [seal(Data(name.utf8), key: key)],
        )
    }
    try cookies.close()
}

@MainActor @Test func fixtureLoginsUseAnInMemoryStoreAndCookiesStayInTheirProfiles() async throws {
    let home = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: home) }
    let locations = BrowserImportLocations(home: home)
    let directory = home.appendingPathComponent(".openarc-test-keychain")
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    let password = Data("stand-in".utf8)
    try password.write(to: directory.appendingPathComponent("Arc Safe Storage"))
    let key = BrowserProfileImporter.derivedKey(fromKeychainPassword: password)
    let root = locations.applicationSupport.appendingPathComponent("Arc/User Data")
    try makeImportProfile(root.appendingPathComponent("Default"), key: key, name: "personal")
    try makeImportProfile(root.appendingPathComponent("Profile 2"), key: key, name: "work")
    let found = try #require(BrowserProfileImporter.detected(locations: locations) { _ in nil }.first)
    let selected = found.selecting(found.profiles)
    try #require(selected.count == 2 && selected.allSatisfy { $0.locations.fixtureHome == home })
    let fixture = SidebarDragFixture()
    let store = ImportPasswordStore()
    fixture.model.passwordStore = store
    _ = await fixture.model.importProfiles(selected, items: [.signIns, .passwords])
    #expect(Set(store.items.keys.map(\.username)) == ["personal", "work"])
    #expect(store.items.values.allSatisfy { $0 == "sample" })
    #expect(fixture.driver.importedCookies.map(\.value) == ["personal"])
    let separate = SidebarDragFixture()
    var created = [BrowserProfile]()
    separate.model.profileDirectories = BrowserSpaceProfileDirectories(
        windowProfile: "Default", profiles: { created }, cachePath: { "/mock/\($0)" },
        createNamedProfile: { name in
            created.append(BrowserProfile(directoryName: "Profile 7", name: name))
            return "Profile 7"
        },
    )
    let before = separate.model.spaces.count
    let fixtureKey = try directory.appendingPathComponent(#require(found.keychainService))
    try FileManager.default.removeItem(at: fixtureKey)
    _ = await separate.model.importProfiles(selected, items: [.signIns])
    #expect(created.isEmpty)
    #expect(separate.driver.importedCookies.isEmpty)
    #expect(separate.model.spaces.count == before)
    try password.write(to: fixtureKey)
    _ = await separate.model.importProfiles(selected, items: [.signIns])
    let paths = Dictionary(uniqueKeysWithValues: zip(
        separate.driver.importedCookies.map(\.value),
        separate.driver.importedCookieProfilePaths,
    ))
    #expect(paths["work"] == .some("/mock/Profile 7"))
    #expect(paths["personal"] == .some(nil))
    #expect(separate.model.spaces.count == before + 1)
    #expect(separate.model.spaceProfilesByID.values.contains("Profile 7"))
    _ = await separate.model.importProfiles(selected, items: [.signIns])
    #expect(created.count == 1)
    #expect(separate.model.spaces.count == before + 1)
}
#endif
