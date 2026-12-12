// Keeps or removes the parity copies' made-up sign-ins (parity.py's `set_logins`). Signed with the copies' own
// identity, the items it adds carry the copies' team in their partition list, and their access lets any application
// read them (as `security -A`), so a copy reads their passwords without a keychain prompt; items `security
// add-generic-password` adds belong to Apple's tools' partition and would ask.
//
//   keychain add SERVICE ACCOUNT LABEL PASSWORD
//   keychain delete SERVICE ACCOUNT

import Foundation
import Security

let arguments = CommandLine.arguments
guard arguments.count >= 4 else {
    FileHandle.standardError.write("usage: keychain add SERVICE ACCOUNT LABEL PASSWORD | delete SERVICE ACCOUNT\n".data(using: .utf8)!)
    exit(2)
}
let query: [String: Any] = [
    kSecClass as String: kSecClassGenericPassword,
    kSecAttrService as String: arguments[2],
    kSecAttrAccount as String: arguments[3],
]
SecItemDelete(query as CFDictionary)
if arguments[1] == "add", arguments.count >= 6 {
    var item = query
    item[kSecAttrLabel as String] = arguments[4]
    item[kSecValueData as String] = Data(arguments[5].utf8)
    var access: SecAccess?
    if SecAccessCreate(arguments[4] as CFString, nil, &access) == errSecSuccess, let access {
        // Reading the secret asks no application to confirm.
        for case let acl as SecACL in SecAccessCopyMatchingACLList(access, kSecACLAuthorizationDecrypt) as? [Any] ?? [] {
            SecACLSetContents(acl, nil, arguments[4] as CFString, [])
        }
        item[kSecAttrAccess as String] = access
    }
    let status = SecItemAdd(item as CFDictionary, nil)
    if status != errSecSuccess {
        FileHandle.standardError.write("SecItemAdd: \(status)\n".data(using: .utf8)!)
        exit(1)
    }
}
