// TestRequestBody.swift

import Foundation

extension URLRequest {
    /// OpenAPI writes on another thread. A temporary lack of bytes is not EOF. Closing the stream while the
    /// writer still has a final chunk can crash its output bridge.
    func readTestBody() -> Data? {
        if let httpBody { return httpBody }
        guard let stream = httpBodyStream else { return nil }
        stream.open()
        defer { stream.close() }
        var body = Data()
        var buffer = [UInt8](repeating: 0, count: 4096)
        while true {
            let count = stream.read(&buffer, maxLength: buffer.count)
            guard count > 0 else { return count == 0 ? body : nil }
            body.append(buffer, count: count)
        }
    }
}
